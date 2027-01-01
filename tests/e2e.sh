#!/usr/bin/env bash
# End-to-end checks against a real box: OPEN_RUNNER_HOST=user@box tests/e2e.sh [path to open-runner]
# It sets the memory budget to 600 MB while it runs, so it refuses a box that has jobs running or waiting.
set -u
run=${1:-$(cd "$(dirname "$0")/.." && pwd)/target/debug/open-runner}
tmp=$(mktemp -d); web=; trap '[ -z "$web" ] || kill $web; rm -rf "$tmp"' EXIT
mkdir "$tmp/my project" && cd "$tmp/my project"
echo hello > in.txt; echo secret > .env; echo .env > .gitignore; ln -s in.txt link
fails=0
ok() { if [ "$2" = "$3" ]; then echo "ok    $1"; else echo "FAIL  $1: wanted '$3', got '$2'"; fails=$((fails + 1)); fi; }
state() { "$run" list | awk -v id="$1" '$1 == id { print $2 }'; }
until_state() { for _ in $(seq 60); do [ "$(state "$1")" = "$2" ] && return; sleep 0.5; done; }
small=(--mem 256M --cpu 1)

# The settings of whoever runs this stay out of it.
export OPEN_RUNNER_CONFIG_DIR=$tmp/settings
on_box() { if [ "${OPEN_RUNNER_HOST:?}" = local ]; then sh -c "$1"; else ssh "$OPEN_RUNNER_HOST" "$1"; fi; }

"$run" check >/dev/null || exit 1
listed=$("$run" list --json) || exit 1
if printf %s "$listed" | grep -qE '"state": *"(running|queued|starting)"'; then
    echo "not testing: $OPEN_RUNNER_HOST has jobs running or waiting, and these checks would reject others" >&2; exit 1
fi
old=$("$run" budget); case $old in *'has room'*) old=auto ;; *) old=$(echo "$old" | grep -o '[0-9]*')M ;; esac
had=$(on_box 'cat "$HOME/.open-runner/job_max_mb" 2>/dev/null')
# However this ends, the box gets its settings back.
restore() {
    "$run" budget "$old" >/dev/null
    if [ -n "$had" ]; then on_box "echo $had > \"\$HOME/.open-runner/job_max_mb\""; else on_box 'rm -f "$HOME/.open-runner/job_max_mb"'; fi
}
trap '[ -z "$web" ] || kill $web; restore; rm -rf "$tmp"' EXIT
trap 'exit 130' HUP INT TERM
"$run" budget 600M >/dev/null

out=$("$run" run "${small[@]}" -e "MSG=it's \$HOME" --out out -- 'cat link; ls -A | tr "\n" " "; echo "$MSG"; mkdir out; echo r > out/r' 2>/dev/null)
ok "exit code of a good job" $? 0
ok "files, .gitignore, environment" "$out" "hello
.gitignore in.txt link it's \$HOME"
ok "results come back" "$(cat open-runner-out/*/out/r)" r
first=$("$run" list | awk 'NR == 2 { print $1 }')
# Actual Docker receipt, not a phase guess from total wall time.
phases=$("$run" list --json | python3 -c 'import json,sys; print(json.dumps(next(j for j in json.load(sys.stdin) if j["id"] == sys.argv[1])["phases"]))' "$first")
for key in admission_s setup_s attached_s container_s artifact_copy_s teardown_s; do
    ok "completed phase $key" "$(printf '%s' "$phases" | grep -c "\"$key\"")" 1
