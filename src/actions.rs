//! What GitHub Actions is doing in the repositories listed under `actions` in the person's own settings.
//!
//! Only reads. The token stays on this side: it goes to curl through its standard input, so that it is in no list of
//! processes, no message and no answer of the web page.

use std::collections::HashMap;
use std::io::Write;
use std::process::{Command, Stdio};
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result, bail, ensure};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use crate::config::{self, Config};

/// GitHub allows 5000 calls an hour, so a report is made at most this often.
const FRESH: Duration = Duration::from_secs(60);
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
}

/// Keeps the last report, and the jobs of runs that have ended: those never change.
#[derive(Default)]
pub struct Watcher {
    ended: Mutex<HashMap<(u64, u32), Vec<Row>>>,
    last: Mutex<Option<(Instant, Report)>>,
}

impl Watcher {
    pub fn report(&self) -> Result<Report> {
        // Held while asking GitHub, so that several pages don't ask at once.
        let mut last = self.last.lock().expect("no thread panics with the lock");
        if let Some((at, report)) = &*last
            && at.elapsed() < FRESH
        {
            return Ok(Report {
                now: now(),
                ..report.clone()
            });
        }
        let report = self.ask(&Config::user()?.actions)?;
        *last = Some((Instant::now(), report.clone()));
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
        for query in [
            "status=in_progress&per_page=50".to_string(),
            "status=queued&per_page=50".to_string(),
            format!("per_page={RECENT}"),
        ] {
            let found: Runs = get(&format!("repos/{repo}/actions/runs?{query}"), token)?;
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
            let jobs: Jobs = get(&path, token)?;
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
fn check_repo(repo: &str) -> Result<()> {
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

fn token() -> Result<String> {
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

fn get<T: DeserializeOwned>(path: &str, token: &str) -> Result<T> {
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
        "403" | "429" => bail!("GitHub refused: the token may not read Actions here, or too many calls were made"),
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
