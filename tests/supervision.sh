#!/bin/sh
# Fake subprocesses only: never contact Docker or a live Open Runner worker.
set -u
source_dir=$(CDPATH= cd -- "$(dirname "$0")/.." && pwd)
. "$source_dir/remote/disk-monitor.sh"
base=$(mktemp -d) || exit 1
trap 'rm -rf -- "$base"' EXIT
fail() { echo "supervision: $*" >&2; exit 1; }
note() { printf '%s\n' "$1" >> "$job/log"; }
monotonic_seconds() { date +%s; }
fixture() {
    job=$base/$1; mkdir -p "$job"; cd "$job" || exit 1
    PROJECT=test; container=fake-container; DISK_MB=50; limit=100; TIMEOUT=100; started=$(date +%s)
    cat > supervise.sh <<'EOF'
#!/bin/sh
cd "$1" || exit 1
case "$2" in
    disk-sample) touch probe-started; sh sample ;;
    cleanup) sh sample ;;
esac
EOF
    printf '%s\n' "$2" > sample
}
docker_bounded() { [ "$2" = kill ] && [ "$3" = fake-container ] || fail 'unexpected Docker call'; kill "$client" 2>/dev/null; }
fixture prompt 'sleep 20; touch probe-finished; echo 1 1'
(sh -c 'while [ ! -f probe-started ]; do sleep 0.1; done') & client=$!
began=$(date +%s)
watch_job 0 8 30
wait "$client" || fail 'ordinary exit was killed'
[ -z "$result" ] && [ -f probe-started ] || fail 'prompt case did not sample and exit naturally'
[ ! -f probe-finished ] || fail 'job exit waited for blocked probe'
# Give the bounded orphaned fake sampler time to exit before its isolated temp dir is removed.
fixture valid 'echo 80 90'
sleep 90 & client=$!
watch_job 0 20 60
wait "$client" 2>/dev/null || :
[ "$result" = disk-full ] && grep -q '80 MB' log || fail 'job limit not enforced'
fixture project 'echo 10 150'
sleep 90 & client=$!
watch_job 0 20 60
wait "$client" 2>/dev/null || :
[ "$result" = disk-full ] && [ "$(cat why)" = repo:100 ] || fail 'project limit not enforced'
fixture stale 'exit 1'
sleep 90 & client=$!
watch_job 0 8 12
wait "$client" 2>/dev/null || :
[ "$result" = failed ] && [ "$(cat why)" = disk-unmeasured ] && grep -q 'no valid measurement' log || fail 'stale accounting was treated as available'
fixture timed 'sleep 10; echo 0 0'
start_disk_probe 1
wait "$probe" || fail 'probe did not report failure'
[ "$(cat .disk-sample)" = unavailable ] || fail 'timeout fabricated a usage reading'
fixture stop 'exit 1'
docker_bounded() { return 1; }
touch cancel
sleep 3 & client=$!
watch_job 0 20 60
wait "$client" || fail 'unconfirmed stop killed attached client'
[ "$result" = cancelled ] && grep -q 'did not confirm the stop' log || fail 'unconfirmed Docker stop not reported'
fixture bounded_cleanup 'sleep 10'
began=$(date +%s)
if run_cleanup_bounded 1 cleanup; then fail 'stuck cleanup reported success'; fi
[ $(( $(date +%s) - began )) -le 5 ] || fail 'cleanup deadline failed'
fixture clean 'touch cleaned'
run_cleanup_bounded 20 cleanup && [ -f cleaned ] || fail 'healthy cleanup did not complete'
# Strict measurement: malformed and failed Docker responses are never a zero reading.
docker_bounded() { echo '<no value>'; }
if disk_snapshot 100; then fail 'malformed layer accepted'; fi
docker_bounded() { return 124; }
if disk_snapshot 100; then fail 'timed-out layer accepted'; fi
printf 'supervision fixtures passed\n'
