# One registry on the coordinator. Only worker-add can choose an SSH destination.
worker_ssh() {
    # Linux limits Unix socket paths to 108 bytes. OpenSSH expands %C to 40
    # bytes and appends a random suffix while opening the master socket.
    if [ "$(printf %s "$root" | wc -c)" -le 44 ]; then
        set -- -o ControlMaster=auto -o ControlPath="$root/ssh-%C" -o ControlPersist=30 -- "$@"
    else
        set -- -o ControlPath=none -- "$@"
    fi
    ssh -o BatchMode=yes -o StrictHostKeyChecking=yes -o ConnectTimeout=4 \
        -o ServerAliveInterval=5 -o ServerAliveCountMax=2 \
        "$@"
}

# The same probe runs on the coordinator and over SSH. Values are data, never sourced.
probe='
    os=linux
    [ ! -r /etc/os-release ] || os=$(. /etc/os-release; echo "$ID")
    mem=$(awk "/^MemTotal/ {print int(\$2 * 0.75 / 1024)}" /proc/meminfo)
    disk=$(df -Pm "$HOME" | awk "NR == 2 {print \$4}")
    echo "$os $(uname -m) $(nproc) $mem $disk"
'
probe_worker() {
    timeout 8 ssh -o BatchMode=yes -o StrictHostKeyChecking=yes -o ConnectTimeout=4 -- "$1" \
        "for tool in flock setsid tar tail awk du; do command -v \"\$tool\" >/dev/null || exit 1; done
         docker info >/dev/null 2>&1 || exit 1
         $probe" </dev/null | awk '
        NF == 5 && $1 ~ /^[a-z0-9._-]+$/ && $2 ~ /^[a-zA-Z0-9._-]+$/ &&
        $3 ~ /^[0-9]+$/ && $4 ~ /^[0-9]+$/ && $5 ~ /^[0-9]+$/ { line=$0 }
        END {if (line == "") exit 1; print line}'
}

# Cache health briefly, across simultaneous submissions and overview requests.
refresh_workers() (
    [ -d "$root/workers" ] || exit 0
    flock -n 7 || exit 0
    for file in "$root"/workers/*; do
        [ -f "$file" ] || continue
        read -r address cap health checked info < "$file" || continue
        [ $(($(date +%s) - checked)) -ge 5 ] || continue
        (
            if current=$(probe_worker "$address" 2>/dev/null); then
                health=online
                info=$current
            else
                health=offline
            fi
            echo "$address $cap $health $(date +%s) $info" > "$root/workers/.${file##*/}" &&
                mv "$root/workers/.${file##*/}" "$file"
        ) &
    done
    wait
) 7> "$root/health.lock"

workers() (
    set -- $(sh -c "$probe")
    echo "worker local online $1 $2 $3 $(budget_mb) $5"
    for file in "$root"/workers/*; do
        [ -f "$file" ] || continue
        read -r address cap health checked os arch threads mem disk < "$file" || continue
        [ "$cap" -eq 0 ] || mem=$cap
        echo "worker ${file##*/} $health $os $arch $threads $mem $disk"
    done
)

register() (
    mkdir -p "$root/workers"
    info=$(probe_worker "$2") || { echo "cannot probe $2 with SSH and Docker from the coordinator" >&2; exit 1; }
    flock 7
    [ ! -e "$root/workers/$1" ] || { echo "worker $1 already exists" >&2; exit 1; }
    for file in "$root"/workers/*; do
        [ -f "$file" ] || continue
        [ "$(cut -d' ' -f1 "$file")" != "$2" ] || { echo "address already registered" >&2; exit 1; }
    done
    echo "$2 $3 online $(date +%s) $info" > "$root/workers/.$1" && mv "$root/workers/.$1" "$root/workers/$1" || exit 1
    echo "Registered $1 ($info)"
) 7> "$root/health.lock"

unregister() (
    flock 7
    flock 9
    [ -f "$root/workers/$1" ] || { echo "unknown worker $1" >&2; exit 1; }
    for d in "$root"/jobs/*/; do
        [ "$(cat "$d/worker" 2>/dev/null)" = "$1" ] && ! ended "$d" || continue
        echo "$1 is in use" >&2
        exit 1
    done
    rm -f "$root/workers/$1"
) 7> "$root/health.lock" 9> "$root/lock"
