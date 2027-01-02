//! Open Runner: run commands on your own machine. A folder is sent over ssh, the command runs there in a container with
//! CPU, memory, disk and time limits, and its log and results come back. The machine ("the box") needs only ssh and Docker.

mod actions;
mod cache;
mod config;
mod history;
mod isolated;
mod jobs;
mod login;
mod metrics;
mod origin;
mod phases;
mod prices;
mod remote;
mod repos;
mod runners;
mod sessions;
mod upload;
mod visible;
mod web;

use std::net::SocketAddr;
use std::path::PathBuf;
use std::process::ExitCode;

use anyhow::{Context, Result, bail};
use clap::{Args, Parser, Subcommand};

use config::{Config, Priority, parse_budget, parse_mb};
use jobs::{Options, Source, Spec, check_id, check_out};
use remote::Host;

#[derive(Parser)]
#[command(version, about)]
struct Cli {
    /// The box as ssh knows it (user@host), or "local" for this machine
    #[arg(long, global = true, env = "OPEN_RUNNER_HOST")]
    host: Option<String>,
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Run a command on this folder, or on a repository on the box
    Run(Box<RunArgs>),
    /// Manage the coordinator's Linux Docker workers
    Worker {
        #[command(subcommand)]
        command: WorkerCommand,
    },
    /// Show or change a project's queue rank on this coordinator, including jobs already waiting
    ProjectPriority {
        /// Exact project key from "list --json"
        project: String,
        /// Omit to inspect. Set normal to remove an override
        #[arg(value_enum)]
        priority: Option<Priority>,
    },
    /// List the jobs on the box
    List {
        #[arg(long)]
        json: bool,
    },
    /// Show how busy the box is
    Status {
        #[arg(long)]
        json: bool,
    },
    /// Show a job's log
    Logs {
        /// A job id, a unique part of one, or "last"
        #[arg(default_value = "last")]
        id: String,
        /// Keep following until the job ends
        #[arg(short, long)]
        follow: bool,
    },
    /// Show GitHub Actions jobs of the repositories listed under "actions" in your settings
    Actions {
        #[arg(long)]
        json: bool,
    },
    /// Stop a job
    Cancel { id: String },
    /// List the result files of a job
    Files { id: String },
    /// Copy files out of a job into open-runner-out/<id>/ (all its results when no path is given)
    Fetch { id: String, paths: Vec<String> },
    /// Delete every job that has ended
    Clean {
        /// Delete Docker images that no container uses and build cache instead, both older than a week, whoever made them
        #[arg(long)]
        docker: bool,
    },
    /// Repositories on the box, and how much disk each may use
    Repo {
        #[command(subcommand)]
        command: RepoCommand,
    },
    /// The shared package cache: which one jobs use, and running one on this computer
    Cache {
        #[command(subcommand)]
        command: Option<CacheCommand>,
    },
    /// Send what ended jobs used to the Observability module of an obop instance, from the computer that runs "web"
    Metrics {
        #[command(subcommand)]
        command: Option<MetricsCommand>,
    },
    /// Show or set the memory all jobs together may use, for example 24G
    Budget { memory: Option<String> },
    /// Check that the box is ready
    Check,
    /// Operate a dedicated controller for disposable Studio workers
    IsolatedPool {
        /// Protected TOML with allowed worker identities, slot limits and credentials
        #[arg(long)]
        config: PathBuf,
        #[arg(long, default_value = "127.0.0.1:7886")]
        listen: SocketAddr,
    },
    /// Serve the web page
    Web {
        /// Address to listen on. Whoever can reach it and sign in can run commands on the box
        #[arg(long, default_value = "127.0.0.1:7878")]
        listen: SocketAddr,
    },
    /// Set the username and password of the web page (for the page served from this computer)
    SetLogin { username: String },
}

#[derive(Subcommand)]
enum MetricsCommand {
    /// Send to this source's collection address; its write key is asked for
    Use { url: String },
    /// Send nothing
    Off,
}

