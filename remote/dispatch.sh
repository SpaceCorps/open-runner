# With "auto" these look at what is in use now, not at what was reserved. Memory: a quarter of it and half of what the
# job may use are free. A job takes a while to grow, so jobs start some time apart.
memory_free() {
    [ $(($(date +%s) - $(stat -c %Y "$root/last_start" 2>/dev/null || echo 0))) -ge 20 ] || return 1
    awk -v mem="$MEM_MB" '/^MemTotal/ { total=$2/1024 } /^MemAvailable/ { free=$2/1024 }
        END { exit !(free >= total/4 && free >= mem/2) }' /proc/meminfo
}

cpu_free() {
    awk -v threads="$(nproc)" '{ exit !($1 < threads*0.9) }' /proc/loadavg
}

# Sets $queued to how many jobs other than $job are queued. True when that is more than $1.
too_many_queued() {
    queued=0
    for d in "$root"/jobs/*/; do
        d=${d%/}
        if [ "$d" != "$job" ] && [ "$(cat "$d/state" 2>/dev/null)" = queued ] && alive "$d"; then
            queued=$((queued + 1))
        fi
    done
    [ "$queued" -gt "$1" ]
}

# Give each admitted job an order on the coordinator, under the reservation lock.
# Two client IDs can have identical timestamps and random suffixes or skewed clocks.
enqueue() {
    number=0
    if [ -f "$root/queue-number" ]; then read -r number < "$root/queue-number" || return 1; fi
    case "$number" in ''|*[!0-9]*) return 1 ;; esac
    printf '%s\n' "$((number+1))" > "$root/queue-number.new" &&
        mv "$root/queue-number.new" "$root/queue-number" &&
        printf '%s\n' "$((number+1))" > queue-number &&
        set_state queued
}

# One band per project rank, each with the three existing job priorities.
# Re-read on every pass for all contenders, without changing CPU shares.
queue_key() {
    setting=normal
    file="$root/project-priorities/$PROJECT"
    if [ -f "$file" ]; then read -r setting < "$file" || setting=normal; fi
    case "$setting" in
        low) rank=$PRIORITY ;;
        high) rank=$((PRIORITY+6)) ;;
        *) rank=$((PRIORITY+3)) ;;
    esac
    # An admission probe comes after admitted peers. Older clients lack a number.
    order=0
    if [ -f "$1/queue-number" ]; then read -r order < "$1/queue-number" || order=0
    elif [ ! -f "$1/state" ]; then order=999999999999999
    fi
}

# Called with the coordinator lock held. Reservations live on the job, so a
# second supervisor cannot claim the same capacity before the first upload.
choose_worker() {
    queue_key "$job"
    auto=0 memory=0 cpus=0
    if auto_budget; then
        auto=1
        if memory_free; then memory=1; fi
        if cpu_free; then cpus=1; fi
    fi
    {
        workers
        for d in "$root"/jobs/*/; do
            d=${d%/}
            [ "$d" != "$job" ] && [ -f "$d/meta" ] || continue
            state=$(cat "$d/state" 2>/dev/null)
            case $state in
                running|queued) ;;
                *) continue ;;
            esac
            assigned=$(cat "$d/worker" 2>/dev/null || echo local)
            if ! alive "$d"; then
                [ "$state" = running ] && [ "$assigned" = local ] &&
                    [ "$(docker inspect -f '{{.State.Running}}' "open-runner-${d##*/}" 2>/dev/null)" = true ] || continue
            fi
            (
                WANT_WORKER=any WANT_OS=any WANT_ARCH=any
                . "$d/meta"
                queue_key "$d"
                echo "$state $assigned $MEM_MB $CPU $rank $ID $WANT_WORKER $WANT_OS $WANT_ARCH $order"
            )
        done
    } | awk -v id="$ID" -v mem="$MEM_MB" -v cpu="$CPU" -v priority="$rank" -v order="$order" \
        -v auto="$auto" -v memory="$memory" -v cpus="$cpus" -v target="$WANT_WORKER" -v os="$WANT_OS" -v arch="$WANT_ARCH" '
        function matches(w,t,o,a,m,c) {
            return (t=="any" || t==w) && (o=="any" || o=="linux" || o==system_os[w]) &&
                (a=="any" || a==machine[w]) && m<=budget[w] && (count==1 || c<=threads[w])
        }
        function full(w) {
            # A full CPU holds back further jobs only: otherwise other work on the box could starve ours.
            if (w=="local" && auto) return !memory || (!cpus && used[w]>0)
            return used[w]+mem>budget[w]
        }
        $1=="worker" {
            names[++count]=$2; up[$2]=($3=="online"); system_os[$2]=$4; machine[$2]=$5
            threads[$2]=$6; budget[$2]=$7; disk[$2]=$8
        }
        $1=="running" { used[$2]+=$3; busy[$2]+=$4 }
        $1=="queued" && ($5>priority || ($5==priority && ($10<order || ($10==order && $6<id)))) {
            for (i=1;i<=count;i++) if (matches(names[i],$7,$8,$9,$3,$4)) blocked[names[i]]=1
        }
        END {
            for (i=1;i<=count;i++) {
                w=names[i]
                if (!matches(w,target,os,arch,mem,cpu)) continue
                possible=1
                if (!up[w] || blocked[w] || full(w) ||
                    (count>1 && (disk[w]<1 || (!(w=="local" && auto) && busy[w]+cpu>threads[w]+0.000001)))) continue
                score=used[w]/budget[w]+busy[w]/threads[w]
                if (best=="" || score<lowest) {best=w; lowest=score}
            }
            if (!possible) print "!"
            else if (best!="") print best
        }'
}

