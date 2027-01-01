//! remote/end.sh against a made-up /proc, with stand-ins for rtm, sudo, docker and id: nothing is really signalled.
#![cfg(target_os = "linux")]

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;

use task_end::{Outcome, Reply, Request, reply};
use tempfile::TempDir;

const SCRIPT: &str = include_str!("../../../remote/end.sh");
const SERVER: u32 = 500;
const RUNNER: u32 = 1234;
const ME: u32 = 1000;

struct Machine(TempDir);

impl Machine {
    fn new() -> Self {
        let m = Self(tempfile::tempdir().unwrap());
        for d in ["bin", "proc"] {
            fs::create_dir(m.path(d)).unwrap();
        }
        // rtm as a user that is not root: what belongs to others is denied, and a wrong start is gone.
        m.tool(
            "rtm",
            r#"echo "$*" >>"$T/rtm.log"
[ "$1 $2" = "kill --json" ] || exit 2
shift 2
[ "$1" != --force ] || shift
out=
for t; do
    p=${t%:*} s=${t#*:}
    o=gone
    if [ -f "$T/proc/$p/stat" ] && [ "$(sed 's/.*) //' "$T/proc/$p/stat" | cut -d' ' -f20)" = "$s" ]; then
        if grep -q "^Uid:.1000" "$T/proc/$p/status"; then o=done; else o=denied; fi
    fi
    out="$out${out:+,}{\"pid\":$p,\"start\":\"$s\",\"outcome\":\"$o\"}"
done
# As if the ID went to another process right after rtm looked.
[ ! -f "$T/reuse" ] || echo "$(cat "$T/reuse") (x) S 1 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 999" >"$T/proc/$(cat "$T/reuse")/stat"
printf '{"results":[%s]}\n' "$out"
"#,
        );
        m.tool("sudo", r#"echo "$*" >>"$T/sudo.log""#);
        // Container aaa... is a job's, bbb... is the package cache, anything else is someone's.
        m.tool(
            "docker",
            r#"case $4 in
    aaaa*) echo "1 /open-runner-20261231-223428-42c0" ;;
    bbbb*) echo "1 /open-runner-cache" ;;
    *) echo " /postgres" ;;
esac"#,
        );
        // "id -u NAME" is the runners' user, "id -u" whoever Open Runner logs in as.
        m.tool(
            "id",
            &format!(
                r#"[ -z "$2" ] || {{ echo {RUNNER}; exit; }}
cat "$T/uid" 2>/dev/null || echo {ME}"#
            ),
        );
        m.process(1, 0, 0, "systemd", &["/sbin/init"], "/init.scope");
        m.process(
            SERVER,
            1,
            ME,
            "open-runner",
            &["open-runner", "web"],
            "/user.slice/x.service",
        );
        m
    }

    fn path(&self, name: &str) -> PathBuf {
        self.0.path().join(name)
    }

    fn tool(&self, name: &str, script: &str) {
        let path = self.path("bin").join(name);
        fs::write(&path, format!("#!/bin/sh\n{script}\n")).unwrap();
        fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
    }

    /// Its start time is its ID times ten.
    fn process(&self, pid: u32, parent: u32, uid: u32, name: &str, args: &[&str], cgroup: &str) {
        let dir = self.path("proc").join(pid.to_string());
        fs::create_dir(&dir).unwrap();
        fs::write(dir.join("comm"), format!("{name}\n")).unwrap();
        fs::write(dir.join("cmdline"), args.join("\0") + "\0").unwrap();
        fs::write(dir.join("cgroup"), format!("0::{cgroup}\n")).unwrap();
        let status = format!("Name:\t{name}\nPPid:\t{parent}\nUid:\t{uid}\t{uid}\t{uid}\t{uid}\n");
        fs::write(dir.join("status"), status).unwrap();
        let stat = format!(
            "{pid} (a ) b) S {parent} 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 {}\n",
            pid * 10
        );
        fs::write(dir.join("stat"), stat).unwrap();
    }

    /// Runs the script as the web server would, and gives what became of each process.
    fn end(&self, action: &str, pids: &[u32]) -> Vec<(u32, Outcome)> {
        let processes: Vec<_> = pids
            .iter()
            .map(|p| serde_json::json!({ "pid": p, "start": (p * 10).to_string() }))
            .collect();
        let request: Request =
            serde_json::from_value(serde_json::json!({ "action": action, "processes": processes })).unwrap();
        let script = format!("proc=\"$T/proc\" self={SERVER}\n{SCRIPT}");
        let path = format!("{}:{}", self.path("bin").display(), std::env::var("PATH").unwrap());
        let out = Command::new("sh")
            .args(["-c", &script, "sh"])
            .args(request.args())
            .env("T", self.0.path())
            .env("PATH", path)
            .output()
            .unwrap();
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
        let Reply::Ended(ended) = reply(&request, &String::from_utf8(out.stdout).unwrap()) else {
            panic!("not ended");
        };
        ended.iter().map(|e| (e.process.pid, e.outcome)).collect()
    }

    fn log(&self, name: &str) -> String {
        fs::read_to_string(self.path(name)).unwrap_or_default()
    }
}