#[derive(Subcommand)]
enum CacheCommand {
    /// Run a cache on this computer, in Docker (on another one: run this command there)
    Start {
        /// Where the packages are kept (default: ~/.open-runner/package-cache)
        #[arg(long)]
        dir: Option<PathBuf>,
        /// The most it keeps
        #[arg(long, default_value = "50G")]
        size: String,
        /// Address to listen on; name one of a private network to keep others out
        #[arg(long, default_value = "0.0.0.0:7879")]
        listen: SocketAddr,
    },
    /// Stop the cache on this computer; its packages stay
    Stop,
    /// Make the box's jobs use the cache at this address, for example http://192.168.1.10:7879
    Use { url: String },
    /// Use no cache
    Off,
}

#[derive(Subcommand)]
enum RepoCommand {
    /// Add a repository, for "run --repo"
    Add {
        /// Its address, as the box can clone it
        url: String,
        /// A name for it (default: the last part of the address)
        #[arg(long)]
        name: Option<String>,
        /// The most disk it may use, with caches, jobs and everything else builds leave behind
        #[arg(long, default_value = "100G")]
        disk: String,
    },
    /// List repositories and folders that had jobs, with the disk they use
    List {
        #[arg(long)]
        json: bool,
    },
    /// Change how much disk one may use
    Set {
        name: String,
        #[arg(long)]
        disk: String,
    },
    /// Delete the caches and ended jobs of one
    Clean { name: String },
    /// Remove one from the box, with its caches and jobs
    Remove { name: String },
}

#[derive(Subcommand)]
enum WorkerCommand {
    /// Register a worker by its SSH address as seen from the coordinator
    Add {
        name: String,
        address: String,
        /// Total job memory on this worker (default 75% of RAM)
        #[arg(long)]
        budget: Option<String>,
    },
    /// Show workers and their current reservations
    List {
        #[arg(long)]
        json: bool,
    },
    /// Stop scheduling on an idle worker
    Remove { name: String },
}

#[derive(Args)]
struct RunArgs {
    /// Host Linux distribution (e.g. ubuntu), linux or any
    #[arg(long)]
    os: Option<String>,
    /// Host architecture as reported by uname -m, or any
    #[arg(long)]
    arch: Option<String>,
    /// Require a registered worker by name, local or any
    #[arg(long)]
    worker: Option<String>,
    /// Use this repository on the box (see "repo add") and not the folder you are in
    #[arg(long)]
    repo: Option<String>,
    /// Branch, tag or commit of the repository
    #[arg(long = "ref", default_value = "HEAD", requires = "repo")]
    reference: String,
    /// CPU threads the job may use
    #[arg(long)]
    cpu: Option<f64>,
    /// Memory limit, for example 16G
    #[arg(long)]
    mem: Option<String>,
    /// Disk limit for the job's folder, log and container (caches are not counted), for example 40G
    #[arg(long)]
    disk: Option<String>,
    /// Time limit, for example 90m or 2h
    #[arg(long)]
    timeout: Option<String>,
    /// Container image
    #[arg(long)]
    image: Option<String>,
    /// Who goes first when the box is busy
    #[arg(long, value_enum)]
    priority: Option<Priority>,
    /// File or folder to bring back when the job ends (repeatable)
    #[arg(long)]
    out: Vec<String>,
    /// Folder kept between this project's jobs, for example target (repeatable)
    #[arg(long)]
    cache: Vec<String>,
    /// Environment variable, KEY=VALUE, or KEY to pass on its value here (repeatable)
    #[arg(short, long)]
    env: Vec<String>,
    /// Queue the job even when more jobs wait than max_queued in your settings allows
    #[arg(long)]
    queue: bool,
    /// Keep the job's copy of the files after it ends, to "fetch" more than --out names
    #[arg(long)]
    keep_work: bool,
    /// Send .git as well
    #[arg(long, conflicts_with = "repo")]
    git: bool,
    /// Ask SSH to compress the folder upload (only for source without secrets)
    #[arg(long, conflicts_with_all = ["repo", "git", "env"])]
    compress_upload: bool,
    /// Start the job and return at once
    #[arg(short, long)]
    detach: bool,
    /// The command; a single quoted argument is run by sh
    #[arg(last = true, required = true)]
    command: Vec<String>,
}

