//! The analysis of one job of one repository: its latest finished runs, their steps, the log of the slowest and the
//! workflow file, and what a model says about them when asked. One is made at a time, and each is kept.

mod collect;
mod store;

use ci_advisor::Advice;
use ci_timings::{Hotspot, StepTime};
use serde::{Deserialize, Serialize};

pub use collect::{Collected, MOST_CALLS, MOST_LOG, collect};
pub use store::{Analyses, Ask, Busy};

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum State {
    #[default]
    None,
    Running,
    Done,
    Failed,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Report {
    pub state: State,
    /// Why it failed, or "".
    pub error: String,
    /// Unix seconds: when it ended, or began while it runs. 0 when there is none.
    pub at: u64,
    pub runs_read: usize,
    pub steps: Vec<StepTime>,
    pub hotspots: Vec<Hotspot>,
    pub log_note: String,
    pub ai: Option<Advice>,
}
