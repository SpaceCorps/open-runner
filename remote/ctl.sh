# Small commands on the build box, sent over ssh by `open-runner`: sh -s -- <command> [args]
set -u
root=$HOME/.open-runner
jobs=$root/jobs
mkdir -p "$jobs"
boot=$(cat /proc/sys/kernel/random/boot_id)

alive() {
    [ -f "$1/pid" ] || return 1
    read -r p b < "$1/pid" || return 1
    [ "$b" = "$boot" ] && grep -q "^State:.[^ZX]" "/proc/$p/status" 2>/dev/null
}

# The state in words. A job whose supervisor is gone without a result was cut off, for example by a restart.
state() {
    s=$(cat "$1/state" 2>/dev/null || echo starting)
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

budget_mb() {
    if [ -s "$root/budget_mb" ]; then cat "$root/budget_mb"; else awk '/^MemTotal/ { print int($2 / 1024 * 0.75) }' /proc/meminfo; fi
}

# One line per job, tab separated: see Job::parse. The command comes last, because it is the only free text.
list() {
    for d in "$jobs"/*/; do
        d=${d%/}
        [ -f "$d/meta" ] || continue
        (
            . "$d/meta"
            printf '%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\n' "$ID" "$(state "$d")" "$(cat "$d/exit" 2>/dev/null)" \
                "$(cat "$d/started" 2>/dev/null)" "$(cat "$d/ended" 2>/dev/null)" "$CPU" "$MEM_MB" "$DISK_MB" "$TIMEOUT" "$PRIORITY" \
                "$IMAGE" "$PROJECT" "$TITLE"
        )
    done
}

box() {
    echo "name $(uname -n)"
    echo "now $(date +%s)"
    echo "threads $(nproc)"
    echo "load $(cut -d' ' -f1 /proc/loadavg)"
    awk '/^MemTotal/ { print "mem_mb", int($2 / 1024) } /^MemAvailable/ { print "mem_free_mb", int($2 / 1024) }' /proc/meminfo
    df -Pm "$root" | awk 'NR == 2 { print "disk_mb", $2; print "disk_free_mb", $4 }'
    echo "budget_mb $(budget_mb)"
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
    echo "open-runner: $1 is not in $found (inside a cache, only --out brings it back)" >&2
    exit 4
}

cmd=$1
shift
case $cmd in
    list) list ;;
    overview) box; echo; list ;;
    box) box ;;
    status)
        find_job "$1"
        printf '%s\t%s\t%s\n' "$found" "$(state "$dir")" "$(cat "$dir/exit" 2>/dev/null || echo -)" ;;
    follow)
        find_job "$1"
        told=
        while :; do
            s=$(state "$dir")
            case $s in queued | starting) ;; *) break ;; esac
            [ -n "$told" ] || { [ "$s" = queued ] && sleep 1 && [ "$(state "$dir")" = queued ] && told=1 && echo "open-runner: waiting for free memory" >&2; }
            sleep 0.3
        done
        pid=$(cut -d' ' -f1 "$dir/pid" 2>/dev/null || echo 1)
        if [ "$s" = running ]; then tail -n +1 -f -s 0.2 --pid="$pid" "$dir/log"; else cat "$dir/log"; fi ;;
    logs) find_job "$1"; cat "$dir/log" ;;
    cancel)
        find_job "$1"
        s=$(state "$dir")
        case $s in
            queued | running) : > "$dir/cancel"; echo "cancelling $found" ;;
            lost) docker rm -f "open-runner-$found" >/dev/null 2>&1; echo "$found was cut off earlier; its container is removed" ;;
            *) echo "$found has already ended ($s)" ;;
        esac ;;
    fetch)
        find_job "$1"
        shift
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
        for d in "$jobs"/*/; do
            d=${d%/}
            case $(state "$d") in
                queued | running | starting) ;;
                lost) docker rm -f "open-runner-${d##*/}" >/dev/null 2>&1; rm -rf "$d" && echo "removed ${d##*/}" ;;
                *) rm -rf "$d" && echo "removed ${d##*/}" ;;
            esac
        done ;;
    budget)
        [ $# -eq 0 ] || echo "$1" > "$root/budget_mb"
        budget_mb ;;
    check)
        ok=0
        for t in docker flock setsid tar tail awk du; do command -v $t >/dev/null || { echo "missing: $t"; ok=1; }; done
        docker info >/dev/null 2>&1 || { echo "docker does not answer for user $(id -un)"; ok=1; }
        echo "$(nproc) CPU threads, $(awk '/^MemTotal/ { print int($2 / 1048576) }' /proc/meminfo) GB of memory, $(df -Ph "$root" | awk 'NR == 2 { print $4 }') of disk free"
        exit $ok ;;
esac