fn main() -> ExitCode {
    match real_main() {
        Ok(code) => ExitCode::from(code),
        Err(e) => {
            eprintln!("open-runner: {e:#}");
            ExitCode::from(if e.is::<jobs::Refused>() { jobs::REFUSED } else { 125 })
        }
    }
}

fn real_main() -> Result<u8> {
    let cli = Cli::parse();
    if let Command::IsolatedPool { config, listen } = &cli.command {
        isolated::serve(config, *listen)?;
        return Ok(0);
    }
    if let Command::SetLogin { username } = &cli.command {
        let path = login::Login::new(username, &login::ask_password()?)?.save()?;
        println!(
            "The login is set, in {}. Whoever was signed in to the web page has to sign in again.",
            path.display()
        );
        return Ok(0);
    }
    // GitHub is asked from here, so no box is needed.
    if let Command::Actions { json } = cli.command {
        show_actions(json)?;
        return Ok(0);
    }
    // Metrics are set on the computer that runs the web page.
    if let Command::Metrics { command } = &cli.command {
        match command {
            Some(MetricsCommand::Use { url }) => metrics::connect(url)?,
            Some(MetricsCommand::Off) => metrics::off()?,
            None => metrics::show()?,
        }
        return Ok(0);
    }
    // A cache runs on the computer the command is typed on.
    match &cli.command {
        Command::Cache {
            command: Some(CacheCommand::Start { dir, size, listen }),
        } => {
            cache::start(dir.clone(), parse_mb(size)?, *listen)?;
            return Ok(0);
        }
        Command::Cache {
            command: Some(CacheCommand::Stop),
        } => {
            cache::stop()?;
            return Ok(0);
        }
        _ => {}
    }
    let config = Config::user()?;
    let host = Host::new(cli.host.as_deref().or(config.host.as_deref()).context(
        "no box is set: use --host user@box, OPEN_RUNNER_HOST, or host = \"user@box\" in ~/.config/open-runner/config.toml",
    )?)?;
    match cli.command {
        Command::Run(args) => return run(&host, config, *args),
        Command::Worker { command } => workers(&host, command)?,
        Command::ProjectPriority { project, priority } => {
            repos::check_name(&project)?;
            let setting = match priority {
                None => "show",
                Some(Priority::Low) => "low",
                Some(Priority::Normal) => "normal",
                Some(Priority::High) => "high",
            };
            host.ctl_inherit(&["project-priority", &project, setting])?;
        }
        Command::List { json } => list(&host, json)?,
        Command::Status { json } => status(&host, json)?,
        Command::Logs { id, follow } => {
            check_id(&id)?;
            if follow {
                return follow_job(&host, &id, &[]);
            }
            host.ctl_inherit(&["logs", &id])?;
        }
        Command::Cancel { id } => {
            check_id(&id)?;
            host.ctl_inherit(&["cancel", &id])?;
        }
        Command::Files { id } => {
            check_id(&id)?;
            for f in jobs::result_files(&host, &id)? {
                println!("{:>12}  {}", f.bytes, f.path);
            }
        }
        Command::Fetch { id, paths } => {
            check_id(&id)?;
            for p in &paths {
                check_out(p)?;
            }
            fetch(&host, &jobs::status(&host, &id)?.id, &paths)?;
        }
        Command::Clean { docker } => host.ctl_inherit(&[if docker { "docker-clean" } else { "clean" }])?,
        Command::Repo { command } => repo(&host, command)?,
        Command::Cache { command } => {
            let setting = match command {
                Some(CacheCommand::Use { url }) => cache::set(&host, &url)?,
                Some(CacheCommand::Off) => cache::set(&host, "")?,
                None => cache::get(&host)?,
                Some(CacheCommand::Start { .. } | CacheCommand::Stop) => {
                    unreachable!("handled before the box is needed")
                }
            };
            match (setting.url.as_str(), setting.answers) {
                ("", _) => println!("Jobs use no package cache."),
                (url, true) => println!("Jobs use the package cache at {url}; it answers."),
                (url, false) => println!(
                    "Jobs are to use the package cache at {url}, but it does not answer from the box. Until it does, they use the public registries."
                ),
            }
        }
        Command::Budget { memory } => {
            let mb = match memory {
                Some(m) => host.ctl(&["budget", &parse_budget(&m)?])?,
                None => host.ctl(&["budget"])?,
            };
            if jobs::overview(&host)?.machine.budget_auto {
                println!(
                    "Jobs start for as long as the machine has room. One job may use {} MB of memory.",
                    mb.trim()
                );
            } else {
                println!("Jobs may use {} MB of memory in total.", mb.trim());
            }
        }
        Command::Check => {
            host.ctl_inherit(&["check"]).context("the box is not ready")?;
            println!("The box is ready.");
        }
        Command::Web { listen } => web::serve(host, listen)?,
        Command::IsolatedPool { .. } | Command::SetLogin { .. } | Command::Actions { .. } | Command::Metrics { .. } => {
            unreachable!("handled before the box is needed")
        }
    }
    Ok(0)
}

