//! A list of repositories that is read page by page from elsewhere, and kept for a while. Only one caller at a time
//! asks for it; the others get the last list at once, so that a slow answer holds up no more than one of them.

use std::sync::{Mutex, TryLockError};
use std::time::{Duration, Instant};

#[derive(Clone, Copy)]
pub struct Limits {
    /// How long the list is good for, and how long to wait after it could not be read.
    pub fresh: Duration,
    pub failed: Duration,
    /// A page with fewer names than this is the last one.
    pub per_page: usize,
    pub most_pages: usize,
    /// No further page is asked for after this long.
    pub longest: Duration,
}

#[derive(Clone, Default, Debug)]
pub struct Found {
    /// When a read fails, those of the last time it did not, or else those of the pages it did give.
    pub names: Vec<String>,
    /// Why the list is not whole.
    pub error: Option<String>,
}

pub struct Kept {
    limits: Limits,
    last: Mutex<Option<(Instant, Found)>>,
    asking: Mutex<()>,
}

const LOCK: &str = "no thread panics with the lock";

impl Kept {
    pub fn new(limits: Limits) -> Self {
        Self {
            limits,
            last: Mutex::new(None),
            asking: Mutex::new(()),
        }
    }

    /// The list. `page` gives the names of one page, counted from 1.
    pub fn list(&self, page: impl FnMut(usize) -> Result<Vec<String>, String>) -> Found {
        if let Some(found) = self.still_good() {
            return found;
        }
        let _asking = match self.asking.try_lock() {
            Ok(asking) => asking,
            Err(TryLockError::Poisoned(p)) => p.into_inner(),
            Err(TryLockError::WouldBlock) => {
                return match &*self.last.lock().expect(LOCK) {
                    Some((_, before)) => before.clone(),
                    None => Found {
                        names: Vec::new(),
                        error: Some("the list is still being read; try again in a moment".into()),
                    },
                };
            }
        };
        // Another caller may have read it since the look above.
        if let Some(found) = self.still_good() {
            return found;
        }
        let mut found = self.read(page);
        let mut last = self.last.lock().expect(LOCK);
        if found.error.is_some()
            && let Some((_, before)) = &*last
            && before.names.len() > found.names.len()
        {
            found.names.clone_from(&before.names);
        }
        *last = Some((Instant::now(), found.clone()));
        found
    }

    fn still_good(&self) -> Option<Found> {
        let last = self.last.lock().expect(LOCK);
        let (at, found) = last.as_ref()?;
        let good_for = match &found.error {
            // Each further question would only count against a rate limit.
            Some(e) if !e.contains("rate limit") => self.limits.failed,
            _ => self.limits.fresh,
        };
        (at.elapsed() < good_for).then(|| found.clone())
    }

    fn read(&self, mut page: impl FnMut(usize) -> Result<Vec<String>, String>) -> Found {
        let started = Instant::now();
        let mut found = Found::default();
        for number in 1..=self.limits.most_pages {
            if number > 1 && started.elapsed() >= self.limits.longest {
                break;
            }
            match page(number) {
                Ok(names) => {
                    let last = names.len() < self.limits.per_page;
                    found.names.extend(names);
                    if last {
                        return found;
                    }
                }
                Err(e) => {
                    found.error = Some(e);
                    return found;
                }
            }
        }
        found.error = Some(format!("only the first {} were read", found.names.len()));
        found
    }
}
