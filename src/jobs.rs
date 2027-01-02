//! What a job is, how one is started, and what the box says about the ones it has.

use std::path::{Component, Path};

use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};

use crate::config::{Config, Priority, parse_duration, parse_mb};
use crate::origin::{self, Origin};
use crate::remote::{self, Host, quote};
use crate::upload::{self, Sent};

pub use box_names::{folder_project, project_name};

/// What the person asked for, on the command line or in the web page. Whatever is missing comes from the settings.
#[derive(Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Options {
    pub os: Option<String>,
    pub arch: Option<String>,
    pub worker: Option<String>,
    pub cpu: Option<f64>,
    pub mem: Option<String>,
    pub disk: Option<String>,
    pub timeout: Option<String>,
    pub image: Option<String>,
    pub priority: Option<Priority>,
    pub out: Vec<String>,
    pub cache: Vec<String>,
    pub env: Vec<String>,
    pub git: bool,
    /// Explicit source-only SSH compression request (off by default).
    pub compress_upload: bool,
    /// Keep the job's copy of the files after it ends.
    pub keep_work: bool,
    pub command: Vec<String>,
}

/// A job with every setting filled in and checked.
pub struct Spec {
    pub os: String,
    pub arch: String,
    pub worker: String,
    pub cpu: f64,
    pub mem_mb: u64,
    pub disk_mb: u64,
    pub timeout: u64,
    pub image: String,
    pub priority: Priority,
    pub outs: Vec<String>,
    /// Paths inside the container.
    pub caches: Vec<String>,
    /// The text of Docker's --env-file.
    pub env: String,
    pub git: bool,
    pub compress_upload: bool,
    pub keep_work: bool,
    pub command: Vec<String>,
    /// Don't join a queue of more than this many jobs.
    pub max_queued: Option<u32>,
}

/// The exit code of "run" when the queue is too long and nothing was submitted.
pub const REFUSED: u8 = 75;

/// Why nothing was submitted: this many jobs are queued.
#[derive(Debug)]
pub struct Refused {
    pub queued: u32,
    pub max: u32,
    pub host: String,
}

impl std::fmt::Display for Refused {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let Self { queued, max, host } = self;
        write!(
            f,
            "not submitted: {queued} job(s) already queued on {host} (max_queued = {max}). \
             Run the command on this computer instead, or add --queue to queue it anyway."
        )
    }
}

impl std::error::Error for Refused {}

/// Selectors match registered capabilities only. They are never connection addresses.
fn selector(value: Option<String>, default: &Option<String>) -> Result<String> {
    let name = value
        .or_else(|| default.clone())
        .unwrap_or_else(|| "any".into())
        .to_ascii_lowercase();
    ensure!(
        name.len() <= 64
            && name.starts_with(|c: char| c.is_ascii_alphanumeric())
            && name.bytes().all(|c| c.is_ascii_alphanumeric() || b"-_.".contains(&c)),
        "invalid worker selector '{name}'"
    );
    Ok(name)
}