fn workers(host: &Host, command: WorkerCommand) -> Result<()> {
    let check = |name: &str| -> Result<()> {
        repos::check_name(name)?;
        anyhow::ensure!(
            name.len() <= 64 && !matches!(name, "local" | "any"),
            "invalid or reserved worker name"
        );
        Ok(())
    };
    match command {
        WorkerCommand::Add { name, address, budget } => {
            check(&name)?;
            anyhow::ensure!(
                !address.is_empty()
                    && !address.starts_with('-')
                    && address
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b"@._-:".contains(&b)),
                "use an SSH alias or user@host"
            );
            let mb = budget.as_deref().map(parse_mb).transpose()?.unwrap_or(0);
            host.ctl_inherit(&["worker-add", &name, &address, &mb.to_string()])?;
        }
        WorkerCommand::Remove { name } => {
            check(&name)?;
            host.ctl_inherit(&["worker-remove", &name])?;
        }
        WorkerCommand::List { json } => {
            let pool = jobs::overview(host)?.machine.workers;
            if json {
                println!("{}", serde_json::to_string_pretty(&pool)?);
            } else {
                print_workers(&pool);
            }
        }
    }
    Ok(())
}

fn print_workers(pool: &[jobs::Worker]) {
    println!(
        "{:<16} {:<8} {:<14} {:<10} {:>12} {:>24} {:>18}",
        "WORKER", "STATE", "OS", "ARCH", "JOB CPU", "CPU AVG (threads/window)", "JOB MEMORY (MB)"
    );
    for w in pool {
        println!(
            "{:<16} {:<8} {:<14} {:<10} {:>12} {:>24} {:>18}",
            w.name,
            if w.online { "online" } else { "offline" },
            w.os,
            w.arch,
            format!("{}/{}", w.jobs_cpu, w.threads),
            match (w.cpu_busy_1m, w.cpu_window_s) {
                (Some(b), Some(s)) => format!("{b:.1}/{} ({s:.0}s)", w.threads),
                _ => "not measured".into(),
            },
            format!("{}/{}", w.jobs_mb, w.budget_mb)
        );
    }
}

