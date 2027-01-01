# Ends processes for the Task Manager page, on the machine they run on. ctl.sh sends it, after setting $proc (/proc) and
# $self (this shell). Arguments: "end" or "kill", then PID:START of each process.
#
# Each process is first ended by "rtm kill" as the user that Open Runner logs in as. Only where the system does not
# permit that, and the process is one of a job, is that one signal sent with "sudo -n". A job's process is one in the
# container of an Open Runner job, or one in no container of the user of the GitHub runners that is in the service of a
# runner or was started by a Runner.Worker. Where Open Runner logs in as root, nothing but a process of a job is ended at
# all. Never ended: process 1, this shell and all that runs it (the web server among them), Open Runner itself, the
# supervisors of jobs and what they started, and the services of GitHub runners and their updates of themselves.
#
# It prints lines for the task-end crate: "name PID NAME", "own PID START OUTCOME MESSAGE" for what it decided itself,
# and "rtm JSON" for what rtm answered.
set -uf
runner_user=ghrunner

case ${1:-} in
    end) signal=TERM force= ;;
    kill) signal=KILL force=--force ;;
    *) echo "not an action" >&2; exit 2 ;;
esac
shift
for target; do
    case $target in
        *[!0-9:]* | *:*:* | :* | *:) echo "not a process" >&2; exit 2 ;;
        *:*) ;;
        *) echo "not a process" >&2; exit 2 ;;
    esac
done

plain() { printf %s "$1" | tr -c 'A-Za-z0-9 ._:+()/-' '?'; }
say() { printf 'own %s %s %s %s\n' "$1" "$2" "$3" "$(plain "$4")"; }
parent() { sed -n 's/^PPid:[[:space:]]*//p' "$proc/$1/status" 2>/dev/null; }
# When process $1 started, in clock ticks since the machine did: field 22 of stat. The name before it may hold anything.
started() (
    line=$(cat "$proc/$1/stat" 2>/dev/null) || exit 0
    set -- ${line##*") "}
    [ $# -ge 20 ] || exit 0
    shift 19
    echo "$1"
)

ancestors=" 1 "
p=$self
while [ "${p:-0}" -gt 1 ]; do
    ancestors="$ancestors$p "
    p=$(parent "$p")
done

# The Docker container that process $1 is in, from its cgroup. Nothing when it is in none.
container() {
    grep -oE '(/docker-[0-9a-f]{64}\.scope|/docker/[0-9a-f]{64})(/|$)' "$proc/$1/cgroup" 2>/dev/null |
        head -n 1 | grep -oE '[0-9a-f]{64}'
}
arguments() { tr '\0' '\n' < "$proc/$1/cmdline" 2>/dev/null; }
supervisor() (
    a=$(arguments "$1")
    printf '%s\n' "$a" | grep -qE '(^|/)supervise\.sh$' && printf '%s\n' "$a" | grep -qE '/\.open-runner(-worker)?/jobs/'
)
# Whether the program of process $1, or the script it runs, fits $2.
runs() { arguments "$1" | head -n 2 | grep -qE "(^|/)($2)\$"; }
updater() { runs "$1" '_work/_update\.sh'; }
worker() { runs "$1" 'Runner\.Worker'; }

# Whether $1 fits one of the tests $2..., or anything that started it does, however deep.
under() (
    p=$1
    shift
    while [ "${p:-0}" -gt 1 ]; do
        for is; do
            ! "$is" "$p" || exit 0
        done
        p=$(parent "$p")
    done
    exit 1
)

protected() {
    case $ancestors in *" $1 "*) return 0 ;; esac
    # The rest runs on the machine itself: what a job runs in its container is the job's.
    [ -z "$(container "$1")" ] || return 1
    [ "$(cat "$proc/$1/comm" 2>/dev/null)" != open-runner ] || return 0
    # A supervisor, or anything one started: the client of the job's container, and the disk checks and clean-ups with
    # the "timeout" and Docker calls under them. The same for a runner that updates itself.
    ! under "$1" supervisor updater || return 0
    runs "$1" 'Runner\.Listener|Runner\.Worker|RunnerService\.js|runsvc\.sh'
}

of_a_job() {
    id=$(container "$1")
    # A container is a job's by its label and name only: what runs in it may have any user ID, the runners' too.
    if [ -n "$id" ]; then
        case $(docker inspect -f '{{index .Config.Labels "open-runner"}} {{.Name}}' "$id" 2>/dev/null) in
            "1 /open-runner-"[0-9]*-[0-9]*-*) return 0 ;;
        esac
        return 1
    fi
    uid=$(id -u "$runner_user" 2>/dev/null) || return 1
    # All four: real, effective, saved and file system. A program that sudo made root is not the runner's.
    [ "$(sed -n 's/^Uid:[[:space:]]*//p' "$proc/$1/status" 2>/dev/null | tr -s '[:space:]' ' ' | sed 's/ $//')" = "$uid $uid $uid $uid" ] ||
        return 1
    # Not all of that user's is a job: its own systemd and its logins are not. What a job leaves behind stays in the
    # cgroup of its runner's service. A runner started by hand has none: there it is what its worker started.
    grep -qE '/actions\.runner\.[^/]+\.service(/|$)' "$proc/$1/cgroup" 2>/dev/null || under "$1" worker
}

# As root, rtm itself could end anything, so the limit to jobs holds for it as well.
root=
[ "$(id -u)" != 0 ] || root=1
not_a_job="Not permitted: it is not a process of a job"

rest=
for target; do
    pid=${target%:*} start=${target#*:}
    if [ -r "$proc/$pid/comm" ]; then
        printf 'name %s %s\n' "$pid" "$(plain "$(cat "$proc/$pid/comm" 2>/dev/null)")"
    fi
    if protected "$pid"; then
        say "$pid" "$start" protected "This process is never ended from here"
    # One that is not there by this start time is left to rtm, which says that it has exited.
    elif [ -n "$root" ] && [ "$(started "$pid")" = "$start" ] && ! of_a_job "$pid"; then
        say "$pid" "$start" denied "$not_a_job"
    else
        rest="$rest $target"
    fi
done
[ -n "$rest" ] || exit 0

rtm=$(command -v rtm) || rtm=$HOME/.cargo/bin/rtm
[ -x "$rtm" ] || { echo "missing $(uname -n)"; exit 0; }
result=$("$rtm" kill --json $force $rest)
code=$?
# An rtm that does not know --json or PID:START says so with 2, and ends nothing.
[ "$code" -ne 2 ] || { echo "outdated $(uname -n)"; exit 0; }
[ -n "$result" ] || exit 1
printf 'rtm %s\n' "$result"

for target in $rest; do
    pid=${target%:*} start=${target#*:}
    case $result in *"{\"pid\":$pid,\"start\":\"$start\",\"outcome\":\"denied\""*) ;; *) continue ;; esac
    if ! of_a_job "$pid"; then
        say "$pid" "$start" denied "$not_a_job"
    # Right before the signal: the ID may be another process by now.
    elif [ "$(started "$pid")" != "$start" ]; then
        say "$pid" "$start" gone "The process has already exited"
    elif said=$(sudo -n kill -s "$signal" "$pid" 2>&1); then
        say "$pid" "$start" done ""
    else
        say "$pid" "$start" denied "sudo did not send the signal: $said"
    fi
done
