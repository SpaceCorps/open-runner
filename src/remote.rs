//! Commands on the build box, over ssh (or on this machine, for "local").

use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};

use anyhow::{Context, Result, bail, ensure};

pub const SUPERVISE: &str = concat!(
    "#!/bin/sh\nset -u\nroot=$(cd \"$1/../..\" && pwd)\n",
    include_str!("../remote/lib.sh"),
    include_str!("../remote/cache.sh"),
    include_str!("../remote/cpu.sh"),
    include_str!("../remote/pool.sh"),
    include_str!("../remote/dispatch.sh"),
    include_str!("../remote/disk-monitor.sh"),
    include_str!("../remote/supervise.sh"),
);
const CTL: &str = concat!(
    "set -u\nroot=$HOME/.open-runner\n",
    include_str!("../remote/lib.sh"),
    include_str!("../remote/cache.sh"),
    include_str!("../remote/cpu.sh"),
    include_str!("../remote/pool.sh"),
    include_str!("../remote/dispatch.sh"),
    // As text of a variable, to run here or to send on to a worker.
    "task_end=$(cat <<'OPEN_RUNNER_END'\n",
    include_str!("../remote/end.sh"),
    "OPEN_RUNNER_END\n)\n",
    include_str!("../remote/uploads.sh"),
    include_str!("../remote/ctl.sh"),
);

pub const WORKER_CTL: &str = concat!(
    "set -u\nroot=$HOME/.open-runner-worker\n",
    include_str!("../remote/lib.sh"),
    include_str!("../remote/cache.sh"),
    include_str!("../remote/cpu.sh"),
    include_str!("../remote/pool.sh"),
    include_str!("../remote/uploads.sh"),
    include_str!("../remote/ctl.sh"),
);

pub struct Host(Option<String>);

/// One word for a POSIX shell.
pub fn quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', r"'\''"))
}

impl Host {
    pub fn new(name: &str) -> Result<Self> {
        ensure!(!name.is_empty() && !name.starts_with('-'), "'{name}' is not a host");
        Ok(Self((name != "local").then(|| name.to_string())))
    }

    pub fn command(&self, script: &str) -> Command {
        self.upload_command(script, false)
    }

    /// Ask OpenSSH to negotiate compression for an upload only. A shared master could ignore
    /// this request, so use a separate connection when explicitly requested. Tar is unchanged.
    pub fn upload_command(&self, script: &str, compress: bool) -> Command {
        match &self.0 {
            Some(host) => {
                let mut c = Command::new("ssh");
                c.args(["-o", "ConnectTimeout=10", "-o", "ServerAliveInterval=15"]);
                // On Windows ssh cannot share a connection: it breaks off as soon as a folder is sent.
                if compress {
                    c.args(["-C", "-o", "ControlPath=none"]);
                } else if cfg!(unix) {
                    c.args([
                        "-o",
                        "ControlMaster=auto",
                        "-o",
                        "ControlPath=~/.ssh/open-runner-%C",
                        "-o",
                        "ControlPersist=60",
                    ]);
                }
                c.args(["--", host, script]);
                c
            }
            None => {
                let mut c = Command::new("sh");
                c.args(["-c", script]);
                c
            }
        }
    }

    /// The name to show.
    pub fn name(&self) -> &str {
        self.0.as_deref().unwrap_or("this machine")
    }

    fn ctl_spawn(&self, args: &[&str], stdout: Stdio, stderr: Stdio) -> Result<std::process::Child> {
        let mut script = String::from("sh -s --");
        for a in args {
            script.push(' ');
            script.push_str(&quote(a));
        }
        let mut child = self
            .command(&script)
            .stdin(Stdio::piped())
            .stdout(stdout)
            .stderr(stderr)
            .spawn()
            .context("could not start ssh")?;
        // A failed write means that the command has already ended; its exit status tells why.
        let _ = child.stdin.take().expect("stdin is piped").write_all(CTL.as_bytes());
        Ok(child)
    }

    /// Runs a control command and returns what it printed.
    pub fn ctl(&self, args: &[&str]) -> Result<String> {
        Ok(String::from_utf8_lossy(&self.ctl_bytes(args)?).into_owned())
    }

    pub fn ctl_bytes(&self, args: &[&str]) -> Result<Vec<u8>> {
        let out = self
            .ctl_spawn(args, Stdio::piped(), Stdio::piped())?
            .wait_with_output()?;
        // What the box says went wrong is the error, so that the web page can show it as well.
        let said = String::from_utf8_lossy(&out.stderr).replace("open-runner: ", "");
        ensure!(out.status.success() || said.trim().is_empty(), "{}", said.trim());
        ended(out.status)?;
        Ok(out.stdout)
    }

    /// Runs a control command whose output is read as it comes. The caller waits for the child.
    pub fn ctl_stream(&self, args: &[&str]) -> Result<std::process::Child> {
        self.ctl_spawn(args, Stdio::piped(), Stdio::inherit())
    }

    /// Runs a control command that prints straight to the terminal.
    pub fn ctl_inherit(&self, args: &[&str]) -> Result<()> {
        ended(self.ctl_spawn(args, Stdio::inherit(), Stdio::inherit())?.wait()?)
    }

    /// Unpacks the tar stream a control command prints. `tar` refuses paths that lead out of `to`.
    pub fn ctl_untar(&self, args: &[&str], to: &Path) -> Result<()> {
        let mut child = self.ctl_spawn(args, Stdio::piped(), Stdio::inherit())?;
        let unpacked = tar::Archive::new(child.stdout.take().expect("stdout is piped")).unpack(to);
        ended(child.wait()?)?;
        unpacked.context("could not unpack the results")
    }

    pub fn start(&self, id: &str) -> Result<()> {
        let script = format!(
            "d=\"$HOME/.open-runner/jobs/{id}\"; setsid nohup sh \"$d/supervise.sh\" \"$d\" >/dev/null 2>&1 </dev/null &"
        );
        ended(self.command(&script).stdin(Stdio::null()).status()?).context("could not start the job")
    }
}

pub fn ended(status: std::process::ExitStatus) -> Result<()> {
    match status.code() {
        Some(0) => Ok(()),
        Some(255) => bail!("ssh could not reach the box"),
        Some(c) => bail!("the box answered with an error (exit code {c})"),
        None => bail!("the connection was cut"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quoting_survives_a_shell() {
        for s in ["", "a b", "it's", "$HOME `id` \"x\" \\ *", "line\nbreak"] {
            let out = Command::new("sh")
                .args(["-c", &format!("printf %s {}", quote(s))])
                .output()
                .unwrap();
            assert_eq!(String::from_utf8(out.stdout).unwrap(), s);
        }
    }

    #[test]
    fn upload_compression_is_explicit_and_never_uses_an_existing_master() {
        let host = Host::new("builder@box").unwrap();
        let command = host.upload_command("tar -xf -", true);
        let args: Vec<_> = command.get_args().map(|arg| arg.to_string_lossy()).collect();
        assert!(args.contains(&"-C".into()));
        assert!(args.contains(&"ControlPath=none".into()));
        assert_eq!(&args[args.len() - 3..], ["--", "builder@box", "tar -xf -"]);
        let normal = host.command("tar -xf -");
        assert!(!normal.get_args().any(|arg| arg == "-C"));
        let local = Host::new("local").unwrap().upload_command("tar -xf -", true);
        assert_eq!(local.get_program(), "sh");
        assert!(!local.get_args().any(|arg| arg == "-C"));
    }

    #[test]
    fn a_host_is_never_an_option() {
        assert!(Host::new("-oProxyCommand=x").is_err());
    }
}
