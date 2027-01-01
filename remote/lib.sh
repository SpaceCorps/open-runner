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

# The folder of job $1's own caches among its project's caches, "" when it has none.
build_of() { sed -n 's|^\(folder-[0-9a-f]*\)/.*|\1|p' "$1/caches" 2>/dev/null | head -n 1; }

# The folders of the jobs of project $1 that run now, other than job $2.
others() {
    jobs_of "$1" | while IFS= read -r d; do
        [ "$d" != "$2" ] && [ "$(cat "$d/state" 2>/dev/null)" = running ] && alive "$d" && echo "$d"
    done
}

# The folders of the jobs of project $1, other than job $2, that may use its caches: those that run, and those that
# ended while Docker did not confirm that their container is gone.
in_use() {
    jobs_of "$1" | while IFS= read -r d; do
        [ "$d" != "$2" ] || continue
        if [ -f "$d/.cleanup-pending" ] || { [ "$(cat "$d/state" 2>/dev/null)" = running ] && alive "$d"; }; then
            echo "$d"
        fi
    done
}

# The folder of the caches that job $1 still builds in on this box, "" when its command is over, or when it runs on a
# worker, which has its own copy.
building_of() { [ -f "$1/built" ] || [ -s "$1/address" ] || build_of "$1"; }

