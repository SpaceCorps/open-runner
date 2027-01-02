//! The web page and its small API. It calls the same functions as the command line and keeps nothing of its own.
//!
//! Whoever is signed in can run commands on the box, so every call needs a session (see sessions.rs), in a cookie that
//! other sites can't send. Calls that change something also need a header of our own: a page on another port of the same machine counts
//! as the same site for the cookie, but can't add that header.

use std::collections::{BTreeSet, HashMap};
use std::fs::File;
use std::io::{Cursor, Read};
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::process::Child;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result, anyhow, ensure};
use ci_collect::Analyses;
use include_dir::{Dir, include_dir};
use serde::Deserialize;
use serde_json::json;
use tempfile::TempDir;
use tiny_http::{Header, Method, Request, Response, ResponseBox, Server, StatusCode};

use crate::actions::{self, Watcher};
use crate::cache;
use crate::config::{Config, parse_budget, parse_mb};
use crate::history;
use crate::jobs::{self, Options, Source, Spec, check_id, check_out};
use crate::login::Login;
use crate::origin::Origin;
use crate::prices::{self, Prices};
use crate::remote::{Host, ended};
use crate::repos;
use crate::runners;
use crate::sessions::{self, Sessions};
use crate::visible::Visible;

/// The built page. `vp build` in web/ makes it, and it is in the repository, so that cargo alone can build the program.
static PAGE: Dir = include_dir!("$CARGO_MANIFEST_DIR/web/dist");
const THREADS: usize = 16;
const MAX_JSON: u64 = 1 << 20;
/// How often the history is brought up to date without anyone looking: before the system log and the folders of old
/// jobs are gone.
const COLLECT: Duration = Duration::from_secs(60);

const LOCK: &str = "no thread panics with the lock";

struct App {
    host: Host,
    cookie: String,
    sessions: Sessions,
    /// Wrong passwords in a row, and when the last one came.
    misses: Mutex<(u32, Option<Instant>)>,
    /// Folders being sent by the page, by a random name. A forgotten one goes when 20 newer ones have come.
    uploads: Mutex<Vec<(String, Arc<TempDir>)>>,
    actions: Watcher,
    visible: Visible,
    prices: PathBuf,
    /// The repositories the history named when it was last collected. None until it has been.
    seen: Mutex<Option<Vec<String>>>,
    /// Why the last collection of the history failed, until one works.
    stale: Mutex<Option<String>>,
    analyses: Arc<Analyses>,
    /// The file of the API key and model for the analysis.
    ai: PathBuf,
}
/// The repositories the history names, each once. Without an owner it is only a project's name on the box.
fn repositories_of(records: &[history::Record]) -> Vec<String> {
    let named: BTreeSet<&String> = records
        .iter()
        .filter(|r| !r.owner.is_empty())
        .map(|r| &r.repository)
        .collect();
    named.into_iter().cloned().collect()
}

