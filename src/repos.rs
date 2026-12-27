//! The repositories and other projects on the box, and the disk space they may use.

use anyhow::{Context, Result, bail, ensure};
use serde::Serialize;

use crate::jobs::project_name;
use crate::remote::Host;

/// A project: a repository that was added, or the name of a folder that jobs were sent from.
#[derive(Debug, PartialEq, Serialize)]
pub struct Repo {
    pub name: String,
    /// Empty for a folder.
    pub url: String,
    pub limit_mb: u64,
    /// Everything: the repository, caches, and jobs with their logs and results.
    pub used_mb: u64,
    pub cache_mb: u64,
    pub jobs: u64,
}

impl Repo {
    fn parse(line: &str) -> Option<Self> {
        let f: Vec<&str> = line.split('\t').collect();
        let [name, url, limit, used, cache, jobs] = f[..] else {
            return None;
        };
        Some(Self {
            name: name.into(),
            url: url.into(),
            limit_mb: limit.parse().ok()?,
            used_mb: used.parse().ok()?,
            cache_mb: cache.parse().ok()?,
            jobs: jobs.trim().parse().ok()?,
        })
    }
}

/// What Docker holds of one kind, in its own words: "Images", "12.3GB", "4.5GB (36%)".
#[derive(Debug, Serialize)]
pub struct DockerUse {
    pub kind: String,
    pub size: String,
    pub unused: String,
}

pub fn list(host: &Host) -> Result<Vec<Repo>> {
    Ok(host.ctl(&["repo-list"])?.lines().filter_map(Repo::parse).collect())
}

pub fn docker(host: &Host) -> Result<Vec<DockerUse>> {
    let text = host.ctl(&["docker-list"])?;
    let parse = |l: &str| {
        let mut f = l.split('\t').map(String::from);
        Some(DockerUse {
            kind: f.next()?,
            size: f.next()?,
            unused: f.next()?,
        })
    };
    Ok(text
        .lines()
        .filter_map(parse)
        .filter(|d| d.kind == "Images" || d.kind == "Build Cache")
        .collect())
}

/// Clones the repository on the box. Returns the name it got.
pub fn add(host: &Host, url: &str, name: Option<&str>, limit_mb: u64) -> Result<String> {
    check_url(url)?;
    let last = url
        .trim_end_matches('/')
        .trim_end_matches(".git")
        .rsplit(['/', ':'])
        .next()
        .unwrap_or_default();
    let name = project_name(name.unwrap_or(last));
    host.ctl(&["repo-add", &name, url, &limit_mb.to_string()])
        .with_context(|| format!("{url} was not added"))?;
    Ok(name)
}

pub fn check_name(name: &str) -> Result<()> {
    ensure!(
        !name.is_empty() && project_name(name) == name,
        "'{name}' is not the name of a repository"
    );
    Ok(())
}

/// Gets the newest commits and finds a branch, tag or commit. Returns the commit and its open-runner.toml.
pub fn resolve(host: &Host, name: &str, reference: &str) -> Result<(String, String)> {
    check_name(name)?;
    let ok = !reference.is_empty() && !reference.starts_with('-') && !reference.contains(char::is_whitespace);
    ensure!(ok, "'{reference}' is not a branch, tag or commit");
    let text = host
        .ctl(&["resolve", name, reference])
        .with_context(|| format!("{reference} of {name}"))?;
    let (commit, settings) = text.split_once('\n').context("the box named no commit")?;
    ensure!(
        commit.len() >= 40 && commit.bytes().all(|b| b.is_ascii_hexdigit()),
        "the box named no commit"
    );
    Ok((commit.into(), settings.into()))
}

fn check_url(url: &str) -> Result<()> {
    let plain = url.bytes().all(|b| b.is_ascii_graphic() && !b"'\"\\".contains(&b));
    // git@github.com:owner/name.git, or a path on the box.
    let short = url
        .split_once(':')
        .is_some_and(|(host, path)| host.contains('@') && !host.contains('/') && !path.starts_with("//"));
    let known = url.starts_with("https://") || url.starts_with("ssh://") || url.starts_with('/') || short;
    ensure!(
        plain && known && !url.starts_with('-'),
        "'{url}' is not the address of a repository"
    );
    if let Some(rest) = url.strip_prefix("https://")
        && rest.split('/').next().is_some_and(|host| host.contains('@'))
    {
        bail!(
            "the address has a password or token in it, which everyone who can see the list would read; give the box its own access instead"
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses() {
        for good in [
            "https://github.com/a/b.git",
            "git@github.com:a/b.git",
            "ssh://git@h:22/a/b",
            "/srv/a.git",
        ] {
            assert!(check_url(good).is_ok(), "{good}");
        }
        let bad = [
            "",
            "-u",
            "ext::sh -c x",
            "https://a/b c",
            "https://token@github.com/a/b",
            "a'b@c:d",
            "file:///x",
            "a/b",
        ];
        for bad in bad {
            assert!(check_url(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn a_line_of_the_list() {
        let r = Repo::parse("app\t\t100\t30\t20\t2").unwrap();
        assert_eq!(
            (
                r.name.as_str(),
                r.url.as_str(),
                r.limit_mb,
                r.used_mb,
                r.cache_mb,
                r.jobs
            ),
            ("app", "", 100, 30, 20, 2)
        );
    }
}
