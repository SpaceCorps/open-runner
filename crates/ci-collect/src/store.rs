//! The analyses and what was read for them, as files in one folder; and which one is being made.

use std::collections::HashMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{SystemTime, UNIX_EPOCH};

use ci_advisor::{Advice, Input};
use github_fetch::Github;
use serde::Serialize;
use serde::de::DeserializeOwned;

use crate::{Collected, Report, State, collect};

/// The most files kept; the oldest go first.
const MOST_FILES: usize = 300;

/// Asks a model about what was collected.
pub type Ask = Box<dyn FnOnce(&Input) -> Result<Advice, String> + Send>;

/// Another analysis is being made.
#[derive(Debug, PartialEq)]
pub struct Busy;

/// A repository and a job.
type Key = (String, String);

pub struct Analyses {
    folder: PathBuf,
    /// The one being made, and what is to be said of it.
    running: Mutex<Option<(Key, Report)>>,
    /// Those made since the program started.
    made: Mutex<HashMap<Key, Report>>,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    // Each change of what is guarded is whole, so a panic leaves nothing half done.
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// A file name for something with a name that a file can't have.
pub(crate) fn file_name(kind: &str, of: &str) -> String {
    // FNV-1a: only to tell files apart.
    let hash = of.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |h, b| {
        (h ^ u64::from(b)).wrapping_mul(0x100_0000_01b3)
    });
    format!("{kind}-{hash:016x}.json")
}

pub(crate) fn read<T: DeserializeOwned>(path: &Path) -> Option<T> {
    serde_json::from_slice(&std::fs::read(path).ok()?).ok()
}

/// Keeping is only to save calls, so a failure is no error.
pub(crate) fn write<T: Serialize>(path: &Path, what: &T) {
    let write = || -> std::io::Result<()> {
        let folder = path.parent().unwrap_or(Path::new("."));
        std::fs::create_dir_all(folder)?;
        // Readable by its owner alone: it holds parts of private logs.
        let mut new = tempfile::NamedTempFile::new_in(folder)?;
        new.write_all(&serde_json::to_vec(what)?)?;
        new.persist(path)?;
        Ok(())
    };
    if let Err(e) = write() {
        eprintln!("can't keep {}: {e}", path.display());
    }
}

fn prune(folder: &Path) {
    let Ok(entries) = std::fs::read_dir(folder) else {
        return;
    };
    let mut files: Vec<(SystemTime, PathBuf)> = entries
        .filter_map(|e| {
            let e = e.ok()?;
            Some((e.metadata().ok()?.modified().ok()?, e.path()))
        })
        .collect();
    files.sort();
    for (_, path) in files.iter().take(files.len().saturating_sub(MOST_FILES)) {
        let _ = std::fs::remove_file(path);
    }
}

/// Frees the place when the analysis ends, however it ends.
struct Place(Arc<Analyses>);

impl Drop for Place {
    fn drop(&mut self) {
        let mut running = lock(&self.0.running);
        if let Some((key, mut report)) = running.take()
            && std::thread::panicking()
        {
            report.state = State::Failed;
            report.error = "the analysis stopped unexpectedly".into();
            lock(&self.0.made).insert(key, report);
        }
    }
}

impl Analyses {
    pub fn new(folder: PathBuf) -> Arc<Self> {
        Arc::new(Self {
            folder,
            running: Mutex::default(),
            made: Mutex::default(),
        })
    }

    fn kept(&self, key: &Key) -> PathBuf {
        self.folder.join(file_name("report", &format!("{} {}", key.0, key.1)))
    }

    /// What is known of this job.
    pub fn get(&self, repository: &str, job: &str) -> Report {
        let key = (repository.to_lowercase(), job.to_string());
        if let Some((running, report)) = &*lock(&self.running)
            && *running == key
        {
            return report.clone();
        }
        if let Some(report) = lock(&self.made).get(&key) {
            return report.clone();
        }
        read(&self.kept(&key)).unwrap_or_default()
    }

    /// Starts an analysis beside the caller, and returns what there is to say of it now. One of the same job that is
    /// already being made stands for this one.
    pub fn start(
        self: &Arc<Self>,
        github: impl Github + Send + 'static,
        repository: &str,
        job: &str,
        ask: Option<Ask>,
    ) -> Result<Report, Busy> {
        let key = (repository.to_lowercase(), job.to_string());
        // What a model said earlier was paid for: it stays until a model says something new.
        let earlier = self.get(repository, job).ai;
        let report = Report {
            state: State::Running,
            at: now(),
            ai: earlier.clone(),
            ..Report::default()
        };
        {
            let mut running = lock(&self.running);
            if let Some((other, report)) = &*running {
                return if *other == key { Ok(report.clone()) } else { Err(Busy) };
            }
            *running = Some((key.clone(), report.clone()));
        }
        let place = Place(self.clone());
        let (repository, job) = (repository.to_string(), job.to_string());
        std::thread::spawn(move || {
            let all = &place.0;
            let mut made = analyse(&github, &all.folder, &repository, &job, ask, |so_far| {
                if let Some((_, report)) = &mut *lock(&all.running) {
                    *report = so_far.clone();
                    report.ai = earlier.clone();
                }
            });
            made.at = now();
            made.ai = made.ai.or_else(|| earlier.clone());
            write(&all.kept(&key), &made);
            prune(&all.folder);
            lock(&all.made).insert(key, made);
        });
        Ok(report)
    }
}

fn analyse(
    github: &dyn Github,
    folder: &Path,
    repository: &str,
    job: &str,
    ask: Option<Ask>,
    so_far: impl Fn(&Report),
) -> Report {
    let Collected {
        mut report,
        workflow_path,
        workflow,
        excerpts,
    } = collect(github, folder, repository, job);
    let Some(ask) = ask.filter(|_| report.state == State::Done) else {
        return report;
    };
    // The timings show while the model thinks.
    so_far(&Report {
        state: State::Running,
        at: now(),
        ..report.clone()
    });
    let input = Input {
        repository,
        job,
        runs_read: report.runs_read,
        workflow_path: &workflow_path,
        workflow: &workflow,
        steps: &report.steps,
        hotspots: &report.hotspots,
        log_note: &report.log_note,
        excerpts: &excerpts,
    };
    match ask(&input) {
        Ok(advice) => report.ai = Some(advice),
        Err(e) => {
            report.state = State::Failed;
            report.error = e;
        }
    }
    report
}
