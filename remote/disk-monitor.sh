# Supervision helpers. Never let a disk walk or a Docker control request block the child watcher.
# Linux coreutils timeout is already used by the worker health probe. A timed-out measurement is
# unknown, not zero. Only a fresh complete sample can authorize further execution.
docker_bounded() { seconds=$1; shift; timeout -k 2s "${seconds}s" docker "$@"; }
monotonic_seconds() { awk '{print int($1); exit}' /proc/uptime 2>/dev/null || date +%s; }
uint() { case "$1" in ''|*[!0-9]*) return 1;; *) return 0;; esac; }

# kept_mb for the kill decision, unlike the display-only project_mb: a partial/error result must never turn into zero
# bytes and permit a job to exceed its disk budget. One walk: du counts a file once, so what other running jobs use is
# listed first, is then left out of the project's folder, and is not added up.
kept_mb_strict() (
    paths=$(mktemp "$job/.disk-paths.XXXXXXXX") || exit 1
    theirs=$(mktemp "$job/.disk-theirs.XXXXXXXX") || exit 1
    trap 'rm -f -- "$paths" "$theirs"' EXIT HUP INT TERM
    mine=$(build_of "$2")
    others "$1" "$2" | while IFS= read -r d; do
        printf '%s\n' "$d"
        f=$(building_of "$d")
        [ -z "$f" ] || [ "$f" = "$mine" ] || [ ! -d "$root/projects/$1/cache/$f" ] || printf '%s\n' "$root/projects/$1/cache/$f"
    done > "$theirs"
    { command cat "$theirs"; printf '%s\n' "$root/projects/$1"; jobs_of "$1"; } | tr '\n' '\0' > "$paths" || exit 1
    measured=$(LC_ALL=C du -scm --files0-from="$paths" 2>/dev/null) || exit 1
    printf '%s\n' "$measured" | awk -F '\t' 'FILENAME == ARGV[1] { skip[$0] = 1; next }
        $2 == "total" { total = $1; next }
        $2 in skip { other += $1 }
        END { if (total !~ /^[0-9]+$/) exit 1; print (total > other ? total - other : 0) }' "$theirs" -
)

# Invoked in a disposable, externally time-bounded supervisor subprocess; stdout is only
# the complete measured pair. Project eviction is still performed under the existing lock.
disk_snapshot() {
    limit=$1
    layer=$(docker_bounded 8 inspect -s -f '{{.SizeRw}}' "$container" 2>/dev/null) || return 1
    uint "$layer" || return 1
    own=$(LC_ALL=C du -sm . 2>/dev/null) || return 1
    own=$(printf '%s\n' "$own" | awk 'NR==1 {if ($1 !~ /^[0-9]+$/) exit 1; print $1}') || return 1
    total=$(kept_mb_strict "$PROJECT" "$job") || return 1
    uint "$own" && uint "$total" || return 1
    # Round writable layer size upwards; du already reports full MB.
    layer_mb=$((layer / 1048576 + (layer % 1048576 != 0)))
    own=$((own + layer_mb)); total=$((total + layer_mb))
    if [ "$own" -le "$DISK_MB" ] && [ "$total" -gt "$limit" ]; then
        # Keep the running job/cache; clean only ended jobs under the project lock. The outer
        # deadline bounds lock wait, any slow du/wipe here, and the final strictly checked walk.
        (flock 8; make_room "$PROJECT" "$limit" "$job" keep | sed 's/^/open-runner: /' >> log) 8> "$project/lock" || return 1
        total=$(kept_mb_strict "$PROJECT" "$job") || return 1
        uint "$total" || return 1
        total=$((total + layer_mb))
    fi
    printf '%s %s\n' "$own" "$total"
}

# In-flight checks write one atomic response. The parent never waits for the probe. timeout
# attempts TERM/KILL even if the Docker CLI or a filesystem walk stalls. An uninterruptible
# process does not cause a second metric probe to pile up while it is still running.
start_disk_probe() {
    (
        if measured=$(timeout -k 2s "${1}s" sh "$job/supervise.sh" "$job" disk-sample "$limit" 2>/dev/null); then
            printf 'ok %s\n' "$measured" > "$job/.disk-sample.new"
        else
            printf 'unavailable\n' > "$job/.disk-sample.new"
        fi
        mv "$job/.disk-sample.new" "$job/.disk-sample"
    ) &
    probe=$!
}

stop_disk_probe() {
    # Only the probe process, never the job/container. The deadline bounds its own descendants.
    [ -z "$probe" ] || kill "$probe" 2>/dev/null || :
}

