#!/bin/sh
# Deterministic fixtures: no docker, SSH, sleep, real runner, or workload.
set -eu
cd "$(dirname "$0")/.."
. ./remote/cpu.sh
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
# Git Bash test runners may lack flock; only single-process fixtures use this local shim.
command -v flock >/dev/null || flock() { return 0; }
h=$work/history
boot=face-1234
[ -z "$(cpu_record "$h" 100 "$boot" 1000 500 32)" ]
[ "$(cpu_record "$h" 105 "$boot" 1100 550 32)" = '16.000 5.00' ]
cpu_record "$h" 120 "$boot" 1400 550 32 >/dev/null
cpu_record "$h" 150 "$boot" 2000 1150 32 >/dev/null
[ "$(cpu_record "$h" 165 "$boot" 2300 1150 32)" = '16.000 60.00' ]
# Counter reset, boot reset, long inactive interval: no average manufactured.
[ -z "$(cpu_record "$h" 166 "$boot" 1 0 32)" ]
[ "$(cpu_record "$h" 171 "$boot" 101 50 32)" = '16.000 5.00' ]
[ -z "$(cpu_record "$h" 1 dead-2222 100 50 32)" ]
[ -z "$(cpu_record "$h" 1000 dead-2222 10000 5000 32)" ]
[ "$(cpu_record "$h" 1005 dead-2222 10100 5050 32)" = '16.000 5.00' ]
[ -z "$(cpu_record "$h" 1010 dead-2222 10200 5100 16)" ]
# Bracket interpolation over a close sample gap, unequal sampling cadence.
h=$work/edge
cpu_record "$h" 100 "$boot" 1000 500 8 >/dev/null
cpu_record "$h" 106 "$boot" 1120 560 8 >/dev/null
cpu_record "$h" 160 "$boot" 2200 1100 8 >/dev/null
[ "$(cpu_record "$h" 165 "$boot" 2300 1150 8)" = '4.000 60.00' ]
[ "$(wc -l < "$h")" -le 64 ]
# Isolate only policy logic from the rest of the Linux-only runner.
root=$work
. ./remote/pool.sh
[ "$(worker_info mini linux x86_64 8 1024 4096 100 "$boot" 1000 500)" = 'linux x86_64 8 1024 4096 - -' ]
[ "$(worker_info mini linux x86_64 8 1024 4096 105 "$boot" 1100 550)" = 'linux x86_64 8 1024 4096 4.000 5.00' ]
[ "$(worker_info old linux x86_64 8 1024 4096)" = 'linux x86_64 8 1024 4096 - -' ]
cat() { case "$*" in /proc/sys/kernel/random/boot_id) echo face-1234;; *) command cat "$@";; esac; }
. ./remote/lib.sh
job=$work/job; mkdir "$job"
# Per folder: what drop_build and make_room take. One folder is this job's, the other that of a worktree that is gone.
# Not named after anything in lib.sh, as the shell's variables are all global.
cache=$work/projects/p/cache
own=$cache/folder-aa
gone=$cache/folder-bb
job=$work/jobs/j
mkdir -p "$job"
echo folder-aa/target-1 > "$job/caches"
joint=$cache/work_target-1
downloads=$cache/usr_local_cargo_registry-1
fill() { mkdir -p "$own/target-1" "$gone/target-1" "$gone/work_node_modules-1" "$gone/dist-1" "$joint" "$downloads"; }
# Unset and =0 both discard; downloads stay where there is no package cache.
for env in '' OPEN_RUNNER_KEEP_BUILD=0; do
    echo "$env" > "$job/env"; fill; drop_build p "$job"
    [ ! -e "$own" ]
    [ ! -e "$gone/target-1" ]
    [ ! -e "$gone/work_node_modules-1" ]
    [ -d "$gone/dist-1" ]
    [ ! -e "$joint" ]
    [ -d "$downloads" ]
done
echo http://cache.test > "$job/cache_url"; fill; drop_build p "$job"
[ ! -e "$downloads" ]
# =1 keeps all of it, and marks the job's folder, which other jobs then leave alone.
printf 'OPEN_RUNNER_KEEP_BUILD=1\n' > "$job/env"; fill; drop_build p "$job"
[ -d "$own/target-1" ]
[ -f "$own/keep" ]
[ -d "$gone/target-1" ]
[ -d "$joint" ]
[ -d "$downloads" ]
rm "$job/cache_url"
: > "$job/env"; fill; : > "$gone/keep"; drop_build p "$job"
[ ! -e "$own" ]
[ -d "$gone/target-1" ]
# Not while a job of that folder still builds.
other=$work/jobs/k
mkdir -p "$other"
printf 'PROJECT=p\n' > "$other/meta"
echo running > "$other/state"
echo folder-bb/target-1 > "$other/caches"
alive() { true; }
rm "$gone/keep"; fill; drop_build p "$job"
[ -d "$gone/target-1" ]
# At the limit, also while it builds: not its folder, then once it is done, its folder but never one's own.
printf 'PROJECT=p\n' > "$job/meta"
fill
head -c 3000000 /dev/zero > "$own/target-1/f"
head -c 3000000 /dev/zero > "$gone/target-1/f"
make_room p 1 "$job" keep >/dev/null
[ -d "$own" ]
[ -d "$gone" ]
: > "$other/built"
make_room p 1 "$job" keep >/dev/null
[ -d "$own" ]
[ ! -e "$gone" ]
# What another running job has built is kept like the rest: it counts, so what make_room takes of it lowers the use.
# A job that runs on a worker builds there: the box's copy of its folder counts and can be reclaimed.
fill
head -c 3000000 /dev/zero > "$gone/target-1/f"
rm "$other/built"
without=$(kept_mb p "$job")
: > "$other/built"
[ "$(kept_mb p "$job")" -gt "$without" ]
rm "$other/built"
echo somewhere > "$other/address"
[ "$(kept_mb p "$job")" -gt "$without" ]
make_room p 1 "$job" keep >/dev/null
[ ! -e "$gone" ]
rm "$other/address"
echo 'rolling CPU and bounded cache policy fixtures passed'