pub fn serve(host: Host, listen: SocketAddr) -> Result<()> {
    // Better to fail here than at the first sign-in.
    Login::load()?;
    let settings = crate::config::folder().context("there is no home folder for the settings")?;
    let server = Server::http(listen).map_err(|e| anyhow!("can't listen on {listen}: {e}"))?;
    let app = App {
        host,
        cookie: format!("open_runner_{}", listen.port()),
        sessions: Sessions::new(settings.join("sessions.toml")),
        misses: Mutex::default(),
        uploads: Mutex::default(),
        actions: Watcher::open_runs(),
        visible: Visible::default(),
        prices: settings.join("prices.toml"),
        seen: Mutex::default(),
        stale: Mutex::default(),
        analyses: Analyses::new(settings.join("ci-cache")),
        ai: settings.join("ai.json"),
    };
    println!("Open Runner for {}: http://{listen}/", app.host.name());
    std::thread::scope(|s| {
        s.spawn(|| {
            loop {
                // Only this thread collects. The pages show what it has saved, without waiting for it.
                match history::read(&app.host) {
                    Ok(records) => {
                        *app.seen.lock().expect(LOCK) = Some(repositories_of(&records));
                        *app.stale.lock().expect(LOCK) = None;
                        let sent = Prices::load(&app.prices).and_then(|p| crate::metrics::send(&records, p));
                        if let Err(e) = sent {
                            eprintln!("can't send the metrics: {e:#}");
                        }
                    }
                    Err(e) => {
                        eprintln!("can't bring the history up to date: {e:#}");
                        *app.stale.lock().expect(LOCK) = Some(format!("{e:#}"));
                    }
                }
                std::thread::sleep(COLLECT);
            }
        });
        for _ in 0..THREADS {
            s.spawn(|| {
                while let Ok(mut request) = server.recv() {
                    let response = app
                        .answer(&mut request)
                        .unwrap_or_else(|e| message(400, &format!("{e:#}")));
                    // The browser may have gone away meanwhile.
                    let _ = request.respond(response);
                }
            });
        }
    });
    Ok(())
}

