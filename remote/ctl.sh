# Small commands on the build box, sent over ssh by `open-runner`: sh -s -- <command> [args]
# lib.sh goes in front of this file.
jobs=$root/jobs
mkdir -p "$jobs" "$root/projects"

# The state in words. A job whose supervisor is gone without a result was cut off, for example by a restart.
state() {
    s=$(cat "$1/state" 2>/dev/null) || {
        # A job that never got a state was cut off while it was sent. After an hour it counts as lost, so it can go.
        s=starting
        [ -z "$(find "$1" -maxdepth 0 -mmin +60 2>/dev/null)" ] || alive "$1" || s=lost
    }
    case $s in queued | running) alive "$1" || s=lost ;; esac
    echo "$s"
}

# A full id, a part of one that fits only one job, or "last".
find_job() {
    if [ "$1" = last ]; then
        found=$(ls "$jobs" | LC_ALL=C sort | tail -n 1)
    else
        found=$(ls "$jobs" | grep -F -- "$1")
    fi
    [ -n "$found" ] || { echo "open-runner: no job matches '$1'" >&2; exit 3; }
    [ "$(printf '%s\n' "$found" | wc -l)" -eq 1 ] || { echo "open-runner: '$1' fits more than one job" >&2; exit 3; }
    dir=$jobs/$found
}

