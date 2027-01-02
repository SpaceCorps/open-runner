//! What GitHub Actions is doing in the repositories listed under `actions` in the person's own settings.
//!
//! Only reads. The token stays on this side: it goes to curl through its standard input, so that it is in no list of
//! processes, no message and no answer of the web page.

use std::collections::HashMap;
use std::io::Write;
use std::process::{Command, Stdio};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result, bail, ensure};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use crate::config::{self, Config};
use crate::runners::Runners;

/// GitHub allows 5000 calls an hour, so a report is made at most this often, and less often when it takes so many
/// calls that reports would take more than a fifth of those: the token is the user's, and their other tools need the rest.
const FRESH: Duration = Duration::from_secs(60);
const CALLS_AN_HOUR: u64 = 1000;
/// How long to leave GitHub alone once it has said that there were too many calls.
const REFUSED: Duration = Duration::from_secs(600);
/// How many of a repository's newest runs are shown, besides all that are queued or running.
const RECENT: u32 = 10;

#[derive(Clone, Serialize)]
pub struct Report {
    /// False when no repository is listed.
    pub configured: bool,
    /// Seconds since 1970, to count waiting and running times from.
    pub now: i64,
    /// Those not yet ended first, then the newest.
    pub jobs: Vec<Row>,
    /// Repositories that could not be read, and why.
    pub errors: Vec<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct Row {
    pub repo: String,
    pub workflow: String,
    pub branch: String,
    /// Empty for a run that has no jobs yet.
    pub job: String,
    /// GitHub's status, or its conclusion once it has ended.
    pub state: String,
    pub done: bool,
    pub created: Option<i64>,
    pub started: Option<i64>,
    pub ended: Option<i64>,
    pub runner: String,
    pub url: String,
    /// What the job asks of a runner, as in `runs-on`.
    pub labels: Vec<String>,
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
    head_branch: Option<String>,
    status: String,
    conclusion: Option<String>,
    created_at: Option<String>,
    html_url: String,
}

#[derive(Deserialize)]
struct Jobs {
    jobs: Vec<Job>,
}

#[derive(Deserialize)]
struct Job {
    name: String,
    status: String,
    conclusion: Option<String>,
    created_at: Option<String>,
    started_at: Option<String>,
    completed_at: Option<String>,
    runner_name: Option<String>,
    html_url: Option<String>,
    #[serde(default)]
    labels: Vec<String>,
}

/// Keeps the last report, and the jobs of runs that have ended: those never change.
#[derive(Default)]
pub struct Watcher {
    ended: Mutex<HashMap<(u64, u32), Vec<Row>>>,
    /// The last report, when it was made and for how long it is good.
    last: Mutex<Option<(Instant, Duration, Report)>>,
    /// Leave out the runs that have ended, which saves calls.
    open_only: bool,
    calls: AtomicU32,
}

impl Watcher {
    /// One that only looks at runs that are queued or running.
    pub fn open_runs() -> Self {
        Self {
            open_only: true,
            ..Self::default()
        }
    }

    pub fn report(&self) -> Result<Report> {
        // Held while asking GitHub, so that several pages don't ask at once.
        let mut last = self.last.lock().expect("no thread panics with the lock");
        if let Some((at, good_for, report)) = &*last
            && at.elapsed() < *good_for
        {
            return Ok(Report {
                now: now(),
                ..report.clone()
            });
        }
        self.calls.store(0, Ordering::Relaxed);
        let report = self.ask(&Config::user()?.actions)?;
        let mut good_for = good_for(self.calls.load(Ordering::Relaxed));
        if report.errors.iter().any(|e| e.contains("rate limit")) {
            good_for = good_for.max(REFUSED);
        }
        *last = Some((Instant::now(), good_for, report.clone()));
        Ok(report)
    }