impl App {
    fn answer(&self, r: &mut Request) -> Result<ResponseBox> {
        let url = r.url().to_string();
        let (path, query) = url.split_once('?').unwrap_or((&url, ""));
        let query: HashMap<String, String> = form_urlencoded::parse(query.as_bytes()).into_owned().collect();
        let parts: Vec<&str> = path.trim_matches('/').split('/').collect();
        let method = r.method().clone();

        if method == Method::Get && !path.starts_with("/api/") {
            return Ok(page(path));
        }
        if method != Method::Get && value(r, "X-Open-Runner").is_none() {
            return Ok(message(403, "the X-Open-Runner header is missing"));
        }
        if method == Method::Post && path == "/api/login" {
            return self.sign_in(body(r)?, https(r));
        }
        let Some((token, login)) = self.session(r)? else {
            return Ok(message(401, "sign in first"));
        };
        if let ["api", "jobs", id, ..] = parts[..] {
            check_id(id)?;
        }
        match (&method, &parts[..]) {
            (Method::Post, ["api", "logout"]) => {
                self.sessions.remove(&token)?;
                Ok(message(200, "signed out")
                    .with_header(header("Set-Cookie", &self.cookie("", 0, https(r))))
                    .boxed())
            }
            (Method::Get, ["api", "repos"]) => Ok(json(
                200,
                &json!({ "repos": repos::list(&self.host)?, "docker": repos::docker(&self.host)? }),
            )),
            (Method::Post, ["api", "repos"]) => {
                let new: NewRepo = body(r)?;
                let name = Some(new.name.trim()).filter(|n| !n.is_empty());
                let name = repos::add(&self.host, new.url.trim(), name, parse_mb(&new.disk)?)?;
                Ok(json(200, &json!({ "name": name })))
            }
            (Method::Post, ["api", "repos", name, "limit"]) => {
                repos::check_name(name)?;
                let disk: String = body(r)?;
                self.host.ctl(&["repo-set", name, &parse_mb(&disk)?.to_string()])?;
                Ok(message(200, "the limit is set"))
            }
            (Method::Post, ["api", "repos", name, action @ ("clean" | "remove")]) => {
                repos::check_name(name)?;
                Ok(message(200, self.host.ctl(&[&format!("repo-{action}"), name])?.trim()))
            }
            (Method::Post, ["api", "docker", "clean"]) => Ok(message(200, self.host.ctl(&["docker-clean"])?.trim())),
            (Method::Get, ["api", "cache"]) => Ok(json(200, &serde_json::to_value(cache::get(&self.host)?)?)),
            (Method::Post, ["api", "cache"]) => {
                let url: String = body(r)?;
                Ok(json(200, &serde_json::to_value(cache::set(&self.host, &url)?)?))
            }
            (Method::Get, ["api", "overview"]) => {
                let mut v = serde_json::to_value(jobs::overview(&self.host)?)?;
                v["host"] = self.host.name().into();
                // Extra: the page has to work without it.
                v["runners"] = serde_json::to_value(runners::read(&self.host).unwrap_or_default())?;
                let answer = json(200, &v);
                // The page asks for this all the time while it is open, so this is where a session in use is renewed.
                Ok(match self.sessions.renew(&token, &login, now()) {
                    Ok(true) => answer
                        .with_header(header("Set-Cookie", &self.cookie(&token, sessions::LASTS, https(r))))
                        .boxed(),
                    Ok(false) => answer,
                    Err(e) => {
                        eprintln!("can't renew a session: {e:#}");
                        answer
                    }
                })
            }
            (Method::Get, ["api", "costs"]) => Ok(json(
                200,
                &json!({
                    "jobs": history::saved(&self.host)?,
                    "collect_error": *self.stale.lock().expect(LOCK),
                    "prices": Prices::load(&self.prices)?,
                    "projects": projects::load(&self.projects())?,
                    "default": prices::DEFAULT,
                    "github": prices::GITHUB_LINUX,
                    "pricing_model_version": prices::VERSION,
                }),
            )),
            (Method::Post, ["api", "prices"]) => {
                body::<Prices>(r)?.save(&self.prices)?;
                Ok(message(200, "the price is set"))
            }
            (Method::Post, ["api", "projects"]) => {
                // The ones the page changed, and what they are to be.
                let (was, next) = body::<(Vec<projects::Project>, Vec<projects::Project>)>(r)?;
                projects::replace(&self.projects(), &was, &next)?;
                Ok(message(200, "the projects are saved"))
            }
            (Method::Get, ["api", "repositories"]) => self.repositories(),
            (Method::Get, ["api", "analytics"]) => self.analytics(query.get("days").map(String::as_str)),
            (Method::Get, ["api", "ai"]) => self.ai_settings(),
            (Method::Post, ["api", "ai"]) => {
                // What is wrong with the request is not said: it could quote the key.
                let new: NewAi = body(r).map_err(|_| anyhow!("the request is not right"))?;
                self.set_ai(&new)
            }
            (Method::Post, ["api", "analysis"]) => self.analyse(body(r)?),
            (Method::Get, ["api", "analysis"]) => {
                let repository = query.get("repository").context("which repository?")?;
                let job = query.get("job").context("which job?")?;
                Ok(json(200, &serde_json::to_value(self.analyses.get(repository, job))?))
            }
            (Method::Get, ["api", "tasks", machine]) => {
                ensure!(jobs::project_name(machine) == *machine, "'{machine}' is not a machine");
                let mut args = vec!["tasks", machine];
                if query.get("ports").is_some_and(|p| p == "1") {
                    args.push("ports");
                }
                // The machine compresses it, as a reading of a busy one is large.
                Ok(Response::from_data(self.host.ctl_bytes(&args)?)
                    .with_header(header("Content-Type", "application/json"))
                    .with_header(header("Content-Encoding", "gzip"))
                    .with_header(header("Cache-Control", "no-store"))
                    .boxed())
            }
            (Method::Post, ["api", "tasks", machine, "end"]) => {
                ensure!(jobs::project_name(machine) == *machine, "'{machine}' is not a machine");
                self.end_tasks(machine, &body(r)?)
            }
            // The GitHub jobs that wait for this box.
            (Method::Get, ["api", "actions"]) => {
                let mut report = self.actions.report()?;
                // Reading the runners reads the system log, so only when there is something to sort out.
                if report.jobs.iter().any(|j| j.state == "queued") {
                    report.jobs = actions::waiting_for(report.jobs, &runners::read(&self.host)?);
                } else {
                    report.jobs.clear();
                }
                Ok(json(200, &serde_json::to_value(report)?))
            }
            (Method::Post, ["api", "uploads"]) => {
                let id = random()?;
                let mut uploads = self.uploads.lock().expect(LOCK);
                if uploads.len() >= 20 {
                    uploads.remove(0);
                }
                uploads.push((id.clone(), Arc::new(TempDir::new()?)));
                Ok(json(200, &json!({ "id": id })))
            }
            (Method::Put, ["api", "uploads", id]) => {
                let folder = self.upload(id)?;
                save(folder.path(), query.get("path").context("which file?")?, r.as_reader())?;
                Ok(json(200, &json!({})))
            }
            (Method::Post, ["api", "jobs"]) => {
                let new: NewJob = body(r)?;
                ensure!(
                    new.options.env.iter().all(|v| v.contains('=')),
                    "write variables as KEY=VALUE"
                );
                if let Some(name) = &new.repo {
                    let reference = Some(new.reference.trim()).filter(|r| !r.is_empty()).unwrap_or("HEAD");
                    let (commit, settings) = repos::resolve(&self.host, name, reference)?;
                    let spec = Spec::new(new.options, &Config::user()?.with_project(&settings)?)?;
                    let source = Source::Commit(&commit);
                    let (id, _) = jobs::submit(&self.host, &spec, &source, name, &Origin::web_page())?;
                    return Ok(json(200, &json!({ "id": id })));
                }
                let folder = match &new.upload {
                    Some(id) => self.upload(id)?,
                    None => Arc::new(TempDir::new()?),
                };
                let spec = Spec::new(new.options, &Config::load(folder.path())?)?;
                let source = Source::Folder(folder.path());
                let (id, _) = jobs::submit(
                    &self.host,
                    &spec,
                    &source,
                    &jobs::project_name(&new.project),
                    &Origin::web_page(),
                )?;
                self.uploads
                    .lock()
                    .expect(LOCK)
                    .retain(|(u, _)| Some(u) != new.upload.as_ref());
                Ok(json(200, &json!({ "id": id })))
            }
            (Method::Post, ["api", "jobs", id, "cancel"]) => Ok(message(200, self.host.ctl(&["cancel", id])?.trim())),
            (Method::Get, ["api", "jobs", id, "log"]) => {
                let from: i64 = query.get("from").map_or(Ok(-1), |f| f.parse())?;
                let out = self.host.ctl_bytes(&["tail", id, &from.to_string()])?;
                let line = out.iter().position(|b| *b == b'\n').context("the box sent no log")?;
                let start = String::from_utf8_lossy(&out[..line]).into_owned();
                Ok(Response::from_data(&out[line + 1..])
                    .with_header(header("Content-Type", "application/octet-stream"))
                    .with_header(header("X-Log-Start", &start))
                    .boxed())
            }
            (Method::Get, ["api", "jobs", id, "files"]) => Ok(json(200, &json!(jobs::result_files(&self.host, id)?))),
            (Method::Get, ["api", "jobs", id, "file"]) => {
                let path = query.get("path").context("which file?")?;
                check_out(path)?;
                self.download(&["read", id, path], path.rsplit('/').next().unwrap_or(path))
            }
            (Method::Get, ["api", "jobs", id, "results.tar"]) => self.download(&["results", id], &format!("{id}.tar")),
            (Method::Post, ["api", "clean"]) => {
                self.host.ctl(&["clean"])?;
                Ok(message(200, "removed the jobs that had ended"))
            }
            (Method::Post, ["api", "budget"]) => {
                let memory: String = body(r)?;
                self.host.ctl(&["budget", &parse_budget(&memory)?])?;
                Ok(message(200, "the budget is set"))
            }
            _ => Ok(message(404, "there is nothing here")),
        }
    }

