#!/usr/bin/env bash
# End-to-end checks against a real box: OPEN_RUNNER_HOST=user@box tests/e2e.sh [path to open-runner]
# It sets the memory budget to 600 MB while it runs, so don't point it at a box that is in use.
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

"$run" check >/dev/null || exit 1
old=$("$run" budget | grep -o '[0-9]*'); "$run" budget 600M >/dev/null

out=$("$run" run "${small[@]}" -e "MSG=it's \$HOME" --out out -- 'cat link; ls -A | tr "\n" " "; echo "$MSG"; mkdir out; echo r > out/r' 2>/dev/null)
ok "exit code of a good job" $? 0
ok "files, .gitignore, environment" "$out" "hello
.gitignore in.txt link it's \$HOME"
ok "results come back" "$(cat open-runner-out/*/out/r)" r
"$run" run "${small[@]}" -- sh -c 'exit 7' 2>/dev/null; ok "exit code of a failed job" $? 7
ok "arguments stay apart" "$("$run" run "${small[@]}" -- printf '%s|' 'a b' "c'd" '$x' 2>/dev/null)" "a b|c'd|\$x|"

"$run" run "${small[@]}" -- 'head -c 400M /dev/zero | tail >/dev/null' > oom.log 2>&1; ok "too much memory fails" $(($? != 0)) 1
ok "too much memory is named" "$(grep -c 'open-runner: out-of-memory' oom.log)" 1
"$run" run "${small[@]}" --timeout 3s -- 'sleep 60' > t.log 2>&1; ok "time limit" "$(grep -c 'open-runner: timeout' t.log)" 1
"$run" run "${small[@]}" --disk 50M -- 'head -c 200M /dev/zero > big; sleep 60' > d.log 2>&1; ok "disk limit in the folder" "$(grep -c 'open-runner: disk-full' d.log)" 1
"$run" run "${small[@]}" --disk 50M -- 'head -c 200M /dev/zero > /tmp/big; sleep 60' > d.log 2>&1; ok "disk limit in the container" "$(grep -c 'open-runner: disk-full' d.log)" 1
"$run" run --mem 2G -- true > r.log 2>&1; ok "more than the budget is refused" "$(grep -c 'open-runner: rejected' r.log)" 1

"$run" run "${small[@]}" --cache keep -- 'echo kept > keep/f' 2>/dev/null
ok "cache is kept" "$("$run" run "${small[@]}" --cache keep -- 'cat keep/f' 2>/dev/null)" kept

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

# The web page's calls
at=http://127.0.0.1:7979; token=abcdefghijklmnop0123
OPEN_RUNNER_TOKEN=$token "$run" web --listen 127.0.0.1:7979 >/dev/null & web=$!
for _ in $(seq 50); do curl -s -o /dev/null $at/ && break; sleep 0.1; done
code() { curl -s -o /dev/null -w '%{http_code}' "$@"; }
api() { curl -s -b "open_runner_7979=$token" -H 'X-Open-Runner: 1' "$@"; }
ok "web: no token, no answer" "$(code $at/api/overview) $(code -b open_runner_7979=wrong $at/api/overview)" "401 401"
ok "web: other pages can't post" "$(code -b open_runner_7979=$token -X POST $at/api/clean)" 403
ok "web: signing in" "$(curl -s -D - -o /dev/null -H 'X-Open-Runner: 1' -d "\"$token\"" $at/api/login | grep -c "^Set-Cookie: open_runner_7979=$token; HttpOnly; SameSite=Strict")" 1
up=$(api -X POST $at/api/uploads | grep -o '[0-9a-f]\{32\}')
api -T in.txt "$at/api/uploads/$up?path=sub/a%20b" >/dev/null
ok "web: no way out of the upload" "$(code -b open_runner_7979=$token -H 'X-Open-Runner: 1' -T in.txt "$at/api/uploads/$up?path=../x")" 400
w=$(api -d "{\"upload\":\"$up\",\"project\":\"My App\",\"options\":{\"command\":[\"cp -r sub out; ln -s /etc/passwd out/l; cat sub/*\"],\"mem\":\"256M\",\"out\":[\"out\"]}}" $at/api/jobs | grep -o '[0-9]\{8\}-[0-9a-f-]*')
until_state "$w" done
ok "web: a job with files" "$(api "$at/api/jobs/$w/log")" hello
ok "web: the log from a point on" "$(api "$at/api/jobs/$w/log?from=3")" lo
ok "result files, page and command line" "$(api "$at/api/jobs/$w/files") $("$run" files "$w" | tr -s ' ')" '[{"bytes":6,"path":"out/a b"}]  6 out/a b'
ok "web: one result" "$(api "$at/api/jobs/$w/file?path=out/a%20b")" hello
ok "web: a link that leads out is refused" "$(code -b open_runner_7979=$token "$at/api/jobs/$w/file?path=out/l")" 400
ok "web: all results" "$(api "$at/api/jobs/$w/results.tar" | tar -tf - | grep -c 'a b')" 1
"$run" fetch "$w" 2>/dev/null; ok "all results on the command line" "$(cat "open-runner-out/$w/out/a b")" hello
ok "machine-readable list" "$("$run" list --json | grep -c "\"id\": \"$w\"")" 1
ok "status" "$("$run" status | grep -c 'of 0.6 GB of their memory budget')" 1

[ -z "$(docker ps -aq --filter label=open-runner 2>/dev/null)" ]; ok "no container is left" $? 0
"$run" clean >/dev/null; ok "clean" "$("$run" list | wc -l)" 1
"$run" budget "${old}M" >/dev/null
[ $fails = 0 ] && echo "all good" || { echo "$fails failed"; exit 1; }