fn run(host: &Host, user: Config, args: RunArgs) -> Result<u8> {
    // KEY alone means its value on this computer.
    let env = args.env.into_iter().map(|v| {
        if v.contains('=') {
            return Ok(v);
        }
        let value = std::env::var(&v).with_context(|| format!("--env {v}: it is not set here"))?;
        Ok(format!("{v}={value}"))
    });
    let options = Options {
        os: args.os,
        arch: args.arch,
        worker: args.worker,
        cpu: args.cpu,
        mem: args.mem,
        disk: args.disk,
        timeout: args.timeout,
        image: args.image,
        priority: args.priority,
        out: args.out,
        cache: args.cache,
        env: env.collect::<Result<_>>()?,
        git: args.git,
        compress_upload: args.compress_upload,
        keep_work: args.keep_work,
        command: args.command,
    };
    let cwd = std::env::current_dir()?;
    let (config, project, commit): (Config, String, String);
    let origin;
    let source = match &args.repo {
        Some(name) => {
            let (found, settings) = repos::resolve(host, name, &args.reference)?;
            config = user.with_project(&settings)?;
            project = name.clone();
            commit = found;
            // The folder we are in has nothing to do with a job on the box's repository.
            origin = origin::Origin {
                sender: jobs::this_computer(),
                ..Default::default()
            };
            Source::Commit(&commit)
        }
        None => {
            config = Config::load(&cwd)?;
            origin = origin::Origin::of_folder(jobs::this_computer(), &cwd);
            let folder = cwd.file_name().unwrap_or_default().to_string_lossy();
            project = jobs::folder_project(&origin.repository, &folder);
            Source::Folder(&cwd)
        }
    };
    let mut spec = Spec::new(options, &config)?;
    spec.max_queued = config.max_queued.filter(|_| !args.queue);
    let (id, sent) = jobs::submit(host, &spec, &source, &project, &origin)?;
    match source {
        Source::Commit(c) => eprintln!("open-runner: {id} ({project} at {})", &c[..10]),
        Source::Folder(_) => {
            eprintln!(
                "open-runner: {id} ({} files, {:.1} MB sent)",
                sent.files,
                sent.bytes as f64 / 1e6
            );
            eprintln!(
                "open-runner: upload {:.3}s ({:.1} MB raw tar, {}; not on-wire bytes)",
                sent.elapsed_ms as f64 / 1000.0,
                sent.tar_bytes as f64 / 1e6,
                if spec.compress_upload {
                    "SSH compression requested"
                } else {
                    "default transport"
                }
            )
        }
    }
    if args.detach {
        println!("{id}");
        return Ok(0);
    }
    follow_job(host, &id, &spec.outs)
}

fn follow_job(host: &Host, id: &str, outs: &[String]) -> Result<u8> {
    let shown = id.to_string();
    ctrlc::set_handler(move || {
        eprintln!("\nopen-runner: the job goes on without you.");
        eprintln!("  follow: open-runner logs -f {shown}\n  stop:   open-runner cancel {shown}");
        std::process::exit(130);
    })?;
    if let Err(e) = host.ctl_inherit(&["follow", id]) {
        eprintln!("open-runner: {e:#}");
    }
    let s = jobs::status(host, id).with_context(|| format!("lost sight of {id}; try: open-runner logs -f {id}"))?;
    if s.state == "lost" {
        bail!("{} was cut off, for example by a restart of the box", s.id);
    }
    let Some(code) = s.exit else {
        bail!(
            "{} is {} on the box; follow it with: open-runner logs -f {}",
            s.id,
            s.state,
            s.id
        );
    };
    if !outs.is_empty()
        && !matches!(s.state.as_str(), "cancelled" | "rejected")
        && let Err(e) = fetch(host, &s.id, outs)
    {
        // The job's own failure is the news then; a missing result of a job that worked is an error.
        if code == 0 {
            return Err(e);
        }
        eprintln!("open-runner: {e:#}");
    }
    if code == 0 {
        eprintln!("open-runner: done")
    } else {
        eprintln!("open-runner: {} (exit code {code})", s.state)
    }
    Ok(u8::try_from(code).unwrap_or(1))
}