done
kept() { on_box 'cd "$HOME/.open-runner/jobs/'"$1"'" && ls -d work results log exit 2>/dev/null | tr "\n" " "'; }
ok "the work folder goes with the job, log and results stay" "$(kept "$first")" "exit log results "
"$run" fetch "$first" in.txt >/dev/null 2>&1; ok "other files are gone" $(($? != 0)) 1
"$run" run "${small[@]}" --keep-work -- 'echo more > more' 2>/dev/null
second=$("$run" list | awk 'END { print $1 }')
"$run" fetch "$second" more 2>/dev/null; ok "--keep-work: other files can be fetched" "$(cat "open-runner-out/$second/more")" more
"$run" run "${small[@]}" -- sh -c 'exit 7' 2>/dev/null; ok "exit code of a failed job" $? 7
# Where a job came from is kept as text: nothing in a folder's name is run, on either side.
odd=$tmp/$'it\'s "a" $(touch pwned) `id` \\n\nend'
mkdir -p "$odd/sub" && git -C "$odd" init -q && git -C "$odd" remote add origin git@github.com:some-owner/some.name.git
id=$(cd "$odd/sub" && "$run" run -d "${small[@]}" -- true 2>/dev/null)
from() { "$run" list --json | jq -r --arg id "$1" ".[] | select(.id == \$id) | .$2"; }
ok "the repository is named" "$(from "$id" repository)" some-owner/some.name
ok "the folder is kept as it is" "$(from "$id" folder)" "$(cd "$odd/sub" && printf %s "$(pwd -P)" | tr '\n' ' ')"
ok "a folder's name runs nothing" "$(on_box 'ls "$HOME/pwned" "$HOME/.open-runner/jobs/'"$id"'/pwned" 2>/dev/null')$(find "$tmp" -name pwned)" ""
ok "arguments stay apart" "$("$run" run "${small[@]}" -- printf '%s|' 'a b' "c'd" '$x' 2>/dev/null)" "a b|c'd|\$x|"

"$run" run "${small[@]}" -- 'head -c 400M /dev/zero | tail >/dev/null' > oom.log 2>&1; ok "too much memory fails" $(($? != 0)) 1
ok "too much memory is named" "$(grep -c 'open-runner: out-of-memory' oom.log)" 1
"$run" run "${small[@]}" --timeout 3s -- 'sleep 60' > t.log 2>&1; ok "time limit" "$(grep -c 'open-runner: timeout' t.log)" 1
"$run" run "${small[@]}" --disk 50M -- 'head -c 200M /dev/zero > big; sleep 60' > d.log 2>&1; ok "disk limit in the folder" "$(grep -c 'open-runner: disk-full' d.log)" 1
"$run" run "${small[@]}" --disk 50M -- 'head -c 200M /dev/zero > /tmp/big; sleep 60' > d.log 2>&1; ok "disk limit in the container" "$(grep -c 'open-runner: disk-full' d.log)" 1
"$run" run --mem 2G -- true > r.log 2>&1; ok "more than the budget is refused" "$(grep -c 'open-runner: rejected' r.log)" 1

"$run" run "${small[@]}" --cache keep -- 'echo kept > keep/f' 2>/dev/null
ok "cache is kept" "$("$run" run "${small[@]}" --cache keep -- 'cat keep/f' 2>/dev/null)" kept

"$run" run "${small[@]}" --cache target -- 'echo built > target/f' 2>/dev/null
ok "build output goes with the job" "$("$run" run "${small[@]}" --cache target -- 'ls target | wc -l' 2>/dev/null)" 0
"$run" run "${small[@]}" --cache target --env OPEN_RUNNER_KEEP_BUILD=0 -- 'echo built > target/f' 2>/dev/null
ok "also with =0" "$("$run" run "${small[@]}" --cache target -- 'ls target | wc -l' 2>/dev/null)" 0
"$run" run "${small[@]}" --cache target --env OPEN_RUNNER_KEEP_BUILD=1 -- 'echo built > target/f' 2>/dev/null
ok "unless the job asks" "$("$run" run "${small[@]}" --cache target --env OPEN_RUNNER_KEEP_BUILD=1 -- 'cat target/f' 2>/dev/null)" built
"$run" run "${small[@]}" --cache keep --out keep/f -- true 2>/dev/null; ok "a result inside a cache" "$(cat open-runner-out/*/keep/f)" kept
"$run" run "${small[@]}" --out nope -- true 2>/dev/null; ok "a missing result is an error" $? 125

