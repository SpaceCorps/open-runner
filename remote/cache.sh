# The shared package cache (see "open-runner cache"), sent along with lib.sh.

# The address in file $1, "" when there is none or it is not a plain one: it goes into scripts and configuration files.
cache_url() { sed -n '1{/^https\{0,1\}:\/\/[A-Za-z0-9.-][A-Za-z0-9.-]*\(:[0-9][0-9]*\)\{0,1\}$/p;}' "$1" 2>/dev/null; }

# Whether the cache at $1 answers now.
answers() {
    if command -v curl >/dev/null; then curl -fsS -m 3 -o /dev/null "$1/health" 2>/dev/null
    else wget -q -T 3 -O /dev/null "$1/health" 2>/dev/null; fi
}

# GitHub runners are other users of this machine: they read a copy of the address in a folder that only we can write
# (see scripts/github-runner-cache.sh).
share_cache_url() {
    shared=${OPEN_RUNNER_SHARED_DIR:-/etc/open-runner}
    [ -d "$shared" ] && [ -O "$shared" ] || return 0
    if [ -f "$root/package_cache" ]; then
        cp "$root/package_cache" "$shared/package_cache" && chmod 644 "$shared/package_cache"
    else
        rm -f "$shared/package_cache"
    fi
}