    /// Ends processes of a machine. Who may be ended is decided there: see remote/end.sh. Each one is logged.
    fn end_tasks(&self, machine: &str, request: &task_end::Request) -> Result<ResponseBox> {
        let mut args = vec!["task-end".to_string(), machine.to_string()];
        args.extend(request.args());
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        let action = request.action.word();
        let log = |what: &str| {
            eprintln!(
                "end task: {} machine={machine} action={action} {what}",
                jiff::Timestamp::now()
            );
        };
        let out = self.host.ctl(&args).inspect_err(|e| {
            for p in &request.processes {
                log(&format!("pid={} outcome=unknown: {e:#}", p.pid));
            }
        })?;
        let install = "cargo install --locked --force --git https://github.com/SpaceCorps/RustTaskManager rtm-cli";
        let why = match task_end::reply(request, &out) {
            task_end::Reply::Ended(ended) => {
                for one in &ended {
                    let message = one.message.as_deref().unwrap_or_default();
                    log(&format!(
                        "pid={} name={:?} outcome={:?} {message}",
                        one.process.pid, one.name, one.outcome
                    ));
                }
                return Ok(json(200, &task_end::answer(&ended)));
            }
            task_end::Reply::Missing(host) => format!("rtm is not installed on {host}. Run there: {install}"),
            task_end::Reply::Outdated(host) => {
                format!("rtm on {host} is too old to end processes. Run there: {install}")
            }
        };
        for p in &request.processes {
            log(&format!("pid={} outcome=not-tried: {why}", p.pid));
        }
        Ok(message(409, &why))
    }

