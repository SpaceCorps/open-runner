//! Sends what ended jobs used to the Observability module of an obop instance: for each job the counters "jobs",
//! "cpu_seconds" and "cost_usd", tagged with the organization. obop stamps them as they arrive, so it can sum them per
//! day. Only jobs that end after the connection is set are sent. curl does the sending, and the key goes to it through
//! its standard input, so that it is in no list of processes.

use std::collections::BTreeSet;
use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};

use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use serde_json::json;

/// The most deliveries in one round: obop takes 600 a minute from a source.
const ROUND: usize = 300;

/// Version of the published estimate policy/rate schema. Previously sent counters are never repriced.
pub const PRICE_MODEL_VERSION: u32 = 2;

pub type PhaseTimes = std::collections::BTreeMap<String, u64>;
pub type PhaseIndex<'a> = std::collections::BTreeMap<String, &'a PhaseTimes>;

/// Where to send, and what has been sent. Kept in one file that only its owner can read.
#[derive(Debug, Serialize, Deserialize)]
pub struct Connection {
    /// The collection address of the source, ".../hooks/observe/SOURCE_ID".
    pub url: String,
    key: String,
    /// Unix seconds. Jobs that ended before this are not sent.
    since: u64,
    #[serde(default)]
    sent: BTreeSet<String>,
}

/// An ended job.
pub struct Job<'a> {
    pub id: &'a str,
    /// The organization, "" when it is not known.
    pub owner: &'a str,
    /// The project it belongs to, "" when it is in none or that is not known.
    pub project: &'a str,
    /// Unix seconds.
    pub started: u64,
    pub ended: u64,
    pub cpu_seconds: Option<f64>,
}

/// What a minute of a runner costs, in US dollars, and how many CPUs it has.
#[derive(Clone, Copy)]
pub struct Price {
    pub per_minute: f64,
    pub vcpus: f64,
}

impl Price {
    /// As on the Costs page (web/src/pricing.ts): the CPU time at its price, and at least the job's started minutes.
    pub fn of(self, cpu_seconds: f64, lasted: u64) -> f64 {
        (cpu_seconds * (self.per_minute / self.vcpus / 60.0)).max(lasted.div_ceil(60) as f64 * self.per_minute)
    }

    /// Missing, negative or nonfinite measurements are unknown, not zero or estimates.
    pub fn quote(self, cpu_seconds: Option<f64>, lasted: u64) -> Option<f64> {
        let cpu = cpu_seconds.filter(|v| v.is_finite() && *v >= 0.0)?;
        if !self.per_minute.is_finite() || self.per_minute < 0.0 || !self.vcpus.is_finite() || self.vcpus <= 0.0 {
            return None;
        }
        let cost = self.of(cpu, lasted);
        cost.is_finite().then_some(cost)
    }
}

/// The measurements of a job, each with the name under which it is remembered as sent. A job without a measurement is
/// counted, and has no CPU time and no cost, as none is ever guessed.
pub fn samples(job: &Job, price: Price) -> Vec<(String, String)> {
    samples_with_phases(job, price, None)
}

/// Additional counters for verified phase receipts; old callers keep their existing API.
pub fn samples_with_phases(job: &Job, price: Price, phases: Option<&PhaseTimes>) -> Vec<(String, String)> {
    let org = if job.owner.is_empty() { "unknown" } else { job.owner };
    let mut values = vec![("jobs", 1.0)];
    if let Some(cpu) = job.cpu_seconds.filter(|v| v.is_finite() && *v >= 0.0) {
        values.push(("cpu_seconds", cpu));
        if let Some(cost) = price.quote(Some(cpu), job.ended.saturating_sub(job.started)) {
            values.push(("cost_usd", cost));
        }
    }
    if let Some(phases) = phases {
        for (key, name) in [
            ("admission_s", "phase_admission_seconds"),
            ("coordinator_setup_s", "phase_coordinator_setup_seconds"),
            ("dispatch_s", "phase_dispatch_seconds"),
            ("setup_s", "phase_setup_seconds"),
            ("attached_s", "phase_attached_seconds"),
            ("container_s", "phase_container_seconds"),
            ("artifact_copy_s", "phase_artifact_copy_seconds"),
            ("teardown_s", "phase_teardown_seconds"),
            ("coordinator_return_s", "phase_coordinator_return_seconds"),
        ] {
            if let Some(value) = phases.get(key) {
                values.push((name, *value as f64));
            }
        }
    }
    values
        .into_iter()
        .map(|(name, value)| {
            let mut sample = json!({"kind": "counter", "name": name, "value": value, "tags": {"org": org}});
            if !job.project.is_empty() {
                sample["tags"]["project"] = job.project.into();
            }
            if name == "cost_usd" {
                sample["tags"]["pricing_model"] = json!(PRICE_MODEL_VERSION.to_string());
            }
            (format!("{}:{name}", job.id), sample.to_string())
        })
        .collect()
}