    fn ask(&self, repos: &[String]) -> Result<Report> {
        let mut report = Report {
            configured: !repos.is_empty(),
            now: now(),
            jobs: Vec::new(),
            errors: Vec::new(),
        };
        if repos.is_empty() {
            return Ok(report);
        }
        let token = token()?;
        std::thread::scope(|s| {
            let asked: Vec<_> = repos
                .iter()
                .map(|repo| (repo, s.spawn(|| self.repo(repo, &token))))
                .collect();
            for (repo, answer) in asked {
                match answer.join().expect("asking does not panic") {
                    Ok(rows) => report.jobs.extend(rows),
                    Err(e) => report.errors.push(format!("{repo}: {e:#}")),
                }
            }
        });
        report.jobs.sort_by_key(|r| (r.done, std::cmp::Reverse(r.created)));
        Ok(report)
    }

    fn repo(&self, repo: &str, token: &str) -> Result<Vec<Row>> {
        check_repo(repo)?;
        let mut runs: Vec<Run> = Vec::new();
        let mut queries = vec![
            "status=in_progress&per_page=50".to_string(),
            "status=queued&per_page=50".to_string(),
        ];
        if !self.open_only {
            queries.push(format!("per_page={RECENT}"));
        }
        for query in queries {
            let found: Runs = self.get(&format!("repos/{repo}/actions/runs?{query}"), token)?;
            for run in found.workflow_runs {
                if !runs.iter().any(|r| r.id == run.id) {
                    runs.push(run);
                }
            }
        }
        let mut rows = Vec::new();
        for run in runs {
            let key = (run.id, run.run_attempt);
            let done = run.status == "completed";
            let kept = self
                .ended
                .lock()
                .expect("no thread panics with the lock")
                .get(&key)
                .cloned();
            if done && let Some(kept) = kept {
                rows.extend(kept);
                continue;
            }
            let path = format!("repos/{repo}/actions/runs/{}/jobs?filter=latest&per_page=100", run.id);
            let jobs: Jobs = self.get(&path, token)?;
            let made = rows_of(repo, &run, jobs.jobs);
            if done {
                self.ended
                    .lock()
                    .expect("no thread panics with the lock")
                    .insert(key, made.clone());
            }
            rows.extend(made);
        }
        Ok(rows)
    }

    fn get<T: DeserializeOwned>(&self, path: &str, token: &str) -> Result<T> {
        self.calls.fetch_add(1, Ordering::Relaxed);
        get(path, token)
    }
}

/// How long a report that took this many calls is good for.
fn good_for(calls: u32) -> Duration {
    FRESH.max(Duration::from_secs(u64::from(calls) * 3600 / CALLS_AN_HOUR))
}

/// The queued jobs that a runner on the box can take, the oldest first. Its runners have the labels `self-hosted`, its
/// system, its processor and its name, and serve one organisation or repository each.
pub fn waiting_for(rows: Vec<Row>, box_: &Runners) -> Vec<Row> {
    let arch = match box_.arch.as_str() {
        "x86_64" => "x64",
        "aarch64" => "arm64",
        other => other,
    };
    let has = ["self-hosted", "linux", arch, box_.host.as_str()];
    let mut waiting: Vec<Row> =
        rows.into_iter()
            .filter(|r| {
                let ours = |label: &String| has.iter().any(|h| h.eq_ignore_ascii_case(label));
                let owner = r.repo.split('/').next().unwrap_or_default();
                // The service of a runner is named after the organisation, or the owner and repository with a hyphen.
                let scope = r.repo.replace('/', "-");
                r.state == "queued"
                    && !r.labels.is_empty()
                    && r.labels.iter().all(ours)
                    && box_.runners.iter().any(|runner| {
                        runner.scope.eq_ignore_ascii_case(owner) || runner.scope.eq_ignore_ascii_case(&scope)
                    })
            })
            .collect();
    waiting.sort_by_key(|r| r.created);
    waiting
}

fn rows_of(repo: &str, run: &Run, jobs: Vec<Job>) -> Vec<Row> {
    let row = |job: String, status: &str, conclusion: &Option<String>| Row {
        repo: repo.into(),
        workflow: run.name.clone().unwrap_or_default(),
        branch: run.head_branch.clone().unwrap_or_default(),
        job,
        state: conclusion.clone().unwrap_or_else(|| status.into()),
        done: status == "completed",
        created: seconds(&run.created_at),
        started: None,
        ended: None,
        runner: String::new(),
        url: run.html_url.clone(),
        labels: Vec::new(),
    };
    if jobs.is_empty() {
        return vec![row(String::new(), &run.status, &run.conclusion)];
    }
    jobs.into_iter()
        .map(|j| {
            let mut r = row(j.name, &j.status, &j.conclusion);
            r.created = seconds(&j.created_at).or(r.created);
            // GitHub gives a start time to jobs that are still waiting.
            if j.status == "in_progress" || j.status == "completed" {
                r.started = seconds(&j.started_at);
                r.ended = seconds(&j.completed_at);
            }
            r.runner = j.runner_name.unwrap_or_default();
            r.url = j.html_url.unwrap_or(r.url);
            r.labels = j.labels;
            r
        })
        .collect()
}

fn seconds(time: &Option<String>) -> Option<i64> {
    time.as_deref()?.parse::<jiff::Timestamp>().ok().map(|t| t.as_second())
}

fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64)
}

