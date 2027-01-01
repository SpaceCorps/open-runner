# Runs one job on the build box: waits for free memory, starts the container, enforces the time and disk limits,
# and records the result. Started detached by `open-runner run` with the job's folder as $1.
# lib.sh goes in front of this file.
cd "$1" || exit 1
MAX_QUEUED=
COMPRESS_UPLOAD=0
. ./meta
job=$PWD
project=$root/projects/$PROJECT
container="open-runner-$ID"
# Private mode of the same bundled script, invoked only by the bounded asynchronous watcher.
if [ "${2:-}" = disk-sample ]; then
    disk_snapshot "$3"
    exit $?
fi

# Only completed intervals are emitted. Host-local monotonic clocks avoid wall-clock jumps
# and are never subtracted across machines. The container interval is a Docker receipt.
phase() {
    phase_end=${3:-$(monotonic_seconds)}
    uint "$2" && uint "$phase_end" && [ "$phase_end" -ge "$2" ] || return 0
    printf '%s\t%s\n' "$1" "$((phase_end - $2))" >> phases
}

set_state() { printf '%s\n' "$1" > state.new && mv state.new state; }
note() { printf 'open-runner: %s\n' "$1" >> log; }

# The job's copy of the files goes as the job ends; the log, the exit state and the declared results (--out) stay.
# "run --keep-work" leaves it, to "fetch" other files, until the 7 days or the disk limit take it.
drop_work() {
    grep -qx 'KEEP_WORK=1' meta || [ ! -d work ] || wipe "$job/work"
}

# Normal cleanup retains the existing ownership/cache policy. If Docker cannot confirm
# removal, leave the mounted work/cache alone; a later healthy sweep can reclaim it.
finalize_cleanup() {
    limit=$1
    removed=$(docker_bounded 8 rm -f "$container" 2>&1)
    rc=$?
    if [ "$rc" -ne 0 ] && ! { [ "$rc" -eq 1 ] && case "$removed" in *"o such container"*) true;; *) false;; esac; }; then
        note "Docker did not confirm container cleanup; work/cache cleanup deferred"
        return 1
    fi
    # Confirmed absent: no mounted work/cache is at risk from deferred cleanup.
    rm -f .cleanup-pending
    if [ "$(id -u)" -ne 0 ]; then
        mkdir -p "$project/cache"
        if ! docker_bounded 20 run --rm --network none --user 0 --entrypoint chown -v "$PWD/work:/work" -v "$project/cache:/cache" "$IMAGE" \
            -R "$(id -u):$(id -g)" /work /cache >/dev/null 2>&1; then
            note "could not take ownership of the files the job wrote; work/cache cleanup deferred"
            return 1
        fi
    fi
    drop_work
    (flock 8; drop_build "$PROJECT" "$job") 8> "$project/lock"
    (flock 8; make_room "$PROJECT" "$limit" "$job" caches | sed 's/^/open-runner: /' >> log) 8> "$project/lock"
}
case ${2:-} in
    finalize-cleanup) finalize_cleanup "$3"; exit $? ;;
    drop-work) drop_work; exit $? ;;
esac

finish() { # state, exit code, optional cleanup-already-attempted
    rm -f env
    if [ "${3:-}" != cleanup-attempted ]; then
        run_cleanup_bounded 15 drop-work || note "work cleanup deferred after its deadline"
    fi
    date +%s > ended
    printf '%s\n' "$2" > exit
    set_state "$1"
    remember "$job"
    exit 0
}

# CPU time and the most memory of the job's container, from its cgroup, into the file "usage": "microseconds bytes".
# The cgroup goes when the container ends, so it is read for as long as it runs: the last 0.2 seconds may be missing.
# Where the cgroup can't be read there is no file, and the cost is unknown.
measure() { # pid of the docker client
    cgroup= usec= peak=0
    while kill -0 "$1" 2>/dev/null; do
        if [ -z "$cgroup" ]; then
            found=$(docker_bounded 5 inspect -f '{{.State.Pid}} {{.Id}}' "$container" 2>/dev/null)
            path=$(sed -n 's/^0:://p' "/proc/${found%% *}/cgroup" 2>/dev/null)
            # Only a cgroup that is named after this container: never one of something else.
            case $path in *"${found##* }"*) [ -z "$found" ] || cgroup=/sys/fs/cgroup$path ;; esac
        fi
        if [ -n "$cgroup" ]; then
            while read -r key value; do
                [ "$key" != usage_usec ] || usec=$value
            done 2>/dev/null < "$cgroup/cpu.stat"
            bytes=
            read -r bytes 2>/dev/null < "$cgroup/memory.peak" || read -r bytes 2>/dev/null < "$cgroup/memory.current"
            [ "${bytes:-0}" -le "$peak" ] || peak=$bytes
            [ -z "$usec" ] || { echo "$usec $peak" > usage.new && mv usage.new usage; }
        fi
        sleep 0.2
    done
}