# Actual job child is checked on every iteration even during a disk walk. Test callers may
# supply a short first interval/deadline/staleness; production uses 5/20/60 seconds.
watch_job() {
    pause=${1:-5}; deadline=${2:-20}; stale=${3:-60}
    checked=$(monotonic_seconds); last_good=$checked; last_used=; last_project=
    probe=; probe_at=; warned=0; last_stop=; stop_warned=0; result=
    rm -f "$job/.disk-sample" "$job/.disk-sample.new"
    while kill -0 "$client" 2>/dev/null; do
        wall=$(date +%s); now=$(monotonic_seconds)
        if [ -z "$result" ]; then
            if [ -f cancel ]; then
                result=cancelled
            elif [ $((wall - started)) -ge "$TIMEOUT" ]; then
                result=timeout
                note "stopped: it ran longer than its limit of $TIMEOUT seconds"
            elif [ -f "$job/.disk-sample" ]; then
                status= own= total=
                read -r status own total < "$job/.disk-sample" || :
                rm -f "$job/.disk-sample"
                # Probe has no work following its atomic rename; avoid any blocking wait.
                probe=; checked=$now; pause=$(((now - probe_at) * 10))
                [ "$pause" -ge 5 ] || pause=5
                [ "$pause" -le 20 ] || pause=20
                if [ "$status" = ok ] && uint "$own" && uint "$total"; then
                    last_good=$now; last_used=$own; last_project=$total; warned=0
                    if [ "$own" -gt "$DISK_MB" ]; then
                        result=disk-full
                        note "stopped: it uses $own MB of disk, its limit is $DISK_MB MB"
                    elif [ "$total" -gt "$limit" ]; then
                        result=disk-full
                        echo "repo:$limit" > why
                        note "stopped: $PROJECT uses $total MB of disk with its caches, its limit is $limit MB (see 'open-runner repo set')"
                    fi
                elif [ "$warned" = 0 ]; then
                    note "disk accounting unavailable; retrying (not treating unknown usage as zero)"
                    warned=1
                fi
            elif [ -n "$probe" ] && ! kill -0 "$probe" 2>/dev/null; then
                # e.g. a failed atomic write: unavailable, never a successful zero reading.
                probe=; checked=$now; pause=5
            elif [ -z "$probe" ] && [ $((now - checked)) -ge "$pause" ]; then
                probe_at=$now
                start_disk_probe "$deadline"
            fi
            # A stale reading is evidence, not permission to consume unlimited disk. Fail
            # closed if a running job cannot be measured for a bounded grace period.
            if [ -z "$result" ] && [ $((now - last_good)) -ge "$stale" ]; then
                result=failed
                echo disk-unmeasured > why
                if [ -n "$last_used" ]; then
                    note "stopped: no verified disk accounting for $stale seconds (last job $last_used MB, project $last_project MB)"
                else
                    note "stopped: no verified disk accounting for $stale seconds (no valid measurement)"
                fi
            fi
        fi
        if [ -n "$result" ]; then
            stop_disk_probe
            probe=
            if [ -z "$last_stop" ] || [ $((now - last_stop)) -ge 5 ]; then
                last_stop=$now
                # A nonresponding daemon is not proof the container was stopped. Do not
                # kill the attached client and claim completion. Keep the reservation until
                # the child actually exits; retry the existing stop request at a bounded rate.
                if ! docker_bounded 5 kill "$container" >/dev/null 2>&1 && [ "$stop_warned" = 0 ]; then
                    note "Docker did not confirm the stop; waiting for the actual job exit"
                    stop_warned=1
                fi
            fi
        fi
        # If the child finished while a stop call or sample was in progress, go straight to wait.
        kill -0 "$client" 2>/dev/null && sleep 1
    done
    stop_disk_probe
}

# Bound optional teardown even if a filesystem walk, Docker CLI or lock remains stuck.
# The caller has already observed the real child exit. Normal healthy cleanup completes
# before recording the result; a stuck cleanup must not prevent the terminal result forever.
run_cleanup_bounded() {
    cleanup_seconds=$1; shift
    timeout -k 2s "${cleanup_seconds}s" sh "$job/supervise.sh" "$job" "$@" &
    cleanup_pid=$!
    cleanup_at=$(monotonic_seconds)
    while kill -0 "$cleanup_pid" 2>/dev/null; do
        cleanup_now=$(monotonic_seconds)
        if [ $((cleanup_now - cleanup_at)) -ge $((cleanup_seconds + 3)) ]; then
            # Only the timeout wrapper for our optional cleanup, never a job process.
            kill "$cleanup_pid" 2>/dev/null || :
            return 1
        fi
        sleep 1
    done
    wait "$cleanup_pid"
}