/// "owner/name", with nothing that could change what is asked for.
pub(crate) fn check_repo(repo: &str) -> Result<()> {
    let part = |p: &str| {
        !p.is_empty() && !p.starts_with('.') && p.chars().all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c))
    };
    ensure!(
        repo.split_once('/')
            .is_some_and(|(owner, name)| part(owner) && part(name)),
        "write it as owner/name"
    );
    Ok(())
}

pub(crate) fn token() -> Result<String> {
    let token = match std::env::var("OPEN_RUNNER_GITHUB_TOKEN") {
        Ok(t) => t,
        Err(_) => {
            let path = config::folder()
                .context("there is no home folder for the settings")?
                .join("github-token");
            std::fs::read_to_string(&path).with_context(|| {
                format!(
                    "no GitHub token: put one in {} or in OPEN_RUNNER_GITHUB_TOKEN",
                    path.display()
                )
            })?
        }
    };
    let token = token.trim().to_string();
    ensure!(
        !token.is_empty(),
        "there is no GitHub token yet: the file github-token in the settings folder is empty"
    );
    // It is written into curl's settings, so only the characters that tokens have.
    ensure!(
        token.chars().all(|c| c.is_ascii_alphanumeric() || c == '_'),
        "the GitHub token is not right"
    );
    Ok(token)
}