    /// Every repository that is known of, and the projects to sort them into. A place that can't be read is named
    /// among the errors, and the others still count.
    fn repositories(&self) -> Result<ResponseBox> {
        let mut errors = Vec::new();
        let github = self.visible.list();
        if let Some(e) = github.error {
            errors.push(format!("GitHub: {e}"));
        }
        // What was last collected needs no connection to the box. The saved history stands in until there is that.
        let seen = self.seen.lock().expect(LOCK).clone();
        let seen = seen.unwrap_or_else(|| match history::saved(&self.host) {
            Ok(records) => repositories_of(&records),
            Err(e) => {
                errors.push(format!("Job history: {e:#}"));
                Vec::new()
            }
        });
        let settings = Config::user().unwrap_or_else(|e| {
            errors.push(format!("Settings: {e:#}"));
            Config::default()
        });
        // Read last: the above takes a while, in which they may be changed.
        let projects = projects::load(&self.projects())?;
        // GitHub comes first, as its spelling of a name is the right one.
        let names = known_repositories::merge(
            (github.names.iter())
                .chain(&seen)
                .chain(&settings.actions)
                .chain(projects.iter().flat_map(|p| &p.repositories))
                .map(String::as_str),
        );
        Ok(json(
            200,
            &json!({ "repositories": names, "projects": projects, "errors": errors }),
        ))
    }

    /// Where the time of the GitHub jobs in the saved history went.
    fn analytics(&self, days: Option<&str>) -> Result<ResponseBox> {
        let days: u64 = days.map_or(Ok(7), str::parse).context("days is a number")?;
        ensure!((1..=3650).contains(&days), "days is from 1 to 3650");
        let records = history::saved(&self.host)?;
        let runs = records.iter().filter(|r| r.kind == "github").map(|r| ci_timings::Run {
            repository: &r.repository,
            job: &r.title,
            ended: r.ended,
            seconds: r.ended.saturating_sub(r.started),
            failed: r.state == "failed",
        });
        let jobs = ci_timings::aggregate(runs, now().saturating_sub(days * 86400));
        Ok(json(200, &json!({ "days": days, "jobs": jobs })))
    }

    fn ai_settings(&self) -> Result<ResponseBox> {
        let settings = ai_settings::load(&self.ai)?;
        Ok(json(
            200,
            &json!({
                "configured": !settings.key.is_empty(),
                "model": chosen(&settings),
                "key_hint": settings.hint(),
                "models": ci_advisor::MODELS,
            }),
        ))
    }

