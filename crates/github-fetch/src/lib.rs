//! What is read from GitHub for the analysis, by curl. Only reads. The token goes to curl through its standard input,
//! and only to the API itself: a log is kept elsewhere, and that address is asked without it.

use std::fmt;
use std::io::{BufRead, BufReader, Read, Write};
use std::process::{Child, Command, Stdio};

const API: &str = "https://api.github.com";
const MOST_TEXT: u64 = 16 << 20;

#[derive(Debug, PartialEq)]
pub enum Failure {
    RateLimit,
    /// The token is wrong or may not read this.
    Denied,
    NotFound,
    Other(String),
}

impl fmt::Display for Failure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::RateLimit => f.write_str("GitHub refused: too many calls were made (rate limit)"),
            Self::Denied => f.write_str("GitHub refused: the token may not read this"),
            Self::NotFound => f.write_str("not found on GitHub, or the token may not see it"),
            Self::Other(e) => f.write_str(e),
        }
    }
}

pub trait Github {
    /// The JSON that a path of the API answers with.
    fn json(&self, path: &str) -> Result<String, Failure>;
    /// A file of a repository as it is, from a "contents" path.
    fn file(&self, path: &str) -> Result<String, Failure>;
    /// Gives the lines of a job's log to `line`, from a ".../logs" path, at most `most` bytes of it. Returns whether
    /// there was more.
    fn log(&self, path: &str, most: u64, line: &mut dyn FnMut(&str)) -> Result<bool, Failure>;
}

pub struct Client {
    base: String,
    token: String,
}

impl Client {
    pub fn new(token: String) -> Self {
        Self::at(API.into(), token)
    }

    /// For tests: another address in place of GitHub's.
    pub fn at(base: String, token: String) -> Self {
        Self { base, token }
    }

    fn local(&self) -> bool {
        self.base.starts_with("http://127.0.0.1")
    }

    fn curl(&self) -> Command {
        let mut curl = Command::new("curl");
        // -q first: no settings file of the person's own, which might print the headers.
        curl.args(["-q", "--silent", "--show-error"]);
        if self.local() {
            curl.args(["--noproxy", "*"]);
        }
        curl.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
        curl
    }

    /// Asks the API, with the token. Returns the status, the body and where it redirects to.
    fn ask(&self, path: &str, accept: &str) -> Result<(u16, Vec<u8>, String), Failure> {
        // Both are written into curl's settings.
        if !quotable(path) || !quotable(&self.token) {
            return Err(Failure::Other("that can't be asked of GitHub".into()));
        }
        let settings = format!(
            "header = \"Authorization: Bearer {}\"\nheader = \"Accept: {accept}\"\n\
             header = \"User-Agent: open-runner\"\nurl = \"{}/{path}\"\n",
            self.token, self.base
        );
        let mut curl = self.curl();
        curl.args([
            "--max-time",
            "30",
            "--write-out",
            "\n%{http_code} %{redirect_url}",
            "--config",
            "-",
        ]);
        let mut child = start(curl, &settings)?;
        let mut out = Vec::new();
        let read = match child.stdout.take() {
            Some(stdout) => stdout.take(MOST_TEXT).read_to_end(&mut out),
            None => Ok(0),
        };
        let ended = child.wait_with_output().map_err(other)?;
        read.map_err(other)?;
        if !ended.status.success() {
            return Err(unreached(&ended.stderr));
        }
        let at = out.iter().rposition(|b| *b == b'\n');
        let at = at.ok_or_else(|| Failure::Other("GitHub sent nothing".into()))?;
        let tail = String::from_utf8_lossy(&out[at + 1..]).into_owned();
        out.truncate(at);
        let (status, to) = tail.split_once(' ').unwrap_or((&tail, ""));
        let status = status
            .parse()
            .map_err(|_| Failure::Other("GitHub sent no status".into()))?;
        Ok((status, out, to.trim().into()))
    }

    fn text(&self, path: &str, accept: &str) -> Result<String, Failure> {
        let (status, body, _) = self.ask(path, accept)?;
        match status {
            200 => Ok(String::from_utf8_lossy(&body).into_owned()),
            status => Err(failure(status, &body)),
        }
    }
}

fn quotable(text: &str) -> bool {
    text.bytes().all(|b| b.is_ascii_graphic() && !b"\"\\".contains(&b))
}

fn other(e: std::io::Error) -> Failure {
    Failure::Other(format!("GitHub could not be read: {e}"))
}

fn unreached(stderr: &[u8]) -> Failure {
    Failure::Other(format!(
        "GitHub was not reached: {}",
        String::from_utf8_lossy(stderr).trim()
    ))
}

fn failure(status: u16, body: &[u8]) -> Failure {
    let rate = String::from_utf8_lossy(body).contains("rate limit");
    match status {
        403 | 429 if rate => Failure::RateLimit,
        429 => Failure::RateLimit,
        401 | 403 => Failure::Denied,
        404 | 410 => Failure::NotFound,
        other => Failure::Other(format!("GitHub answered with error {other}")),
    }
}

fn start(mut curl: Command, settings: &str) -> Result<Child, Failure> {
    let mut child = curl
        .spawn()
        .map_err(|e| Failure::Other(format!("can't run curl: {e}")))?;
    if let Some(mut stdin) = child.stdin.take() {
        stdin.write_all(settings.as_bytes()).map_err(other)?;
    }
    Ok(child)
}

impl Github for Client {
    fn json(&self, path: &str) -> Result<String, Failure> {
        self.text(path, "application/vnd.github+json")
    }

    fn file(&self, path: &str) -> Result<String, Failure> {
        self.text(path, "application/vnd.github.raw+json")
    }

    fn log(&self, path: &str, most: u64, line: &mut dyn FnMut(&str)) -> Result<bool, Failure> {
        let (status, body, to) = self.ask(path, "application/vnd.github+json")?;
        if !(300..400).contains(&status) {
            return Err(failure(status, &body));
        }
        let safe = to.starts_with("https://") || (self.local() && to.starts_with("http://127.0.0.1"));
        if !safe || !quotable(&to) {
            return Err(Failure::Other("GitHub named no address for the log".into()));
        }
        // No token here. The address holds its own, short-lived right to read, so it stays off the command line too.
        let mut curl = self.curl();
        curl.args(["--fail", "--max-time", "300", "--config", "-"]);
        let mut child = start(curl, &format!("header = \"User-Agent: open-runner\"\nurl = \"{to}\"\n"))?;
        let mut out = match child.stdout.take() {
            Some(stdout) => BufReader::new(stdout.take(most)),
            None => return Err(Failure::Other("curl has no output".into())),
        };
        let mut read = 0;
        let mut bytes = Vec::new();
        loop {
            bytes.clear();
            let n = out.read_until(b'\n', &mut bytes).map_err(other)?;
            if n == 0 {
                break;
            }
            read += n as u64;
            line(String::from_utf8_lossy(&bytes).trim_end_matches(['\r', '\n']));
        }
        if read >= most {
            // Enough. The rest is not waited for.
            let _ = child.kill();
            let _ = child.wait();
            return Ok(true);
        }
        let ended = child.wait_with_output().map_err(other)?;
        if !ended.status.success() {
            return Err(Failure::Other("the log could not be downloaded".into()));
        }
        Ok(false)
    }
}