fn scope(letter: &str) -> String {
    format!("/open-runner.slice/docker-{}.scope", letter.repeat(64))
}

#[test]
fn sudo_is_for_the_processes_of_jobs_only() {
    let m = Machine::new();
    m.process(10, 1, ME, "make", &["make"], "/user.slice");
    m.process(11, 1, 0, "cargo", &["cargo", "test"], &scope("a"));
    m.process(12, 1, RUNNER, "rustc", &["rustc"], "/ci.slice/actions.runner.x.service");
    m.process(13, 1, 0, "package-cache", &["package-cache"], &scope("b"));
    m.process(
        14,
        1,
        0,
        "postgres",
        &["postgres"],
        &format!("/docker/{}", "c".repeat(64)),
    );
    m.process(15, 1, 0, "sshd", &["sshd"], "/system.slice/ssh.service");
    m.process(16, 1, 1001, "vim", &["vim"], "/user.slice");
    use Outcome::{Denied, Done};
    assert_eq!(
        m.end("kill", &[10, 11, 12, 13, 14, 15, 16]),
        [
            (10, Done),
            (11, Done),
            (12, Done),
            (13, Denied),
            (14, Denied),
            (15, Denied),
            (16, Denied)
        ]
    );
    assert_eq!(m.log("sudo.log"), "-n kill -s KILL 11\n-n kill -s KILL 12\n");
    assert!(m.log("rtm.log").starts_with("kill --json --force 10:100 11:110"));
}

#[test]
fn the_runners_user_id_in_another_container_is_not_a_job() {
    let m = Machine::new();
    m.process(50, 1, RUNNER, "postgres", &["postgres"], &scope("c"));
    m.process(51, 1, RUNNER, "package-cache", &["package-cache"], &scope("b"));
    assert_eq!(m.end("kill", &[50, 51]), [(50, Outcome::Denied), (51, Outcome::Denied)]);
    assert_eq!(m.log("sudo.log"), "");
}

#[test]
fn a_root_login_ends_processes_of_jobs_only() {
    let m = Machine::new();
    fs::write(m.path("uid"), "0\n").unwrap();
    m.process(60, 1, 0, "sshd", &["sshd"], "/system.slice/ssh.service");
    m.process(61, 1, 1001, "vim", &["vim"], "/user.slice");
    m.process(62, 1, RUNNER, "rustc", &["rustc"], "/ci.slice/actions.runner.x.service");
    m.process(63, 1, 0, "cargo", &["cargo"], &scope("a"));
    use Outcome::{Denied, Gone};
    // The stand-in for rtm is not root: it answers denied for all, and sudo sends for the jobs.
    assert_eq!(
        m.end("kill", &[60, 61, 62, 63, 64]),
        [
            (60, Denied),
            (61, Denied),
            (62, Outcome::Done),
            (63, Outcome::Done),
            (64, Gone)
        ]
    );
    assert!(
        m.log("rtm.log")
            .starts_with("kill --json --force 62:620 63:630 64:640\n")
    );
}

