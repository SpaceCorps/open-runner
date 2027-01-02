//! A fake GitHub with the shape of a real slow cargo job.

use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use ci_advisor::{Advice, Input};
use ci_collect::{Analyses, MOST_CALLS, State, collect};
use ci_timings::Kind;
use github_fetch::{Failure, Github};
use serde_json::json;

const SHA: &str = "0123456789012345678901234567890123456789";

#[derive(Clone, Default)]
struct Fake {
    asked: Arc<Mutex<Vec<String>>>,
    /// The runs list is answered only once this has come.
    gate: Arc<Mutex<Option<Receiver<()>>>>,
    limited_after: Option<usize>,
    no_file: bool,
    /// The job is one that a called workflow has.
    called: bool,
}

impl Fake {
    fn ask(&self, path: &str) -> Result<(), Failure> {
        let mut asked = self.asked.lock().unwrap();
        asked.push(path.into());
        match self.limited_after {
            Some(n) if asked.len() > n => Err(Failure::RateLimit),
            _ => Ok(()),
        }
    }
}

impl Github for Fake {
    fn json(&self, path: &str) -> Result<String, Failure> {
        self.ask(path)?;
        if path.contains("/actions/workflows?") {
            return Ok(json!({ "workflows": [{ "id": 7, "name": "Nightly" }, { "id": 8, "name": "CI" }] }).to_string());
        }
        if path.contains("/workflows/7/runs?") {
            // A run with a name of its own.
            return Ok(
                json!({ "workflow_runs": [{ "id": 101, "run_attempt": 1, "name": "night of the 1st",
                "path": ".github/workflows/nightly.yml", "head_sha": SHA }] })
                .to_string(),
            );
        }
        if path.contains("/runs?") {
            if let Some(gate) = self.gate.lock().unwrap().take() {
                gate.recv().unwrap();
            }
            let runs: Vec<_> = (1..=30)
                .map(|id| {
                    json!({ "id": id, "run_attempt": 1, "name": if id % 2 == 0 { "Docs" } else { "CI" },
                        "path": ".github/workflows/ci.yml", "head_sha": SHA,
                        "referenced_workflows": [
                            { "path": format!("O/A/.github/workflows/build.yml@{SHA}"), "sha": SHA },
                            { "path": "other/b/.github/workflows/x.yml@v1", "sha": SHA }] })
                })
                .collect();
            return Ok(json!({ "workflow_runs": runs }).to_string());
        }
        let id: u64 = path.split('/').nth(5).unwrap().parse().unwrap();
        // Run 5 is the slowest of those taken.
        let end = if id == 5 { "03:00:00" } else { "01:00:00" };
        let name = if self.called { "check / cargo" } else { "cargo" };
        Ok(json!({ "jobs": [
            { "id": id * 10, "name": name, "status": "completed", "conclusion": "success",
              "started_at": "2027-01-01T00:00:00Z", "completed_at": format!("2027-01-01T{end}Z"),
              "steps": [{ "name": "Run cargo test", "conclusion": "success",
                "started_at": "2027-01-01T00:00:00Z", "completed_at": format!("2027-01-01T{end}Z") }] },
            { "id": id * 10 + 1, "name": "web", "status": "completed", "conclusion": "success" }] })
        .to_string())
    }

    fn file(&self, path: &str) -> Result<String, Failure> {
        self.ask(path)?;
        if self.no_file {
            return Err(Failure::Denied);
        }
        Ok("jobs:\n  cargo:\n".into())
    }

    fn log(&self, path: &str, _: u64, line: &mut dyn FnMut(&str)) -> Result<bool, Failure> {
        self.ask(path)?;
        line("2027-01-01T00:00:00Z      Running unittests src/lib.rs (target/debug/deps/app-00ff)");
        line("2027-01-01T00:10:00Z test result: ok. 1 passed; 0 failed; finished in 600.00s");
        Ok(false)
    }
}

#[test]
fn the_latest_five_runs_of_the_job_the_slowest_log_and_the_workflow() {
    let dir = tempfile::tempdir().unwrap();
    let github = Fake::default();
    let found = collect(&github, dir.path(), "o/a", "CI / cargo");
    let report = &found.report;
    assert_eq!(
        (report.state, report.error.as_str(), report.runs_read),
        (State::Done, "", 5)
    );
    assert_eq!((report.steps[0].avg_s, report.steps[0].max_s), (5040, 10800));
    assert_eq!(report.hotspots[0].kind, Kind::TestProgram);
    assert!(report.log_note.contains("1 test programs"), "{}", report.log_note);
    assert_eq!(found.workflow, "jobs:\n  cargo:\n");
    let asked = github.asked.lock().unwrap().clone();
    assert!(asked.len() as u32 <= MOST_CALLS);
    // The runs of the other workflow are not asked about.
    assert_eq!(asked.len(), 1 + 5 + 1 + 1);
    assert!(asked.contains(&"repos/o/a/actions/jobs/50/logs".to_string()));
    assert!(asked.contains(&format!("repos/o/a/contents/.github/workflows/ci.yml?ref={SHA}")));

    // What has ended is not asked for again.
    let again = collect(&github, dir.path(), "o/a", "CI / cargo");
    assert_eq!(again.report.hotspots, report.hotspots);
    assert_eq!(github.asked.lock().unwrap().len(), asked.len() + 1);
}

