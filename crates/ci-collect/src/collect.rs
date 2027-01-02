//! The collecting. Each answer about something that has ended is kept on disk, and not asked for again.

use std::cell::Cell;
use std::path::Path;

use ci_timings::{Job, LogAnalyzer, LogReport, between, parse_jobs};
use github_fetch::{Failure, Github};
use serde::Deserialize;
use serde::de::DeserializeOwned;

use crate::{Report, State, store};

/// The most calls to GitHub for one analysis.
pub const MOST_CALLS: u32 = 23;
/// The most files of called workflows that are read.
const MOST_CALLED: usize = 3;
/// The most of a log that is read.
pub const MOST_LOG: u64 = 64 << 20;
const MOST_RUNS_ASKED: usize = 15;
const RUNS_WANTED: usize = 5;

/// A report, and what else a model is to be told.
#[derive(Default)]
pub struct Collected {
    pub report: Report,
    pub workflow_path: String,
    pub workflow: String,
    pub excerpts: Vec<String>,
}

#[derive(Deserialize)]
struct Runs {
    workflow_runs: Vec<Run>,
}

#[derive(Deserialize)]
struct Run {
    id: u64,
    #[serde(default)]
    run_attempt: u32,
    name: Option<String>,
    #[serde(default)]
    path: String,
    #[serde(default)]
    head_sha: String,
    /// The reusable workflows that the run calls.
    #[serde(default)]
    referenced_workflows: Vec<Called>,
}

#[derive(Deserialize)]
struct Called {
    /// "owner/name/path@ref".
    path: String,
    #[serde(default)]
    sha: String,
}

#[derive(Deserialize)]
struct Workflows {
    workflows: Vec<Workflow>,
}

#[derive(Deserialize)]
struct Workflow {
    id: u64,
    name: String,
}

struct Counted<'a> {
    github: &'a dyn Github,
    calls: Cell<u32>,
}

impl Counted<'_> {
    fn call(&self) -> Result<&dyn Github, Failure> {
        if self.calls.get() >= MOST_CALLS {
            return Err(Failure::Other("the analysis needs more calls than it may make".into()));
        }
        self.calls.set(self.calls.get() + 1);
        Ok(self.github)
    }
}

/// The names the workflow of this job may have: the history calls a job "workflow / job", and either may hold " / ".
fn workflows(title: &str) -> Vec<&str> {
    title.match_indices(" / ").map(|(at, _)| &title[..at]).collect()
}

/// `repository` is "owner/name" and is put into addresses as it is: the caller has checked it.
pub fn collect(github: &dyn Github, cache: &Path, repository: &str, job: &str) -> Collected {
    let github = Counted {
        github,
        calls: Cell::new(0),
    };
    let mut found = Collected::default();
    match fill(&github, cache, repository, job, &mut found) {
        Ok(()) => found.report.state = State::Done,
        Err(e) => {
            found.report.state = State::Failed;
            found.report.error = e.to_string();
        }
    }
    found
}

fn fill(github: &Counted, cache: &Path, repository: &str, title: &str, found: &mut Collected) -> Result<(), Failure> {
    let path = format!("repos/{repository}/actions/runs?status=completed&per_page=50");
    let mut runs = ask::<Runs>(github, &path)?.workflow_runs;
    let named = workflows(title);
    let is_named = |r: &Run| r.name.as_deref().is_some_and(|n| named.contains(&n));
    // Runs of other workflows need not be asked about.
    if runs.iter().any(is_named) {
        runs.retain(is_named);
    } else if !named.is_empty() {
        // A workflow that has not run lately, or whose runs have names of their own. Another's job is never taken.
        runs = runs_of(github, repository, &named)?;
    }
    let mut taken: Vec<(Run, Job)> = Vec::new();
    let mut cancelled: Vec<(Run, Job)> = Vec::new();
    let mut stopped = Ok(());
    for run in runs.into_iter().take(MOST_RUNS_ASKED) {
        let jobs = match jobs_of(github, cache, repository, &run) {
            Ok(jobs) => jobs,
            // What has been read so far is still shown.
            Err(e) => {
                stopped = Err(e);
                break;
            }
        };
        let workflow = run.name.as_deref().unwrap_or_default();
        let this = jobs
            .into_iter()
            .find(|j| j.name == title || format!("{workflow} / {}", j.name) == title);
        let Some(job) = this.filter(|j| j.status == "completed") else {
            continue;
        };
        match job.conclusion.as_deref() {
            Some("skipped") => {}
            Some("cancelled") => cancelled.push((run, job)),
            _ => taken.push((run, job)),
        }
        if taken.len() >= RUNS_WANTED {
            break;
        }
    }
    // A cancelled run is cut short, unless it is all there is: a job that ran into its time limit.
    if taken.is_empty() {
        cancelled.truncate(RUNS_WANTED);
        taken = cancelled;
    }
    let jobs: Vec<Job> = taken.iter().map(|(_, j)| j.clone()).collect();
    found.report.runs_read = jobs.len();
    found.report.steps = ci_timings::steps(&jobs);
    stopped?;
    let slowest = taken
        .iter()
        .max_by_key(|(_, j)| between(&j.started_at, &j.completed_at).unwrap_or(0));
    let Some((run, job)) = slowest else {
        return Err(Failure::Other(
            "no finished run of this job was found among the repository's latest runs".into(),
        ));
    };
    let mut notes = Vec::new();
    match log_of(github, cache, repository, job.id) {
        Ok((log, more)) => {
            if log.hotspots.is_empty() && log.summary.is_empty() {
                notes.push("Nothing that takes long could be told from the log of the slowest run.".to_string());
            } else {
                notes.push(log.summary);
            }
            if more {
                notes.push(format!("Only the first {} MB of the log were read.", MOST_LOG >> 20));
            }
            found.report.hotspots = log.hotspots;
            found.excerpts = log.excerpts;
        }
        Err(Failure::RateLimit) => return Err(Failure::RateLimit),
        Err(e) => notes.push(format!("The log of the slowest run could not be read: {e}.")),
    }
    match workflow_of(github, cache, repository, run) {
        Ok((path, text)) => (found.workflow_path, found.workflow) = (path, text),
        Err(Failure::RateLimit) => return Err(Failure::RateLimit),
        Err(e) => notes.push(format!(
            "The workflow file could not be read (the token needs Contents: read for it): {e}."
        )),
    }
    // "caller / callee": the steps of such a job are in the workflow that is called.
    if job.name.contains(" / ") {
        called_of(github, cache, repository, run, &mut found.workflow, &mut notes)?;
    }
    notes.retain(|n| !n.is_empty());
    found.report.log_note = notes.join(" ");
    Ok(())
}