#[test]
fn what_must_stay_is_not_even_tried() {
    let m = Machine::new();
    let job = "/home/u/.open-runner/jobs/20261231-223428-42c0";
    let supervise = format!("{job}/supervise.sh");
    m.process(20, 1, ME, "sh", &["sh", &supervise, job], "/user.slice");
    m.process(21, 20, ME, "docker", &["docker", "run"], "/user.slice");
    let worker = "/home/u/.open-runner-worker/jobs/x";
    m.process(
        22,
        1,
        ME,
        "sh",
        &["sh", "./supervise.sh", worker, "worker"],
        "/user.slice",
    );
    m.process(
        23,
        1,
        RUNNER,
        "Runner.Listener",
        &["/opt/r/bin/Runner.Listener", "run"],
        "/ci.slice",
    );
    m.process(24, 1, RUNNER, "bash", &["/bin/bash", "/opt/r/runsvc.sh"], "/ci.slice");
    m.process(25, 1, 0, "open-runner", &["open-runner", "web"], "/system.slice");
    let kept = [1, SERVER, 20, 21, 22, 23, 24, 25];
    assert_eq!(m.end("kill", &kept), kept.map(|p| (p, Outcome::Protected)));
    assert_eq!(m.log("rtm.log") + &m.log("sudo.log"), "");
    // The same name in a job's container is the job's.
    m.process(26, 1, 0, "open-runner", &["open-runner"], &scope("a"));
    assert_eq!(m.end("end", &[26]), [(26, Outcome::Done)]);
    assert_eq!(m.log("sudo.log"), "-n kill -s TERM 26\n");
}

#[test]
fn the_helpers_of_a_supervisor_stay_too() {
    let m = Machine::new();
    let job = "/home/u/.open-runner/jobs/20261231-223428-42c0";
    let supervise = format!("{job}/supervise.sh");
    m.process(70, 1, ME, "sh", &["sh", &supervise, job], "/user.slice");
    // A disk check: a timeout around the supervisor's own script, then a timeout around a Docker call.
    let check = [
        "timeout",
        "-k",
        "2s",
        "20s",
        "sh",
        &supervise,
        job,
        "disk-sample",
        "100",
    ];
    m.process(71, 70, ME, "timeout", &check, "/user.slice");
    m.process(
        72,
        71,
        ME,
        "sh",
        &["sh", &supervise, job, "disk-sample", "100"],
        "/user.slice",
    );
    m.process(
        73,
        72,
        ME,
        "timeout",
        &["timeout", "-k", "2s", "8s", "docker"],
        "/user.slice",
    );
    m.process(74, 73, ME, "docker", &["docker", "inspect"], "/user.slice");
    m.process(75, 72, ME, "du", &["du", "-sm", "."], "/user.slice");
    let kept = [70, 71, 72, 73, 74, 75];
    assert_eq!(m.end("kill", &kept), kept.map(|p| (p, Outcome::Protected)));
    assert_eq!(m.log("rtm.log") + &m.log("sudo.log"), "");
}

#[test]
fn a_reused_id_gets_no_signal() {
    let m = Machine::new();
    m.process(30, 1, RUNNER, "rustc", &["rustc"], "/ci.slice/actions.runner.x.service");
    fs::write(m.path("reuse"), "30").unwrap();
    assert_eq!(m.end("kill", &[30]), [(30, Outcome::Gone)]);
    assert_eq!(m.log("sudo.log"), "");
}

