# Shared by supervise.sh and ctl.sh, and sent in front of them. Both set $root (the folder of Open Runner on the box) first.
boot=$(cat /proc/sys/kernel/random/boot_id)
DEFAULT_LIMIT_MB=102400

# True when the supervisor of the job in folder $1 still runs (and the box has not restarted since).
alive() {
    [ -f "$1/pid" ] || return 1
    read -r p b < "$1/pid" || return 1
    [ "$b" = "$boot" ] && grep -q "^State:.[^ZX]" "/proc/$p/status" 2>/dev/null
}

# "auto": jobs start while the machine has room, whatever they reserve together. It is a file of its own, so that the
# number in budget_mb stays: a job sent by an older open-runner still reads that one.
auto_budget() { [ -f "$root/budget_auto" ]; }

# With "auto" it is only the most that one job may ask for.
budget_mb() {
    if auto_budget; then
        awk '/^MemTotal/ { print int($2 / 1024 * 0.93) }' /proc/meminfo
    elif [ -s "$root/budget_mb" ]; then cat "$root/budget_mb"; else awk '/^MemTotal/ { print int($2 / 1024 * 0.75) }' /proc/meminfo; fi
}

# Whether the job in folder $1 has ended. One that was cut off counts too, a new one that is still being sent does not.
ended() {
    [ -f "$1/exit" ] || { [ -f "$1/pid" ] && ! alive "$1"; }
}

# The folders of a project's jobs, oldest first.
jobs_of() {
    for d in "$root"/jobs/*/; do
        d=${d%/}
        [ -f "$d/meta" ] && [ "$(. "$d/meta"; echo "$PROJECT")" = "$1" ] && echo "$d"
    done
}

limit_mb() { # project
    # shellcheck disable=SC2030
    (LIMIT_MB=; [ ! -f "$root/projects/$1/conf" ] || . "$root/projects/$1/conf"; echo "${LIMIT_MB:-$DEFAULT_LIMIT_MB}")
}

size_mb() { # paths; those that don't exist count as nothing
    du -scm -- "$@" 2>/dev/null | awk 'END { print $1 + 0 }'
}

# All that a project has on the disk: its caches, its copy of the repository, and its jobs with their logs and results.
project_mb() {
    # Our own paths have no spaces unless the home folder has some, so the list goes through NUL.
    { printf '%s\n' "$root/projects/$1"; jobs_of "$1"; } | tr '\n' '\0' | du -scm --files0-from=- 2>/dev/null | awk 'END { print $1 + 0 }'
}

# The address of a repository of the box, "" for a project of sent folders.
url_of() { (URL=; [ ! -f "$root/projects/$1/conf" ] || . "$root/projects/$1/conf"; echo "$URL"); }

# One line per job that ran, in history/, which outlives the job's folder: what "Costs" counts. Tab separated: see
# history::parse. A worker keeps none, as its coordinator does.
keep() { # name of the line, its fields
    mkdir -p "$root/history" || return 0
    name=$1
    shift
    (IFS=$(printf '\t'); printf '%s\n' "$*") > "$root/history/.$name.$$" && mv "$root/history/.$name.$$" "$root/history/$name"
}
remember() { # job folder
    case $root in */.open-runner-worker) return 0 ;; esac
    # "meta" is run as shell here, outside any container. So only a job's own folder counts: what a job can write,
    # its "work" folder and its caches, may hold files of these names too.
    [ "$(cd -P -- "$1/.." 2>/dev/null && pwd -P)" = "$(cd -P -- "$root/jobs" 2>/dev/null && pwd -P)" ] &&
        [ ! -L "$1" ] && [ -f "$1/meta" ] && [ -f "$1/started" ] || return 0
    (
        ID= PROJECT= COMMIT= CPU= SOURCE= REPOSITORY= TITLE=
        . "$1/meta"
        # A job on a repository of the box is that repository's. A password in its address stays out.
        [ -z "$COMMIT" ] || REPOSITORY=$(url_of "$PROJECT" | sed 's#//[^/@]*@#//#')
        usec= peak=
        [ ! -s "$1/usage" ] || read -r usec peak < "$1/usage"
        end=$(cat "$1/ended" 2>/dev/null || stat -c %Y "$1/log" 2>/dev/null)
        state=lost
        [ ! -f "$1/exit" ] || state=$(cat "$1/state")
        keep "$ID" "$ID" open-runner "$REPOSITORY" "$PROJECT" "$state" "$(cat "$1/started")" "$end" "$CPU" "$usec" "$peak" "$SOURCE" "$TITLE"
        if [ -s "$1/phases" ] || [ -s "$1/worker-phases" ]; then
            mkdir -p "$root/history-phases"
            phase_records "$1" "$ID" > "$root/history-phases/.$ID.$$" && mv "$root/history-phases/.$ID.$$" "$root/history-phases/$ID"
        fi
    )
}

# Separate protocol records: older clients ignore short lines rather than misparse free-text titles.
phase_records() {
    for file in "$1/phases" "$1/worker-phases"; do
        [ ! -f "$file" ] || awk -F '\t' -v id="$2" 'NF==2 && $1 ~ /^[a-z_]+$/ && $2 ~ /^[0-9]+$/ {printf "phase\t%s\t%s\t%s\n", id, $1, $2}' "$file"
    done
}

