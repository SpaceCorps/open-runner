#!/bin/sh
# Test only the upload SSH command selection without a real SSH connection.
set -eu
cd "$(dirname "$0")/.."
. ./remote/pool.sh
box=$(mktemp -d)
cleanup() {
    rm -f -- "$box/env" "$box/work/.git" 2>/dev/null || :
    rmdir -- "$box/work/.git" "$box/work" "$box" 2>/dev/null || :
}
trap cleanup EXIT HUP INT TERM
cd "$box"
mkdir work
: > env
# These local functions replace real SSH entirely.
worker_ssh() { printf 'plain\n%s\n' "$@"; }
ssh() { printf 'requested\n%s\n' "$@"; }
assert_plain() { [ "$(worker_upload_ssh builder@box 'tar -xf -' | head -n 1)" = plain ]; }
assert_plain
COMPRESS_UPLOAD=1
out=$(worker_upload_ssh builder@box 'tar -xf -')
printf '%s\n' "$out" | grep -Fx -- requested >/dev/null
printf '%s\n' "$out" | grep -Fx -- -C >/dev/null
printf '%s\n' "$out" | grep -Fx -- ControlPath=none >/dev/null
printf '%s\n' "$out" | grep -Fx -- StrictHostKeyChecking=yes >/dev/null
printf '%s\n' "$out" | grep -Fx -- builder@box >/dev/null
printf '%s\n' "$out" | grep -Fx -- 'tar -xf -' >/dev/null
printf 'BUILD_KEY=synthetic\n' > env
assert_plain
: > env
mkdir work/.git
assert_plain
rmdir work/.git
if [ "$(uname -s)" = Linux ]; then
    ln -s missing work/.git
    assert_plain
fi
printf 'upload SSH selection and sensitive-source fallback passed\n'