# With an automatic budget --mem is what has to be free for the job to start, not where it dies. It may grow while the
# machine has memory, up to a ceiling that leaves an eighth of it (2 GB at least) to everything else, or what
# $root/job_max_mb says. When the machine does run out, the kernel kills jobs first (oom-score-adj), and a limit set on
# open-runner.slice holds all of them together. A job with OPEN_RUNNER_HARD_MEM=1 keeps the hard limit. run.sh was
# written by the computer that sent the job, with the hard limit: it is changed here.
soften() {
    auto_budget && ! grep -qx 'OPEN_RUNNER_HARD_MEM=1' env 2>/dev/null || return 0
    most=$(cat "$root/job_max_mb" 2>/dev/null)
    ceiling_mb=$(awk -v mem="$MEM_MB" -v most="$most" '/^MemTotal/ {
        total=int($2 / 1024); keep=int(total / 8); if (keep < 2048) keep=2048
        c=most == "" ? total - keep : most + 0; print (c > mem ? c : mem) }' /proc/meminfo)
    swap=$(awk '/^SwapTotal/ { s=int($2 / 4096); print (s < 2048 ? s : 2048) }' /proc/meminfo)
    flags="'--memory=${ceiling_mb}m' '--memory-swap=$((ceiling_mb + swap))m' '--memory-reservation=${MEM_MB}m'"
    flags="$flags '--oom-score-adj=900' '--cgroup-parent=open-runner.slice'"
    sed "/^exec 'docker' 'run' /s/'--memory=[0-9]*m' '--memory-swap=[0-9]*m'/$flags/" run.sh > run.new && mv run.new run.sh
}

# What jobs of one project share must stand being used by several at once. Called with the project's lock held.
share_caches() {
    # cargo locks its downloads with these two files, which lie beside the folders that are shared: shared as well,
    # or jobs would unpack the same crate at once.
    if grep -qE '^usr_local_cargo_(registry|git)-' caches; then
        flags=
        for f in .package-cache .package-cache-mutate; do
            : >> "$project/cache/$f"
            flags="$flags -v \"\$project/cache/$f:/usr/local/cargo/$f\""
        done
        sed "/^exec 'docker' 'run' /s|'--init'|'--init' $flags|" run.sh > run.new && mv run.new run.sh
    fi
    # rustup has no lock: two installs into one folder can break it. Each job that runs has a toolchain folder to
    # itself, and there are as many as jobs have run at once.
    grep -q 'rustup-' caches || return 0
    n=0
    taken=$(in_use "$PROJECT" "$job" | while IFS= read -r d; do cat "$d/slot" 2>/dev/null; done)
    while printf '%s\n' "$taken" | grep -qx "$n"; do n=$((n + 1)); done
    echo "$n" > slot
    [ "$n" -gt 0 ] || return 0
    while IFS= read -r c; do
        case $c in
            *rustup-*)
                mkdir -p "$project/cache/$c.$n"
                sed "/^exec 'docker' 'run' /s|/cache/$c\"|/cache/$c.$n\"|" run.sh > run.new && mv run.new run.sh ;;
        esac
    done < caches
}