    fn set_ai(&self, new: &NewAi) -> Result<ResponseBox> {
        if new.remove {
            ai_settings::remove(&self.ai)?;
        } else {
            ensure!(
                ci_advisor::MODELS.contains(&new.model.as_str()),
                "that model is not offered"
            );
            ai_settings::save(&self.ai, new.key.as_deref(), &new.model)?;
        }
        self.ai_settings()
    }

    /// Starts the analysis of a job of a listed repository.
    fn analyse(&self, new: NewAnalysis) -> Result<ResponseBox> {
        // Only the listed ones, in the list's own spelling: the name becomes part of addresses.
        let repository = Config::user()?
            .actions
            .into_iter()
            .find(|r| r.eq_ignore_ascii_case(&new.repository))
            .context("that repository is not listed under actions in the settings")?;
        actions::check_repo(&repository)?;
        ensure!(
            !new.job.is_empty() && new.job.len() <= 300 && !new.job.chars().any(char::is_control),
            "that is not a job"
        );
        let ask: Option<ci_collect::Ask> = if new.ai {
            let settings = ai_settings::load(&self.ai)?;
            ensure!(!settings.key.is_empty(), "set an API key for the AI first");
            let url = anthropic_call::url(std::env::var("OPEN_RUNNER_AI_URL").ok().as_deref())?;
            Some(Box::new(move |input: &ci_advisor::Input| {
                let model = chosen(&settings);
                let body = ci_advisor::request(model, input).to_string();
                let headers = ci_advisor::headers(model);
                let (status, answer) =
                    anthropic_call::post(&url, &settings.key, &headers, &body).map_err(|e| format!("{e:#}"))?;
                ci_advisor::answer(model, status, &answer)
            }))
        } else {
            None
        };
        let github = github_fetch::Client::new(actions::token()?);
        Ok(match self.analyses.start(github, &repository, &new.job, ask) {
            Ok(report) => json(200, &serde_json::to_value(report)?),
            Err(ci_collect::Busy) => message(409, "another analysis is running, try again when it is done"),
        })
    }

    /// Next to the prices.
    fn projects(&self) -> PathBuf {
        self.prices.with_file_name("projects.toml")
    }

    /// After five wrong passwords in a row, one more may be tried every 10 seconds.
    fn sign_in(&self, given: Credentials, https: bool) -> Result<ResponseBox> {
        // The lock is held on purpose: passwords are tried one at a time.
        let mut misses = self.misses.lock().expect(LOCK);
        if misses.0 >= 5 && misses.1.is_some_and(|t| t.elapsed() < Duration::from_secs(10)) {
            return Ok(message(429, "too many wrong passwords, wait 10 seconds"));
        }
        // Read each time, so that "set-login" takes effect at once.
        let login = Login::load()?;
        if !login.fits(&given.username, &given.password) {
            *misses = (misses.0 + 1, Some(Instant::now()));
            return Ok(message(401, "wrong username or password"));
        }
        *misses = (0, None);
        let token = random()?;
        self.sessions.add(&token, &login.mark(), now())?;
        Ok(message(200, "signed in")
            .with_header(header("Set-Cookie", &self.cookie(&token, sessions::LASTS, https)))
            .boxed())
    }

    /// The token of the request's session and the mark of the login, when it has one that still holds.
    fn session(&self, r: &Request) -> Result<Option<(String, String)>> {
        let Some(cookies) = value(r, "Cookie") else {
            return Ok(None);
        };
        let mut given = cookies
            .split(';')
            .filter_map(|c| c.trim().split_once('='))
            .filter(|(k, _)| *k == self.cookie)
            .peekable();
        if given.peek().is_none() {
            return Ok(None);
        }
        let login = Login::load()?.mark();
        let token = given.find(|(_, v)| self.sessions.holds(v, &login, now()));
        Ok(token.map(|(_, v)| (v.to_string(), login)))
    }

