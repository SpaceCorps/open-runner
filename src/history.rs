//! The jobs that have ended, as the box keeps them in its history: what each one used, and whose it was. What it costs
//! is worked out in the web page (web/src/pricing.ts).

use anyhow::Result;
use serde::Serialize;

use crate::remote::Host;

#[derive(Debug, PartialEq, Serialize)]
pub struct Record {
    pub id: String,
    /// "open-runner" or "github".
    pub kind: String,
    /// The owner of the repository, "" when the job was on no known repository.
    pub owner: String,
    /// "owner/name", or the project's name.
    pub repository: String,
    pub state: String,
    /// Unix seconds.
    pub started: u64,
    pub ended: u64,
    #[serde(skip_serializing_if = "crate::phases::PhaseTimes::is_empty")]
    pub phases: crate::phases::PhaseTimes,
    /// The CPU threads the job could use. Unknown for a GitHub runner's job.
    pub cpus: Option<f64>,
    /// Measured. Without it the cost is an estimate.
    pub cpu_seconds: Option<f64>,
    pub peak_bytes: Option<u64>,
    /// The runner, or the computer that sent the job.
    pub runner: String,
    pub title: String,
    /// The folder it was sent from, on that computer. Empty when it was not sent from one, or is not known.
    pub folder: String,
}

/// Collects what has ended since the last time, and returns all of the history.
pub fn read(host: &Host) -> Result<Vec<Record>> {
    Ok(parse(&host.ctl(&["history"])?))
}

/// The history as it was last collected. Collects nothing, so it does not keep a page waiting.
pub fn saved(host: &Host) -> Result<Vec<Record>> {
    Ok(parse(&host.ctl(&["history-saved"])?))
}

fn parse(text: &str) -> Vec<Record> {
    let mut phases = crate::phases::parse(text);
    let mut records: Vec<Record> = text.lines().filter_map(record).collect();
    for record in &mut records {
        record.phases = phases.remove(&record.id).unwrap_or_default();
    }
    records.sort_by(|a, b| b.started.cmp(&a.started).then_with(|| a.id.cmp(&b.id)));
    records
}

fn record(line: &str) -> Option<Record> {
    let mut f: Vec<&str> = line.splitn(13, '\t').collect();
    // Lines from before the folder was kept end with the title.
    let folder = if f.len() == 13 { f.pop().unwrap_or_default() } else { "" };
    let [
        id,
        kind,
        address,
        project,
        state,
        started,
        ended,
        cpus,
        usec,
        peak,
        runner,
        title,
    ] = f[..]
    else {
        return None;
    };
    let repository = repository(address);
    Some(Record {
        id: id.into(),
        kind: kind.into(),
        owner: repository.as_ref().map(|(owner, _)| owner.clone()).unwrap_or_default(),
        repository: repository.map_or_else(|| project.into(), |(owner, name)| format!("{owner}/{name}")),
        state: state.into(),
        started: started.parse().ok()?,
        ended: ended.parse().ok()?,
        phases: Default::default(),
        cpus: cpus.parse().ok(),
        cpu_seconds: usec.parse::<u64>().ok().map(|u| u as f64 / 1e6),
        peak_bytes: peak.parse().ok().filter(|p| *p > 0),
        runner: runner.into(),
        title: title.into(),
        folder: folder.into(),
    })
}

/// The owner and the name in "owner/name" or in the address of a repository on a server. A folder has neither.
fn repository(address: &str) -> Option<(String, String)> {
    let path = match address.split_once("://") {
        Some(("https" | "http" | "ssh" | "git" | "git+ssh", rest)) => rest.split_once('/')?.1,
        Some(_) => return None,
        None => match address.split_once(':') {
            // The short form of ssh, user@host:path. A drive letter has no "@".
            Some((host, path)) if host.contains('@') => path,
            Some(_) => return None,
            None if address.matches('/').count() == 1 => address,
            None => return None,
        },
    };
    let path = path.trim_matches('/');
    let path = path.strip_suffix(".git").unwrap_or(path);
    let mut parts = path.rsplit('/');
    let (name, owner) = (parts.next()?, parts.next()?);
    let ok = |p: &str| !p.is_empty() && p != "." && p != "..";
    (ok(owner) && ok(name)).then(|| (owner.into(), name.into()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn owners_of_repositories() {
        let owner = |a| repository(a).map(|(owner, name)| format!("{owner} {name}"));
        for address in [
            "org/app",
            "https://github.com/org/app.git",
            "https://token@github.com/org/app/",
            "git@github.com:org/app.git",
            "ssh://git@ssh.github.com:443/org/app",
        ] {
            assert_eq!(owner(address).as_deref(), Some("org app"), "{address}");
        }
        for address in [
            "",
            "app",
            "/srv/git/app",
            r"C:\git\app",
            "../app",
            "file:///srv/app.git",
        ] {
            assert_eq!(owner(address), None, "{address}");
        }
    }

    #[test]
    fn lines_of_the_history() {
        let records = parse(
            "a\topen-runner\t\tfolder\tdone\t10\t20\t4\t2500000\t1048576\tPC\techo a\tC:\\git\\app\n\
             b\tgithub\torg/app\t\tfailed\t30\t90\t\t\t\tbox-1\tCI / test\n\
             cut\topen-runner\t\tp\tlost\t10\t\t4\t\t\t\tx\nnonsense\n\
             phase\ta\tsetup_s\t3\nphase\tb\tteardown_s\t8\n",
        );
        assert_eq!(records.len(), 2);
        let (gh, own) = (&records[0], &records[1]);
        assert_eq!((gh.owner.as_str(), gh.repository.as_str()), ("org", "org/app"));
        assert_eq!((gh.cpus, gh.cpu_seconds, gh.peak_bytes), (None, None, None));
        assert_eq!((own.owner.as_str(), own.repository.as_str()), ("", "folder"));
        assert_eq!((own.cpu_seconds, own.peak_bytes), (Some(2.5), Some(1 << 20)));
        assert_eq!((own.title.as_str(), own.folder.as_str()), ("echo a", r"C:\git\app"));
        assert_eq!(gh.folder, "");
        // Phases come on lines of their own, for a line with a folder and for one from before folders.
        assert_eq!((own.phases["setup_s"], gh.phases["teardown_s"]), (3, 8));
    }
}