# Why the command of job folder $1 failed, as far as its log says: tests, build, command (not found) or nothing. Kept in
# the folder, so that a log is read once.
why() {
    if [ ! -f "$1/why" ]; then
        w=
        case $(cat "$1/exit" 2>/dev/null) in
            126 | 127) w=command ;;
            *)
                end=$(tail -n 400 "$1/log" 2>/dev/null)
                if printf '%s\n' "$end" | grep -qE 'test result: FAILED|^FAILS |^FAILED |(^| )[1-9][0-9]* (tests? )?failed'; then
                    w=tests
                elif printf '%s\n' "$end" | grep -qE '^error(\[E[0-9]+\])?:|could not compile|build failed'; then
                    w=build
                fi ;;
        esac
        echo "$w" > "$1/why"
    fi
    cat "$1/why"
}

# Deletes a folder. A job that was cut off may have left files of the container's root in it: Docker deletes those.
wipe() {
    remember "$1"
    rm -rf -- "$1" 2>/dev/null && return
    image=$(timeout -k 2s 5s docker images -q | head -n 1)
    [ -z "$image" ] || timeout -k 2s 15s docker run --rm --network none --user 0 --entrypoint rm -v "$(dirname "$1"):/wipe" "$image" -rf "/wipe/$(basename "$1")" >/dev/null 2>&1
    rm -rf -- "$1"
}

# Deletes the work folders that ended jobs left, unless they were to be kept. Not one that changed in the last ten
# minutes (someone may be fetching from it), nor one whose container still runs without its supervisor.
sweep_work() (
    flock -n 6 || exit 0
    for d in "$root"/jobs/*/; do
        d=${d%/}
        ended "$d" || continue
        if [ ! -f "$d/.cleanup-pending" ]; then
            [ -d "$d/work" ] && [ ! -L "$d/work" ] || continue
            ! grep -qx 'KEEP_WORK=1' "$d/meta" 2>/dev/null || continue
        fi
        [ -z "$(find "$d" -maxdepth 0 -mmin -10 2>/dev/null)" ] || continue
        # Docker outage/timeout is not proof the old container is stopped. Reclaim only
        # confirmed stopped or absent containers; unknown state is left for a later sweep.
        if state=$(timeout -k 2s 5s docker inspect -f '{{.State.Running}}' "open-runner-${d##*/}" 2>&1); then
            [ "$state" = false ] || continue
        else
            case $state in *"No such object"* | *"No such container"*) ;; *) continue ;; esac
        fi
        rm -f "$d/.cleanup-pending"
        [ -d "$d/work" ] && [ ! -L "$d/work" ] || continue
        ! grep -qx 'KEEP_WORK=1' "$d/meta" 2>/dev/null || continue
        wipe "$d/work"
    done
) 6> "$root/sweep.lock"

# True when a job of project $1 other than $2 runs now.
busy() {
    jobs_of "$1" | (
        while IFS= read -r d; do
            [ "$d" != "$2" ] || continue
            [ ! -f "$d/.cleanup-pending" ] || exit 0
            [ "$(cat "$d/state" 2>/dev/null)" = running ] && alive "$d" && exit 0
        done
        exit 1
    )
}

# Retain warm build output by default when the disk has room. The per-project cleanup still
# enforces its normal budget immediately afterwards. Explicit 0/1 retain old operator control.
keep_build_cache() {
    if grep -qx 'OPEN_RUNNER_KEEP_BUILD=1' "$1/env" 2>/dev/null; then return 0; fi
    if grep -qx 'OPEN_RUNNER_KEEP_BUILD=0' "$1/env" 2>/dev/null; then return 1; fi
    # Fail closed with unknown space; protect both an absolute 10 GiB and 10% free.
    df -Pm "$root" | awk 'NR==2 { ok=($2>0 && $4>=10240 && $4/$2>=0.10) } END { exit !ok }'
}

# When storage is constrained or explicitly requested, delete build output once no other job of
# the project runs. Crate downloads go too where the package cache has them.
drop_build() {
    ! keep_build_cache "$2" || return 0
    ! busy "$1" "$2" || return 0
    for c in "$root/projects/$1/cache"/*; do
        [ -d "$c" ] && [ ! -L "$c" ] || continue
        case ${c##*/} in
            target-* | *_target-*) wipe "$c" ;;
            usr_local_cargo_registry-*) [ ! -s "$2/cache_url" ] || wipe "$c" ;;
        esac
    done
}

# Brings project $1 down to $2 MB as far as it can. What goes first is what is missed least: the folders of ended jobs,
# then the caches (unless job $3 is not the only one running), then the logs and results of ended jobs. Says what it did.
make_room() {
    now_mb=$(project_mb "$1")
    [ "$now_mb" -gt "$2" ] || return 0
    before_mb=$now_mb
    for what in work caches jobs; do
        if [ $what = caches ]; then
            [ -d "$root/projects/$1/cache" ] && [ "$4" = caches ] && ! busy "$1" "$3" || continue
            wipe "$root/projects/$1/cache"
            now_mb=$(project_mb "$1")
            [ "$now_mb" -gt "$2" ] || break
            continue
        fi
        jobs_of "$1" > "$root/projects/$1/list"
        while IFS= read -r d; do
            [ "$d" != "$3" ] && ended "$d" && [ ! -f "$d/.cleanup-pending" ] || continue
            if [ $what = work ]; then [ -d "$d/work" ] || continue; wipe "$d/work"; else wipe "$d"; fi
            now_mb=$(project_mb "$1")
            [ "$now_mb" -gt "$2" ] || break
        done < "$root/projects/$1/list"
        [ "$now_mb" -gt "$2" ] || break
    done
    rm -f "$root/projects/$1/list"
    echo "cleaned up $((before_mb - now_mb)) MB of leftovers of $1, it now uses $now_mb MB of its $(limit_mb "$1") MB"
}