fn list(host: &Host, json: bool) -> Result<()> {
    let o = jobs::overview(host)?;
    if json {
        println!("{}", serde_json::to_string_pretty(&o.jobs)?);
        return Ok(());
    }
    println!(
        "{:<21} {:<13} {:>4} {:>7} {:>5} {:>8}  {:<16} {:<20} COMMAND",
        "ID", "STATE", "EXIT", "TIME", "CPU", "MEMORY", "WORKER", "PROJECT"
    );
    for j in &o.jobs {
        let exit = j.exit.map_or("-".into(), |e| e.to_string());
        let time = j.started.map_or("-".into(), |s| {
            duration(j.ended.unwrap_or(o.machine.now).saturating_sub(s))
        });
        let phases = if j.phases.is_empty() {
            String::new()
        } else {
            format!(
                " [measured: {}]",
                j.phases
                    .iter()
                    .map(|(key, value)| format!("{}={}", key, duration(*value)))
                    .collect::<Vec<_>>()
                    .join(", ")
            )
        };
        println!(
            "{:<21} {:<13} {exit:>4} {time:>7} {:>5} {:>8}  {:<16} {:<20} {}{}",
            j.id,
            j.state,
            j.cpu,
            format!("{} MB", j.mem_mb),
            j.worker.as_deref().unwrap_or("-"),
            j.project,
            j.command,
            phases
        );
    }
    Ok(())
}

fn show_actions(json: bool) -> Result<()> {
    let report = actions::Watcher::default().report()?;
    if json {
        println!("{}", serde_json::to_string_pretty(&report)?);
        return Ok(());
    }
    if !report.configured {
        println!("No repositories are listed. Add actions = [\"owner/name\"] to ~/.config/open-runner/config.toml");
        return Ok(());
    }
    for e in &report.errors {
        eprintln!("open-runner: {e}");
    }
    println!(
        "{:<12} {:>7} {:>7}  {:<30} {:<20} {:<16} JOB",
        "STATE", "WAITED", "RAN", "REPOSITORY", "BRANCH", "RUNNER"
    );
    let time = |from: Option<i64>, to: i64| from.map_or("-".into(), |f| duration(u64::try_from(to - f).unwrap_or(0)));
    for r in &report.jobs {
        let waited = match r.started {
            Some(started) => time(r.created, started),
            None if !r.done => time(r.created, report.now),
            None => "-".into(),
        };
        let ran = time(r.started, r.ended.unwrap_or(report.now));
        let job = if r.job.is_empty() {
            r.workflow.clone()
        } else {
            format!("{} / {}", r.workflow, r.job)
        };
        println!(
            "{:<12} {waited:>7} {ran:>7}  {:<30} {:<20} {:<16} {job}",
            r.state, r.repo, r.branch, r.runner
        );
    }
    Ok(())
}

fn status(host: &Host, json: bool) -> Result<()> {
    let o = jobs::overview(host)?;
    let m = &o.machine;
    if json {
        println!("{}", serde_json::to_string_pretty(m)?);
        return Ok(());
    }
    for upload in &m.uploads {
        println!("Upload  {}: {} (not admitted)", upload.id, upload.state);
    }
    let count = |s: &str| o.jobs.iter().filter(|j| j.state == s).count();
    let gb = |mb: u64| mb as f64 / 1024.0;
    println!("{}: {} running, {} waiting", m.name, count("running"), count("queued"));
    match (m.cpu_busy_1m, m.cpu_window_s, m.cpu_busy) {
        (Some(busy), Some(window), _) => println!(
            "CPU     {busy:.1} of {} threads busy (avg {:.0}s{}), load {:.1}",
            m.threads,
            window,
            if window < 59.5 { ", warming up" } else { "" },
            m.load
        ),
        (_, _, Some(busy)) => println!(
            "CPU     {busy:.1} of {} threads busy (instant; older worker), load {:.1}",
            m.threads, m.load
        ),
        _ => println!(
            "CPU     1m average collecting samples; load {:.1} on {} threads",
            m.load, m.threads
        ),
    }
    println!("Memory  {:.1} of {:.1} GB free", gb(m.mem_free_mb), gb(m.mem_mb));
    if m.budget_auto {
        println!("Jobs    {:.1} GB of memory reserved, automatic budget", gb(m.jobs_mb));
    } else {
        println!(
            "Jobs    {:.1} of {:.1} GB of their memory budget given out",
            gb(m.jobs_mb),
            gb(m.budget_mb)
        );
    }
    if m.workers.len() > 1 {
        print_workers(&m.workers);
    }
    println!("Disk    {:.1} of {:.1} GB free", gb(m.disk_free_mb), gb(m.disk_mb));
    Ok(())
}