# Packages come from the shared cache when one is set and answers as the job starts, and from the public registries as
# before when not. Lock files stay the same either way. cargo gets a config file above /work, which a project's own
# settings win over; pnpm a variable that npm does not read, and npm's only in a folder that pnpm locked. Say no for a
# job with OPEN_RUNNER_NO_CACHE=1.
use_cache() {
    url=$(cache_url cache_url)
    [ -n "$url" ] && ! grep -qx 'OPEN_RUNNER_NO_CACHE=1' env 2>/dev/null || return 0
    if ! answers "$url"; then
        note "the package cache at $url does not answer: packages come from the public registries"
        return 0
    fi
    mkdir -p pkg || return 0
    printf '[source.crates-io]\nreplace-with = "open-runner-cache"\n[source.open-runner-cache]\nregistry = "sparse+%s/crates/"\n' \
        "$url" > pkg/cargo.toml
    flags='-v "$PWD/pkg/cargo.toml:/.cargo/config.toml:ro"'
    # A project with a registry of its own for every package keeps it.
    if ! find work -maxdepth 3 -name .npmrc -not -path '*/node_modules/*' -exec grep -q '^registry=' {} \; -print 2>/dev/null |
        grep -q .; then
        grep -qi '^pnpm_config_registry=' env 2>/dev/null || flags="$flags '--env=pnpm_config_registry=$url/npm/'"
        # npm would write the cache's address into its lock file, so it is told only where no such file is.
        locks=$(find work -maxdepth 3 \( -name pnpm-lock.yaml -o -name package-lock.json -o -name npm-shrinkwrap.json -o \
            -name yarn.lock \) -not -path '*/node_modules/*' -exec basename {} \; 2>/dev/null | sort -u)
        [ "$locks" != pnpm-lock.yaml ] || grep -qi '^npm_config_registry=' env 2>/dev/null ||
            flags="$flags '--env=npm_config_registry=$url/npm/'"
    fi
    sed "/^exec 'docker' 'run' /s|'--init'|'--init' $flags|" run.sh > run.new && mv run.new run.sh
}

: >> log
echo "$$ $boot" > pid
# A worker is sent the address with the job; here it is the box's setting.
[ "${2:-}" = worker ] || { cat "$root/package_cache" 2>/dev/null || :; } > cache_url
# A job that may be refused gets a state only once it is let in, so that those sent at once don't count each other.
if [ "${2:-}" = worker ]; then
    set_state queued
elif [ -z "$MAX_QUEUED" ]; then
    (flock 9 && enqueue) 9> "$root/lock" || { note "cannot record queue order"; finish rejected 125; }
fi

# Finished jobs are kept for 7 days.
find "$root/jobs" -mindepth 2 -maxdepth 2 -name exit -mtime +7 2>/dev/null | while read -r f; do [ -f "${f%/exit}/.cleanup-pending" ] || wipe "${f%/exit}"; done
# The work folders of jobs that could not drop theirs (cut off, or sent by an older open-runner) go here.
sweep_work
sweep_projects
sweep_builds
# Deleting old leftovers is no part of the wait for admission.
phase_entered=$(monotonic_seconds)

if [ "${2:-}" = worker ]; then
    # The coordinator already reserved the resources and supplied a checkout.
    COMMIT=
    mkdir -p "$project"
    printf 'LIMIT_MB=%s\n' "$(cat limit)" > "$project/conf.$ID" && mv "$project/conf.$ID" "$project/conf"
    set_state running
else
    while :; do
        [ -f cancel ] && finish cancelled 130
        refresh_workers
        (
            flock 9
            reserve && exit 0
            [ ! -f state ] || exit 1
            # It can't start now: it joins the queue, unless that is too long already.
            if too_many_queued "$MAX_QUEUED"; then
                echo "$queued" > refused
                note "not queued: $queued job(s) wait already"
                finish rejected 75
            fi
            enqueue || { note "cannot record queue order"; finish rejected 125; }
            exit 1
        ) 9> "$root/lock" && break
        sleep 1
    done
    [ ! -f exit ] || exit 0
fi
[ -f cancel ] && finish cancelled 130

phase_admitted=$(monotonic_seconds)
if [ "${2:-}" != worker ]; then phase admission_s "$phase_entered" "$phase_admitted"; fi
started=$(date +%s)
echo "$started" > started

# Leftovers go before the job starts, while there is still a fifth of the limit left to work in.
mkdir -p "$project"
limit=$(limit_mb "$PROJECT")
(
    flock 8
    make_room "$PROJECT" $((limit * 8 / 10)) "$job" caches | sed 's/^/open-runner: /' >> log
    # The folders for the caches, made by us and not by Docker, so that they are ours.
    [ ! -s address ] || exit 0
    mkdir -p "$project/cache"
    while IFS= read -r c; do mkdir -p "$project/cache/$c"; done < caches
    share_caches
) 8> "$project/lock"