reserve() {
    chosen=$(choose_worker) || return 1
    case "$chosen" in
        "") return 1 ;;
        "!") note "no registered worker fits worker=$WANT_WORKER os=$WANT_OS arch=$WANT_ARCH cpu=$CPU memory=${MEM_MB}M"
             finish rejected 125 ;;
        local) touch "$root/last_start" ;;
        *) cut -d' ' -f1 "$root/workers/$chosen" > address || return 1 ;;
    esac
    echo "$chosen" > worker && set_state running
}

# Stage first, then launch once. Never resubmit after an ambiguous SSH failure.
# Keep the authoritative log and declared results on the coordinator.
dispatch() {
    phase_dispatch=$(monotonic_seconds)
    address=$(cat address)
    remote='cd -P "$HOME/.open-runner-worker/jobs/'"$ID"'" || exit 1; '
    echo "$limit" > limit
    tar -cf - meta run.sh env outs caches supervise.sh ctl.sh limit cache_url work |
        worker_upload_ssh "$address" 'umask 077; base="$HOME/.open-runner-worker"; mkdir -p "$base/jobs" "$base/projects" &&
            mkdir "$base/jobs/'"$ID"'" && cd "$base/jobs/'"$ID"'" && tar -xf - && touch ready' 2>> log ||
        { note "worker upload failed"; finish failed 125; }

    worker_ssh "$address" "$remote"'mv ready launched && {
        setsid nohup sh ./supervise.sh "$PWD" worker </dev/null >/dev/null 2>&1 &
    }' </dev/null 2>> log || note "checking whether the worker started"
    phase dispatch_s "$phase_dispatch"
    rm -f env
    # The original checkout is now on the worker. Fetching undeclared files
    # uses that copy, never stale inputs on the coordinator.
    wipe "$job/work"
    offset=0
    failures=0
    while :; do
        cancel=
        [ ! -f cancel ] || cancel='touch cancel; '
        if worker_ssh "$address" "$remote$cancel"'s=$(cat state 2>/dev/null || echo starting)
            if [ -f exit ]; then s=$(cat state); fi
            case $s in
                running|queued)
                    read -r p b < pid
                    if [ "$b" != "$(cat /proc/sys/kernel/random/boot_id)" ] || ! grep -q "^State:.[^ZX]" "/proc/$p/status" 2>/dev/null; then s=lost; fi ;;
            esac
            echo "$s $(cat exit 2>/dev/null || echo 125)"
            [ ! -f log ] || tail -c +'"$((offset + 1))"' log' </dev/null > reply 2>/dev/null &&
            read -r outcome code < reply && [ "$outcome" != starting ]; then
            failures=0
            tail -n +2 reply > delta
            cat delta >> log || finish failed 125
            offset=$((offset + $(wc -c < delta)))
            rm -f reply delta
            case "$outcome" in
                running|queued) ;;
                done|failed|out-of-memory|disk-full|timeout|cancelled|rejected|lost) break ;;
                *) note "invalid worker response"; finish lost 125 ;;
            esac
        else
            failures=$((failures + 1))
            if [ "$failures" -ge 15 ]; then
                note "worker unreachable, job may still be running; not retrying"
                finish lost 125
            fi
        fi
        sleep 1
    done
    phase_return=$(monotonic_seconds)
    # What the job used was measured on the worker.
    if [ "$outcome" != lost ] && worker_ssh "$address" "$remote"'printf "%s\n" "$(cat usage 2>/dev/null || :)"; cat phases 2>/dev/null || :' </dev/null > usage-and-phases 2>> log; then
        head -n 1 usage-and-phases > usage
        tail -n +2 usage-and-phases > worker-phases.new && mv worker-phases.new worker-phases
        rm -f usage-and-phases
    fi
    if [ -s outs ] && [ "$outcome" != lost ]; then
        mkdir -p results
        if ! worker_ssh "$address" "$remote"'[ -d results ] || mkdir results; tar -cf - -C results .' </dev/null |
            tar --no-same-owner -xf - -C results; then
            note "could not retrieve worker results"
            finish failed 125
        fi
        rmdir results 2>/dev/null || :
    fi
    (flock 8; make_room "$PROJECT" "$limit" "$job" caches | sed 's/^/open-runner: /' >> log) 8> "$project/lock"
    phase coordinator_return_s "$phase_return"
    finish "$outcome" "$code"
}
