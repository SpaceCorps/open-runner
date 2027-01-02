//! The repositories that the GitHub token can see, for the page that sorts repositories into projects.

use std::time::Duration;

use repository_list::{Kept, Limits};
use serde::Deserialize;

use crate::actions;

pub use repository_list::Found;

const PER_PAGE: usize = 100;

#[derive(Deserialize)]
struct Repository {
    full_name: String,
}

/// Keeps the last list of "owner/name".
pub struct Visible(Kept);

impl Default for Visible {
    fn default() -> Self {
        Self(Kept::new(Limits {
            fresh: Duration::from_secs(600),
            failed: Duration::from_secs(60),
            per_page: PER_PAGE,
            most_pages: 50,
            longest: Duration::from_secs(30),
        }))
    }
}

impl Visible {
    pub fn list(&self) -> Found {
        let mut token = None;
        self.0.list(|page| {
            let token = match &token {
                Some(token) => token,
                None => token.insert(actions::token().map_err(|e| format!("{e:#}"))?),
            };
            let path = format!("user/repos?per_page={PER_PAGE}&sort=full_name&page={page}");
            let repositories = actions::get::<Vec<Repository>>(&path, token).map_err(|e| format!("{e:#}"))?;
            Ok(repositories.into_iter().map(|r| r.full_name).collect())
        })
    }
}
