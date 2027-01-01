# Runs one job on the build box: waits for free memory, starts the container, enforces the time and disk limits,
# and records the result. Started detached by `open-runner run` with the job's folder as $1.
# lib.sh goes in front of this file.
cd "$1" || exit 1
MAX_QUEUED=
. ./meta
job=$PWD
project=$root/projects/$PROJECT
container="open-runner-$ID"

set_state() { printf '%s\n' "$1" > state.new && mv state.new state; }
note() { printf 'open-runner: %s\n' "$1" >> log; }

# The job's copy of the files goes as the job ends; the log, the exit state and the declared results (--out) stay.
# "run --keep-work" leaves it, to "fetch" other files, until the 7 days or the disk limit take it.
drop_work() {
    grep -qx 'KEEP_WORK=1' meta || [ ! -d work ] || wipe "$job/work"
}

finish() { # state, exit code
    rm -f env
    drop_work
    date +%s > ended
    printf '%s\n' "$2" > exit
    set_state "$1"
    remember "$job"
    exit 0
}

# CPU time and the most memory of the job's container, from its cgroup, into the file "usage": "microseconds bytes".
# The cgroup goes when the container ends, so it is read for as long as it runs: the last 0.2 seconds may be missing.
# Where the cgroup can't be read there is no file, and the cost is an estimate.
measure() { # pid of the docker client
    cgroup= usec= peak=0
    while kill -0 "$1" 2>/dev/null; do
        if [ -z "$cgroup" ]; then
            found=$(docker inspect -f '{{.State.Pid}} {{.Id}}' "$container" 2>/dev/null)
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
            [ -z "$usec" ] || echo "$usec $peak" > usage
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
    taken=$(others "$PROJECT" "$job" | while IFS= read -r d; do cat "$d/slot" 2>/dev/null; done)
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
[ -n "$MAX_QUEUED" ] && [ "${2:-}" != worker ] || set_state queued

# Finished jobs are kept for 7 days.
find "$root/jobs" -mindepth 2 -maxdepth 2 -name exit -mtime +7 2>/dev/null | while read -r f; do wipe "${f%/exit}"; done
# The work folders of jobs that could not drop theirs (cut off, or sent by an older open-runner) go here.
sweep_work
sweep_projects
sweep_builds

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
            set_state queued
            exit 1
        ) 9> "$root/lock" && break
        sleep 1
    done
    [ ! -f exit ] || exit 0
fi
[ -f cancel ] && finish cancelled 130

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
    dispatch
fi

ceiling_mb=
soften
use_cache
sh ./run.sh >> log 2>&1 &
client=$!
measure "$client" &
meter=$!
checked=$started
pause=5
result=
while kill -0 "$client" 2>/dev/null; do
    now=$(date +%s)
    if [ -f cancel ]; then
        result=cancelled
    elif [ $((now - started)) -ge "$TIMEOUT" ]; then
        result=timeout
        note "stopped: it ran longer than its limit of $TIMEOUT seconds"
    elif [ $((now - checked)) -ge "$pause" ]; then
        layer=$(docker inspect -s -f '{{.SizeRw}}' "$container" 2>/dev/null)
        mb=$(($(du -sm . 2>/dev/null | cut -f1) + ${layer:-0} / 1048576))
        all=$(($(kept_mb "$PROJECT" "$job") + ${layer:-0} / 1048576))
        if [ "$mb" -gt "$DISK_MB" ]; then
            result=disk-full
            note "stopped: it uses $mb MB of disk, its limit is $DISK_MB MB"
        elif [ "$all" -gt "$limit" ]; then
            # Ended jobs can still go. The caches can't: this job is using them.
            (flock 8; make_room "$PROJECT" "$limit" "$job" keep | sed 's/^/open-runner: /' >> log) 8> "$project/lock"
            all=$(($(kept_mb "$PROJECT" "$job") + ${layer:-0} / 1048576))
            if [ "$all" -gt "$limit" ]; then
                result=disk-full
                # Which limit it was: the project's, not the job's own --disk.
                echo "repo:$limit" > why
                note "stopped: $PROJECT uses $all MB of disk with its caches, its limit is $limit MB (see 'open-runner repo set')"
            fi
        fi
        # Measuring a big folder takes a while: never spend more than a tenth of the time on it.
        checked=$(date +%s)
        pause=$(((checked - now) * 10))
        [ "$pause" -ge 5 ] || pause=5
    fi
    if [ -n "$result" ]; then
        docker kill "$container" >/dev/null 2>&1 || kill "$client" 2>/dev/null
        break
    fi
    sleep 1
done
wait "$client"
code=$?
wait "$meter"

if [ -z "$result" ]; then
    if [ "$code" -eq 0 ]; then
        result=done
    elif [ "$(docker inspect -f '{{.State.OOMKilled}}' "$container" 2>/dev/null)" = true ]; then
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
while IFS= read -r out; do
    to=$(dirname "results/$out")
    # -L: a result that is a link must not stay one, as what it points to goes with the work folder.
    mkdir -p "$to" && docker cp -q -L "$container:/work/$out" "$to/" 2>/dev/null
done < outs
docker rm -f "$container" >/dev/null 2>&1

# The container writes as root: hand the files back, so that they can be fetched, measured and deleted.
if [ "$(id -u)" -ne 0 ]; then
    mkdir -p "$project/cache"
    docker run --rm --network none --user 0 --entrypoint chown -v "$PWD/work:/work" -v "$project/cache:/cache" "$IMAGE" \
        -R "$(id -u):$(id -g)" /work /cache >/dev/null 2>&1 || note "could not take ownership of the files the job wrote"
fi
# Before making room, so that the caches don't go for the sake of files that go anyway.
drop_work
(flock 8; drop_build "$PROJECT" "$job") 8> "$project/lock"
(flock 8; make_room "$PROJECT" "$limit" "$job" caches | sed 's/^/open-runner: /' >> log) 8> "$project/lock"
finish "$result" "$code"
