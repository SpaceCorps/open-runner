//! One request to the Anthropic Messages API, sent by curl. The key goes to curl through its standard input, so that
//! it is on no command line, in no file and in no message.

use std::io::{Read, Write};
use std::process::{Command, Stdio};

use anyhow::{Context, Result, bail, ensure};

const URL: &str = "https://api.anthropic.com/v1/messages";
/// A long answer takes minutes.
const SECONDS: &str = "900";
const MOST_ANSWER: u64 = 4 << 20;

/// Where to send. Tests may name a server of their own, but only one on this computer: the key goes with the request.
pub fn url(instead: Option<&str>) -> Result<String> {
    let Some(url) = instead.filter(|u| !u.is_empty()) else {
        return Ok(URL.into());
    };
    ensure!(
        local(url),
        "OPEN_RUNNER_AI_URL may only point at 127.0.0.1 or localhost"
    );
    Ok(url.into())
}

fn local(url: &str) -> bool {
    let Some(rest) = url.strip_prefix("http://") else {
        return false;
    };
    let address = rest.split('/').next().unwrap_or_default();
    let (host, port) = address.split_once(':').unwrap_or((address, "80"));
    matches!(host, "127.0.0.1" | "localhost")
        && port.parse::<u16>().is_ok()
        && url.bytes().all(|b| b.is_ascii_graphic() && !b"\"\\".contains(&b))
}

/// Returns the HTTP status and the body.
pub fn post(url: &str, key: &str, headers: &[(&str, &str)], body: &str) -> Result<(u16, String)> {
    ensure!(url == URL || local(url), "the key is not sent there");
    let plain = |t: &str| t.bytes().all(|b| (b' '..=b'~').contains(&b) && !b"\"\\".contains(&b));
    ensure!(
        !key.is_empty() && plain(key) && headers.iter().all(|(n, v)| plain(n) && plain(v)),
        "the API key is not right"
    );
    let mut file = tempfile::NamedTempFile::new()?;
    file.write_all(body.as_bytes())?;
    let mut settings = format!("header = \"x-api-key: {key}\"\nheader = \"content-type: application/json\"\n");
    for (name, value) in headers {
        settings += &format!("header = \"{name}: {value}\"\n");
    }
    settings += &format!("url = \"{url}\"\n");

    let mut command = Command::new("curl");
    // -q first: no settings file of the person's own, which might print the headers. No redirects are followed.
    command.args(["-q", "--silent", "--show-error", "--max-time", SECONDS]);
    if local(url) {
        command.args(["--noproxy", "*"]);
    }
    let mut curl = command
        .arg("--data-binary")
        .arg(format!("@{}", file.path().display()))
        .args(["--write-out", "\n%{http_code}", "--config", "-"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .context("can't run curl")?;
    curl.stdin
        .take()
        .context("curl has no input")?
        .write_all(settings.as_bytes())?;
    let mut out = Vec::new();
    curl.stdout
        .take()
        .context("curl has no output")?
        .take(MOST_ANSWER)
        .read_to_end(&mut out)?;
    let ended = curl.wait_with_output()?;
    if !ended.status.success() {
        bail!(
            "Anthropic was not reached: {}",
            String::from_utf8_lossy(&ended.stderr).trim()
        );
    }
    let text = String::from_utf8_lossy(&out);
    let (answer, status) = text.rsplit_once('\n').context("Anthropic sent nothing")?;
    let status = status.parse().context("Anthropic sent no status")?;
    Ok((status, answer.into()))
}