fn repo(host: &Host, command: RepoCommand) -> Result<()> {
    match command {
        RepoCommand::Add { url, name, disk } => {
            let limit = parse_mb(&disk)?;
            eprintln!("open-runner: cloning {url} on the box");
            let name = repos::add(host, &url, name.as_deref(), limit)?;
            println!("Added {name}. Run something on it with: open-runner run --repo {name} -- <command>");
            let given: u64 = repos::list(host)?.iter().map(|r| r.limit_mb).sum();
            let disk = jobs::overview(host)?.machine.disk_mb;
            if given > disk {
                eprintln!(
                    "open-runner: the limits now add up to {} GB, more than the {} GB the disk has",
                    given / 1024,
                    disk / 1024
                );
            }
        }
        RepoCommand::List { json } => {
            let all = repos::list(host)?;
            if json {
                println!("{}", serde_json::to_string_pretty(&all)?);
                return Ok(());
            }
            let gb = |mb: u64| format!("{:.1} GB", mb as f64 / 1024.0);
            println!(
                "{:<24} {:>9} {:>9} {:>9} {:>5}  ADDRESS",
                "NAME", "USED", "LIMIT", "CACHES", "JOBS"
            );
            for r in all {
                let url = if r.url.is_empty() { "(sent folders)" } else { &r.url };
                println!(
                    "{:<24} {:>9} {:>9} {:>9} {:>5}  {url}",
                    r.name,
                    gb(r.used_mb),
                    gb(r.limit_mb),
                    gb(r.cache_mb),
                    r.jobs
                );
            }
            for d in repos::docker(host)? {
                println!("Docker {}: {}, not in use: {}", d.kind.to_lowercase(), d.size, d.unused);
            }
        }
        RepoCommand::Set { name, disk } => {
            repos::check_name(&name)?;
            host.ctl_inherit(&["repo-set", &name, &parse_mb(&disk)?.to_string()])?;
        }
        RepoCommand::Clean { name } => {
            repos::check_name(&name)?;
            host.ctl_inherit(&["repo-clean", &name])?;
        }
        RepoCommand::Remove { name } => {
            repos::check_name(&name)?;
            host.ctl_inherit(&["repo-remove", &name])?;
        }
    }
    Ok(())
}

fn duration(s: u64) -> String {
    match s {
        0..60 => format!("{s}s"),
        60..3600 => format!("{}m{:02}s", s / 60, s % 60),
        _ => format!("{}h{:02}m", s / 3600, s / 60 % 60),
    }
}

fn fetch(host: &Host, id: &str, paths: &[String]) -> Result<()> {
    let to = PathBuf::from("open-runner-out").join(id);
    let mut args = if paths.is_empty() {
        vec!["results", id]
    } else {
        vec!["fetch", id]
    };
    args.extend(paths.iter().map(String::as_str));
    std::fs::create_dir_all(&to)?;
    host.ctl_untar(&args, &to).with_context(|| match paths {
        [] => "could not bring back the results".to_string(),
        _ => format!("could not bring back {}", paths.join(", ")),
    })?;
    eprintln!("open-runner: results are in {}", to.display());
    Ok(())
}
