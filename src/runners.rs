//! The GitHub Actions runners that are services on the box, and their jobs, as the system log of the box tells them.

use anyhow::Result;
use serde::Serialize;

use crate::remote::Host;

#[derive(Debug, Default, Serialize)]
pub struct Runners {
    pub runners: Vec<Runner>,
    /// The newest first.
    pub jobs: Vec<RunnerJob>,
}

#[derive(Debug, Serialize)]
pub struct Runner {
    pub name: String,
    pub online: bool,
}

/// The repository, run, branch and workflow are empty unless the runner logs them: see the README.
#[derive(Debug, Serialize)]
pub struct RunnerJob {
    pub runner: String,
    pub started: u64,
    pub ended: Option<u64>,
    /// In the words of Open Runner's own jobs.
    pub state: String,
    pub repo: String,
    pub run: String,
    pub branch: String,
    pub workflow: String,
    pub job: String,
}

pub fn read(host: &Host) -> Result<Runners> {
    Ok(parse(&host.ctl(&["runners"])?))
}

fn parse(text: &str) -> Runners {
    let mut found = Runners::default();
    for line in text.lines() {
        let f: Vec<&str> = line.split('\t').collect();
        match f[..] {
            ["runner", name, state] => found.runners.push(Runner {
                name: name.into(),
                online: state == "active",
            }),
            ["job", runner, started, ended, result, repo, run, branch, workflow, job] => {
                let Ok(started) = started.parse() else { continue };
                found.jobs.push(RunnerJob {
                    runner: runner.into(),
                    started,
                    ended: ended.parse().ok(),
                    state: match result {
                        "Succeeded" => "done".into(),
                        "Canceled" => "cancelled".into(),
                        other => other.to_lowercase(),
                    },
                    repo: repo.into(),
                    // It becomes part of a link.
                    run: if run.bytes().all(|b| b.is_ascii_digit()) {
                        run.into()
                    } else {
                        String::new()
                    },
                    branch: branch.into(),
                    workflow: workflow.into(),
                    job: job.into(),
                });
            }
            _ => {}
        }
    }
    found.jobs.sort_by_key(|j| std::cmp::Reverse(j.started));
    found.jobs.truncate(50);
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn runners_and_their_jobs() {
        let r = parse(
            "runner\tbox-1\tactive\njob\tbox-1\t5\t9\tSucceeded\to/a\t77\tmain\tCI\tfmt · test\njob\tbox-1\t10\t\trunning\t\t../x\t\t\tweb\nrunner\tbox-2\tfailed\nnonsense\n",
        );
        assert_eq!((r.runners[0].online, r.runners[1].online), (true, false));
        assert_eq!(
            (r.jobs[0].job.as_str(), r.jobs[0].state.as_str(), r.jobs[0].ended),
            ("web", "running", None)
        );
        assert_eq!(r.jobs[0].run, "");
        assert_eq!(
            (r.jobs[1].state.as_str(), r.jobs[1].run.as_str(), r.jobs[1].ended),
            ("done", "77", Some(9))
        );
        assert!(parse("").jobs.is_empty());
    }
}