impl Spec {
    pub fn new(options: Options, config: &Config) -> Result<Self> {
        let or = |a: &Option<String>, b: &Option<String>, c: &str| {
            a.clone().or_else(|| b.clone()).unwrap_or_else(|| c.into())
        };
        let list = |a: Vec<String>, b: &Vec<String>| if a.is_empty() { b.clone() } else { a };
        let cpu = options.cpu.or(config.cpu).unwrap_or(4.0);
        ensure!(cpu.is_finite() && cpu >= 0.1, "a job needs at least 0.1 CPU");
        let image = or(&options.image, &config.image, "debian:stable-slim");
        let ok = !image.is_empty() && !image.starts_with('-') && !image.contains(char::is_whitespace);
        ensure!(ok, "'{image}' is not an image name");
        ensure!(
            options.command.iter().any(|a| !a.trim().is_empty()),
            "there is no command to run"
        );
        let outs = list(options.out, &config.out);
        for o in &outs {
            check_out(o)?;
        }
        let caches = list(options.cache, &config.cache);
        let env = env_file(config.env.iter().chain(&options.env))?;
        ensure!(
            !options.compress_upload || (env.is_empty() && !options.git),
            "--compress-upload is not allowed with environment variables or --git"
        );
        Ok(Self {
            os: selector(options.os, &config.os)?,
            arch: selector(options.arch, &config.arch)?,
            worker: selector(options.worker, &config.worker)?,
            cpu,
            mem_mb: parse_mb(&or(&options.mem, &config.mem, "8G"))?,
            disk_mb: parse_mb(&or(&options.disk, &config.disk, "40G"))?,
            timeout: parse_duration(&or(&options.timeout, &config.timeout, "4h"))?,
            image,
            priority: options.priority.or(config.priority).unwrap_or(Priority::Normal),
            outs,
            caches: caches.iter().map(|c| cache_path(c)).collect::<Result<_>>()?,
            env,
            git: options.git,
            compress_upload: options.compress_upload,
            keep_work: options.keep_work,
            command: options.command,
            max_queued: None,
        })
    }
}

