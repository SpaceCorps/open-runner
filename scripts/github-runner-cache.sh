#!/bin/sh
# Lets the jobs of a self-hosted GitHub runner on the box use Open Runner's package cache. Call it from the script its
# .env names in ACTIONS_RUNNER_HOOK_JOB_STARTED:
#     sh /path/to/github-runner-cache.sh
# The address is the one "open-runner cache use" set; Open Runner writes a copy to /etc/open-runner/package_cache when
# that folder belongs to its user (once: sudo install -d -o <that user> -m 755 /etc/open-runner). When the cache does
# not answer, the job uses the public registries. Lock files stay the same. A hook that fails fails the job, so this
# never does.
mark='# Written by Open Runner for its package cache; it is rewritten at the start of every job.'
shared=${OPEN_RUNNER_SHARED_DIR:-/etc/open-runner}
cargo=${CARGO_HOME:-$HOME/.cargo}/config.toml

# What the job before got goes first. A config.toml that somebody else wrote is left alone.
if [ -f "$cargo" ]; then
    [ "$(head -n 1 "$cargo")" = "$mark" ] || exit 0
    rm -f "$cargo"
fi

# A release publishes to the public registries, which a replaced registry gets in the way of.
case "${GITHUB_EVENT_NAME:-} ${GITHUB_REF:-} ${GITHUB_WORKFLOW:-} ${GITHUB_JOB:-}" in
    release\ * | *refs/tags/* | *[Rr]elease* | *[Pp]ublish*) exit 0 ;;
esac
url=$(sed -n '1{/^https\{0,1\}:\/\/[A-Za-z0-9.-][A-Za-z0-9.-]*\(:[0-9][0-9]*\)\{0,1\}$/p;}' "$shared/package_cache" 2>/dev/null)
[ -n "$url" ] && curl -fsS -m 3 -o /dev/null "$url/health" 2>/dev/null || exit 0

if mkdir -p "$(dirname "$cargo")" 2>/dev/null; then
    printf '%s\n[source.crates-io]\nreplace-with = "open-runner-cache"\n[source.open-runner-cache]\nregistry = "sparse+%s/crates/"\n' \
        "$mark" "$url" > "$cargo" 2>/dev/null
fi
# pnpm 11 reads this one, and npm does not, so npm's lock files never get the cache's address.
[ -z "${GITHUB_ENV:-}" ] || echo "pnpm_config_registry=$url/npm/" >> "$GITHUB_ENV"
exit 0
