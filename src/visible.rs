//! The repositories that the GitHub token can see, for the page that sorts repositories into projects.

use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde::Deserialize;

use crate::actions;

/// How long the list is good for, and how long to wait after GitHub could not give it.
const FRESH: Duration = Duration::from_secs(600);
const FAILED: Duration = Duration::from_secs(60);
const PER_PAGE: usize = 100;
const MOST_PAGES: usize = 50;

#[derive(Deserialize)]
struct Repository {
    full_name: String,
}

#[derive(Clone, Default)]
pub struct Found {
    /// "owner/name". When GitHub failed, those of the last time it did not, or else those of the pages it did give.
    pub names: Vec<String>,
    /// Why the list is not whole.
    pub error: Option<String>,
}

/// Keeps the last list.
#[derive(Default)]
pub struct Visible {
    last: Mutex<Option<(Instant, Found)>>,
}

impl Visible {
    pub fn list(&self) -> Found {
        // Held while asking GitHub, so that several pages don't ask at once.
        let mut last = self.last.lock().expect("no thread panics with the lock");
        if let Some((at, found)) = &*last {
            let good_for = match &found.error {
                // Each further question would only count against the limit.
                Some(e) if !e.contains("rate limit") => FAILED,
                _ => FRESH,
            };
            if at.elapsed() < good_for {
                return found.clone();
            }
        }
        let mut found = ask();
        if found.error.is_some()
            && let Some((_, before)) = &*last
            && before.names.len() > found.names.len()
        {
            found.names.clone_from(&before.names);
        }
        *last = Some((Instant::now(), found.clone()));
        found
    }
}

fn ask() -> Found {
    let mut found = Found::default();
    let token = match actions::token() {
        Ok(token) => token,
        Err(e) => {
            found.error = Some(format!("{e:#}"));
            return found;
        }
    };
    for page in 1..=MOST_PAGES {
        let path = format!("user/repos?per_page={PER_PAGE}&sort=full_name&page={page}");
        match actions::get::<Vec<Repository>>(&path, &token) {
            Ok(repositories) => {
                let last = repositories.len() < PER_PAGE;
                found.names.extend(repositories.into_iter().map(|r| r.full_name));
                if last {
                    return found;
                }
            }
            Err(e) => {
                found.error = Some(format!("{e:#}"));
                return found;
            }
        }
    }
    found.error = Some(format!("only the first {} were read", found.names.len()));
    found
}