fn jobs_of(github: &Counted, cache: &Path, repository: &str, run: &Run) -> Result<Vec<Job>, Failure> {
    let name = store::file_name("jobs", &format!("{repository} {} {}", run.id, run.run_attempt));
    if let Some(jobs) = store::read(&cache.join(&name)) {
        return Ok(jobs);
    }
    let path = format!(
        "repos/{repository}/actions/runs/{}/jobs?filter=latest&per_page=100",
        run.id
    );
    let jobs = parse_jobs(&github.call()?.json(&path)?).map_err(Failure::Other)?;
    // A run that is listed as completed does not change, until it is run again under another attempt.
    if jobs.iter().all(|j| j.status == "completed") {
        store::write(&cache.join(name), &jobs);
    }
    Ok(jobs)
}

fn log_of(github: &Counted, cache: &Path, repository: &str, job: u64) -> Result<(LogReport, bool), Failure> {
    let name = store::file_name("log", &format!("{repository} {job}"));
    if let Some(kept) = store::read(&cache.join(&name)) {
        return Ok(kept);
    }
    let mut analyzer = LogAnalyzer::default();
    let path = format!("repos/{repository}/actions/jobs/{job}/logs");
    let more = github.call()?.log(&path, MOST_LOG, &mut |line| analyzer.push(line))?;
    let kept = (analyzer.finish(), more);
    store::write(&cache.join(name), &kept);
    Ok(kept)
}

fn ask<T: DeserializeOwned>(github: &Counted, path: &str) -> Result<T, Failure> {
    serde_json::from_str(&github.call()?.json(path)?)
        .map_err(|_| Failure::Other("GitHub's answer is not as expected".into()))
}

/// The finished runs of the workflow that has one of these names, each under that name. None when there is no such one.
fn runs_of(github: &Counted, repository: &str, named: &[&str]) -> Result<Vec<Run>, Failure> {
    let path = format!("repos/{repository}/actions/workflows?per_page=100");
    let all: Workflows = ask(github, &path)?;
    let Some(workflow) = all.workflows.into_iter().find(|w| named.contains(&w.name.as_str())) else {
        return Ok(Vec::new());
    };
    let path = format!(
        "repos/{repository}/actions/workflows/{}/runs?status=completed&per_page=50",
        workflow.id
    );
    let mut runs = ask::<Runs>(github, &path)?.workflow_runs;
    for run in &mut runs {
        run.name = Some(workflow.name.clone());
    }
    Ok(runs)
}

fn workflow_of(github: &Counted, cache: &Path, repository: &str, run: &Run) -> Result<(String, String), Failure> {
    // "path@ref" for some runs.
    let file = run.path.split('@').next().unwrap_or_default();
    let text = file_of(github, cache, repository, file, &run.head_sha)?;
    Ok((file.into(), text))
}

/// Puts the called workflows of the same repository after the caller's, and notes what could not be read.
fn called_of(
    github: &Counted,
    cache: &Path,
    repository: &str,
    run: &Run,
    workflow: &mut String,
    notes: &mut Vec<String>,
) -> Result<(), Failure> {
    let mut read = 0;
    let mut missed = run.referenced_workflows.is_empty();
    for called in &run.referenced_workflows {
        let path = called.path.split('@').next().unwrap_or_default();
        let own = path
            .split_at_checked(repository.len())
            .filter(|(of, _)| of.eq_ignore_ascii_case(repository))
            .and_then(|(_, rest)| rest.strip_prefix('/'));
        let Some(file) = own.filter(|_| read < MOST_CALLED) else {
            missed = true;
            continue;
        };
        match file_of(github, cache, repository, file, &called.sha) {
            Ok(text) => {
                read += 1;
                workflow.push_str(&format!("\n\n# The called workflow {file}:\n{text}"));
            }
            Err(Failure::RateLimit) => return Err(Failure::RateLimit),
            Err(_) => missed = true,
        }
    }
    if missed {
        notes.push("This job comes from a reusable workflow, and not every called workflow file was read.".into());
    }
    Ok(())
}

/// A workflow file as it was at a commit.
fn file_of(github: &Counted, cache: &Path, repository: &str, file: &str, sha: &str) -> Result<String, Failure> {
    let safe = file.starts_with(".github/")
        && !file.contains("..")
        && file.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_./".contains(&b));
    if !safe || sha.len() < 40 || !sha.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(Failure::Other("the run names no workflow file".into()));
    }
    let name = store::file_name("workflow", &format!("{repository} {sha} {file}"));
    if let Some(text) = store::read::<String>(&cache.join(&name)) {
        return Ok(text);
    }
    let text = github
        .call()?
        .file(&format!("repos/{repository}/contents/{file}?ref={sha}"))?;
    store::write(&cache.join(name), &text);
    Ok(text)
}
