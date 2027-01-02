//! Where the time of a CI job goes. Nothing here reads or asks for anything: it is given the saved history, the jobs as
//! GitHub names them with their steps, and the lines of a log.

mod log;

use std::collections::{BTreeMap, HashMap};

use serde::{Deserialize, Serialize};

pub use log::{LogAnalyzer, LogReport};

/// How many of a job's newest runs are listed.
pub const RECENT: usize = 20;
const MOST_STEPS: usize = 60;

/// One run of a job, as the history has it.
pub struct Run<'a> {
    pub repository: &'a str,
    pub job: &'a str,
    /// Unix seconds.
    pub ended: u64,
    pub seconds: u64,
    pub failed: bool,
}

#[derive(Debug, PartialEq, Serialize)]
pub struct Recent {
    pub ended: u64,
    pub seconds: u64,
    pub failed: bool,
}

#[derive(Debug, PartialEq, Serialize)]
pub struct JobTime {
    pub repository: String,
    pub job: String,
    pub runs: u64,
    pub failed: u64,
    pub total_s: u64,
    pub avg_s: u64,
    pub max_s: u64,
    /// The newest runs, the oldest of them first.
    pub recent: Vec<Recent>,
}

/// The runs that ended at `since` or later, by repository and job, the most time first.
pub fn aggregate<'a>(runs: impl IntoIterator<Item = Run<'a>>, since: u64) -> Vec<JobTime> {
    let mut jobs: BTreeMap<(&str, &str), Vec<Recent>> = BTreeMap::new();
    for r in runs.into_iter().filter(|r| r.ended >= since) {
        jobs.entry((r.repository, r.job)).or_default().push(Recent {
            ended: r.ended,
            seconds: r.seconds,
            failed: r.failed,
        });
    }
    let mut all: Vec<JobTime> = jobs
        .into_iter()
        .map(|((repository, job), mut runs)| {
            runs.sort_by_key(|r| r.ended);
            let count = runs.len() as u64;
            let total_s = runs.iter().map(|r| r.seconds).sum::<u64>();
            JobTime {
                repository: repository.into(),
                job: job.into(),
                runs: count,
                failed: runs.iter().filter(|r| r.failed).count() as u64,
                total_s,
                avg_s: total_s / count,
                max_s: runs.iter().map(|r| r.seconds).max().unwrap_or(0),
                recent: runs.split_off(runs.len().saturating_sub(RECENT)),
            }
        })
        .collect();
    all.sort_by_key(|j| std::cmp::Reverse(j.total_s));
    all
}

/// A job of a run, as GitHub's "jobs" answer has it.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Job {
    pub id: u64,
    pub name: String,
    pub status: String,
    pub conclusion: Option<String>,
    pub started_at: Option<String>,
    pub completed_at: Option<String>,
    pub steps: Vec<Step>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Step {
    pub name: String,
    pub conclusion: Option<String>,
    pub started_at: Option<String>,
    pub completed_at: Option<String>,
}

#[derive(Deserialize)]
struct Jobs {
    jobs: Vec<Job>,
}

pub fn parse_jobs(json: &str) -> Result<Vec<Job>, String> {
    serde_json::from_str::<Jobs>(json)
        .map(|j| j.jobs)
        .map_err(|_| "GitHub's answer is not as expected".into())
}

/// Seconds between two of GitHub's times.
pub fn between(from: &Option<String>, to: &Option<String>) -> Option<u64> {
    let time = |t: &Option<String>| t.as_deref()?.parse::<jiff::Timestamp>().ok();
    u64::try_from(time(to)?.as_second() - time(from)?.as_second()).ok()
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct StepTime {
    pub name: String,
    /// Over the runs that had the step.
    pub avg_s: u64,
    pub max_s: u64,
    /// Of the time of all steps of all runs, from 0 to 1.
    pub share: f64,
}

/// The steps of several runs of one job, the most time first. Skipped steps do not count.
pub fn steps(runs: &[Job]) -> Vec<StepTime> {
    // The total, the runs that had it and the longest, by name, in the order first seen.
    let mut seen: Vec<(String, u64, u64, u64)> = Vec::new();
    let mut places: HashMap<String, usize> = HashMap::new();
    for job in runs {
        let mut own: Vec<(&str, u64)> = Vec::new();
        for step in &job.steps {
            if step.conclusion.as_deref() == Some("skipped") {
                continue;
            }
            let Some(seconds) = between(&step.started_at, &step.completed_at) else {
                continue;
            };
            match own.iter_mut().find(|(n, _)| *n == step.name) {
                Some((_, total)) => *total += seconds,
                None => own.push((&step.name, seconds)),
            }
        }
        for (name, seconds) in own {
            let at = *places.entry(name.into()).or_insert_with(|| {
                seen.push((name.into(), 0, 0, 0));
                seen.len() - 1
            });
            let step = &mut seen[at];
            step.1 += seconds;
            step.2 += 1;
            step.3 = step.3.max(seconds);
        }
    }
    let all: u64 = seen.iter().map(|s| s.1).sum();
    seen.sort_by_key(|s| std::cmp::Reverse(s.1));
    seen.truncate(MOST_STEPS);
    seen.into_iter()
        .map(|(name, total, runs, max_s)| StepTime {
            name,
            avg_s: total / runs,
            max_s,
            share: if all == 0 { 0.0 } else { total as f64 / all as f64 },
        })
        .collect()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    TestProgram,
    SlowTest,
    Build,
    QuietGap,
}

/// Something in a log that took long.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Hotspot {
    pub kind: Kind,
    pub name: String,
    pub seconds: u64,
    pub detail: String,
}

/// "45s", "12m 05s" or "3h 02m".
pub fn duration(s: u64) -> String {
    match s {
        0..60 => format!("{s}s"),
        60..3600 => format!("{}m {:02}s", s / 60, s % 60),
        _ => format!("{}h {:02}m", s / 3600, s / 60 % 60),
    }
}
