//! The web page and its small API. It calls the same functions as the command line and keeps nothing of its own.
//!
//! Whoever is signed in can run commands on the box, so every call needs the token, as a cookie that other sites can't
//! send. Calls that change something also need a header of our own: a page on another port of the same machine counts
//! as the same site for the cookie, but can't add that header.

use std::collections::HashMap;
use std::fs::File;
use std::io::{Cursor, Read};
use std::net::SocketAddr;
use std::path::Path;
use std::process::Child;
use std::sync::{Arc, Mutex};

use anyhow::{Context, Result, anyhow, ensure};
use serde::Deserialize;
use serde_json::json;
use tempfile::TempDir;
use tiny_http::{Header, Method, Request, Response, ResponseBox, Server, StatusCode};

use crate::config::{Config, parse_mb};
use crate::jobs::{self, Options, Spec, check_id, check_out};
use crate::remote::{Host, ended};

const PAGE: &str = include_str!("../web/index.html");
const THREADS: usize = 16;
const MAX_JSON: u64 = 1 << 20;

struct App {
    host: Host,
    token: String,
    cookie: String,
    /// Folders being sent by the page, by a random name. A forgotten one goes when 20 newer ones have come.
    uploads: Mutex<Vec<(String, Arc<TempDir>)>>,
}

pub fn serve(host: Host, listen: SocketAddr, token: Option<String>) -> Result<()> {
    let token = match token {
        Some(t) => {
            ensure!(
                t.len() >= 16 && t.bytes().all(|b| b.is_ascii_alphanumeric()),
                "the token needs 16 or more letters and digits"
            );
            t
        }
        None => random()?,
    };
    let server = Server::http(listen).map_err(|e| anyhow!("can't listen on {listen}: {e}"))?;
    let app = App {
        host,
        cookie: format!("open_runner_{}", listen.port()),
        token,
        uploads: Mutex::default(),
    };
    println!("Open Runner for {}: http://{listen}/#{}", app.host.name(), app.token);
    std::thread::scope(|s| {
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

        if method == Method::Get && path == "/" {
            let csp = "default-src 'none'; script-src 'unsafe-inline'; style-src 'unsafe-inline'; connect-src 'self'; \
                       img-src data:; base-uri 'none'; form-action 'none'; frame-ancestors 'none'";
            return Ok(Response::from_string(PAGE)
                .with_header(header("Content-Type", "text/html; charset=utf-8"))
                .with_header(header("Content-Security-Policy", csp))
                .boxed());
        }
        if method != Method::Get && value(r, "X-Open-Runner").is_none() {
            return Ok(message(403, "the X-Open-Runner header is missing"));
        }
        if method == Method::Post && path == "/api/login" {
            let token: String = body(r)?;
            if !same(&token, &self.token) {
                std::thread::sleep(std::time::Duration::from_millis(500));
                return Ok(message(401, "that token is not right"));
            }
            let cookie = format!(
                "{}={}; HttpOnly; SameSite=Strict; Path=/; Max-Age=31536000",
                self.cookie, self.token
            );
            return Ok(message(200, "signed in")
                .with_header(header("Set-Cookie", &cookie))
                .boxed());
        }
        if !self.signed_in(r) {
            return Ok(message(401, "sign in first"));
        }
        if let ["api", "jobs", id, ..] = parts[..] {
            check_id(id)?;
        }
        match (&method, &parts[..]) {
            (Method::Get, ["api", "overview"]) => {
                let mut v = serde_json::to_value(jobs::overview(&self.host)?)?;
                v["host"] = self.host.name().into();
                Ok(json(200, &v))
            }
            (Method::Post, ["api", "uploads"]) => {
                let id = random()?;
                let mut uploads = self.uploads.lock().expect("no thread panics with the lock");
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
                let folder = match &new.upload {
                    Some(id) => self.upload(id)?,
                    None => Arc::new(TempDir::new()?),
                };
                ensure!(
                    new.options.env.iter().all(|v| v.contains('=')),
                    "write variables as KEY=VALUE"
                );
                let spec = Spec::new(new.options, &Config::load(folder.path())?)?;
                let (id, _) = jobs::submit(&self.host, &spec, folder.path(), &jobs::project_name(&new.project))?;
                self.uploads
                    .lock()
                    .expect("no thread panics with the lock")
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
                self.host.ctl(&["budget", &parse_mb(&memory)?.to_string()])?;
                Ok(message(200, "the budget is set"))
            }
            _ => Ok(message(404, "there is nothing here")),
        }
    }

    fn signed_in(&self, r: &Request) -> bool {
        value(r, "Cookie").is_some_and(|c| {
            c.split(';')
                .filter_map(|c| c.trim().split_once('='))
                .any(|(k, v)| k == self.cookie && same(v, &self.token))
        })
    }

    fn upload(&self, id: &str) -> Result<Arc<TempDir>> {
        let uploads = self.uploads.lock().expect("no thread panics with the lock");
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
struct NewJob {
    upload: Option<String>,
    #[serde(default)]
    project: String,
    options: Options,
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

/// Compares without telling by its time how much was right.
fn same(a: &str, b: &str) -> bool {
    a.len() == b.len() && a.bytes().zip(b.bytes()).fold(0, |d, (x, y)| d | (x ^ y)) == 0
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
        assert!(same("abc", "abc") && !same("abc", "abd") && !same("abc", "ab"));
        assert_ne!(random().unwrap(), random().unwrap());
    }
}
