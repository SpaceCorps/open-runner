#!/bin/sh
# Records what a job of a self-hosted GitHub runner used, for "Costs" in Open Runner. Call it from the runner's hooks,
# the scripts its .env names in ACTIONS_RUNNER_HOOK_JOB_STARTED and ACTIONS_RUNNER_HOOK_JOB_COMPLETED:
#     sh /path/to/github-runner-usage.sh started
#     sh /path/to/github-runner-usage.sh completed
# The runner must be a systemd service: the CPU time is that of its cgroup, which holds one job at a time. Containers
# that a job starts run in Docker's cgroups and are not counted. A hook that fails fails the job, so this never does.
case ${1:-} in
    started | completed) ;;
    *) echo "usage: $0 started|completed" >&2; exit 0 ;;
esac
cgroup=$(sed -n 's/^0:://p' /proc/self/cgroup 2>/dev/null)
# Only the cgroup of a runner's own service: never that of a login session or of something else.
case $cgroup in */actions.runner.*.service) ;; *) exit 0 ;; esac
cgroup=/sys/fs/cgroup$cgroup
state=${XDG_CACHE_HOME:-$HOME/.cache}/open-runner-usage
file=$state/$(printf '%s' "${RUNNER_NAME:-runner}" | tr -c 'A-Za-z0-9._-' '_')
used() { awk '$1 == "usage_usec" { print $2 }' "$cgroup/cpu.stat" 2>/dev/null; }

if [ "$1" = started ]; then
    mkdir -p "$state" || exit 0
    used > "$file.cpu"
    cat "$cgroup/memory.current" > "$file.mem" 2>/dev/null
    # Watches the memory until the job ends. Without RUNNER_TRACKING_ID, the runner does not end it with the step.
    RUNNER_TRACKING_ID= setsid sh -c '
        echo $$ > "$2.pid"
        for _ in $(seq 43200); do
            sleep 2
            [ "$(cat "$2.pid" 2>/dev/null)" = $$ ] || exit 0
            read -r now < "$1/memory.current" || exit 0
            read -r most < "$2.mem" || most=0
            [ "$now" -le "$most" ] || echo "$now" > "$2.mem"
        done' sh "$cgroup" "$file" </dev/null >/dev/null 2>&1 &
else
    rm -f "$file.pid"
    before=$(cat "$file.cpu" 2>/dev/null)
    after=$(used)
    most=$(cat "$file.mem" 2>/dev/null)
    rm -f "$file.cpu" "$file.mem"
    if [ -n "$before" ] && [ -n "$after" ]; then
        logger -t open-runner-cost "${RUNNER_NAME:-runner} | $((after - before)) | $most"
    fi
fi
exit 0
