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
. ./remote/disk-monitor.sh
# The mocks of docker below are shell functions, which the real timeout can't run.
timeout() { shift 3; "$@"; }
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
# The supervisor's strict count is the same in one walk, whoever builds there (du rounds each part up).
near() { [ $(($1 - $2)) -ge -2 ] && [ $(($1 - $2)) -le 2 ]; }
near "$(kept_mb_strict p "$job")" "$without"
: > "$other/built"
[ "$(kept_mb p "$job")" -gt "$without" ]
near "$(kept_mb_strict p "$job")" "$(kept_mb p "$job")"
rm "$other/built"
echo somewhere > "$other/address"
[ "$(kept_mb p "$job")" -gt "$without" ]
make_room p 1 "$job" keep >/dev/null
[ ! -e "$gone" ]
rm "$other/address"
# Shared node_modules and target folders of any name are build output too; what is not made from the folder stays.
rm -r "$other"
named() { mkdir -p "$cache/work_node_modules-1" "$cache/work_web_node_modules-1" "$cache/work_target_tests-1" "$own/work_target_release-1" "$cache/usr_lib_node_modules-1"; }
: > "$job/env"; named; drop_build p "$job"
[ ! -e "$cache/work_node_modules-1" ]
[ ! -e "$cache/work_web_node_modules-1" ]
[ ! -e "$cache/work_target_tests-1" ]
[ ! -e "$own" ]
[ -d "$cache/usr_lib_node_modules-1" ]
# An ended job whose container Docker could not confirm gone still counts as building there.
mkdir -p "$other"
printf 'PROJECT=p\n' > "$other/meta"
echo done > "$other/state"
echo folder-bb/target-1 > "$other/caches"
: > "$other/.cleanup-pending"
: > "$job/env"; fill; drop_build p "$job"
[ -d "$gone/target-1" ]
[ -d "$joint" ]
rm -r "$other"
# What no job deleted goes with the next sweep, also of a project that gets no more jobs, but not what was asked for.
docker() { return 1; }
named; rm -f "$cache/keep"; sweep_builds
[ ! -e "$cache/work_target_tests-1" ]
[ ! -e "$own" ]
printf 'OPEN_RUNNER_KEEP_BUILD=1\n' > "$job/env"; named; drop_build p "$job"; sweep_builds
[ -d "$cache/work_target_tests-1" ]
[ -d "$own/work_target_release-1" ]
# Nor under a container that outlived its supervisor.
rm "$cache/keep" "$own/keep"
alive() { false; }
docker() { echo true; }
sweep_builds
[ -d "$cache/work_target_tests-1" ]
# Nor while Docker does not say.
docker() { return 124; }
sweep_builds
[ -d "$cache/work_target_tests-1" ]
docker() { echo 'error: no such object: x'; return 1; }
echo 0 > "$job/exit"; sweep_builds
[ ! -e "$cache/work_target_tests-1" ]
echo 'rolling CPU and bounded cache policy fixtures passed'