impl Connection {
    pub fn new(url: &str, key: &str, now: u64) -> Result<Self> {
        // Both are written into curl's settings, so no character that could end a value there.
        let plain = |s: &str| !s.is_empty() && s.chars().all(|c| c.is_ascii_graphic() && c != '"' && c != '\\');
        ensure!(
            (url.starts_with("https://") || url.starts_with("http://")) && plain(url),
            "the address is the source's collection address, https://HOST/hooks/observe/SOURCE_ID"
        );
        ensure!(plain(key), "that is not a write key");
        Ok(Self {
            url: url.into(),
            key: key.into(),
            since: now,
            sent: BTreeSet::new(),
        })
    }

    /// None when nothing is connected.
    pub fn load(path: &Path) -> Result<Option<Self>> {
        match std::fs::read_to_string(path) {
            Ok(text) => serde_json::from_str(&text)
                .map(Some)
                .with_context(|| format!("{} is not right", path.display())),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e).with_context(|| format!("can't read {}", path.display())),
        }
    }

    pub fn save(&self, path: &Path) -> Result<()> {
        let folder = path.parent().context("not a file")?;
        std::fs::create_dir_all(folder)?;
        let new = path.with_extension("new");
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create(true).truncate(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        options.open(&new)?.write_all(&serde_json::to_vec(self)?)?;
        std::fs::rename(&new, path).with_context(|| format!("can't write {}", path.display()))
    }

    /// Sends what has not been sent yet, a round's worth, and returns how much. `deliver` sends one sample; the first
    /// that fails ends the round, and it is tried again in the next.
    pub fn send(&mut self, jobs: &[Job], price: Price, deliver: impl FnMut(&str) -> Result<()>) -> (usize, Result<()>) {
        self.send_with_phases(jobs, price, &Default::default(), deliver)
    }

    pub fn send_with_phases(
        &mut self,
        jobs: &[Job],
        price: Price,
        phases: &PhaseIndex<'_>,
        mut deliver: impl FnMut(&str) -> Result<()>,
    ) -> (usize, Result<()>) {
        let mut sent = 0;
        for job in jobs.iter().filter(|j| j.ended >= self.since) {
            for (name, sample) in samples_with_phases(job, price, phases.get(job.id).copied()) {
                if sent == ROUND {
                    return (sent, Ok(()));
                }
                if self.sent.contains(&name) {
                    continue;
                }
                if let Err(e) = deliver(&sample) {
                    return (sent, Err(e));
                }
                self.sent.insert(name);
                sent += 1;
            }
        }
        (sent, Ok(()))
    }

    pub fn deliver_with_phases(&mut self, jobs: &[Job], price: Price, phases: &PhaseIndex<'_>) -> (usize, Result<()>) {
        let (url, key) = (self.url.clone(), self.key.clone());
        self.send_with_phases(jobs, price, phases, |sample| post(&url, &key, sample))
    }

    /// One round, delivered to obop.
    pub fn deliver(&mut self, jobs: &[Job], price: Price) -> (usize, Result<()>) {
        let (url, key) = (self.url.clone(), self.key.clone());
        self.send(jobs, price, |sample| post(&url, &key, sample))
    }
}

fn post(url: &str, key: &str, sample: &str) -> Result<()> {
    let mut curl = Command::new("curl")
        .args(["--silent", "--show-error", "--max-time", "20", "--output"])
        .arg(if cfg!(windows) { "NUL" } else { "/dev/null" })
        .args(["--write-out", "%{http_code}", "--config", "-"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .context("can't run curl")?;
    let quoted = sample.replace('\\', "\\\\").replace('"', "\\\"");
    let settings = format!(
        "url = \"{url}\"\nheader = \"Authorization: Bearer {key}\"\nheader = \"Content-Type: application/json\"\ndata = \"{quoted}\"\n"
    );
    curl.stdin
        .take()
        .context("curl has no input")?
        .write_all(settings.as_bytes())?;
    let out = curl.wait_with_output()?;
    let code = String::from_utf8_lossy(&out.stdout);
    ensure!(
        out.status.success() && code.starts_with('2'),
        "obop answered {code} {}",
        String::from_utf8_lossy(&out.stderr).trim()
    );
    Ok(())
}

#[cfg(test)]
mod phase_tests {
    use super::*;
    #[test]
    fn measured_phase_counters_are_optional() {
        let phases = std::collections::BTreeMap::from([
            ("container_s".into(), 12),
            ("setup_s".into(), 0),
            ("unsupported".into(), 9),
        ]);
        let job = Job {
            id: "x",
            owner: "a",
            project: "",
            started: 1,
            ended: 2,
            cpu_seconds: None,
        };
        let samples = samples_with_phases(
            &job,
            Price {
                per_minute: 0.012,
                vcpus: 2.0,
            },
            Some(&phases),
        );
        assert_eq!(samples.len(), 3);
        assert!(
            samples
                .iter()
                .any(|(id, body)| id == "x:phase_container_seconds" && body.contains("12.0"))
        );
        assert!(samples.iter().any(|(id, _)| id == "x:phase_setup_seconds"));
    }
}