if [ -n "$COMMIT" ]; then
    # Only this commit is copied out of the box's copy of the repository, and the job can't reach that copy.
    if ! (
        export GIT_LFS_SKIP_SMUDGE=1
        git -c init.defaultBranch=main init -q work && cd work && git remote add origin "file://$project/repo.git" &&
            git fetch -q --depth 1 origin "$COMMIT" && git checkout -q FETCH_HEAD &&
            git remote set-url origin "$(git -C "$project/repo.git" remote get-url origin)" || exit 1
        [ ! -f .gitmodules ] || git submodule -q update --init --recursive --depth 1
    ) >> log 2>&1; then
        note "could not check out $COMMIT"
        finish failed 125
    fi
fi

if [ -s address ]; then
    phase coordinator_setup_s "$phase_admitted"
    dispatch
fi

ceiling_mb=
soften
use_cache
phase_launch=$(monotonic_seconds)
phase setup_s "$phase_admitted" "$phase_launch"
sh ./run.sh >> log 2>&1 &
client=$!
measure "$client" &
meter=$!
watch_job
# watch_job returns only after the actual attached client is gone, never on a disk timeout.
wait "$client"
code=$?
phase_exited=$(monotonic_seconds)
phase attached_s "$phase_launch" "$phase_exited"
# One bounded inspection gives an actual container execution receipt, not a split inferred
# from the client lifetime (which may include image pull/startup). Missing receipt stays unknown.
container_info=$(docker_bounded 5 inspect -f '{{.State.StartedAt}} {{.State.FinishedAt}} {{.State.OOMKilled}}' "$container" 2>/dev/null) || container_info=
container_start= container_end= oom=
read -r container_start container_end oom <<EOF
$container_info
EOF
case "$container_start $container_end" in *0001-01-01*) ;; ????-??-??T*Z\ ????-??-??T*Z)
    from=$(date -d "$container_start" +%s 2>/dev/null) || from=
    to=$(date -d "$container_end" +%s 2>/dev/null) || to=
    uint "$from" && uint "$to" && [ "$to" -ge "$from" ] && phase container_s "$from" "$to"
    ;;
    *) ;;
esac
# The meter may itself be waiting on an unresponsive Docker daemon; do not let an optional
# measurement delay the actual result. Its Docker inspection has its own short deadline.
if kill -0 "$meter" 2>/dev/null; then
    kill "$meter" 2>/dev/null || :
else
    wait "$meter" || :
fi

if [ -z "$result" ]; then
    if [ "$code" -eq 0 ]; then
        result=done
    elif [ "$oom" = true ]; then
        result=out-of-memory
        if [ -n "$ceiling_mb" ]; then
            note "ran out of memory: it had $MEM_MB MB set aside (--mem) and may use up to $ceiling_mb MB while the machine has them free, and they ran out"
        else
            note "ran out of memory: its limit is $MEM_MB MB (raise it with --mem)"
        fi
    else
        result=failed
    fi
elif [ "$code" -eq 0 ]; then
    code=137
fi

# Results are copied out through Docker, because a cache folder is mounted over it and not part of ./work.
phase_outputs=$(monotonic_seconds)
while IFS= read -r out; do
    to=$(dirname "results/$out")
    # -L: a result that is a link must not stay one, as what it points to goes with the work folder.
    if ! { mkdir -p "$to" && docker_bounded 120 cp -q -L "$container:/work/$out" "$to/" 2>/dev/null; }; then
        note "could not retrieve declared result $out (Docker copy failed or timed out)"
        if [ "$result" = done ]; then result=failed; code=125; fi
    fi
done < outs
[ ! -s outs ] || phase artifact_copy_s "$phase_outputs"
# Artifact collection and actual exit are already resolved. Do not indefinitely wait on
# optional container removal/chown/cache/disk cleanup before recording the terminal state.
touch .cleanup-pending
run_cleanup_bounded 30 finalize-cleanup "$limit" || note "teardown cleanup deferred after failure or deadline"
phase teardown_s "$phase_exited"
finish "$result" "$code" cleanup-attempted