# One line per job, tab separated: see Job::parse. The command comes last, because it is the only free text.
list() {
    for d in "$jobs"/*/; do
        d=${d%/}
        [ -f "$d/meta" ] || continue
        (
            SOURCE= FOLDER= REPOSITORY=
            . "$d/meta"
            # A job on a repository of the box is that repository's.
            [ -z "$COMMIT" ] || REPOSITORY=$(url_of "$PROJECT")
            now=$(state "$d")
            because=
            [ "$now" != failed ] || because=$(why "$d")
            [ "$now" != disk-full ] || because=$(cat "$d/why" 2>/dev/null)
            printf '%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\n' "$ID" "$now" "$(cat "$d/exit" 2>/dev/null)" \
                "$(cat "$d/started" 2>/dev/null)" "$(cat "$d/ended" 2>/dev/null)" "$CPU" "$MEM_MB" "$DISK_MB" "$TIMEOUT" "$PRIORITY" \
                "$IMAGE" "$PROJECT" "$COMMIT" "$(cat "$d/worker" 2>/dev/null)" "${WANT_OS:-any}" "${WANT_ARCH:-any}" "${WANT_WORKER:-any}" "$SOURCE" "$FOLDER" "$REPOSITORY" "$because" "$TITLE"
            phase_records "$d" "$ID"
        )
    done
}

box() {
    echo "name $(uname -n)"
    echo "now $(date +%s)"
    echo "threads $(nproc)"
    echo "load $(cut -d' ' -f1 /proc/loadavg)"
    # The actual busy threads over up to the last minute, separate from runnable/IO-wait load.
    if sample=$(cpu_sample); then
        reading=$(cpu_record "$root/cpu-history-local" $sample)
        if [ -n "$reading" ]; then
            set -- $reading
            echo "cpu_busy_1m $1"
            echo "cpu_window_s $2"
        fi
    fi
    # The part of the last 10 seconds in which every task that wanted to run waited for the disk.
    awk '/^full/ { sub("avg10=", "", $2); printf "disk_wait %d\n", $2 }' /proc/pressure/io 2>/dev/null
    awk '/^MemTotal/ { print "mem_mb", int($2 / 1024) } /^MemAvailable/ { print "mem_free_mb", int($2 / 1024) }' /proc/meminfo
    df -Pm "$root" | awk 'NR == 2 { print "disk_mb", $2; print "disk_free_mb", $4 }'
    echo "budget_mb $(budget_mb)"
    if auto_budget; then echo "budget_auto 1"; fi
}

# Whether $2 lies inside $1 once links are followed: a job may have written a link that leads out of its folder.
inside() {
    case $(realpath -m -- "$2") in "$(realpath -- "$1")"/*) ;; *) return 1 ;; esac
}

# Sets $from to the folder that holds $1: the copied results, or the job's own folder.
locate() {
    from=$dir/work
    [ -e "$dir/results/$1" ] && from=$dir/results
    { [ -e "$from/$1" ] || [ -L "$from/$1" ]; } && inside "$dir" "$(dirname "$from/$1")" && return
    echo "open-runner: $1 is not in $found. Only what --out names is kept after a job ends; for other files use" \
        "'run --keep-work' (inside a cache, only --out brings it back)" >&2
    exit 4
}

need_project() {
    [ -d "$root/projects/$1" ] || { echo "open-runner: there is no repository or project '$1'" >&2; exit 3; }
}

conf() { # project, url, limit
    printf "URL='%s'\nLIMIT_MB=%s\n" "$2" "$3" > "$root/projects/$1/conf.new" && mv "$root/projects/$1/conf.new" "$root/projects/$1/conf"
}

# git that fails instead of asking for a password.
quiet_git() { GIT_TERMINAL_PROMPT=0 GIT_SSH_COMMAND='ssh -o BatchMode=yes -o StrictHostKeyChecking=accept-new' git "$@"; }

# GitHub Actions runners that are services here, and their jobs of the last week, from the system log. See runners::parse.
# Without the right to read that log (group adm or systemd-journal) there are no jobs.
runners() { # since when; "usage" to add what the hooks measured
    command -v journalctl >/dev/null || return 0
    # What a queued job of GitHub Actions must ask for to run here.
    printf 'box\t%s\t%s\n' "$(uname -n)" "$(uname -m)"
    # Also the stopped ones that are not loaded: a runner that waits to be started still takes jobs, and has old ones.
    {
        systemctl list-units --all --plain --no-legend 'actions.runner.*' 2>/dev/null | awk '{ print $1, $3 }'
        systemctl list-unit-files --no-legend 'actions.runner.*' 2>/dev/null | awk '{ print $1, "inactive" }'
    } | awk '$1 ~ /[.]service$/ && $1 !~ /@/ && !seen[$1]++' | while read -r unit active; do
        name=${unit%.service}
        scope=${name#actions.runner.}
        scope=${scope%.*}
        name=${name##*.}
        printf 'runner\t%s\t%s\t%s\n' "$name" "$active" "$scope"
        {
            [ "${2:-}" != usage ] || journalctl -q -t open-runner-cost --since="$1" -o short-unix --no-pager --grep="^$name \\| "
            journalctl -q -u "$unit" --since="$1" -o short-unix --no-pager --grep='Z: (Running job: |Job .* completed with result: )'
            journalctl -q -t open-runner-ci --since="$1" -o short-unix --no-pager --grep="^$name \\| "
        } 2>/dev/null | LC_ALL=C sort -n | awk -v runner="$name" -v active="$active" '
            function put(end, result) {
                if (job != "") printf "job\t%s\t%d\t%s\t%s\t%s\t%s\n", runner, start, end, result, info, job
                if (job != "" && used != "") printf "used\t%s\t%d\t%s\n", runner, start, used
                job = ""; used = ""
            }
            / open-runner-cost(\[[0-9]+\])?: / {
                sub(/^.*open-runner-cost(\[[0-9]+\])?: [^ ]* \| /, "")
                sub(/ \| /, "\t")
                if (job != "") used = $0
                next
            }
            BEGIN { none = "\t\t\t"; info = none }
            / open-runner-ci(\[[0-9]+\])?: / {
                sub(/^.*open-runner-ci(\[[0-9]+\])?: [^ ]* \| /, "")
                for (i = 0; i < 3; i++) sub(/ \| /, "\t")
                if (job != "") info = $0
                next
            }
            /Z: Running job: / { put("", "lost"); start = $1; info = none; sub(/^.*Z: Running job: /, ""); job = $0; next }
            { end = int($1); sub(/^.* completed with result: /, ""); put(end, $0) }
            END { put("", active == "active" ? "running" : "lost") }'
    done
}

# Brings the history up to date and prints it: the jobs that ended and are still here, and those of the GitHub runners
# in the system log. All of that log the first time, then from a day before the last look.
collect_history() {
    mkdir -p "$root/history"
    for d in "$jobs"/*/; do
        d=${d%/}
        [ -f "$d/meta" ] && ! recorded "$d" && ended "$d" && remember "$d"
    done
    since=@0
    [ ! -f "$root/history/.collected" ] || since=@$(($(stat -c %Y "$root/history/.collected") - 86400))
    now=$(date +%s)
    # One program makes all the lines, and a line that is already saved starts none: almost all are, every time.
    runners "$since" usage | awk -F '\t' '
        $1 == "job" && $4 != "" { key[++n] = $2 FS $3; line[$2 FS $3] = $0 }
        $1 == "used" { used[$2 FS $3] = $4 FS $5 }
        END {
            for (i = 1; i <= n; i++) {
                k = key[i]
                $0 = line[k] FS (k in used ? used[k] : FS)
                id = "gh-" $2 "-" $3; gsub(/[^A-Za-z0-9._-]/, "_", id)
                title = $9 == "" ? $10 : $9 " / " $10
                state = $5 == "Succeeded" ? "done" : $5 == "Canceled" ? "cancelled" : tolower($5)
                print id, "github", $6, "", state, $3, $4, "", $11, $12, $2, title
            }
        }' OFS='\t' |
        while IFS= read -r row; do
            old=$root/history/${row%%"$TAB"*}
            if [ -f "$old" ]; then
                have=
                IFS= read -r have < "$old"
                [ "$have" != "$row" ] || continue
                # A measured line is never replaced by an estimate: the log may no longer have what the hook said.
                [ -z "$(cpu_time "$have")" ] || [ -n "$(cpu_time "$row")" ] || continue
            fi
            printf '%s\n' "$row" > "$root/history/.row" && mv "$root/history/.row" "$old"
        done
    rm -f "$root/history/.row"
    touch -d "@$now" "$root/history/.collected"
    saved_history
}

