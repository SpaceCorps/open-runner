//! The projects that costs are sorted into: each names the organizations, repositories and folders that belong to it.
//! They are set in the web page and kept in projects.toml, next to the prices.
//!
//! A job is in at most one project, and the most specific rule wins: a folder (the longest first), then the repository,
//! then the organization. web/src/projects.ts follows the same rules; change both together.

use std::collections::HashSet;
use std::path::Path;

use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};

const MOST_PROJECTS: usize = 100;
const MOST_RULES: usize = 500;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Project {
    pub name: String,
    /// Owners of repositories.
    #[serde(default)]
    pub organizations: Vec<String>,
    /// "owner/name".
    #[serde(default)]
    pub repositories: Vec<String>,
    /// The starts of paths, as jobs report them.
    #[serde(default)]
    pub folders: Vec<String>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    #[serde(default)]
    project: Vec<Project>,
}

/// A path as it is compared: with "/" between its parts and none at its end. One of Windows, with a drive letter or of a
/// share, has no case.
pub fn folder_key(path: &str) -> String {
    let slashed = path.replace('\\', "/");
    let key = slashed.trim_end_matches('/');
    let b = key.as_bytes();
    let windows = (b.len() >= 2 && b[0].is_ascii_alphabetic() && b[1] == b':') || key.starts_with("//");
    if windows { key.to_lowercase() } else { key.into() }
}

/// The name of the project of a job. `owner` and `folder` are "" when not known, and `repository` counts only with an
/// owner.
pub fn project_of<'a>(projects: &'a [Project], owner: &str, repository: &str, folder: &str) -> Option<&'a str> {
    let folder = folder_key(folder);
    let longest = projects
        .iter()
        .flat_map(|p| p.folders.iter().map(move |f| (p, folder_key(f))))
        .filter(|(_, rule)| {
            !rule.is_empty()
                && folder
                    .strip_prefix(rule.as_str())
                    .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
        })
        .max_by_key(|(_, rule)| rule.len())
        .map(|(p, _)| p);
    let has = |list: fn(&Project) -> &Vec<String>, value: &str| {
        projects
            .iter()
            .find(|p| list(p).iter().any(|v| v.eq_ignore_ascii_case(value)))
    };
    longest
        .or_else(|| {
            (!owner.is_empty())
                .then(|| has(|p| &p.repositories, repository))
                .flatten()
        })
        .or_else(|| (!owner.is_empty()).then(|| has(|p| &p.organizations, owner)).flatten())
        .map(|p| p.name.as_str())
}

fn plain(text: &str, most: usize) -> bool {
    !text.is_empty() && text.trim() == text && text.len() <= most && !text.chars().any(char::is_control)
}

/// An owner's or a repository's name.
fn part(text: &str) -> bool {
    text != "."
        && text != ".."
        && plain(text, 100)
        && text.chars().all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c))
}

/// Refuses projects that are not right, or a rule that two of them have.
pub fn check(projects: &[Project]) -> Result<()> {
    ensure!(
        projects.len() <= MOST_PROJECTS,
        "there are at most {MOST_PROJECTS} projects"
    );
    let mut names = HashSet::new();
    let mut rules = HashSet::new();
    for p in projects {
        ensure!(plain(&p.name, 80), "a project needs a name of at most 80 characters");
        ensure!(
            names.insert(p.name.to_lowercase()),
            "there is already a project '{}'",
            p.name
        );
        ensure!(
            p.organizations.len() + p.repositories.len() + p.folders.len() <= MOST_RULES,
            "a project has at most {MOST_RULES} rules"
        );
        for o in &p.organizations {
            ensure!(part(o), "'{o}' is not an organization");
            if !rules.insert(format!("o{}", o.to_ascii_lowercase())) {
                bail!("the organization '{o}' is in two places");
            }
        }
        for r in &p.repositories {
            ensure!(
                r.split_once('/').is_some_and(|(o, n)| part(o) && part(n)),
                "'{r}' is not owner/name"
            );
            if !rules.insert(format!("r{}", r.to_ascii_lowercase())) {
                bail!("the repository '{r}' is in two places");
            }
        }
        for f in &p.folders {
            ensure!(plain(f, 1000) && !folder_key(f).is_empty(), "'{f}' is not a folder");
            if !rules.insert(format!("f{}", folder_key(f))) {
                bail!("the folder '{f}' is in two places");
            }
        }
    }
    Ok(())
}

/// None until a project has been saved.
pub fn load(path: &Path) -> Result<Vec<Project>> {
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(e).with_context(|| format!("can't read {}", path.display())),
    };
    let file: File = toml::from_str(&text).with_context(|| format!("{} is not right", path.display()))?;
    check(&file.project).with_context(|| format!("{} is not right", path.display()))?;
    Ok(file.project)
}

/// Replaces all of them. The file is renamed into place, so that a reader never sees half of it.
pub fn save(path: &Path, projects: &[Project]) -> Result<()> {
    check(projects)?;
    std::fs::create_dir_all(path.parent().context("not a file")?)?;
    let new = path.with_extension("new");
    let text = toml::to_string(&File {
        project: projects.to_vec(),
    })?;
    std::fs::write(&new, text).with_context(|| format!("can't write {}", new.display()))?;
    std::fs::rename(&new, path).with_context(|| format!("can't write {}", path.display()))
}