#[test]
fn a_job_that_is_not_there_and_refusals_are_said() {
    let dir = tempfile::tempdir().unwrap();
    let none = collect(&Fake::default(), dir.path(), "o/a", "CI / nothing");
    assert_eq!(none.report.state, State::Failed);
    assert!(none.report.error.contains("no finished run"));

    let limited = Fake {
        limited_after: Some(3),
        ..Fake::default()
    };
    let dir = tempfile::tempdir().unwrap();
    let found = collect(&limited, dir.path(), "o/a", "CI / cargo");
    assert_eq!(found.report.state, State::Failed);
    assert!(found.report.error.contains("rate limit"));
    // What was read first is still there.
    assert_eq!(found.report.runs_read, 2);
    assert!(!found.report.steps.is_empty());

    let no_file = Fake {
        no_file: true,
        ..Fake::default()
    };
    let dir = tempfile::tempdir().unwrap();
    let found = collect(&no_file, dir.path(), "o/a", "CI / cargo");
    assert_eq!(found.report.state, State::Done);
    assert!(found.report.log_note.contains("Contents: read"));
}

#[test]
fn a_workflow_that_has_not_run_lately_is_looked_up_and_no_others_job_is_taken() {
    let dir = tempfile::tempdir().unwrap();
    let github = Fake::default();
    let found = collect(&github, dir.path(), "o/a", "Nightly / cargo");
    assert_eq!((found.report.state, found.report.runs_read), (State::Done, 1));
    assert_eq!(found.workflow_path, ".github/workflows/nightly.yml");
    let asked = github.asked.lock().unwrap().clone();
    assert!(asked.contains(&"repos/o/a/actions/jobs/1010/logs".to_string()));
    assert!(!asked.iter().any(|p| p.contains("/runs/1/")));

    // CI has a job of the same name, and no workflow is called this.
    let none = collect(&Fake::default(), dir.path(), "o/a", "Release / cargo");
    assert_eq!((none.report.state, none.report.runs_read), (State::Failed, 0));
    assert!(none.report.error.contains("no finished run"));
}

#[test]
fn the_called_workflow_of_the_same_repository_is_read_too() {
    let dir = tempfile::tempdir().unwrap();
    let github = Fake {
        called: true,
        ..Fake::default()
    };
    let found = collect(&github, dir.path(), "o/a", "CI / check / cargo");
    assert_eq!(found.report.state, State::Done, "{}", found.report.error);
    assert!(
        found
            .workflow
            .contains("# The called workflow .github/workflows/build.yml:")
    );
    // The one of the other repository is not.
    assert!(
        found.report.log_note.contains("not every called workflow"),
        "{}",
        found.report.log_note
    );
    let asked = github.asked.lock().unwrap().clone();
    assert!(asked.contains(&format!("repos/o/a/contents/.github/workflows/build.yml?ref={SHA}")));
    assert!(!asked.iter().any(|p| p.contains("x.yml")));
}

fn wait(all: &Analyses, job: &str) -> ci_collect::Report {
    for _ in 0..500 {
        let report = all.get("O/A", job);
        if report.state != State::Running {
            return report;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("it never ended");
}

#[test]
fn one_is_made_at_a_time_and_kept() {
    let dir = tempfile::tempdir().unwrap();
    let all = Analyses::new(dir.path().into());
    assert_eq!(all.get("o/a", "CI / cargo").state, State::None);
    let (open, gate) = channel();
    let github = Fake {
        gate: Arc::new(Mutex::new(Some(gate))),
        ..Fake::default()
    };
    let ask = Box::new(|input: &Input| {
        assert_eq!(input.runs_read, 5);
        Ok(Advice {
            model: "m".into(),
            summary: "s".into(),
            suggestions: Vec::new(),
        })
    });
    let started = all.start(github, "o/a", "CI / cargo", Some(ask)).unwrap();
    assert_eq!(started.state, State::Running);
    assert!(all.start(Fake::default(), "o/a", "CI / other", None).is_err());
    let same = all.start(Fake::default(), "O/a", "CI / cargo", None).unwrap();
    assert_eq!(same.state, State::Running);
    open.send(()).unwrap();
    let done = wait(&all, "CI / cargo");
    assert_eq!(done.state, State::Done);
    assert_eq!(done.ai.unwrap().summary, "s");
    assert!(done.at > 0);
    // Another program run finds it on disk.
    assert_eq!(
        Analyses::new(dir.path().into()).get("o/a", "CI / cargo").state,
        State::Done
    );

    // A model that fails leaves the timings. The place is free again, which may take a moment.
    for _ in 0..500 {
        let failing = Box::new(|_: &Input| Err("the model declined".to_string()));
        if all.start(Fake::default(), "o/a", "CI / web", Some(failing)).is_ok() {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    let failed = wait(&all, "CI / web");
    assert_eq!(
        (failed.state, failed.error.as_str()),
        (State::Failed, "the model declined")
    );
    assert_eq!(failed.runs_read, 5);
    assert!(failed.ai.is_none());

    // What the model said stays over a later reading of the timings, and over a model that fails.
    let failing: ci_collect::Ask = Box::new(|_: &Input| Err("the model declined".to_string()));
    for ask in [None, Some(failing)] {
        let started = all.start(Fake::default(), "o/a", "CI / cargo", ask).unwrap();
        assert_eq!(started.ai.unwrap().summary, "s");
        assert_eq!(wait(&all, "CI / cargo").ai.unwrap().summary, "s");
    }
}