# The CPU time of a line of the history, its 9th field: empty for an estimate. Without starting a program.
cpu_time() {
    rest=$1
    for _ in 1 2 3 4 5 6 7 8; do rest=${rest#*"$TAB"}; done
    printf %s "${rest%%"$TAB"*}"
}

# The history as it was last brought up to date, at once.
saved_history() {
    [ -d "$root/history" ] || return 0
    find "$root/history" -maxdepth 1 -type f ! -name '.*' -exec cat {} + | tr '\r' ' '
    [ ! -d "$root/history-phases" ] || find "$root/history-phases" -maxdepth 1 -type f ! -name '.*' -exec cat {} +
}

# One reading of a machine by RustTaskManager's command line tool, for the Task Manager page, compressed. Read only. The
# machine needs "rtm" (see README). The page works out the rates from two readings, so nothing here waits.
tasks_probe='
    rtm=$(command -v rtm) || rtm=$HOME/.cargo/bin/rtm
    [ -x "$rtm" ] || { printf "{\"missing\":true,\"host\":\"%s\"}\n" "$(uname -n)" | gzip -n; exit 0; }
    d=$(mktemp -d) || exit 1
    trap "rm -rf \"$d\"" EXIT
    if "$rtm" reading $flag >"$d/out" 2>"$d/err"; then
        gzip -1 -n -c "$d/out"
    elif grep -q "unrecognized subcommand" "$d/err"; then
        printf "{\"outdated\":true,\"host\":\"%s\"}\n" "$(uname -n)" | gzip -n
    else
        cat "$d/err" >&2
        exit 1
    fi
'

tasks() { # machine: "local" or a registered worker; "ports" to list the open ports too
    probe="flag=
$tasks_probe"
    [ "${2:-}" != ports ] || probe="flag=--ports
$tasks_probe"
    if [ "$1" = local ]; then
        sh -c "$probe" </dev/null
        return
    fi
    [ -f "$root/workers/$1" ] || { echo "open-runner: there is no machine '$1'" >&2; exit 3; }
    read -r address _ < "$root/workers/$1"
    worker_ssh "$address" "$probe" </dev/null || { echo "open-runner: could not read the processes of $1" >&2; exit 5; }
}

# Ends processes of a machine for the Task Manager page: see end.sh, which is in $task_end.
end_tasks() { # machine, "end" or "kill", PID:START...
    machine=$1
    shift
    # They become a part of a command: only these characters.
    for word; do
        case $word in end | kill) ;; *[!0-9:]* | '') echo "open-runner: '$word' is not a process" >&2; exit 2 ;; esac
    done
    start='proc=/proc self=$$'
    if [ "$machine" = local ]; then
        sh -c "$start
