//! A request of the Task Manager page to end processes, and what became of them. The request is checked here; who may be
//! ended is decided on the machine itself, by remote/end.sh, whose lines are read here.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};

/// A larger tree would not fit on the command line of ssh.
pub const MOST: usize = 1000;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Action {
    /// Asks a process to exit.
    End,
    /// Ends it at once.
    Kill,
}

impl Action {
    pub fn word(self) -> &'static str {
        match self {
            Self::End => "end",
            Self::Kill => "kill",
        }
    }
}

/// One process: its ID and when it started, as the system counts it. The system reuses IDs.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Process {
    pub pid: u32,
    pub start: u64,
}

/// A request that has passed the checks: numbers and one of two actions, nothing else.
#[derive(Debug, Deserialize)]
#[serde(try_from = "Raw")]
pub struct Request {
    pub action: Action,
    /// In the order to end them: what a process started comes before it.
    pub processes: Vec<Process>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Raw {
    action: Action,
    processes: Vec<RawProcess>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawProcess {
    pid: u32,
    /// A string, as not every start time fits a number of JavaScript.
    start: String,
}

impl TryFrom<Raw> for Request {
    type Error = String;

    fn try_from(raw: Raw) -> Result<Self, String> {
        if raw.processes.is_empty() || raw.processes.len() > MOST {
            return Err(format!("name 1 to {MOST} processes"));
        }
        let processes = raw
            .processes
            .into_iter()
            .map(|one| {
                let digits = !one.start.is_empty() && one.start.bytes().all(|b| b.is_ascii_digit());
                let start = one.start.parse().ok().filter(|_| digits);
                match (one.pid, start) {
                    (1.., Some(start)) => Ok(Process { pid: one.pid, start }),
                    _ => Err("a process is an ID and a start time".to_string()),
                }
            })
            .collect::<Result<_, _>>()?;
        Ok(Self {
            action: raw.action,
            processes,
        })
    }
}

impl Request {
    /// The arguments of remote/end.sh.
    pub fn args(&self) -> Vec<String> {
        let processes = self.processes.iter().map(|p| format!("{}:{}", p.pid, p.start));
        std::iter::once(self.action.word().to_string())
            .chain(processes)
            .collect()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Outcome {
    Done,
    Gone,
    Denied,
    Protected,
    Failed,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Ended {
    pub process: Process,
    /// Empty when the machine found no such process.
    pub name: String,
    pub outcome: Outcome,
    pub message: Option<String>,
}

/// What the machine did with a request.
#[derive(Debug, PartialEq, Eq)]
pub enum Reply {
    /// One for each process of the request, in its order.
    Ended(Vec<Ended>),
    /// The machine of this name has no rtm.
    Missing(String),
    /// Its rtm can't end processes by start time.
    Outdated(String),
}

/// The answer of `rtm kill --json`, and ours to the page, which reads the same form.
#[derive(Serialize, Deserialize)]
struct Answer {
    results: Vec<Entry>,
}

#[derive(Serialize, Deserialize)]
struct Entry {
    pid: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    start: Option<String>,
    outcome: Outcome,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    message: Option<String>,
}

/// Reads the lines of remote/end.sh. What it says itself about a process counts over what rtm said.
pub fn reply(request: &Request, output: &str) -> Reply {
    let mut names = HashMap::new();
    let mut own = HashMap::new();
    let mut rtm = HashMap::new();
    for line in output.lines() {
        let (kind, rest) = line.split_once(' ').unwrap_or((line, ""));
        match kind {
            "missing" => return Reply::Missing(rest.to_string()),
            "outdated" => return Reply::Outdated(rest.to_string()),
            "name" => {
                if let Some((pid, name)) = rest.split_once(' ') {
                    names.insert(pid.to_string(), name.to_string());
                }
            }
            "own" => {
                let mut words = rest.splitn(4, ' ');
                let (Some(pid), Some(start), Some(outcome)) = (words.next(), words.next(), words.next()) else {
                    continue;
                };
                let Ok(outcome) = serde_json::from_value::<Outcome>(outcome.into()) else {
                    continue;
                };
                let message = words.next().filter(|m| !m.is_empty()).map(String::from);
                own.insert(format!("{pid}:{start}"), (outcome, message));
            }
            "rtm" => {
                let results = serde_json::from_str::<Answer>(rest).map_or_else(|_| Vec::new(), |a| a.results);
                for one in results {
                    if let Some(start) = one.start {
                        rtm.insert(format!("{}:{start}", one.pid), (one.outcome, one.message));
                    }
                }
            }
            _ => {}
        }
    }
    let ended = request.processes.iter().map(|&process| {
        let key = format!("{}:{}", process.pid, process.start);
        let (outcome, message) = own
            .get(&key)
            .or_else(|| rtm.get(&key))
            .cloned()
            .unwrap_or_else(|| (Outcome::Failed, Some("No answer".to_string())));
        Ended {
            process,
            name: names.get(&process.pid.to_string()).cloned().unwrap_or_default(),
            outcome,
            message,
        }
    });
    Reply::Ended(ended.collect())
}

/// What the page hands to the app.
pub fn answer(ended: &[Ended]) -> serde_json::Value {
    let results = ended
        .iter()
        .map(|one| Entry {
            pid: one.process.pid,
            start: Some(one.process.start.to_string()),
            outcome: one.outcome,
            message: one.message.clone(),
        })
        .collect();
    serde_json::to_value(Answer { results }).expect("plain data")
}