# What counts against project $1's limit for its job $2: all that is kept, and what $2 uses. The job folders of other
# jobs that run now, and the folders of caches they still build in, are theirs, so that jobs of one repository don't
# stop each other.
kept_mb() {
    mine=$(build_of "$2")
    all_mb=$(project_mb "$1")
    theirs_mb=$(others "$1" "$2" | while IFS= read -r d; do
        printf '%s\n' "$d"
        f=$(building_of "$d")
        [ -z "$f" ] || [ "$f" = "$mine" ] || printf '%s\n' "$root/projects/$1/cache/$f"
    done | tr '\n' '\0' | du -scm --files0-from=- 2>/dev/null | awk 'END { print $1 + 0 }')
    echo $((all_mb > theirs_mb ? all_mb - theirs_mb : 0))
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
# Whether the job of folder $1 has its line in history/. A line from before it held the folder gets it now, while the
# job's folder is still there to say.
# It is asked for every job's folder on every look, so it starts no program for a line that is as it should be.
TAB=$(printf '\t')
recorded() {
    f=$root/history/${1##*/}
    [ -f "$f" ] || return 1
    line= tabs=0
    IFS= read -r line < "$f"
    while [ "$line" != "${line#*"$TAB"}" ]; do
        line=${line#*"$TAB"} tabs=$((tabs + 1))
    done
    [ "$tabs" != 11 ] ||
        keep "${1##*/}" "$(cat "$f")" "$([ -L "$1" ] || { FOLDER='' && . "$1/meta" && printf %s "$FOLDER"; })"
}
remember() { # job folder
    case $root in */.open-runner-worker) return 0 ;; esac
    # "meta" is run as shell here, outside any container. So only a job's own folder counts: what a job can write,
    # its "work" folder and its caches, may hold files of these names too.
    [ "$(cd -P -- "$1/.." 2>/dev/null && pwd -P)" = "$(cd -P -- "$root/jobs" 2>/dev/null && pwd -P)" ] &&
        [ ! -L "$1" ] && [ -f "$1/meta" ] && [ -f "$1/started" ] || return 0
    (
        ID= PROJECT= COMMIT= CPU= SOURCE= REPOSITORY= TITLE= FOLDER=
        . "$1/meta"
        # A job on a repository of the box is that repository's. A password in its address stays out.
        [ -z "$COMMIT" ] || REPOSITORY=$(url_of "$PROJECT" | sed 's#//[^/@]*@#//#')
        usec= peak=
        [ ! -s "$1/usage" ] || read -r usec peak < "$1/usage"
        end=$(cat "$1/ended" 2>/dev/null || stat -c %Y "$1/log" 2>/dev/null)
        state=lost
        [ ! -f "$1/exit" ] || state=$(cat "$1/state")
        keep "$ID" "$ID" open-runner "$REPOSITORY" "$PROJECT" "$state" "$(cat "$1/started")" "$end" "$CPU" "$usec" "$peak" "$SOURCE" "$TITLE" "$FOLDER"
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

# Deletes the projects that have no job left and nothing set: no repository was added and no limit chosen, so they are
# only what jobs from folders left behind, caches included. A worker's "conf" is sent with each job, so it sets nothing.
sweep_projects() {
    used=$(for d in "$root"/jobs/*/; do sed -n "s/^PROJECT=//p" "${d}meta" 2>/dev/null; done | tr -d "'")
    for p in "$root"/projects/*/; do
        p=${p%/}
        [ -d "$p" ] && [ ! -L "$p" ] || continue
        ! printf '%s\n' "$used" | grep -qxF -- "${p##*/}" || continue
        (
            flock -n 8 || exit 0
            case $root in */.open-runner-worker) ;; *) [ ! -f "$p/conf" ] || exit 0 ;; esac
            [ ! -e "$p/repo.git" ] && [ -z "$(jobs_of "${p##*/}")" ] && wipe "$p"
        ) 8> "$p/lock"
    done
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
            case $state in *"o such object"* | *"o such container"*) ;; *) continue ;; esac
        fi
        rm -f "$d/.cleanup-pending"
        [ -d "$d/work" ] && [ ! -L "$d/work" ] || continue
        ! grep -qx 'KEEP_WORK=1' "$d/meta" 2>/dev/null || continue
        wipe "$d/work"
    done
) 6> "$root/sweep.lock"

# True when a job of project $1 other than $2 may use its caches.
busy() { [ -n "$(in_use "$1" "$2")" ]; }

# Whether a job of project $1 other than $2 still builds in the folder $3 of its caches.
building() {
    in_use "$1" "$2" | (
        while IFS= read -r d; do
            [ "$(building_of "$d")" = "$3" ] && exit 0
        done
        exit 1
    )
}

# Deletes the build output of project $1 that no job builds in and none asked to keep: target and node_modules of a
# folder, and what jobs share once no job of the project runs. $2 is the job that is ending, "" for none: crate downloads
# go with it where the package cache has them.
clear_builds() {
    for c in "$root/projects/$1/cache"/folder-*; do
        [ -d "$c" ] && [ ! -L "$c" ] && [ ! -f "$c/keep" ] || continue
        ! building "$1" "$2" "${c##*/}" || continue
        for b in "$c"/target-* "$c"/*_target-* "$c"/work_target_* "$c"/*_node_modules-*; do
            [ ! -d "$b" ] || [ -L "$b" ] || wipe "$b"
        done
        rmdir "$c" 2>/dev/null || : # only once nothing is left in it
    done
    ! busy "$1" "$2" || return 0
    for c in "$root/projects/$1/cache"/*; do
        [ -d "$c" ] && [ ! -L "$c" ] || continue
        case ${c##*/} in
            target-* | *_target-* | work_target_* | work_node_modules-* | work_*_node_modules-*)
                [ -f "$root/projects/$1/cache/keep" ] || wipe "$c" ;;
            usr_local_cargo_registry-*) [ -z "$2" ] || [ ! -s "$2/cache_url" ] || [ -f "$root/projects/$1/cache/keep" ] || wipe "$c" ;;
        esac
    done
}

# As job $2 of project $1 ends: delete build output, unless the job was sent with OPEN_RUNNER_KEEP_BUILD=1. The last job
# to end decides, of its folder for the folder's output, and of the project for what jobs share.
drop_build() {
    # Its command is over: of two jobs that end together, the second one deletes.
    : > "$2/built"
    keeps=
    ! grep -qx 'OPEN_RUNNER_KEEP_BUILD=1' "$2/env" 2>/dev/null || keeps=1
    mine=$(build_of "$2")
    # When a folder was last used: make_room takes the oldest first.
    [ -z "$mine" ] || [ ! -d "$root/projects/$1/cache/$mine" ] || touch "$root/projects/$1/cache/$mine"
    for c in ${mine:+"$root/projects/$1/cache/$mine"} "$root/projects/$1/cache"; do
        [ -d "$c" ] || continue
        if [ -n "$keeps" ]; then : > "$c/keep"; else rm -f "$c/keep"; fi
    done
    [ -n "$keeps" ] || clear_builds "$1" "$2"
}

