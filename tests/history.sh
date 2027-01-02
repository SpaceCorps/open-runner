#!/usr/bin/env bash
# The history of GitHub runners' jobs: a saved line is left alone, a measured one is never replaced by an estimate, and
# the saved history can be read without collecting. The system log is replaced by a fake list of jobs.
set -eu
cd "$(dirname "$0")/.."
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
root=$work/box jobs=$work/box/jobs
mkdir -p "$jobs"
TAB=$(printf '\t')
eval "$(sed -n '/^collect_history() {/,/^# One reading of a machine/p' remote/ctl.sh)"
# runner, start, end, result, repository, run, ref, workflow, job; then what the hook measured.
runners() { cat "$work/rows"; }
job() { printf 'job\tbox-1\t%s\t%s\t%s\tacme/app\t1\tmain\tCI\tbuild\n' "$1" "$2" "$3"; }
line=$root/history/gh-box-1-100
fail() { echo "FAIL: $*" >&2; exit 1; }

[ -z "$(saved_history)" ] || fail "an empty box has a history"
{ job 100 160 Succeeded; printf 'used\tbox-1\t100\t5000000\t1024\n'; } > "$work/rows"
collect_history > /dev/null
want=$(printf 'gh-box-1-100\tgithub\tacme/app\t\tdone\t100\t160\t\t5000000\t1024\tbox-1\tCI / build')
[ "$(cat "$line")" = "$want" ] || fail "measured line: $(cat "$line")"
[ "$(saved_history)" = "$want" ] || fail "saved history: $(saved_history)"

# Unchanged: the file is not written again.
touch -d @1000 "$line"
collect_history > /dev/null
[ "$(stat -c %Y "$line")" = 1000 ] || fail "an unchanged line was written again"

# The log no longer has what the hook measured.
job 100 160 Failed > "$work/rows"
collect_history > /dev/null
[ "$(cat "$line")" = "$want" ] || fail "an estimate replaced a measured line"

# A new job, with no measure, is saved, and a changed estimate replaces it.
job 200 210 Failed > "$work/rows"
collect_history > /dev/null
job 200 220 Canceled >> "$work/rows"
collect_history > /dev/null
[ "$(cut -f5,7 "$root/history/gh-box-1-200")" = "$(printf 'cancelled\t220')" ] || fail "a changed estimate was not saved"
[ "$(saved_history | wc -l)" = 2 ] || fail "two lines are saved"
echo "history: ok"