#[test]
fn an_old_rtm_or_none_is_said() {
    let m = Machine::new();
    m.process(40, 1, ME, "make", &["make"], "/user.slice");
    let run = |tool: &str| {
        m.tool("rtm", tool);
        let path = format!("{}:/usr/bin:/bin", m.path("bin").display());
        let script = format!("proc=\"$T/proc\" self={SERVER}\n{SCRIPT}");
        let out = Command::new("sh")
            .args(["-c", &script, "sh", "end", "40:400"])
            .env("T", m.0.path())
            .env("PATH", path)
            .env("HOME", Path::new("/nonexistent"))
            .output()
            .unwrap();
        String::from_utf8(out.stdout).unwrap()
    };
    assert!(run("echo 'error: unexpected argument' >&2; exit 2").contains("\noutdated "));
    fs::remove_file(m.path("bin").join("rtm")).unwrap();
    let request: Request = serde_json::from_str(r#"{"action":"end","processes":[{"pid":40,"start":"400"}]}"#).unwrap();
    // Without rtm on PATH or in the home folder.
    let script = format!("proc=\"$T/proc\" self={SERVER}\n{SCRIPT}");
    let out = Command::new("sh")
        .args(["-c", &script, "sh", "end", "40:400"])
        .env("T", m.0.path())
        // The stand-in for id stays: run as root, the real one would say so.
        .env("PATH", format!("{}:/usr/bin:/bin", m.path("bin").display()))
        .env("HOME", "/nonexistent")
        .output()
        .unwrap();
    let out = String::from_utf8(out.stdout).unwrap();
    assert!(matches!(reply(&request, &out), Reply::Missing(_)), "{out}");
}

#[test]
fn not_everything_of_the_runners_user_is_a_job() {
    let m = Machine::new();
    // Its own session, and a runner started by hand: neither is a job.
    let session = "/user.slice/user-1234.slice/user@1234.service/init.scope";
    m.process(
        80,
        1,
        RUNNER,
        "systemd",
        &["/usr/lib/systemd/systemd", "--user"],
        session,
    );
    m.process(81, 80, RUNNER, "(sd-pam)", &["(sd-pam)"], session);
    let login = "/user.slice/user-1234.slice/session-1.scope";
    m.process(82, 1, RUNNER, "run.sh", &["/bin/bash", "./run.sh"], login);
    m.process(
        83,
        82,
        RUNNER,
        "run-helper.sh",
        &["/bin/bash", "/opt/r/run-helper.sh"],
        login,
    );
    // The runner's update of itself, and what it runs.
    let service = "/ci.slice/actions.runner.o-r.name.service";
    m.process(84, 1, RUNNER, "bash", &["bash", "/opt/r/_work/_update.sh"], service);
    m.process(85, 84, RUNNER, "cp", &["cp", "-r", "bin"], service);
    use Outcome::{Denied, Protected};
    assert_eq!(
        m.end("kill", &[80, 81, 82, 83, 84, 85]),
        [
            (80, Denied),
            (81, Denied),
            (82, Denied),
            (83, Denied),
            (84, Protected),
            (85, Protected)
        ]
    );
    assert_eq!(m.log("sudo.log"), "");
    // A job of a runner that runs by hand: what its worker started, wherever that is.
    m.process(
        86,
        83,
        RUNNER,
        "Runner.Worker",
        &["/opt/r/bin/Runner.Worker", "spawnclient"],
        login,
    );
    m.process(87, 86, RUNNER, "bash", &["bash", "-e", "step.sh"], login);
    m.process(88, 87, RUNNER, "cargo", &["cargo", "test"], login);
    // And what a job left behind in the service of its runner.
    m.process(89, 1, RUNNER, "sccache", &["sccache"], service);
    use Outcome::Done;
    assert_eq!(m.end("kill", &[87, 88, 89]), [(87, Done), (88, Done), (89, Done)]);
}
