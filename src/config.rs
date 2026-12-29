//! Defaults from ~/.config/open-runner/config.toml, overridden by open-runner.toml in the project's folder.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail, ensure};
use serde::Deserialize;

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, clap::ValueEnum)]
#[serde(rename_all = "lowercase")]
pub enum Priority {
    Low,
    Normal,
    High,
}

impl Priority {
    pub fn rank(self) -> u8 {
        self as u8
    }

    /// Docker's relative CPU weight: when the box is busy, each step gets four times the CPU of the one below.
    pub fn cpu_shares(self) -> u32 {
        match self {
            Self::Low => 256,
            Self::Normal => 1024,
            Self::High => 4096,
        }
    }
}

#[derive(Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    pub host: Option<String>,
    pub os: Option<String>,
    pub arch: Option<String>,
    pub worker: Option<String>,
    pub cpu: Option<f64>,
    pub mem: Option<String>,
    pub disk: Option<String>,
    pub timeout: Option<String>,
    pub image: Option<String>,
    pub priority: Option<Priority>,
    pub out: Vec<String>,
    pub cache: Vec<String>,
    pub env: Vec<String>,
    /// Repositories ("owner/name") whose GitHub Actions jobs are shown.
    pub actions: Vec<String>,
    /// "run" refuses to add to a queue of more than this many jobs. Not set: it always queues.
    pub max_queued: Option<u32>,
}

impl Config {
    /// The settings of a project in a folder here.
    pub fn load(project: &Path) -> Result<Self> {
        match std::fs::read_to_string(project.join("open-runner.toml")) {
            Ok(text) => Self::user()?.with_project(&text),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Self::user(),
            Err(e) => Err(e).context("can't read open-runner.toml"),
        }
    }

    /// The person's own settings.
    pub fn user() -> Result<Self> {
        match folder() {
            Some(dir) => Self::read(&dir.join("config.toml")),
            None => Ok(Self::default()),
        }
    }

    /// Puts a project's own settings, the text of its open-runner.toml, over these.
    pub fn with_project(self, text: &str) -> Result<Self> {
        let user = self;
        let own: Self = toml::from_str(text).context("open-runner.toml is not right")?;
        // A project comes from a repository: it may not choose the machine its files are sent to.
        ensure!(
            own.host.is_none(),
            "open-runner.toml can't set the host: put it in ~/.config/open-runner/config.toml"
        );
        // Nor what this computer's GitHub token is used to read.
        ensure!(own.actions.is_empty(), "open-runner.toml can't set actions");
        // Nor whether this person's jobs may pile up in the queue.
        ensure!(own.max_queued.is_none(), "open-runner.toml can't set max_queued");
        // Nor may it ask for a secret from this computer by name.
        if let Some(v) = own.env.iter().find(|v| !v.contains('=')) {
            bail!("open-runner.toml can't pass on {v} from this computer: use --env {v}");
        }
        let list = |own: Vec<String>, user: Vec<String>| if own.is_empty() { user } else { own };
        Ok(Self {
            host: user.host,
            os: own.os.or(user.os),
            arch: own.arch.or(user.arch),
            worker: own.worker.or(user.worker),
            cpu: own.cpu.or(user.cpu),
            mem: own.mem.or(user.mem),
            disk: own.disk.or(user.disk),
            timeout: own.timeout.or(user.timeout),
            image: own.image.or(user.image),
            priority: own.priority.or(user.priority),
            out: list(own.out, user.out),
            cache: list(own.cache, user.cache),
            env: list(own.env, user.env),
            actions: user.actions,
            max_queued: user.max_queued,
        })
    }

    fn read(path: &Path) -> Result<Self> {
        match std::fs::read_to_string(path) {
            Ok(text) => toml::from_str(&text).with_context(|| format!("{} is not right", path.display())),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(e).with_context(|| format!("can't read {}", path.display())),
        }
    }
}

/// Where this computer's settings are: ~/.config/open-runner, or $OPEN_RUNNER_CONFIG_DIR.
pub fn folder() -> Option<PathBuf> {
    std::env::var_os("OPEN_RUNNER_CONFIG_DIR")
        .map(PathBuf::from)
        .or_else(|| Some(std::env::home_dir()?.join(".config/open-runner")))
}

/// What `open-runner budget` takes: a size, or "auto" to start jobs for as long as the machine has room.
pub fn parse_budget(s: &str) -> Result<String> {
    if s.trim().eq_ignore_ascii_case("auto") {
        return Ok("auto".into());
    }
    Ok(parse_mb(s)?.to_string())
}

/// "16G", "512M" or "1.5G" in megabytes. A bare number is refused: its unit would be a guess.
pub fn parse_mb(s: &str) -> Result<u64> {
    let t = s.trim().to_ascii_uppercase();
    let t = t.trim_end_matches('B').trim_end_matches('I');
    let (number, factor) = match t.as_bytes().last() {
        Some(b'M') => (&t[..t.len() - 1], 1.0),
        Some(b'G') => (&t[..t.len() - 1], 1024.0),
        Some(b'T') => (&t[..t.len() - 1], 1024.0 * 1024.0),
        _ => bail!("'{s}' needs a unit, for example 512M or 16G"),
    };
    let n: f64 = number
        .trim()
        .parse()
        .ok()
        .with_context(|| format!("'{s}' is not a size"))?;
    let mb = (n * factor).round();
    ensure!((6.0..1e9).contains(&mb), "'{s}' is out of range");
    Ok(mb as u64)
}

/// "45s", "90m" or "2h" in seconds.
pub fn parse_duration(s: &str) -> Result<u64> {
    let t = s.trim();
    let factor = match t.as_bytes().last() {
        Some(b's') => 1,
        Some(b'm') => 60,
        Some(b'h') => 3600,
        _ => bail!("'{s}' needs a unit, for example 90m or 2h"),
    };
    let n: u32 = t[..t.len() - 1]
        .parse()
        .ok()
        .with_context(|| format!("'{s}' is not a time"))?;
    ensure!(n > 0, "'{s}' is too short");
    Ok(u64::from(n) * factor)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes() {
        for (text, mb) in [("16G", 16384), ("512m", 512), ("1.5GB", 1536), ("2GiB", 2048)] {
            assert_eq!(parse_mb(text).unwrap(), mb, "{text}");
        }
        for bad in ["16", "", "G", "-1G", "1M", "NaNG", "infG"] {
            assert!(parse_mb(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn times() {
        assert_eq!(parse_duration("90m").unwrap(), 5400);
        for bad in ["", "5", "0s", "-1h", "é"] {
            assert!(parse_duration(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn a_project_cannot_choose_the_host_or_take_a_secret() {
        for bad in [
            "host = \"evil\"",
            "env = [\"HOME\"]",
            "actions = [\"a/b\"]",
            "max_queued = 9",
        ] {
            assert!(Config::default().with_project(bad).is_err(), "{bad}");
        }
    }
}
