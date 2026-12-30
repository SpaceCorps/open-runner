//! Open Runner's shared package cache: an nginx container that keeps what it gets from crates.io and the npm registry.
//! Here is its configuration and the Docker command that runs it; whoever calls this runs them.

use std::net::SocketAddr;
use std::path::Path;

use anyhow::{Context, Result, ensure};

/// The container's name, so that there is one per machine.
pub const NAME: &str = "open-runner-cache";
pub const IMAGE: &str = "nginx:1.31-alpine";
const PORT: u16 = 8080;
const TEMPLATE: &str = include_str!("nginx.conf.template");

/// The nginx configuration of a cache that keeps at most this much.
pub fn config(max_mb: u64) -> String {
    TEMPLATE.replace("@MAX_MB@", &max_mb.to_string())
}

/// An address of a cache as it is kept and handed to jobs: "http://host:port", nothing after it. It goes into shell
/// scripts and configuration files, so only plain characters are taken.
pub fn check_url(url: &str) -> Result<String> {
    let url = url.trim().trim_end_matches('/');
    let rest = url
        .strip_prefix("http://")
        .or_else(|| url.strip_prefix("https://"))
        .with_context(|| format!("'{url}' is not the address of a cache: it starts with http:// or https://"))?;
    let (host, port) = match rest.split_once(':') {
        Some((host, port)) => (host, Some(port)),
        None => (rest, None),
    };
    let host_ok = !host.is_empty()
        && !host.starts_with('-')
        && host.bytes().all(|b| b.is_ascii_alphanumeric() || b".-".contains(&b));
    let port_ok = port.is_none_or(|p| p.bytes().all(|b| b.is_ascii_digit()) && p.parse::<u16>().is_ok_and(|p| p > 0));
    ensure!(
        host_ok && port_ok,
        "'{url}' is not the address of a cache, such as http://192.168.1.10:7879"
    );
    Ok(url.into())
}

/// Writes the configuration into the storage folder and gives the arguments of `docker` that start the cache there.
pub fn prepare(dir: &Path, max_mb: u64, listen: SocketAddr) -> Result<Vec<String>> {
    let dir = std::path::absolute(dir)?;
    let text = dir.to_str().context("the folder's name is not text")?;
    // ':' separates the parts of Docker's -v, apart from the one after a Windows drive letter.
    ensure!(
        !text.get(2..).unwrap_or(text).contains([':', ',', '\n']),
        "'{text}' can't be given to Docker"
    );
    let config_dir = dir.join("config");
    std::fs::create_dir_all(&config_dir)?;
    std::fs::create_dir_all(dir.join("data"))?;
    let file = config_dir.join("default.conf.template");
    std::fs::write(&file, config(max_mb)).with_context(|| format!("can't write {}", file.display()))?;
    let args = [
        "run",
        "--detach",
        "--name",
        NAME,
        "--restart=unless-stopped",
        "--log-opt=max-size=10m",
        "--log-opt=max-file=3",
        "--env=NGINX_ENTRYPOINT_LOCAL_RESOLVERS=1",
    ];
    let mut args: Vec<String> = args.map(String::from).into();
    args.push(format!("--publish={listen}:{PORT}"));
    args.push(format!(
        "--volume={}:/etc/nginx/templates/default.conf.template:ro",
        file.display()
    ));
    args.push(format!("--volume={}:/cache", dir.join("data").display()));
    args.push(IMAGE.into());
    Ok(args)
}