a=$("$run" run -d --mem 400M -- 'sleep 60' 2>/dev/null); until_state "$a" running
b=$("$run" run -d --mem 400M --priority low -- 'sleep 60' 2>/dev/null); until_state "$b" queued
c=$("$run" run -d --mem 400M --priority high -- 'sleep 60' 2>/dev/null); until_state "$c" queued; sleep 2
ok "the queue holds" "$(state "$a") $(state "$b") $(state "$c")" "running queued queued"
"$run" cancel "$a" >/dev/null; until_state "$c" running; sleep 2
ok "high priority goes first" "$(state "$a") $(state "$b") $(state "$c")" "cancelled queued running"
"$run" cancel "$b" >/dev/null; until_state "$b" cancelled; ok "cancel in the queue" "$(state "$b")" cancelled
"$run" cancel "$c" >/dev/null; until_state "$c" cancelled

# max_queued: don't add to a queue
mkdir -p "$tmp/settings"; echo 'max_queued = 0' > "$tmp/settings/config.toml"
count() { "$run" list | awk -v s="$1" '$2 == s' | wc -l; }
jobs_now() { "$run" list | awk 'NR > 1' | wc -l; }
a=$("$run" run -d --mem 400M -- 'sleep 60' 2>/dev/null); until_state "$a" running
pids=(); for i in 1 2 3 4 5 6; do "$run" run -d --mem 400M -- 'sleep 60' >/dev/null 2>"q$i.log" & pids+=($!); done
: > codes; for p in "${pids[@]}"; do wait "$p"; echo $? >> codes; done
codes=$(sort codes | uniq -c | tr -s ' \n' ' ')
ok "max_queued: of jobs sent at once one waits" "$codes$(count queued)" " 1 0 5 75 1"
before=$(jobs_now)
"$run" run --mem 400M -- true > r.log 2>&1; ok "max_queued: refused with its own exit code" $? 75
ok "max_queued: nothing is submitted" "$(jobs_now)" "$before"
ok "max_queued: it says what to do" "$(grep -c '1 job(s) already queued on this machine.*on this computer.*--queue' r.log)" 1
d=$("$run" run -d --mem 100M --cpu 1 --priority high -- 'sleep 60' 2>/dev/null); ok "max_queued: a job that starts now is taken" $? 0
until_state "$d" running
"$run" run -d --queue --mem 400M -- 'sleep 60' >/dev/null 2>&1; ok "max_queued: --queue submits anyway" "$? $(count queued)" "0 2"
rm "$tmp/settings/config.toml"
"$run" run -d --mem 400M -- 'sleep 60' >/dev/null 2>&1; ok "without max_queued it queues" "$? $(count queued)" "0 3"
for i in $("$run" list | awk '$2 == "queued" || $2 == "running" { print $1 }'); do "$run" cancel "$i" >/dev/null; until_state "$i" cancelled; done