$task_end" sh "$@" </dev/null
        return
    fi
    case $machine in *[!a-z0-9._-]* | .*) echo "open-runner: there is no machine '$machine'" >&2; exit 3 ;; esac
    [ -f "$root/workers/$machine" ] || { echo "open-runner: there is no machine '$machine'" >&2; exit 3; }
    read -r address _ < "$root/workers/$machine"
    worker_ssh "$address" "$start
set -- $*
$task_end" </dev/null || { echo "open-runner: could not end processes of $machine" >&2; exit 5; }
}

cmd=$1
shift
case $cmd in
    list) list ;;
    worker-add) register "$@" ;;
    worker-remove) unregister "$1" ;;
    overview) refresh_workers; box; workers; upload_records; echo; list ;;
    box) box ;;
    project-priority)
        case "$1" in ''|-*|*-|*[!a-z0-9-]*) echo "invalid project key" >&2; exit 2 ;; esac
        (
            flock 9 || exit 1
            dir="$root/project-priorities"
            file="$dir/$1"
            case "$2" in
                show) ;;
                normal) rm -f "$file" || exit 1 ;;
                low|high)
                    mkdir -p "$dir" && printf '%s\n' "$2" > "$file.new" && mv "$file.new" "$file" || exit 1 ;;
                *) echo "invalid project priority" >&2; exit 2 ;;
            esac
            value=normal
            if [ -f "$file" ]; then read -r value < "$file" || exit 1; fi
            printf '%s %s\n' "$1" "$value"
        ) 9> "$root/lock" ;;
    room) # max_queued, id, mem_mb, cpu, priority, os, arch, worker, project: prints the queued jobs if it is too many
        ID=$2 MEM_MB=$3 CPU=$4 PRIORITY=$5 WANT_OS=$6 WANT_ARCH=$7 WANT_WORKER=$8 PROJECT=$9
        job=$jobs/$ID
        refresh_workers
        (
            flock 9
            if too_many_queued "$1" && [ -z "$(choose_worker)" ]; then echo "$queued"; fi
        ) 9> "$root/lock" ;;
    admission) # id: waits until the box has decided on a new job; a refused one is deleted and the queued jobs printed
        find_job "$1"
        n=0
        while [ ! -f "$dir/state" ] && [ "$n" -lt 600 ]; do
            sleep 0.1
            n=$((n + 1))
        done
        if [ -f "$dir/refused" ]; then
            cat "$dir/refused"
            wipe "$dir"
        fi ;;
    runners) runners -7days ;;
    history) collect_history ;;
    history-saved) saved_history ;;
    tasks) tasks "$@" ;;
    task-end) end_tasks "$@" ;;
    status)
        find_job "$1"
        printf '%s\t%s\t%s\n' "$found" "$(state "$dir")" "$(cat "$dir/exit" 2>/dev/null || echo -)" ;;
    follow)
        find_job "$1"
        told=
        while :; do
            s=$(state "$dir")
            case $s in queued | starting) ;; *) break ;; esac
            [ -n "$told" ] || { [ "$s" = queued ] && sleep 1 && [ "$(state "$dir")" = queued ] && told=1 && echo "open-runner: waiting for a compatible worker with free capacity" >&2; }
            sleep 0.3
        done
        # PID 1 inside a container may leave zombies around after the job ends.
        # Read exactly the bytes measured each time, then drain the final log.
        pos=0
        while [ "$(state "$dir")" = running ]; do
            size=$(wc -c < "$dir/log") || exit 1
            if [ "$size" -gt "$pos" ]; then
                tail -c "+$((pos + 1))" "$dir/log" | head -c "$((size - pos))" || exit 1
                pos=$size
            fi
            sleep 0.2
        done
        tail -c "+$((pos + 1))" "$dir/log" ;;
    logs) find_job "$1"; cat "$dir/log" ;;
    cancel)
        find_job "$1"
        s=$(state "$dir")
        case $s in
            queued | running) : > "$dir/cancel"; echo "cancelling $found" ;;
            lost)
                if [ -s "$dir/address" ]; then
                    worker_ssh "$(cat "$dir/address")" "sh \"\$HOME/.open-runner-worker/jobs/$found/ctl.sh\" cancel '$found'" </dev/null
                    exit $?
                fi
                docker rm -f "open-runner-$found" >/dev/null 2>&1; echo "$found was cut off earlier; its container is removed" ;;
            *) echo "$found has already ended ($s)" ;;
        esac ;;
    fetch)
        find_job "$1"
        shift
        if [ -s "$dir/address" ]; then
            # Explicit paths may be outside --out. Ask the worker to perform
            # the same path validation against the actual working directory.
            args=
            for p in "$@"; do
                args="$args '$(printf '%s' "$p" | sed "s/'/'\\\\''/g")'"
            done
            worker_ssh "$(cat "$dir/address")" "sh \"\$HOME/.open-runner-worker/jobs/$found/ctl.sh\" fetch '$found'$args" </dev/null
            exit $?
        fi
        for p in "$@"; do
            shift
            locate "$p"
            set -- "$@" -C "$from" "./$p"
        done
        exec tar -cf - "$@" ;;
    read)
        find_job "$1"
        locate "$2"
        [ -f "$from/$2" ] && inside "$dir" "$from/$2" || { echo "open-runner: $2 is not a file" >&2; exit 4; }
        exec cat "$from/$2" ;;
    files)
        find_job "$1"
        [ ! -d "$dir/results" ] || { cd "$dir/results" && find . -type f -printf '%s\t%P\n' | LC_ALL=C sort -k2 | head -n 1000; } ;;
    results)
        find_job "$1"
        [ -d "$dir/results" ] || { echo "open-runner: $found has no results" >&2; exit 4; }
        exec tar -cf - -C "$dir/results" . ;;
    tail) # the log from byte $2 on (or its last part, for -1), after a line with the byte it starts at
        find_job "$1"
        from=$2
        size=$(wc -c < "$dir/log" 2>/dev/null || echo 0)
        [ "$from" -ge 0 ] || from=$((size > 262144 ? size - 262144 : 0))
        echo "$from"
        [ "$size" -le "$from" ] || tail -c "+$((from + 1))" "$dir/log" | head -c 262144 ;;
    clean)
        clean_uploads
        for d in "$jobs"/*/; do
            d=${d%/}
            case $(state "$d") in
                queued | running | starting) ;;
                lost) docker rm -f "open-runner-${d##*/}" >/dev/null 2>&1; wipe "$d" && echo "removed ${d##*/}" ;;
                *) wipe "$d" && echo "removed ${d##*/}" ;;
            esac
        done
        sweep_projects
        sweep_builds ;;
    repo-add) # name, url, limit
        name=$1
        command -v git >/dev/null || { echo "open-runner: the box has no git" >&2; exit 5; }
        [ -z "$(url_of "$name")" ] || { echo "open-runner: there is already a repository '$name' (use --name for another name)" >&2; exit 3; }
        (
            flock 8
            wipe "$root/projects/$name/repo.git"
            if ! quiet_git clone -q --bare -- "$2" "$root/projects/$name/repo.git"; then
                wipe "$root/projects/$name/repo.git"
                [ -f "$root/projects/$name/conf" ] || [ -d "$root/projects/$name/cache" ] || wipe "$root/projects/$name"
                echo "open-runner: the box could not clone $2. For a private repository, give $(id -un)@$(uname -n) access, for example with a deploy key" >&2
                exit 5
            fi
            git -C "$root/projects/$name/repo.git" config uploadpack.allowAnySHA1InWant true
            conf "$name" "$2" "$3"
        ) 8> "$(mkdir -p "$root/projects/$name"; echo "$root/projects/$name/lock")" ;;
    repo-list)
        for d in "$root"/projects/*/; do
            d=${d%/}
            [ -d "$d" ] || continue
            n=${d##*/}
            printf '%s\t%s\t%s\t%s\t%s\t%s\n' "$n" "$(url_of "$n")" "$(limit_mb "$n")" "$(project_mb "$n")" "$(size_mb "$d/cache")" "$(jobs_of "$n" | wc -l)"
        done ;;
    repo-set) # name, limit
        need_project "$1"
        # Under the lock, as a sweep may be deleting an entry that has no limit yet.
        (
            flock 8
            need_project "$1"
            conf "$1" "$(url_of "$1")" "$2"
        ) 8> "$root/projects/$1/lock" ;;
    repo-clean) # name: all but the repository itself and its settings
        need_project "$1"
        busy "$1" '' && { echo "open-runner: a job of $1 is running" >&2; exit 6; }
        before=$(project_mb "$1")
        (
            flock 8
            wipe "$root/projects/$1/cache"
            jobs_of "$1" | while IFS= read -r d; do ended "$d" && wipe "$d"; done
        ) 8> "$root/projects/$1/lock"
        echo "freed $((before - $(project_mb "$1"))) MB" ;;
    repo-remove)
        need_project "$1"
        jobs_of "$1" | while IFS= read -r d; do ended "$d" || exit 1; done || { echo "open-runner: a job of $1 is running or waiting" >&2; exit 6; }
        jobs_of "$1" | while IFS= read -r d; do wipe "$d"; done
        wipe "$root/projects/$1"
        echo "removed $1" ;;
    resolve) # name, ref: gets the newest commits; prints the commit, then the repository's open-runner.toml
        [ -n "$(url_of "$1")" ] || { echo "open-runner: there is no repository '$1' on the box" >&2; exit 3; }
        cd "$root/projects/$1/repo.git" || exit 1
        (flock 8; quiet_git fetch -q --prune --tags --force origin '+refs/heads/*:refs/heads/*') 8> "$root/projects/$1/lock" ||
            { echo "open-runner: could not get the newest commits of $1" >&2; exit 5; }
        commit=$(git rev-parse -q --verify "$2^{commit}") || { echo "open-runner: $1 has no branch, tag or commit '$2'" >&2; exit 3; }
        echo "$commit"
        git show "$commit:open-runner.toml" 2>/dev/null || true ;;
    docker-list) docker system df --format '{{.Type}}\t{{.Size}}\t{{.Reclaimable}}' ;;
    docker-clean) # what no container uses and is older than a week, whoever made it
        docker image prune -af --filter until=168h | tail -n 1
        docker builder prune -af --filter until=168h | tail -n 1 ;;
    budget)
        case ${1:-} in
            '') ;;
            auto) : > "$root/budget_auto" ;;
            *) echo "$1" > "$root/budget_mb"; rm -f "$root/budget_auto" ;;
        esac
        budget_mb ;;
    cache) # "set URL" or "set" alone to use none; then, and alone, the address and whether it answers from here
        if [ "${1:-}" = set ]; then
            if [ -n "${2:-}" ]; then echo "$2" > "$root/package_cache"; else rm -f "$root/package_cache"; fi
            share_cache_url
        fi
        url=$(cache_url "$root/package_cache")
        up=0
        [ -z "$url" ] || ! answers "$url" || up=1
        printf '%s\t%s\n' "$url" "$up" ;;
    check)
        ok=0
        for t in docker flock setsid tar tail awk du timeout; do command -v $t >/dev/null || { echo "missing: $t"; ok=1; }; done
        docker info >/dev/null 2>&1 || { echo "docker does not answer for user $(id -un)"; ok=1; }
        echo "$(nproc) CPU threads, $(awk '/^MemTotal/ { print int($2 / 1048576) }' /proc/meminfo) GB of memory, $(df -Ph "$root" | awk 'NR == 2 { print $4 }') of disk free"
        exit $ok ;;
esac