# True when a job of project $1 has lost its supervisor and its container runs on, or Docker does not say in time.
orphaned() {
    jobs_of "$1" | (
        while IFS= read -r d; do
            [ ! -f "$d/exit" ] && ! alive "$d" || continue
            if state=$(timeout -k 2s 5s docker inspect -f '{{.State.Running}}' "open-runner-${d##*/}" 2>&1); then
                [ "$state" != true ] || exit 0
            else
                case $state in *"o such object"* | *"o such container"*) ;; *) exit 0 ;; esac
            fi
        done
        exit 1
    )
}

# Whether the project in folder $1 has build output that no job asked to keep.
leftovers() {
    for b in "$1"/cache/folder-*/target-* "$1"/cache/folder-*/*_target-* "$1"/cache/folder-*/work_target_* "$1"/cache/folder-*/*_node_modules-*; do
        [ -d "$b" ] && [ ! -f "${b%/*}/keep" ] && return 0
    done
    [ ! -f "$1/cache/keep" ] || return 1
    for b in "$1"/cache/target-* "$1"/cache/*_target-* "$1"/cache/work_target_* "$1"/cache/work_node_modules-* "$1"/cache/work_*_node_modules-*; do
        [ -d "$b" ] && return 0
    done
    return 1
}

# Deletes the build output that no job is left to delete: a job that was cut off could not, and an older open-runner kept
# it, also in projects that get no more jobs.
sweep_builds() {
    for p in "$root"/projects/*/; do
        p=${p%/}
        # Most projects have none: only then are the jobs looked through.
        [ ! -L "$p" ] && leftovers "$p" || continue
        (
            flock -n 8 || exit 0
            orphaned "${p##*/}" || clear_builds "${p##*/}" ''
        ) 8> "$p/lock"
    done
}

# Brings project $1 down to $2 MB as far as it can. What goes first is what is missed least: the folders of ended jobs,
# then the caches of folders that no running job builds in, longest unused first (a deleted worktree's among them; never
# job $3's own), then all caches (unless job $3 is not the only one running), then the logs and results of ended jobs.
# Says what it did.
make_room() {
    now_mb=$(kept_mb "$1" "$3")
    [ "$now_mb" -gt "$2" ] || return 0
    before_mb=$now_mb
    for what in work idle caches jobs; do
        if [ $what = idle ]; then
            for f in $(ls -1tr "$root/projects/$1/cache" 2>/dev/null | grep '^folder-'); do
                c=$root/projects/$1/cache/$f
                [ "$f" != "$(build_of "$3")" ] && [ -d "$c" ] && [ ! -L "$c" ] && ! building "$1" "$3" "$f" || continue
                wipe "$c"
                now_mb=$(kept_mb "$1" "$3")
                [ "$now_mb" -gt "$2" ] || break
            done
            [ "$now_mb" -gt "$2" ] || break
            continue
        fi
        if [ $what = caches ]; then
            [ -d "$root/projects/$1/cache" ] && [ "$4" = caches ] && ! busy "$1" "$3" || continue
            wipe "$root/projects/$1/cache"
            now_mb=$(kept_mb "$1" "$3")
            [ "$now_mb" -gt "$2" ] || break
            continue
        fi
        jobs_of "$1" > "$root/projects/$1/list"
        while IFS= read -r d; do
            [ "$d" != "$3" ] && ended "$d" && [ ! -f "$d/.cleanup-pending" ] || continue
            if [ $what = work ]; then [ -d "$d/work" ] || continue; wipe "$d/work"; else wipe "$d"; fi
            now_mb=$(kept_mb "$1" "$3")
            [ "$now_mb" -gt "$2" ] || break
        done < "$root/projects/$1/list"
        [ "$now_mb" -gt "$2" ] || break
    done
    rm -f "$root/projects/$1/list"
    echo "cleaned up $((before_mb - now_mb)) MB of leftovers of $1, it now uses $now_mb MB of its $(limit_mb "$1") MB"
}
