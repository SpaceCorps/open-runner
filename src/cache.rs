//! The shared package cache: where the box's jobs look for one, and running one on this computer.

use std::net::SocketAddr;
use std::path::PathBuf;
use std::process::Command;

use anyhow::{Context, Result, ensure};
use serde::Serialize;

use crate::remote::Host;

#[derive(Serialize)]
pub struct Setting {
    /// Empty when no cache is used.
    pub url: String,
    /// Whether it answers from the box now.
    pub answers: bool,
}

/// What the box uses.
pub fn get(host: &Host) -> Result<Setting> {
    parse(&host.ctl(&["cache"])?)
}

/// Sets the cache the box's jobs use, "" for none.
pub fn set(host: &Host, url: &str) -> Result<Setting> {
    let url = match url.trim() {
        "" => String::new(),
        url => package_cache::check_url(url)?,
    };
    parse(&host.ctl(&["cache", "set", &url])?)
}

fn parse(line: &str) -> Result<Setting> {
    let (url, up) = line
        .trim_end()
        .split_once('\t')
        .context("the box said nothing about its cache")?;
    Ok(Setting {
        url: url.into(),
        answers: up == "1",
    })
}

/// Starts the cache on this computer, in Docker. It goes on running, also after a restart.
pub fn start(dir: Option<PathBuf>, max_mb: u64, listen: SocketAddr) -> Result<()> {
    let dir = match dir {
        Some(dir) => dir,
        None => std::env::home_dir()
            .context("there is no home folder: name one with --dir")?
            .join(".open-runner/package-cache"),
    };
    let args = package_cache::prepare(&dir, max_mb, listen)?;
    docker(&args)?;
    println!(
        "The package cache runs in the container {}, keeps up to {} GB in {} and listens on {listen}.",
        package_cache::NAME,
        max_mb / 1024,
        dir.display()
    );
    println!("Anyone who can reach that address can read public packages through it; nothing can be put into it.");
    println!(
        "Make jobs use it with: open-runner cache use http://<this computer's address>:{}",
        listen.port()
    );
    Ok(())
}

/// Removes the container. The packages stay in their folder.
pub fn stop() -> Result<()> {
    docker(&["rm".into(), "--force".into(), package_cache::NAME.into()])?;
    println!("The package cache is stopped. What it kept is still in its folder.");
    Ok(())
}

fn docker(args: &[String]) -> Result<()> {
    let status = Command::new("docker")
        .args(args)
        .stdout(std::process::Stdio::null())
        .status()
        .context("could not run docker")?;
    ensure!(status.success(), "docker could not do that (see above)");
    Ok(())
}
