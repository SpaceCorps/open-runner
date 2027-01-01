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

# Only the explicit source upload requests compression. Never reuse a possibly uncompressed
# ControlMaster for this transfer; keep the same trusted address and strict host-key policy.
worker_upload_ssh() {
    if [ "${COMPRESS_UPLOAD:-0}" = 1 ] && [ ! -s env ] && [ ! -e work/.git ] && [ ! -L work/.git ]; then
        ssh -C -o ControlPath=none -o BatchMode=yes -o StrictHostKeyChecking=yes -o ConnectTimeout=4 \
            -o ServerAliveInterval=5 -o ServerAliveCountMax=2 -- "$@"
    else
        worker_ssh "$@"
    fi
}

# The same probe runs on the coordinator and over SSH. Values are data, never sourced.
probe='
    os=linux
    [ ! -r /etc/os-release ] || os=$(. /etc/os-release; echo "$ID")
    mem=$(awk "/^MemTotal/ {print int(\$2 * 0.75 / 1024)}" /proc/meminfo)
    disk=$(df -Pm "$HOME" | awk "NR == 2 {print \$4}")
    threads=$(nproc)
    if [ "${PROBE_CPU:-0}" != 1 ]; then
        echo "$os $(uname -m) $threads $mem $disk"
        exit 0
    fi
    boot=$(cat /proc/sys/kernel/random/boot_id 2>/dev/null)
    uptime=$(cut -d" " -f1 /proc/uptime 2>/dev/null)
    ticks=$(awk "/^cpu /{total=0; for(i=2;i<=9;i++) total+=\$i; printf \"%.0f %.0f\\n\",total,\$5+\$6; exit}" /proc/stat 2>/dev/null)
    echo "$os $(uname -m) $threads $mem $disk $uptime $boot $ticks"
'
probe_worker() {
    timeout 8 ssh -o BatchMode=yes -o StrictHostKeyChecking=yes -o ConnectTimeout=4 -- "$1" \
        "for tool in flock setsid tar tail awk du timeout; do command -v \"\$tool\" >/dev/null || exit 1; done
         docker info >/dev/null 2>&1 || exit 1
         PROBE_CPU=1; $probe" </dev/null | awk '
        NF >= 5 && $1 ~ /^[a-z0-9._-]+$/ && $2 ~ /^[a-zA-Z0-9._-]+$/ &&
        $3 ~ /^[0-9]+$/ && $4 ~ /^[0-9]+$/ && $5 ~ /^[0-9]+$/ {
            line=$1" "$2" "$3" "$4" "$5
            if(NF==9 && $6 ~ /^[0-9]+([.][0-9]+)?$/ && $7 ~ /^[a-fA-F0-9-]+$/ && $8 ~ /^[0-9]+$/ && $9 ~ /^[0-9]+$/) line=$0
        }
        END {if (line == "") exit 1; print line}'
}

# Keep health/scheduler fields unchanged; append optional measured utilization and actual sample span.
worker_info() (
    name=$1; shift
    os=$1 arch=$2 threads=$3 mem=$4 disk=$5
    shift 5
    reading=
    if [ "$#" -eq 4 ]; then
        reading=$(cpu_record "$root/cpu-history-$name" "$1" "$2" "$3" "$4" "$threads")
    fi
    echo "$os $arch $threads $mem $disk ${reading:-- -}"
)

# Cache health briefly, across simultaneous submissions and overview requests.
refresh_workers() (
    [ -d "$root/workers" ] || exit 0
    flock -n 7 || exit 0
    for file in "$root"/workers/*; do
        [ -f "$file" ] || continue
        read -r address cap health checked info < "$file" || continue
        age=$(($(date +%s) - checked))
        [ "$age" -ge 5 ] || [ "$age" -lt 0 ] || continue
        (
            if current=$(probe_worker "$address" 2>/dev/null); then
                health=online
                info=$(worker_info "${file##*/}" $current)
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
        read -r address cap health checked os arch threads mem disk cpu window < "$file" || continue
        [ "$cap" -eq 0 ] || mem=$cap
        age=$(($(date +%s) - checked))
        if [ "$health" != online ] || [ "$age" -gt 15 ] || [ "$age" -lt 0 ]; then cpu=-; window=-; fi
        echo "worker ${file##*/} $health $os $arch $threads $mem $disk ${cpu:--} ${window:--}"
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
    info=$(worker_info "$1" $info)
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
    rm -f "$root/workers/$1" "$root/cpu-history-$1" "$root/cpu-history-$1.lock"
) 7> "$root/health.lock" 9> "$root/lock"