pub(crate) fn get<T: DeserializeOwned>(path: &str, token: &str) -> Result<T> {
    let mut curl = Command::new("curl")
        // -q first: no settings file of the person's own, which might print the headers.
        .args(["-q", "--silent", "--show-error", "--max-time", "20"])
        .args(["--write-out", "\n%{http_code}", "--config", "-"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .context("can't run curl")?;
    let settings = format!(
        "header = \"Authorization: Bearer {token}\"\nheader = \"Accept: application/vnd.github+json\"\n\
         header = \"User-Agent: open-runner\"\nurl = \"https://api.github.com/{path}\"\n"
    );
    curl.stdin
        .take()
        .expect("stdin is piped")
        .write_all(settings.as_bytes())?;
    let out = curl.wait_with_output()?;
    ensure!(
        out.status.success(),
        "GitHub was not reached: {}",
        String::from_utf8_lossy(&out.stderr).trim()
    );
    let text = String::from_utf8_lossy(&out.stdout);
    let (body, status) = text.rsplit_once('\n').context("GitHub sent nothing")?;
    match status {
        "200" => serde_json::from_str(body).context("GitHub's answer is not as expected"),
        "401" => bail!("GitHub does not accept the token"),
        "403" | "429" if body.contains("rate limit") => bail!("GitHub refused: too many calls were made (rate limit)"),
        "403" | "429" => bail!("GitHub refused: the token may not read this, or too many calls were made"),
        "404" => bail!("not found, or the token may not see it"),
        other => bail!("GitHub answered with error {other}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_repository_can_be_asked_for() {
        assert!(check_repo("SpaceCorps/open-runner").is_ok());
        for bad in ["open-runner", "a/b/c", "a/..", "../b", "a/b?x=1", "a/b\"", "a/", "/b"] {
            assert!(check_repo(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn only_queued_jobs_of_the_box_wait_for_it() {
        let box_ =
            crate::runners::parse("box\tmm1\tx86_64\nrunner\tmm1-1\tinactive\tAcme\nrunner\tsolo\tactive\tme-tool\n");
        let row = |repo: &str, job: &str, state: &str, created, labels: &[&str]| Row {
            repo: repo.into(),
            workflow: "CI".into(),
            branch: "main".into(),
            job: job.into(),
            state: state.into(),
            done: false,
            created: Some(created),
            started: None,
            ended: None,
            runner: String::new(),
            url: String::new(),
            labels: labels.iter().map(|l| l.to_string()).collect(),
        };
        let ours = &["self-hosted", "Linux", "X64"];
        let found = waiting_for(
            vec![
                row("acme/app", "later", "queued", 9, ours),
                row("acme/app", "named", "queued", 1, &["mm1"]),
                row("me/tool", "one repository", "queued", 5, ours),
                row("me/other", "no runner", "queued", 2, ours),
                row("acme/app", "mac", "queued", 2, &["self-hosted", "macOS"]),
                row("acme/app", "hosted", "queued", 2, &["ubuntu-latest"]),
                row("acme/app", "runs", "in_progress", 2, ours),
                row("acme/app", "no labels", "queued", 2, &[]),
            ],
            &box_,
        );
        let names: Vec<&str> = found.iter().map(|r| r.job.as_str()).collect();
        assert_eq!(names, ["named", "one repository", "later"]);
    }

    #[test]
    fn many_calls_make_reports_rarer() {
        assert_eq!(good_for(10), FRESH);
        assert_eq!(good_for(100), Duration::from_secs(360));
    }

    #[test]
    fn a_waiting_job_has_not_started() {
        let run: Run = serde_json::from_str(
            r#"{"id":1,"name":"CI","head_branch":"main","status":"queued","conclusion":null,
                "created_at":"2026-01-01T00:00:00Z","html_url":"https://github.com/a/b/actions/runs/1"}"#,
        )
        .unwrap();
        let jobs: Jobs = serde_json::from_str(
            r#"{"jobs":[
                {"name":"test","status":"queued","conclusion":null,"created_at":"2026-01-01T00:00:05Z",
                 "started_at":"2026-01-01T00:00:05Z","completed_at":null,"runner_name":null,"html_url":null},
                {"name":"build","status":"completed","conclusion":"failure","created_at":"2026-01-01T00:00:05Z",
                 "started_at":"2026-01-01T00:01:00Z","completed_at":"2026-01-01T00:02:00Z","runner_name":"mm1",
                 "html_url":"https://github.com/a/b/job/2"}]}"#,
        )
        .unwrap();
        let rows = rows_of("a/b", &run, jobs.jobs);
        assert_eq!(
            (rows[0].state.as_str(), rows[0].started, rows[0].done),
            ("queued", None, false)
        );
        assert_eq!(rows[0].url, run.html_url);
        assert_eq!((rows[1].state.as_str(), rows[1].done), ("failure", true));
        assert_eq!(rows[1].ended.unwrap() - rows[1].started.unwrap(), 60);
        assert_eq!(rows_of("a/b", &run, Vec::new())[0].job, "");
    }
}