    /// Scripts can't read it and other sites can't send it. An age of 0 takes it away.
    fn cookie(&self, token: &str, age: u64, https: bool) -> String {
        let secure = if https { "; Secure" } else { "" };
        format!(
            "{}={token}; HttpOnly; SameSite=Strict; Path=/; Max-Age={age}{secure}",
            self.cookie
        )
    }

    fn upload(&self, id: &str) -> Result<Arc<TempDir>> {
        let uploads = self.uploads.lock().expect(LOCK);
        uploads
            .iter()
            .find(|(u, _)| u == id)
            .map(|(_, dir)| dir.clone())
            .context("that upload is gone, send it again")
    }

    fn download(&self, args: &[&str], name: &str) -> Result<ResponseBox> {
        let mut child = self.host.ctl_stream(args)?;
        let mut out = child.stdout.take().expect("stdout is piped");
        // Wait for the first bytes, so that a refusal is an error and not an empty file.
        let mut first = vec![0; 64 * 1024];
        let n = out.read(&mut first)?;
        first.truncate(n);
        if n == 0 {
            ended(child.wait()?).context("could not read that from the box")?;
        }
        let name: String = name
            .chars()
            .map(|c| {
                if c.is_ascii_graphic() && !"\"\\".contains(c) {
                    c
                } else {
                    '_'
                }
            })
            .collect();
        let headers = vec![
            header("Content-Type", "application/octet-stream"),
            header("Content-Disposition", &format!("attachment; filename=\"{name}\"")),
            header("X-Content-Type-Options", "nosniff"),
        ];
        let reader = Cursor::new(first).chain(Output { out, child });
        Ok(Response::new(StatusCode(200), headers, reader, None, None).boxed())
    }
}

/// What a command on the box prints. An error at its end breaks the download off, so that half a file never looks whole.
struct Output {
    out: std::process::ChildStdout,
    child: Child,
}

impl Read for Output {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let n = self.out.read(buf)?;
        if n == 0 && !buf.is_empty() {
            ended(self.child.wait()?).map_err(std::io::Error::other)?;
        }
        Ok(n)
    }
}