# Repositories and their disk limits
"$run" repo remove e2e-app >/dev/null 2>&1
src=$(on_box 'd=$(mktemp -d); cd "$d"; git init -q -b main; git config user.email e2e@example.com; git config user.name e2e
echo one > f; printf "cache = [\"keep\"]\nmem = \"256M\"\ncpu = 1\n" > open-runner.toml; git add .; git commit -qm 1; git tag v1; echo two > f; git commit -qam 2; pwd')
used() { "$run" repo list --json | tr -d ' \n' | sed 's/.*"name":"e2e-app"\([^}]*\)}.*/\1/' | grep -o "\"$1\":[0-9]*" | cut -d: -f2; }
"$run" repo add "$src" --name e2e-app --disk 300M >/dev/null 2>&1; ok "a repository is added" "$(used limit_mb)" 300
"$run" repo add "$src" --name e2e-app >/dev/null 2>&1; ok "not twice" $(($? != 0)) 1
"$run" repo add "$src/nope" --name e2e-nope >/dev/null 2>&1; ok "not one that can't be cloned" "$? $("$run" repo list | grep -c e2e-nope)" "125 0"
app() { "$run" run --repo e2e-app "$@"; }
ok "a job on the newest commit" "$(app -- 'cat f; ls -d .git' 2>/dev/null)" "two
.git"
ok "a job on a tag" "$(app --ref v1 -- 'cat f' 2>/dev/null)" one
app --ref nope -- true >/dev/null 2>&1; ok "an unknown branch is an error" $? 125
on_box "cd '$src' && echo three > f && git commit -qam 3"; ok "a new commit is found" "$(app -- 'cat f' 2>/dev/null)" three

app --keep-work -- 'head -c 100M /dev/zero > left' 2>/dev/null; app --keep-work -- 'head -c 100M /dev/zero > left' 2>/dev/null
before=$(used used_mb); app --keep-work -- 'head -c 60M /dev/zero > keep/a; head -c 100M /dev/zero > left' > g.log 2>&1
ok "leftovers count, and go before the limit is reached" "$? $((before >= 200)) $(($(used used_mb) <= 300)) $(grep -c 'cleaned up' g.log)" "0 1 1 1"
ok "the cache is spared while other leftovers do" "$(app -- 'ls keep' 2>/dev/null | grep -v ^open-runner:)" a
app -- 'head -c 250M /dev/zero > keep/b; sleep 60' > g.log 2>&1; ok "a job that needs more than the limit stops" "$(grep -c 'open-runner: disk-full' g.log)" 1
ok "and leaves room" "$(($(used used_mb) <= 300))" 1
"$run" repo set e2e-app --disk 1G; ok "the limit can change" "$(used limit_mb)" 1024
app -- 'echo x > keep/x' 2>/dev/null; "$run" repo clean e2e-app >/dev/null; ok "clean keeps the repository" "$(used jobs) $(used cache_mb) $(app -- 'ls keep | wc -l' 2>/dev/null)" "0 0 0"
"$run" repo remove e2e-app >/dev/null; ok "a repository is removed" "$("$run" repo list | grep -c e2e-app)" 0
on_box "rm -rf '$src'"

# Folders of one GitHub repository share an entry on the box, and jobs from them run at once without getting in each
# other's way.
repo=$tmp/checkout
mkdir "$repo" && git -C "$repo" init -q -b main && git -C "$repo" remote add origin https://github.com/e2e-owner/wt.git
git -C "$repo" -c user.name=e2e -c user.email=e2e@example.com -c commit.gpgsign=false commit -q --allow-empty -m 1
git -C "$repo" worktree add -q "$tmp/piece" 2>/dev/null
of=e2e-owner--wt
"$run" repo remove $of >/dev/null 2>&1
in_folder() { (cd "$1" && shift && "$run" run "$@"); }
builds() { on_box 'ls -d "$HOME/.open-runner/projects/'$of'/cache"/folder-* 2>/dev/null | wc -l'; }
shared=(--cache target --cache /usr/local/cargo/registry --cache /usr/local/rustup)
a=$(in_folder "$repo" -d "${small[@]}" "${shared[@]}" -- \
    'touch target/a /usr/local/rustup/a /usr/local/cargo/registry/a; flock /usr/local/cargo/.package-cache sleep 20' 2>/dev/null)
until_state "$a" running; sleep 3
seen=$(in_folder "$tmp/piece" "${small[@]}" "${shared[@]}" -- 'echo "[$(ls target)][$(ls /usr/local/rustup)][$(ls /usr/local/cargo/registry)]"
    flock -n /usr/local/cargo/.package-cache true || echo locked' 2>/dev/null)
ok "worktrees: build output and toolchain apart, downloads and cargo's lock shared" "$seen" "[][][a]
locked"
ok "worktrees: one entry for both" "$("$run" list --json | jq -r --arg p $of '[.[] | select(.project == $p)] | length')" 2
ok "worktrees: build output goes with its folder's last job" "$(builds)" 1
until_state "$a" done; ok "and none is left" "$(builds)" 0
ok "a toolchain folder is used again" "$(in_folder "$tmp/piece" "${small[@]}" "${shared[@]}" -- 'ls /usr/local/rustup' 2>/dev/null)" a
# Any other cache inside the sent folder is that folder's own too. It stays, build output goes.
made=(--cache dist --cache target --out dist/app)
a=$(in_folder "$repo" -d "${small[@]}" "${made[@]}" -- 'echo repo > dist/app; touch target/x; sleep 10' 2>/dev/null)
until_state "$a" running; sleep 2
b=$(in_folder "$tmp/piece" -d "${small[@]}" "${made[@]}" -- 'echo piece > dist/app; touch target/y' 2>/dev/null)
until_state "$a" done; until_state "$b" done
"$run" fetch "$a" dist/app 2>/dev/null; "$run" fetch "$b" dist/app 2>/dev/null
ok "worktrees: each gets its own result back" "$(cat "open-runner-out/$a/dist/app") $(cat "open-runner-out/$b/dist/app")" "repo piece"
left='echo "$(cat dist/app) $(ls target | wc -l)"'
ok "worktrees: caches stay apart, build output goes" "$(in_folder "$repo" "${small[@]}" --cache dist --cache target -- "$left" 2>/dev/null), $(in_folder "$tmp/piece" "${small[@]}" --cache dist --cache target -- "$left" 2>/dev/null)" "repo 0, piece 0"
keeping=("${small[@]}" --cache target -e OPEN_RUNNER_KEEP_BUILD=1)
in_folder "$repo" "${keeping[@]}" -- 'touch target/x' 2>/dev/null; in_folder "$tmp/piece" "${keeping[@]}" -- 'touch target/y' 2>/dev/null
ok "worktrees: kept build output is apart" "$(in_folder "$repo" "${keeping[@]}" -- 'ls target' 2>/dev/null) $(in_folder "$tmp/piece" "${keeping[@]}" -- 'ls target' 2>/dev/null)" "x y"
in_folder "$tmp/piece" "${small[@]}" --cache target -- true 2>/dev/null
ok "worktrees: discarding one's build output leaves the other's" "$(in_folder "$repo" "${keeping[@]}" -- 'ls target' 2>/dev/null) [$(in_folder "$tmp/piece" "${keeping[@]}" -- 'ls target' 2>/dev/null)]" "x []"
"$run" repo set $of --disk 300M
big='head -c 180M /dev/zero > big; sleep 15'
a=$(in_folder "$repo" -d "${small[@]}" -- "$big" 2>/dev/null); b=$(in_folder "$tmp/piece" -d "${small[@]}" -- "$big" 2>/dev/null)
until_state "$a" done; until_state "$b" done
ok "jobs of one repository don't stop each other at its limit" "$(state "$a") $(state "$b")" "done done"
# The kept output of a worktree that is gone makes way when the limit is reached, also while a job runs.
warm() { on_box 'find "$HOME/.open-runner/projects/'$of'/cache" -name warm | wc -l'; }
in_folder "$tmp/piece" "${keeping[@]}" -- 'head -c 180M /dev/zero > target/warm' 2>/dev/null
ok "a worktree's kept build output stays" "$(warm)" 1
git -C "$repo" worktree remove --force "$tmp/piece"
a=$(in_folder "$repo" -d "${small[@]}" --cache target -- "$big" 2>/dev/null); until_state "$a" done
ok "a deleted worktree's build output is reclaimed at the limit" "$(state "$a") $(warm)" "done 0"
has() { "$run" repo list | awk -v n="$1" '$1 == n' | wc -l; }
ok "a folder has an entry" "$(has my-project)" 1
"$run" clean >/dev/null
ok "without jobs it goes, with its caches" "$(has my-project) $(on_box 'ls -d "$HOME/.open-runner/projects/my-project" 2>/dev/null')" "0 "
ok "one with a limit set stays" "$(has $of)" 1
"$run" repo remove $of >/dev/null

# The web page's calls
at=http://127.0.0.1:7979
"$run" web --listen 127.0.0.1:7979 >/dev/null 2>&1; ok "web: it doesn't start without a login" $? 125
echo 'not-a-secret' | "$run" set-login ada >/dev/null
ok "web: only a hash is kept" "$(grep -c not-a-secret "$tmp/settings/login.toml") $(stat -c %a "$tmp/settings/login.toml")" "0 600"
# A stand-in for RustTaskManager's command line tool, which says what it was asked for.
mkdir "$tmp/bin"
printf '#!/bin/sh\necho "{\\"version\\":1,\\"args\\":\\"$*\\"}"\n' >"$tmp/bin/rtm"
chmod +x "$tmp/bin/rtm"
PATH="$tmp/bin:$PATH" "$run" web --listen 127.0.0.1:7979 >/dev/null & web=$!
for _ in $(seq 50); do curl -s -o /dev/null $at/ && break; sleep 0.1; done
code() { curl -s -o /dev/null -w '%{http_code}' "$@"; }
login() { curl -s -D - -o /dev/null -H 'X-Open-Runner: 1' -d "{\"username\":\"$1\",\"password\":\"$2\"}" $at/api/login; }
ok "web: a wrong login" "$(login ada nope | head -1 | cut -d' ' -f2) $(login bob not-a-secret | head -1 | cut -d' ' -f2)" "401 401"
answer=$(login ada not-a-secret); session=$(echo "$answer" | grep -o 'open_runner_7979=[0-9a-f]*')
ok "web: signing in" "$(echo "$answer" | grep -c '^Set-Cookie: open_runner_7979=[0-9a-f]\{32\}; HttpOnly; SameSite=Strict; Path=/; Max-Age=7776000')" 1
api() { curl -s -b "$session" -H 'X-Open-Runner: 1' "$@"; }
ok "web: no session, no answer" "$(code $at/api/overview) $(code -b open_runner_7979=wrong $at/api/overview) $(code -b "$session" $at/api/overview)" "401 401 200"
ok "web: other pages can't post" "$(code -b "$session" -X POST $at/api/clean)" 403
up=$(api -X POST $at/api/uploads | grep -o '[0-9a-f]\{32\}')
api -T in.txt "$at/api/uploads/$up?path=sub/a%20b" >/dev/null
ok "web: no way out of the upload" "$(code -b "$session" -H 'X-Open-Runner: 1' -T in.txt "$at/api/uploads/$up?path=../x")" 400
w=$(api -d "{\"upload\":\"$up\",\"project\":\"My App\",\"options\":{\"command\":[\"cp -r sub out; ln -s /etc/passwd out/l; cat sub/*\"],\"mem\":\"256M\",\"out\":[\"out\"]}}" $at/api/jobs | grep -o '[0-9]\{8\}-[0-9a-f-]*')
until_state "$w" done
ok "web: a job with files" "$(api "$at/api/jobs/$w/log")" hello
ok "web: the log from a point on" "$(api "$at/api/jobs/$w/log?from=3")" lo
ok "result files, page and command line" "$(api "$at/api/jobs/$w/files") $("$run" files "$w" | tr -s ' ')" '[{"bytes":6,"path":"out/a b"}]  6 out/a b'
ok "web: one result" "$(api "$at/api/jobs/$w/file?path=out/a%20b")" hello
ok "web: a link that leads out is refused" "$(code -b "$session" "$at/api/jobs/$w/file?path=out/l")" 400
ok "web: all results" "$(api "$at/api/jobs/$w/results.tar" | tar -tf - | grep -c 'a b')" 1
ok "web: task manager: a reading" "$(api --compressed $at/api/tasks/local)" '{"version":1,"args":"reading"}'
ok "web: task manager: with the ports" "$(api --compressed "$at/api/tasks/local?ports=1")" '{"version":1,"args":"reading --ports"}'
# Ending: the stand-in only says what it was asked to end and denies nothing, so no signal and no sudo.
printf '#!/bin/sh\necho "$*" >>"%s/killed"\nfor a; do last=$a; done\necho "{\\"results\\":[{\\"pid\\":${last%%%%:*},\\"start\\":\\"${last#*:}\\",\\"outcome\\":\\"done\\"}]}"\n' "$tmp" >"$tmp/bin/rtm"
end() { api -d "$2" "$at/api/tasks/$1/end"; }
# No process has this ID: it is above what Linux gives out.
gone='{"action":"kill","processes":[{"pid":4999999,"start":"7"}]}'
ok "web: task manager: end task" "$(end local "$gone") $(cat "$tmp/killed")" '{"results":[{"outcome":"done","pid":4999999,"start":"7"}]} kill --json --force 4999999:7'
ok "web: task manager: process 1 and the server stay" "$(end local "{\"action\":\"kill\",\"processes\":[{\"pid\":1,\"start\":\"1\"},{\"pid\":$web,\"start\":\"1\"}]}" | grep -o '"outcome":"protected"' | wc -l) $(wc -l <"$tmp/killed")" "2 1"
ok "web: task manager: ending only for the signed in, from our page, on a known machine" "$(code -H 'X-Open-Runner: 1' -d "$gone" $at/api/tasks/local/end) $(code -b "$session" -d "$gone" $at/api/tasks/local/end) $(code -b "$session" -H 'X-Open-Runner: 1' -d "$gone" $at/api/tasks/nope/end) $(code -b "$session" -H 'X-Open-Runner: 1' -d '{"action":"kill","processes":[{"pid":2,"start":"$(id)"}]}' $at/api/tasks/local/end)" "401 403 400 400"
printf '#!/bin/sh\necho "error: unexpected argument" >&2\nexit 2\n' >"$tmp/bin/rtm"
ok "web: task manager: an rtm too old to end" "$(end local "$gone" | grep -c 'too old to end processes')" 1
printf '#!/bin/sh\necho "error: unrecognized subcommand" >&2\nexit 2\n' >"$tmp/bin/rtm"
ok "web: task manager: an old rtm" "$(api --compressed $at/api/tasks/local | grep -c '"outdated":true')" 1
ok "web: task manager: only for machines, and signed in" "$(code -b "$session" $at/api/tasks/nope) $(code -b "$session" $at/api/tasks/..%2Fx) $(code $at/api/tasks/local)" "400 400 401"
policy() { curl -s -D - -o /dev/null "$at/$1" | grep -i '^content-security-policy:'; }
ok "web: only the frame of the task manager may compile WebAssembly" "$(policy '' | grep -c wasm) $(policy taskmanager/index.html | grep -c "'wasm-unsafe-eval'.*frame-ancestors 'self'")" "0 1"
kill "$web"; wait "$web" 2>/dev/null
"$run" web --listen 127.0.0.1:7979 >/dev/null & web=$!
for _ in $(seq 50); do curl -s -o /dev/null $at/ && break; sleep 0.1; done
ok "web: still signed in after a restart" "$(code -b "$session" $at/api/overview)" 200
ok "web: only a hash of the session is kept" "$(grep -c "${session#*=}" "$tmp/settings/sessions.toml") $(stat -c %a "$tmp/settings/sessions.toml")" "0 600"
echo 'not-a-secret' | "$run" set-login ada >/dev/null
ok "web: set-login ends the sessions" "$(code -b "$session" $at/api/overview)" 401
session=$(login ada not-a-secret | grep -o 'open_runner_7979=[0-9a-f]*')
api -X POST $at/api/logout >/dev/null; ok "web: signing out" "$(code -b "$session" $at/api/overview)" 401
for _ in 1 2 3 4 5; do login ada nope >/dev/null; done; ok "web: guessing is slowed down" "$(login ada not-a-secret | head -1 | cut -d' ' -f2)" 429
"$run" fetch "$w" 2>/dev/null; ok "all results on the command line" "$(cat "open-runner-out/$w/out/a b")" hello
ok "machine-readable list" "$("$run" list --json | grep -c "\"id\": \"$w\"")" 1
ok "status" "$("$run" status | grep -c 'of 0.6 GB of their memory budget')" 1

# The package cache: a real one on the Docker bridge, unless this machine runs one already.
if [ "${OPEN_RUNNER_HOST:?}" = local ] && ! docker inspect open-runner-cache >/dev/null 2>&1; then
    gateway=$(docker network inspect bridge -f '{{(index .IPAM.Config 0).Gateway}}')
    was=$(cat "$HOME/.open-runner/package_cache" 2>/dev/null)
    url=http://$gateway:7998
    "$run" cache start --dir "$tmp/packages" --size 1G --listen "$gateway:7998" >/dev/null; ok "a cache starts" $? 0
    for _ in $(seq 50); do curl -s -o /dev/null "$url/health" && break; sleep 0.2; done
    "$run" cache use "$url" | grep -q 'it answers'; ok "the box uses it" $? 0
    seen='cat /.cargo/config.toml 2>/dev/null | grep sparse; echo "[$pnpm_config_registry][$npm_config_registry]"'
    ok "a job is told of the cache" "$("$run" run "${small[@]}" -- "$seen" 2>/dev/null)" "registry = \"sparse+$url/crates/\"
[$url/npm/][]"
    ok "npm's registry only where pnpm locked" "$("$run" run "${small[@]}" -- 'echo "$npm_config_registry"' 2>/dev/null)$(touch pnpm-lock.yaml; "$run" run "${small[@]}" -- 'echo "$npm_config_registry"' 2>/dev/null)" "$url/npm/"
    rm pnpm-lock.yaml
    ok "a job can do without" "$("$run" run "${small[@]}" -e OPEN_RUNNER_NO_CACHE=1 -- "$seen" 2>/dev/null)" "[][]"
    through() { curl -s -D - -o /dev/null "$url/$1" | tr -d '\r' | awk 'NR == 1 { code=$2 } /^X-Package-Cache:/ { hit=$2 } END { print code, hit }'; }
    ok "a crate comes through the cache, then from it" "$(through crates-dl/itoa/1.0.0/download) $(through crates-dl/itoa/1.0.0/download)" "200 MISS 200 HIT"
    ok "npm's tarballs are named at the cache" "$(curl -s "$url/npm/is-number" | grep -c "\"$url/npm/is-number/-/")" 1
    ok "nothing can be put into it" "$(curl -s -o /dev/null -w '%{http_code}' -X PUT -d x "$url/npm/is-number")" 405
    "$run" cache stop >/dev/null
    "$run" run "${small[@]}" -- "$seen" > c.log 2>&1
    ok "without an answer jobs go to the public registries" "$? $(grep -c 'does not answer' c.log) $(grep -c '^\[\]\[\]$' c.log)" "0 1 1"
    "$run" cache off >/dev/null; [ -z "$was" ] || "$run" cache use "$was" >/dev/null
    docker run --rm --network none -v "$tmp:/t" --entrypoint rm debian:stable-slim -rf /t/packages
fi

# Only those of these jobs: the box may be running others.
left=$(docker ps -a --format '{{.Names}}' 2>/dev/null | grep -cFx -f <("$run" list | awk 'NR > 1 { print "open-runner-" $1 }'))
ok "no container is left" "$left" 0
"$run" clean >/dev/null; ok "clean" "$("$run" list | wc -l)" 1
"$run" budget auto >/dev/null; ok "automatic budget" "$("$run" budget | grep -c 'as long as the machine has room')" 1
# Nothing of ours runs, so this one starts however busy the CPU is.
d=$("$run" run -d "${small[@]}" -- 'sleep 60' 2>/dev/null); until_state "$d" running
ok "automatic budget: the first job starts" "$(state "$d")" running
"$run" cancel "$d" >/dev/null; until_state "$d" cancelled
# --mem is what is set aside, not a wall. The ceiling is made small here, so that the machine is never filled.
on_box 'echo 800 > "$HOME/.open-runner/job_max_mb"'
grow='head -c 400M /dev/zero | tail >/dev/null'
"$run" run "${small[@]}" -- "$grow" > soft.log 2>&1; ok "automatic budget: a job may grow past --mem" $? 0
"$run" run "${small[@]}" -e OPEN_RUNNER_HARD_MEM=1 -- "$grow" > soft.log 2>&1
ok "automatic budget: a hard limit can be asked for" "$(grep -c 'its limit is 256 MB' soft.log)" 1
"$run" run "${small[@]}" -- 'tail /dev/zero' > soft.log 2>&1
ok "automatic budget: a job can't take everything" "$(grep -c 'may use up to 800 MB' soft.log)" 1
"$run" clean >/dev/null
[ $fails = 0 ] && echo "all good" || { echo "$fails failed"; exit 1; }
