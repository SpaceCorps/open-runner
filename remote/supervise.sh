# Runs one job on the build box: waits for free memory, starts the container, enforces the time and disk limits,
# and records the result. Started detached by `open-runner run` with the job's folder as $1.
# lib.sh goes in front of this file.
cd "$1" || exit 1
. ./meta
job=$PWD
project=$root/projects/$PROJECT
container="open-runner-$ID"

set_state() { printf '%s\n' "$1" > state.new && mv state.new state; }
note() { printf 'open-runner: %s\n' "$1" >> log; }

# Called with the lock held. True when this job is first in the queue and its memory fits.
may_start() {
    used=0
    for d in "$root"/jobs/*/; do
        d=${d%/}
        [ "$d" != "$root/jobs/$ID" ] && [ -f "$d/state" ] && [ -f "$d/meta" ] || continue
        other=$(. "$d/meta"; echo "$ID $PRIORITY $MEM_MB")
        # shellcheck disable=SC2086
        set -- $other
        case $(cat "$d/state") in
            running)
                if alive "$d" || [ "$(docker inspect -f '{{.State.Running}}' "open-runner-$1" 2>/dev/null)" = true ]; then
                    used=$((used + $3))
                fi ;;
            queued)
                alive "$d" || continue
                [ "$2" -gt "$PRIORITY" ] && return 1
                [ "$2" -eq "$PRIORITY" ] && [ "$(printf '%s\n%s\n' "$1" "$ID" | LC_ALL=C sort | head -n 1)" = "$1" ] && return 1 ;;
        esac
    done
    [ $((used + MEM_MB)) -le "$(budget_mb)" ]
}

finish() { # state, exit code
    rm -f env
    date +%s > ended
    printf '%s\n' "$2" > exit
    set_state "$1"
    exit 0
}

: >> log
echo "$$ $boot" > pid
set_state queued

# Finished jobs are kept for 7 days.
find "$root/jobs" -mindepth 2 -maxdepth 2 -name exit -mtime +7 2>/dev/null | while read -r f; do wipe "${f%/exit}"; done

if [ "$MEM_MB" -gt "$(budget_mb)" ]; then
    note "this job asks for $MEM_MB MB, but jobs may use $(budget_mb) MB in total (see 'open-runner budget')"
    finish rejected 125
fi

while :; do
    [ -f cancel ] && finish cancelled 130
    (
        flock 9
        may_start && set_state running
    ) 9> "$root/lock" && break
    sleep 1
done

started=$(date +%s)
echo "$started" > started

# Leftovers go before the job starts, while there is still a fifth of the limit left to work in.
mkdir -p "$project"
limit=$(limit_mb "$PROJECT")
(
    flock 8
    make_room "$PROJECT" $((limit * 8 / 10)) "$job" caches | sed 's/^/open-runner: /' >> log
    # The folders for the caches, made by us and not by Docker, so that they are ours.
    while IFS= read -r c; do mkdir -p "$project/cache/$c"; done < caches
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

sh ./run.sh >> log 2>&1 &
client=$!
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
        all=$(($(project_mb "$PROJECT") + ${layer:-0} / 1048576))
        if [ "$mb" -gt "$DISK_MB" ]; then
            result=disk-full
            note "stopped: it uses $mb MB of disk, its limit is $DISK_MB MB"
        elif [ "$all" -gt "$limit" ]; then
            # Ended jobs can still go. The caches can't: this job is using them.
            (flock 8; make_room "$PROJECT" "$limit" "$job" keep | sed 's/^/open-runner: /' >> log) 8> "$project/lock"
            all=$(($(project_mb "$PROJECT") + ${layer:-0} / 1048576))
            if [ "$all" -gt "$limit" ]; then
                result=disk-full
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

if [ -z "$result" ]; then
    if [ "$code" -eq 0 ]; then
        result=done
    elif [ "$(docker inspect -f '{{.State.OOMKilled}}' "$container" 2>/dev/null)" = true ]; then
        result=out-of-memory
        note "ran out of memory: its limit is $MEM_MB MB (raise it with --mem)"
    else
        result=failed
    fi
elif [ "$code" -eq 0 ]; then
    code=137
fi

# Results are copied out through Docker, because a cache folder is mounted over it and not part of ./work.
while IFS= read -r out; do
    to=$(dirname "results/$out")
    mkdir -p "$to" && docker cp -q "$container:/work/$out" "$to/" 2>/dev/null
done < outs
docker rm -f "$container" >/dev/null 2>&1

# The container writes as root: hand the files back, so that they can be fetched, measured and deleted.
if [ "$(id -u)" -ne 0 ]; then
    mkdir -p "$project/cache"
    docker run --rm --network none --user 0 --entrypoint chown -v "$PWD/work:/work" -v "$project/cache:/cache" "$IMAGE" \
        -R "$(id -u):$(id -g)" /work /cache >/dev/null 2>&1 || note "could not take ownership of the files the job wrote"
fi
(flock 8; make_room "$PROJECT" "$limit" "$job" caches | sed 's/^/open-runner: /' >> log) 8> "$project/lock"
finish "$result" "$code"