impl Drop for Output {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[derive(Deserialize)]
struct Credentials {
    username: String,
    password: String,
}

#[derive(Deserialize)]
struct NewRepo {
    url: String,
    #[serde(default)]
    name: String,
    disk: String,
}

#[derive(Deserialize)]
struct NewAi {
    key: Option<String>,
    #[serde(default)]
    model: String,
    #[serde(default)]
    remove: bool,
}

#[derive(Deserialize)]
struct NewAnalysis {
    repository: String,
    job: String,
    ai: bool,
}

/// The chosen model, or the default when none is, or it is no longer offered.
fn chosen(settings: &ai_settings::Settings) -> &str {
    let offered = ci_advisor::MODELS.contains(&settings.model.as_str());
    if offered {
        &settings.model
    } else {
        ci_advisor::DEFAULT_MODEL
    }
}

/// A job on a repository of the box, on an upload, or on nothing.
#[derive(Deserialize)]
struct NewJob {
    repo: Option<String>,
    #[serde(default, rename = "ref")]
    reference: String,
    upload: Option<String>,
    #[serde(default)]
    project: String,
    options: Options,
}

/// The components set styles on elements, so those are allowed; scripts come from our own files only.
const CSP: &str = "default-src 'none'; script-src 'self'; style-src 'self' 'unsafe-inline'; font-src 'self'; connect-src 'self'; \
                   img-src 'self' data:; frame-src 'self'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'";
/// For the frame of the Task Manager only: it may compile WebAssembly, and our own page may show it.
const TASK_MANAGER_CSP: &str = "default-src 'none'; script-src 'self' 'wasm-unsafe-eval'; style-src 'self' 'unsafe-inline'; \
                                connect-src 'self'; img-src 'self' data:; base-uri 'none'; form-action 'none'; \
                                frame-ancestors 'self'";

fn page(path: &str) -> ResponseBox {
    let name = if path == "/" {
        "index.html"
    } else {
        path.trim_start_matches('/')
    };
    let Some(file) = PAGE.get_file(name) else {
        return message(404, "there is nothing here");
    };
    // WebAssembly is kept compressed, and the browser unpacks it.
    let packed = name.ends_with(".wasm.gz");
    let kind = match name.rsplit('.').next() {
        _ if packed => "application/wasm",
        Some("html") => "text/html; charset=utf-8",
        Some("js") => "text/javascript",
        Some("css") => "text/css",
        Some("svg") => "image/svg+xml",
        Some("woff2") => "font/woff2",
        _ => "application/octet-stream",
    };
    let csp = if name == "taskmanager/index.html" {
        TASK_MANAGER_CSP
    } else {
        CSP
    };
    // The build puts a hash of the contents in the names under assets/.
    let cache = if name.starts_with("assets/") {
        "max-age=31536000, immutable"
    } else {
        "no-cache"
    };
    let mut response = Response::from_data(file.contents())
        .with_header(header("Content-Type", kind))
        .with_header(header("Content-Security-Policy", csp))
        .with_header(header("X-Content-Type-Options", "nosniff"))
        .with_header(header("Cache-Control", cache));
    if packed {
        response.add_header(header("Content-Encoding", "gzip"));
    }
    response.boxed()
}

fn save(folder: &Path, path: &str, mut from: impl Read) -> Result<()> {
    check_out(path)?;
    ensure!(
        !path.split('/').any(|p| p.eq_ignore_ascii_case(".git")),
        ".git can't be sent from the page"
    );
    let to = folder.join(path);
    std::fs::create_dir_all(to.parent().context("not a file")?)?;
    std::io::copy(&mut from, &mut File::create(to)?)?;
    Ok(())
}

fn body<T: serde::de::DeserializeOwned>(r: &mut Request) -> Result<T> {
    let mut text = String::new();
    r.as_reader().take(MAX_JSON).read_to_string(&mut text)?;
    serde_json::from_str(&text).context("the request is not right")
}

fn value<'a>(r: &'a Request, name: &str) -> Option<&'a str> {
    r.headers()
        .iter()
        .find(|h| h.field.as_str().as_str().eq_ignore_ascii_case(name))
        .map(|h| h.value.as_str())
}

/// The server itself speaks plain http; a proxy in front that speaks https says so in this header.
fn https(r: &Request) -> bool {
    value(r, "X-Forwarded-Proto").is_some_and(|p| p.eq_ignore_ascii_case("https"))
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

fn random() -> Result<String> {
    let mut bytes = [0u8; 16];
    getrandom::fill(&mut bytes).map_err(|e| anyhow!("no random numbers: {e}"))?;
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}

fn header(name: &str, value: &str) -> Header {
    Header::from_bytes(name, value).expect("our headers are plain text")
}

fn json(status: u16, v: &serde_json::Value) -> ResponseBox {
    Response::from_string(v.to_string())
        .with_status_code(status)
        .with_header(header("Content-Type", "application/json"))
        .with_header(header("Cache-Control", "no-store"))
        .boxed()
}

fn message(status: u16, text: &str) -> ResponseBox {
    json(status, &json!({ "message": text }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_upload_stays_in_its_folder() {
        let dir = TempDir::new().unwrap();
        save(dir.path(), "a/b.txt", &b"x"[..]).unwrap();
        assert_eq!(std::fs::read(dir.path().join("a/b.txt")).unwrap(), b"x");
        for bad in ["../x", "/etc/x", "a/../../x", "", ".git/config", "sub/.GIT/hooks/x"] {
            assert!(save(dir.path(), bad, &b"x"[..]).is_err(), "{bad}");
        }
    }

    #[test]
    fn tokens() {
        assert_ne!(random().unwrap(), random().unwrap());
    }
}