/// What a job works on.
pub enum Source<'a> {
    /// A folder on this computer.
    Folder(&'a Path),
    /// A commit of the repository on the box that has the project's name.
    Commit(&'a str),
}

/// What this computer calls itself.
pub fn this_computer() -> String {
    std::env::var("COMPUTERNAME")
        .ok()
        .or_else(|| {
            let out = std::process::Command::new("uname").arg("-n").output().ok()?;
            String::from_utf8(out.stdout).ok()
        })
        .map(|name| name.trim().to_string())
        .unwrap_or_default()
}

/// Sends what the job needs and starts it. Returns its id.
pub fn submit(host: &Host, spec: &Spec, source: &Source, project: &str, origin: &Origin) -> Result<(String, Sent)> {
    ensure!(
        !spec.compress_upload || matches!(source, Source::Folder(_)),
        "--compress-upload requires a local source folder"
    );
    let id = new_id(matches!(source, Source::Folder(_)));
    let (folder, commit) = match source {
        Source::Folder(path) => (Some(*path), ""),
        Source::Commit(commit) => (None, *commit),
    };
    let title = spec.command.join(" ").replace(['\n', '\t', '\r'], " ");
    let mut docker: Vec<String> = ["docker", "run", "--init", "--name"].map(String::from).into();
    docker.push(format!("open-runner-{id}"));
    docker.extend([
        "--label=open-runner=1".into(),
        format!("--cpus={}", spec.cpu),
        format!("--cpu-shares={}", spec.priority.cpu_shares()),
        format!("--memory={}m", spec.mem_mb),
        format!("--memory-swap={}m", spec.mem_mb),
        "--pids-limit=8192".into(),
        // The sent files belong to the ssh user, so the command needs root inside the container, whatever the image says.
        "--user=0".into(),
        "--env-file=env".into(),
        "--workdir=/work".into(),
    ]);
    // Git refuses a repository that belongs to someone else, and to root in the container ./work does.
    if !spec.env.lines().any(|l| l.starts_with("GIT_CONFIG_COUNT=")) {
        for v in ["COUNT=1", "KEY_0=safe.directory", "VALUE_0=/work"] {
            docker.push(format!("--env=GIT_CONFIG_{v}"));
        }
    }
    let mut script = format!(
        "cd \"$(dirname \"$0\")\" || exit 125\nproject=$(cd ../../projects/{project} && pwd) || exit 125\nexec"
    );
    for a in &docker {
        script.push(' ');
        script.push_str(&quote(a));
    }
    script.push_str(" -v \"$PWD/work:/work\"");
    for path in &spec.caches {
        let place = cache_place(path, origin);
        script.push_str(&format!(" -v \"$project/cache/{place}\":{}", quote(path)));
    }
    script.push(' ');
    script.push_str(&quote(&spec.image));
    if let [one] = spec.command.as_slice() {
        script.push_str(&format!(" sh -c {}", quote(one)));
    } else {
        for a in &spec.command {
            script.push(' ');
            script.push_str(&quote(a));
        }
    }
    script.push('\n');

    let mut meta = format!(
        "ID={id}\nWANT_OS={}\nWANT_ARCH={}\nWANT_WORKER={}\nPRIORITY={}\nCPU={}\nMEM_MB={}\nDISK_MB={}\nTIMEOUT={}\nIMAGE={}\nPROJECT={}\nCOMMIT={}\nSOURCE={}\nFOLDER={}\nREPOSITORY={}\nTITLE={}\n",
        spec.os,
        spec.arch,
        spec.worker,
        spec.priority.rank(),
        spec.cpu,
        spec.mem_mb,
        spec.disk_mb,
        spec.timeout,
        quote(&spec.image),
        quote(project),
        commit,
        quote(&origin.sender),
        quote(&origin.folder),
        quote(&origin.repository),
        quote(&title),
    );

    if spec.keep_work {
        meta.push_str("KEEP_WORK=1\n");
    }
    if spec.compress_upload {
        meta.push_str("COMPRESS_UPLOAD=1\n");
    }

    if let Some(max) = spec.max_queued {
        // Asked before anything is sent. The box decides again when the job is there, for those who ask at once.
        let answer = host.ctl(&[
            "room",
            &max.to_string(),
            &id,
            &spec.mem_mb.to_string(),
            &spec.cpu.to_string(),
            &spec.priority.rank().to_string(),
            &spec.os,
            &spec.arch,
            &spec.worker,
            project,
        ])?;
        refused(host, max, &answer)?;
        meta.push_str(&format!("MAX_QUEUED={max}\n"));
    }

    if folder.is_some() {
        eprintln!("open-runner: receiving source for {id}");
    }
    let sent = upload::send(
        host,
        &id,
        folder,
        spec.git,
        spec.compress_upload,
        &[
            ("meta", &meta),
            ("run.sh", &script),
            ("env", &spec.env),
            ("outs", &spec.outs.iter().map(|o| format!("{o}\n")).collect::<String>()),
            (
                "caches",
                &spec
                    .caches
                    .iter()
                    .map(|c| format!("{}\n", cache_place(c, origin)))
                    .collect::<String>(),
            ),
            ("supervise.sh", remote::SUPERVISE),
            ("ctl.sh", remote::WORKER_CTL),
        ],
    )?;
    host.start(&id)?;
    if let Some(max) = spec.max_queued {
        let answer = host
            .ctl(&["admission", &id])
            .with_context(|| format!("can't tell whether {id} was accepted; see: open-runner list"))?;
        refused(host, max, &answer)?;
    }
    Ok((id, sent))
}

/// The box answers with the number of queued jobs when it won't take another one, and else with nothing.
fn refused(host: &Host, max: u32, answer: &str) -> Result<()> {
    match answer.trim() {
        "" => Ok(()),
        n => Err(Refused {
            queued: n
                .parse()
                .with_context(|| format!("the box gave an answer that makes no sense: {n:?}"))?,
            max,
            host: host.name().to_string(),
        }
        .into()),
    }
}

/// A job as the box describes it. Times are in Unix seconds.
#[derive(Debug, PartialEq, Serialize)]
pub struct Job {
    pub id: String,
    pub state: String,
    pub worker: Option<String>,
    pub os: String,
    pub arch: String,
    pub requested_worker: String,
    pub exit: Option<i32>,
    pub started: Option<u64>,
    pub ended: Option<u64>,
    #[serde(skip_serializing_if = "crate::phases::PhaseTimes::is_empty")]
    pub phases: crate::phases::PhaseTimes,
    pub cpu: f64,
    pub mem_mb: u64,
    pub disk_mb: u64,
    pub timeout: u64,
    pub priority: String,
    pub image: String,
    pub project: String,
    /// Empty for a job on a folder that was sent.
    pub commit: String,
    /// The computer that sent it, or "web page". Empty for a job from before this was kept.
    pub source: String,
    /// The folder it was sent from, on that computer. Empty for a job from before this was kept, from the web page,
    /// or on a repository of the box.
    pub folder: String,
    /// "owner/name" on GitHub of the repository it works on. Empty when that is not known.
    pub repository: String,
    /// Of a failed job: "tests", "build" or "command" (not found), empty when its log doesn't say.
    pub why: String,
    pub command: String,
}

impl Job {
    fn parse(line: &str) -> Option<Self> {
        let f: Vec<&str> = line.splitn(22, '\t').collect();
        let [
            id,
            state,
            exit,
            started,
            ended,
            cpu,
            mem,
            disk,
            timeout,
            priority,
            image,
            project,
            commit,
            worker,
            os,
            arch,
            requested_worker,
            source,
            folder,
            repository,
            why,
            command,
        ] = f[..]
        else {
            return None;
        };
        Some(Self {
            id: id.into(),
            state: state.into(),
            worker: (!worker.is_empty()).then(|| worker.into()),
            os: os.into(),
            arch: arch.into(),
            requested_worker: requested_worker.into(),
            exit: exit.parse().ok(),
            started: started.parse().ok(),
            ended: ended.parse().ok(),
            phases: Default::default(),
            cpu: cpu.parse().ok()?,
            mem_mb: mem.parse().ok()?,
            disk_mb: disk.parse().ok()?,
            timeout: timeout.parse().ok()?,
            priority: match priority {
                "0" => "low",
                "2" => "high",
                _ => "normal",
            }
            .into(),
            image: image.into(),
            project: project.into(),
            commit: commit.into(),
            source: source.into(),
            folder: folder.into(),
            // For a job on a repository of the box this is that repository's address.
            repository: origin::slug(repository)
                .or_else(|| origin::github(repository))
                .unwrap_or_default(),
            why: why.into(),
            command: command.into(),
        })
    }
}

#[derive(Debug, Serialize)]
pub struct Worker {
    pub name: String,
    pub online: bool,
    pub os: String,
    pub arch: String,
    pub threads: u64,
    pub budget_mb: u64,
    pub disk_free_mb: u64,
    pub jobs_mb: u64,
    pub jobs_cpu: f64,
    pub cpu_busy_1m: Option<f64>,
    pub cpu_window_s: Option<f64>,
}

impl Worker {
    fn parse(value: &str) -> Option<Self> {
        let mut f = value.split_whitespace();
        Some(Self {
            name: f.next()?.into(),
            online: f.next()? == "online",
            os: f.next()?.into(),
            arch: f.next()?.into(),
            threads: f.next()?.parse().ok()?,
            budget_mb: f.next()?.parse().ok()?,
            disk_free_mb: f.next()?.parse().ok()?,
            jobs_mb: 0,
            jobs_cpu: 0.0,
            cpu_busy_1m: f
                .next()
                .and_then(|v| v.parse::<f64>().ok())
                .filter(|v| v.is_finite() && *v >= 0.0),
            cpu_window_s: f
                .next()
                .and_then(|v| v.parse::<f64>().ok())
                .filter(|v| (1.0..=60.01).contains(v)),
        })
    }
}

/// The box itself. The memory of queued jobs is not in `jobs_mb`.
#[derive(Debug, Serialize)]
pub struct UploadReceipt {
    pub id: String,
    pub state: String,
}

#[derive(Debug, Default, Serialize)]
pub struct Machine {
    /// Unadmitted folder uploads observed separately from job reservations.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub uploads: Vec<UploadReceipt>,
    pub name: String,
    pub workers: Vec<Worker>,
    pub now: u64,
    pub threads: u64,
    pub load: f64,
    /// Legacy instantaneous reading, only supplied by an older box.
    pub cpu_busy: Option<f64>,
    /// Mean busy threads over up to the last minute, with its actual observed duration.
    pub cpu_busy_1m: Option<f64>,
    pub cpu_window_s: Option<f64>,
    /// Percent of the time in which everything waited for the disk.
    pub disk_wait: u64,
    pub mem_mb: u64,
    pub mem_free_mb: u64,
    pub disk_mb: u64,
    pub disk_free_mb: u64,
    pub budget_mb: u64,
    /// Jobs start for as long as the machine has room; the budget is only the most for one job.
    pub budget_auto: bool,
    pub jobs_mb: u64,
}

#[derive(Serialize)]
pub struct Overview {
    #[serde(rename = "box")]
    pub machine: Machine,
    /// Oldest first.
    pub jobs: Vec<Job>,
}

pub fn overview(host: &Host) -> Result<Overview> {
    Ok(parse_overview(&host.ctl(&["overview"])?))
}

fn parse_overview(text: &str) -> Overview {
    let (head, rows) = text.split_once("\n\n").unwrap_or((text, ""));
    let mut phases = crate::phases::parse(rows);
    let mut jobs: Vec<Job> = rows.lines().filter_map(Job::parse).collect();
    for job in &mut jobs {
        job.phases = phases.remove(&job.id).unwrap_or_default();
    }
    let mut m = Machine::default();
    let mut uploads = std::collections::BTreeMap::new();
    for (key, value) in head.lines().filter_map(|l| l.split_once(' ')) {
        let n = value.parse().unwrap_or(0);
        match key {
            "upload" => {
                if let Some((id, state)) = value.split_once(' ')
                    && !id.is_empty()
                    && id.bytes().all(|c| c.is_ascii_hexdigit() || c == b'-')
                    && matches!(state, "receiving" | "interrupted" | "unknown" | "received")
                {
                    uploads.insert(
                        id.to_string(),
                        UploadReceipt {
                            id: id.into(),
                            state: state.into(),
                        },
                    );
                }
            }
            "worker" => {
                if let Some(worker) = Worker::parse(value) {
                    m.workers.push(worker);
                }
            }
            "name" => m.name = value.into(),
            "now" => m.now = n,
            "threads" => m.threads = n,
            "load" => m.load = value.parse().unwrap_or(0.0),
            "cpu_busy" => m.cpu_busy = value.parse().ok(),
            "cpu_busy_1m" => m.cpu_busy_1m = value.parse::<f64>().ok().filter(|v| v.is_finite() && *v >= 0.0),
            "cpu_window_s" => m.cpu_window_s = value.parse::<f64>().ok().filter(|v| (1.0..=60.01).contains(v)),
            "disk_wait" => m.disk_wait = value.parse().unwrap_or(0),
            "mem_mb" => m.mem_mb = n,
            "mem_free_mb" => m.mem_free_mb = n,
            "disk_mb" => m.disk_mb = n,
            "disk_free_mb" => m.disk_free_mb = n,
            "budget_mb" => m.budget_mb = n,
            "budget_auto" => m.budget_auto = n == 1,
            _ => {}
        }
    }
    m.uploads = uploads.into_values().collect();
    if m.cpu_busy_1m.is_none() || m.cpu_window_s.is_none() || m.cpu_busy_1m.is_some_and(|v| v > m.threads as f64) {
        m.cpu_busy_1m = None;
        m.cpu_window_s = None;
    }
    for w in &mut m.workers {
        if w.name == "local" {
            w.cpu_busy_1m = m.cpu_busy_1m;
            w.cpu_window_s = m.cpu_window_s;
        }
        if !w.online
            || w.cpu_busy_1m.is_none()
            || w.cpu_window_s.is_none()
            || w.cpu_busy_1m.is_some_and(|v| v > w.threads as f64)
        {
            w.cpu_busy_1m = None;
            w.cpu_window_s = None;
        }
        for j in jobs
            .iter()
            .filter(|j| j.state == "running" && j.worker.as_deref().unwrap_or("local") == w.name)
        {
            w.jobs_mb += j.mem_mb;
            w.jobs_cpu += j.cpu;
        }
    }
    m.jobs_mb = jobs
        .iter()
        .filter(|j| j.state == "running" && j.worker.as_deref().unwrap_or("local") == "local")
        .map(|j| j.mem_mb)
        .sum();
    Overview { machine: m, jobs }
}

pub struct Status {
    pub id: String,
    pub state: String,
    pub exit: Option<i32>,
}

pub fn status(host: &Host, id: &str) -> Result<Status> {
    let line = host.ctl(&["status", id])?;
    let mut f = line.trim_end().split('\t').map(String::from);
    match (f.next(), f.next(), f.next()) {
        (Some(id), Some(state), Some(exit)) => Ok(Status {
            id,
            state,
            exit: exit.parse().ok(),
        }),
        _ => bail!("the box gave an answer that makes no sense: {line:?}"),
    }
}

#[derive(Debug, PartialEq, Serialize)]
pub struct ResultFile {
    pub path: String,
    pub bytes: u64,
}

/// The files that the job's --out brought back to the box's results folder (at most 1000).
pub fn result_files(host: &Host, id: &str) -> Result<Vec<ResultFile>> {
    let text = host.ctl(&["files", id])?;
    let file = |l: &str| {
        l.split_once('\t').and_then(|(b, p)| {
            Some(ResultFile {
                path: p.into(),
                bytes: b.parse().ok()?,
            })
        })
    };
    Ok(text.lines().filter_map(file).collect())
}

/// Ids are used in file names and patterns on the box.
pub fn check_id(id: &str) -> Result<()> {
    let ok = !id.is_empty()
        && id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-');
    ensure!(ok, "'{id}' is not a job id");
    Ok(())
}

pub fn check_out(path: &str) -> Result<()> {
    let ok = !path.is_empty()
        && Path::new(path)
            .components()
            .all(|c| matches!(c, Component::Normal(_) | Component::CurDir));
    ensure!(ok && !path.contains('\n'), "'{path}' must be a path inside the folder");
    Ok(())
}

fn cache_path(c: &str) -> Result<String> {
    ensure!(
        !c.is_empty() && !c.contains(':') && !c.split('/').any(|p| p == ".."),
        "'{c}' is not a usable cache folder"
    );
    let path = if c.starts_with('/') {
        c.to_string()
    } else {
        format!("/work/{}", c.trim_start_matches("./"))
    };
    let path = path.trim_end_matches('/').to_string();
    ensure!(
        !path.is_empty() && path != "/work" && path != "/work/.",
        "the whole folder can't be a cache"
    );
    Ok(path)
}

/// The name of a cache's folder on the box.
fn cache_key(path: &str) -> String {
    let safe: String = path
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .collect();
    // A hash of the path keeps two paths apart that read the same once cleaned.
    format!("{}-{:08x}", safe.trim_matches('_'), box_names::hash(path) as u32)
}

/// Where a cache is among the project's caches. A job from a folder has its own for what is made from that folder.
fn cache_place(path: &str, origin: &Origin) -> String {
    if !origin.folder.is_empty() && box_names::is_per_folder(path) {
        let folder = box_names::build_folder(&origin.sender, &origin.folder);
        format!("{folder}/{}", cache_key(path))
    } else {
        cache_key(path)
    }
}

fn new_id(folder: bool) -> String {
    use std::hash::{BuildHasher, Hasher, RandomState};
    let random = RandomState::new().build_hasher().finish();
    let time = jiff::Timestamp::now().strftime("%Y%m%d-%H%M%S");
    if folder {
        format!("{time}-{random:016x}")
    } else {
        format!("{time}-{:04x}", random as u16)
    }
}

fn env_file<'a>(vars: impl Iterator<Item = &'a String>) -> Result<String> {
    let mut out = String::new();
    for v in vars {
        let (key, value) = match v.split_once('=') {
            Some((k, val)) => (k, val.to_string()),
            None => (
                v.as_str(),
                std::env::var(v).with_context(|| format!("--env {v}: it is not set here"))?,
            ),
        };
        let ok = !key.is_empty() && key.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_');
        ensure!(ok, "'{key}' is not a variable name");
        ensure!(
            !value.contains(['\n', '\r']),
            "the value of {key} has a line break, which can't be sent"
        );
        out.push_str(&format!("{key}={value}\n"));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_folder_ids_are_disjoint_from_legacy_sender_ids() {
        let folder = new_id(true);
        let legacy = new_id(false);
        assert_eq!(folder.rsplit_once('-').unwrap().1.len(), 16);
        assert_eq!(legacy.rsplit_once('-').unwrap().1.len(), 4);
        assert!(check_id(&folder).is_ok() && check_id(&legacy).is_ok());
    }

    #[test]
    fn unadmitted_uploads_are_separate_from_jobs_and_reservations() {
        let o = parse_overview(
            "name box\nupload 20270101-120000-000000000000abcd receiving\nupload 20270101-120001-000000000000abcd interrupted\nupload 20270101-120002-000000000000abcd receiving\nupload 20270101-120002-000000000000abcd received\nupload bad/path receiving\nupload 20270101-120003-000000000000abcd fabricated\n\n",
        );
        assert_eq!(o.machine.uploads.len(), 3);
        assert_eq!(o.machine.uploads[0].state, "receiving");
        assert_eq!(o.machine.uploads[1].state, "interrupted");
        assert_eq!(o.machine.uploads[2].state, "received");
        assert!(o.jobs.is_empty());
        assert_eq!(o.machine.jobs_mb, 0);
        let old = parse_overview("name legacy\n\n");
        assert!(old.machine.uploads.is_empty());
    }

    #[test]
    fn rolling_cpu_status_is_optional_and_not_load_or_reservations() {
        let o = parse_overview(
            "name box\nthreads 32\nload 80\ncpu_busy_1m 16.25\ncpu_window_s 60\nworker local online linux x86_64 32 1024 4096\nworker other online linux x86_64 8 1024 4096 3.125 20\nworker missing online linux x86_64 4 1024 4096\nworker stale offline linux x86_64 4 1024 4096 3 60\n\n",
        );
        assert_eq!(o.machine.cpu_busy_1m, Some(16.25));
        assert_eq!(o.machine.cpu_window_s, Some(60.0));
        assert_eq!(o.machine.workers[0].cpu_busy_1m, Some(16.25));
        assert_eq!(o.machine.workers[1].cpu_busy_1m, Some(3.125));
        assert_eq!(o.machine.workers[1].cpu_window_s, Some(20.0));
        assert_eq!(o.machine.workers[2].cpu_busy_1m, None);
        assert_eq!(o.machine.workers[3].cpu_busy_1m, None);
        let older = parse_overview("threads 32\nload 80\ncpu_busy 6.1\n\n");
        assert_eq!(older.machine.cpu_busy, Some(6.1));
        assert_eq!(older.machine.cpu_busy_1m, None);
    }

    #[test]
    fn results_must_be_inside_the_folder() {
        assert!(check_out("dist/app").is_ok());
        for bad in ["", "/etc", "../x", "a/../../b"] {
            assert!(check_out(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn cache_paths() {
        assert_eq!(cache_path("target/").unwrap(), "/work/target");
        assert_eq!(
            cache_path("/usr/local/cargo/registry").unwrap(),
            "/usr/local/cargo/registry"
        );
        for bad in ["", ".", "/", "/work", "a:b", "../x"] {
            assert!(cache_path(bad).is_err(), "{bad}");
        }
        assert_ne!(cache_key("/a/b"), cache_key("/a_b"));
    }

    #[test]
    fn env_values() {
        assert_eq!(env_file([&"A=b=c d".to_string()].into_iter()).unwrap(), "A=b=c d\n");
        assert!(env_file([&"A=x\ny".to_string()].into_iter()).is_err());
        assert!(env_file([&"A B=x".to_string()].into_iter()).is_err());
    }

    #[test]
    fn overview_of_the_box() {
        let o = parse_overview(
            "name box\nload 1.5\nbudget_mb 900\n\na\trunning\t\t5\t\t2\t300\t10\t60\t2\timg\tp\t\tlocal\tany\tany\tany\tPC\tC:\\a b\to/n\t\techo a\tb\nb\tfailed\t7\t5\t9\t1\t200\t10\t60\t1\timg\tp\t\tmini\tubuntu\tany\tmini\t\t\thttps://t@github.com/o/r.git\ttests\tx\n",
        );
        assert_eq!(
            (o.machine.name.as_str(), o.machine.load, o.machine.jobs_mb),
            ("box", 1.5, 300)
        );
        assert_eq!(
            (o.jobs[0].exit, o.jobs[0].started, o.jobs[0].priority.as_str()),
            (None, Some(5), "high")
        );
        assert_eq!(o.jobs[0].command, "echo a\tb");
        assert_eq!(
            (o.jobs[0].folder.as_str(), o.jobs[0].repository.as_str()),
            (r"C:\a b", "o/n")
        );
        assert_eq!((o.jobs[1].folder.as_str(), o.jobs[1].repository.as_str()), ("", "o/r"));
        assert_eq!((o.jobs[1].exit, o.jobs[1].ended), (Some(7), Some(9)));
        assert!(parse_overview("name box\n\n").jobs.is_empty());
    }

    #[test]
    fn selectors_merge_and_never_accept_an_address() {
        let config = Config::default()
            .with_project("os='Ubuntu'\narch='x86_64'\nworker='mini'")
            .unwrap();
        let options = || Options {
            command: vec!["true".into()],
            ..Options::default()
        };
        let spec = Spec::new(options(), &config).unwrap();
        assert_eq!((&*spec.os, &*spec.arch, &*spec.worker), ("ubuntu", "x86_64", "mini"));
        let spec = Spec::new(
            Options {
                os: Some("any".into()),
                ..options()
            },
            &config,
        )
        .unwrap();
        assert_eq!(spec.os, "any");
        for bad in ["", "-oProxyCommand", "user@host", "../host", "a\nb", "$(whoami)"] {
            assert!(
                Spec::new(
                    Options {
                        worker: Some(bad.into()),
                        ..options()
                    },
                    &config
                )
                .is_err()
            );
        }
    }

    #[test]
    fn reservations_do_not_reduce_the_coordinators_budget() {
        let o = parse_overview(
            "worker local online debian x86_64 8 1024 5000\nworker mini offline ubuntu aarch64 4 2048 9000\n\nid\trunning\t\t5\t\t1.5\t300\t10\t60\t2\timg\tp\t\tmini\tubuntu\tany\tany\t\t\t\t\techo\n",
        );
        assert_eq!(o.machine.jobs_mb, 0);
        let remote = &o.machine.workers[1];
        assert!(!remote.online);
        assert_eq!((remote.jobs_cpu, remote.jobs_mb), (1.5, 300));
        assert_eq!(o.jobs[0].worker.as_deref(), Some("mini"));
    }

    #[test]
    fn compression_requires_explicit_source_without_environment_or_git() {
        let options = || Options {
            command: vec!["true".into()],
            ..Options::default()
        };
        let plain = Spec::new(options(), &Config::default()).unwrap();
        assert!(!plain.compress_upload);
        let compressed = || Options {
            compress_upload: true,
            ..options()
        };
        assert!(Spec::new(compressed(), &Config::default()).unwrap().compress_upload);
        assert!(
            Spec::new(
                Options {
                    git: true,
                    ..compressed()
                },
                &Config::default()
            )
            .is_err()
        );
        assert!(
            Spec::new(
                Options {
                    env: vec!["BUILD_KEY=synthetic".into()],
                    ..compressed()
                },
                &Config::default()
            )
            .is_err()
        );
        let config = Config::default().with_project("env=['BUILD_KEY=synthetic']").unwrap();
        assert!(Spec::new(compressed(), &config).is_err());
    }

    #[test]
    fn a_job_needs_a_command() {
        let options = Options {
            command: vec![" ".into()],
            ..Options::default()
        };
        assert!(Spec::new(options, &Config::default()).is_err());
    }
}
