#!/bin/sh
# Exercise the real control and scheduling functions on a temporary coordinator.
# No uploads, Docker, SSH, workers or live coordinator needed.
set -eu
cd "$(dirname "$0")/.."
base=$PWD
. ./remote/dispatch.sh
root=$(mktemp -d)
trap 'rm -rf "$root"' EXIT
command -v flock >/dev/null || flock() { return 0; }
alive() { return 0; }
auto_budget() { return 1; }
workers() { echo 'worker local online linux x86_64 4 1024 4096'; }
refresh_workers() { :; }
set_state() { echo "$1" > state; }
ctl() ( . "$base/remote/ctl.sh" )
expect() {
    [ "$1" = "$2" ] || { echo "expected '$2', got '$1'" >&2; exit 1; }
}

# The CLI passes the exact normalized project key to the control script.
expect "$(ctl project-priority acme--game show)" "acme--game normal"
expect "$(ctl project-priority acme--game high)" "acme--game high"
expect "$(ctl project-priority acme--game show)" "acme--game high"
if ctl project-priority ../bad high 2>/dev/null; then exit 1; fi
if ctl project-priority acme--game unknown 2>/dev/null; then exit 1; fi

admit() (
    mkdir -p "$root/jobs/$1"
    cd "$root/jobs/$1"
    printf 'ID=%s\nPROJECT=%s\nPRIORITY=%s\nCPU=1\nMEM_MB=512\n' "$1" "$2" "$3" > meta
    enqueue
)
choose() (
    job="$root/jobs/$1"
    WANT_OS=any WANT_ARCH=any WANT_WORKER=any
    . "$job/meta"
    choose_worker
)

# A newer low-priority job in a high project beats an older high-priority job.
admit z older 2
admit a acme--game 0
expect "$(choose z)" ""
expect "$(choose a)" local
# Before uploading, max_queued uses the very same policy. An equal peer joins last.
expect "$(ctl room 0 new 512 1 2 any any any acme--game)" ""
expect "$(ctl room 0 new 512 1 0 any any any acme--game)" 2

# Live demotion and reset apply to queued work. Job priority still breaks project ties.
expect "$(ctl project-priority acme--game low)" "acme--game low"
expect "$(choose a)" ""
expect "$(choose z)" local
expect "$(ctl project-priority acme--game normal)" "acme--game normal"
expect "$(choose a)" ""
expect "$(choose z)" local

# Arrival order wins over lexicographic IDs and client clock skew.
admit b third 2
expect "$(choose b)" ""
expect "$(choose z)" local
# A higher rank cannot displace a running job. Only actual free capacity counts.
echo running > "$root/jobs/z/state"
echo MEM_MB=1024 >> "$root/jobs/z/meta"
ctl project-priority third high >/dev/null
expect "$(choose b)" ""
expect "$(cat "$root/jobs/z/state")" running
echo done > "$root/jobs/z/state"
expect "$(choose b)" local
# No head-of-line blocking on a worker the leading job cannot use.
echo WANT_WORKER=other >> "$root/jobs/b/meta"
expect "$(choose a)" local
expect "$(choose b)" "!"
echo "project priority checks passed"
