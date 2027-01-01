//! `open-runner metrics`, and what the web page's server does with it: ended jobs go to obop. The sending itself is in
//! crates/obop-metrics.

use std::io::BufRead;
use std::path::PathBuf;

use anyhow::{Context, Result};
use obop_metrics::{Connection, Job, Price};

use crate::history::Record;
use crate::prices::Prices;

fn file() -> Result<PathBuf> {
    Ok(crate::config::folder()
        .context("there is no home folder for the settings")?
        .join("metrics.json"))
}

/// The write key is read from the standard input, so that it is in no history of commands.
pub fn connect(url: &str) -> Result<()> {
    eprintln!("Write key of the source (from obop: observation rotate):");
    let mut key = String::new();
    std::io::stdin().lock().read_line(&mut key)?;
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)?
        .as_secs();
    Connection::new(url, key.trim(), now)?.save(&file()?)?;
    println!("Jobs that end from now on go to {url}, as long as `open-runner web` runs on this computer.");
    Ok(())
}

pub fn off() -> Result<()> {
    match std::fs::remove_file(file()?) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.into()),
        _ => Ok(()),
    }
}

pub fn show() -> Result<()> {
    match Connection::load(&file()?)? {
        Some(c) => println!("Metrics go to {}.", c.url),
        None => println!("Metrics go nowhere."),
    }
    Ok(())
}

/// Sends what is new, when a connection is set.
pub fn send(records: &[Record], prices: Prices) -> Result<()> {
    let path = file()?;
    let Some(mut connection) = Connection::load(&path)? else {
        return Ok(());
    };
    // Without the projects the jobs still go, only untagged by them.
    let projects = projects::load(&path.with_file_name("projects.toml")).unwrap_or_else(|e| {
        eprintln!("can't tag the metrics by project: {e:#}");
        Vec::new()
    });
    // The oldest first: the history has the newest first.
    let jobs: Vec<Job> = records
        .iter()
        .rev()
        .map(|r| Job {
            id: &r.id,
            owner: &r.owner,
            project: projects::project_of(&projects, &r.owner, &r.repository, &r.folder).unwrap_or_default(),
            started: r.started,
            ended: r.ended,
            cpu_seconds: r.cpu_seconds,
        })
        .collect();
    let price = Price {
        per_minute: prices.per_minute,
        vcpus: prices.vcpus,
    };
    let phases = records
        .iter()
        .filter(|r| !r.phases.is_empty())
        .map(|r| (r.id.clone(), &r.phases))
        .collect();
    let (sent, result) = connection.deliver_with_phases(&jobs, price, &phases);
    if sent > 0 {
        connection.save(&path)?;
    }
    result
}
