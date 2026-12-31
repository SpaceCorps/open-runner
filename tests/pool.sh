#!/usr/bin/env bash
# Two disposable Linux homes. Docker runs real jobs. Only the SSH transport is
# replaced for CI. Pass a dedicated SSH worker as $2 to exercise real SSH.
set -euo pipefail
run=$(realpath "${1:-target/debug/open-runner}")
tmp=$(mktemp -d "${TMPDIR:-/tmp}/open-runner-pool.XXXXXXXX")
shim=$(mktemp -d /tmp/open-runner-ssh.XXXXXXXX)
export HOME=$tmp/coordinator OPEN_RUNNER_HOST=local OPEN_RUNNER_CONFIG_DIR=$tmp/config
mkdir -p "$HOME" "$tmp/project" "$tmp/device"
cd "$tmp/project"
jobs=()
cleanup() {
    for id in "${jobs[@]}"; do "$run" cancel "$id" >/dev/null 2>&1 || :; done
    for id in "${jobs[@]}"; do
        timeout 40 "$run" logs -f "$id" >/dev/null 2>&1 || :
    done
    rm -rf "$tmp" "$shim"
}
trap cleanup EXIT
if [ "$#" -lt 2 ]; then
    export PATH="$shim:$PATH" DEVICE="$tmp/device"
    cat > "$shim/ssh" <<'EOF'
#!/bin/sh
while [ "$1" != -- ]; do shift; done
[ "$2" = device ] && [ ! -e "$DEVICE/offline" ] || exit 255
export HOME=$DEVICE
exec sh -c "$3"
EOF
    chmod +x "$shim/ssh"
fi
"$run" budget 512M
"$run" worker add mini "${2:-device}" --budget 512M
os=$("$run" worker list | awk '$1=="mini" {print $3}')
test -n "$os"
echo hello > input
submit() {
    id=$("$run" run -d --mem 400M --cpu 1 "$@")
    jobs+=("$id")
}
expect() {
    for _ in {1..90}; do
        if "$run" list | awk -v id="$1" -v s="$2" -v w="$3" '$1==id && $2==s && $8==w {found=1} END{exit !found}'; then
            echo "ok $1 $2 $3"
            return
        fi
        sleep 0.5
    done
    "$run" list
    "$run" logs "$1"
    exit 1
}
submit --worker local -- 'sleep 180'
a=$id
expect "$a" running local
# An unrestricted job fills the spare worker while local is busy.
submit -- 'echo ready; sleep 180'
b=$id
expect "$b" running mini
if "$run" worker remove mini; then exit 1; fi
submit --worker mini --os "$os" --out out --keep-work -- 'cat input; cp input out; cp input "more files"'
c=$id
expect "$c" queued -
"$run" cancel "$a"
expect "$a" cancelled local
expect "$c" queued -
# A blocked, higher-ranked job must not stall a compatible free machine.
submit --priority low -- 'echo spare'
expect "$id" done local
"$run" cancel "$b"
expect "$b" cancelled mini
expect "$c" done mini
"$run" list --json | python3 -c 'import json,sys; p=next(j for j in json.load(sys.stdin) if j["id"] == sys.argv[1])["phases"]; assert {"admission_s","coordinator_setup_s","dispatch_s","setup_s","attached_s","container_s","artifact_copy_s","teardown_s","coordinator_return_s"}.issubset(p)' "$c"
test "$("$run" logs "$c")" = hello
"$run" fetch "$c"
"$run" fetch "$c" 'more files'
cmp input "open-runner-out/$c/out"
cmp input "open-runner-out/$c/more files"
submit --os impossible -- 'exit 1'
expect "$id" rejected -
if [ "$#" -lt 2 ]; then
    touch "$DEVICE/offline"
    sleep 6
    "$run" worker list | grep -E '^mini +offline'
    submit --worker mini -- 'echo resumed'
    expect "$id" queued -
    rm "$DEVICE/offline"
    expect "$id" done mini
fi
"$run" worker remove mini
echo "worker pool checks passed"
