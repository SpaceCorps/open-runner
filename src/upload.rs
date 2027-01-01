//! Sends a job, and the folder it works on if there is one, as one tar stream. What .gitignore names stays here, and so does .git unless asked for.

use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Instant;

use anyhow::{Context, Result, ensure};
use ignore::WalkBuilder;

use crate::remote::{Host, ended};

#[derive(Default)]
pub struct Sent {
    pub files: u64,
    /// Regular source payload bytes, before archive headers and SSH.
    pub bytes: u64,
    /// Actual uncompressed tar bytes written, including headers and metadata, not on-wire bytes.
    pub tar_bytes: u64,
    /// Client wall time including connection, file enumeration/packing and confirmed extraction.
    pub elapsed_ms: u64,
}

struct Counted<W> {
    inner: W,
    bytes: u64,
}
impl<W: Write> Write for Counted<W> {
    fn write(&mut self, data: &[u8]) -> std::io::Result<usize> {
        let n = self.inner.write(data)?;
        self.bytes = self.bytes.saturating_add(n as u64);
        Ok(n)
    }
    fn flush(&mut self) -> std::io::Result<()> {
        self.inner.flush()
    }
}

pub fn send(
    host: &Host,
    id: &str,
    folder: Option<&Path>,
    with_git: bool,
    compress: bool,
    extra: &[(&str, &str)],
) -> Result<Sent> {
    let started = Instant::now();
    let script = if folder.is_some() {
        receive_script(id)
    } else {
        // A repository job sends only its metadata here, not the checkout. Do not label it as
        // a source-upload receipt; its existing coordinator setup and dispatch phases apply.
        format!(
            "umask 077; d=\"$HOME/.open-runner/jobs/{id}\"; mkdir -p \"$d/work\" && tar -xf - -C \"$d\" && chmod 755 \"$d/work\""
        )
    };
    let mut child = host
        .upload_command(&script, compress)
        .stdin(Stdio::piped())
        .spawn()
        .context("could not start ssh")?;
    let packed = pack(
        BufWriter::with_capacity(1 << 20, child.stdin.take().expect("stdin is piped")),
        folder,
        with_git,
        extra,
    );
    // When the box refuses, writing fails as well: the box's own answer says more.
    ended(child.wait()?).context("could not send the folder")?;
    let mut sent = packed.context("could not send the folder")?;
    sent.elapsed_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
    Ok(sent)
}

fn receive_script(id: &str) -> String {
    // Host-local monotonic receipt: never compare clocks across machines. Missing or invalid
    // timing data must not prevent a successful extraction, or claim a completed phase.
    format!(
        r#"umask 077; d="$HOME/.open-runner/jobs/{id}";
start=$(awk '{{print int($1); exit}}' /proc/uptime 2>/dev/null) || start=;
mkdir -p "$d/work" && tar -xf - -C "$d" && chmod 755 "$d/work" || exit $?;
end=$(awk '{{print int($1); exit}}' /proc/uptime 2>/dev/null) || end=;
case "$start" in ''|*[!0-9]*) exit 0;; esac;
case "$end" in ''|*[!0-9]*) exit 0;; esac;
if [ "$end" -ge "$start" ]; then printf 'source_receive_s\t%s\n' "$((end - start))" >> "$d/phases" || :; fi"#
    )
}

fn pack(out: impl Write, folder: Option<&Path>, with_git: bool, extra: &[(&str, &str)]) -> Result<Sent> {
    let mut tar = tar::Builder::new(Counted { inner: out, bytes: 0 });
    tar.follow_symlinks(false);
    let mut sent = Sent::default();
    for (name, text) in extra {
        let mut h = tar::Header::new_gnu();
        h.set_size(text.len() as u64);
        h.set_mode(0o600);
        h.set_cksum();
        tar.append_data(&mut h, name, text.as_bytes())?;
    }
    if let Some(folder) = folder {
        for path in files(folder, with_git)? {
            let inside = path.strip_prefix(folder)?;
            let meta = path
                .symlink_metadata()
                .with_context(|| format!("{}", inside.display()))?;
            // Sockets and pipes can't be sent.
            if !(meta.is_file() || meta.is_dir() || meta.is_symlink()) {
                continue;
            }
            tar.append_path_with_name(&path, Path::new("work").join(inside))
                .with_context(|| format!("{}", inside.display()))?;
            if meta.is_file() {
                sent.files += 1;
                sent.bytes += meta.len();
            }
        }
    }
    let mut counted = tar.into_inner()?;
    counted.flush()?;
    sent.tar_bytes = counted.bytes;
    Ok(sent)
}

fn files(folder: &Path, with_git: bool) -> Result<Vec<PathBuf>> {
    let mut found = match git_files(folder) {
        Some(files) => files,
        None => walk(folder)?,
    };
    if with_git {
        let git = folder.join(".git");
        ensure!(
            git.is_dir(),
            "--git needs a folder with its own .git (a worktree has only a link to one)"
        );
        for entry in WalkBuilder::new(git).standard_filters(false).build() {
            found.push(entry?.into_path());
        }
    }
    Ok(found)
}

/// Asks git, which also knows the files that are tracked although .gitignore names them. None outside a repository.
fn git_files(folder: &Path) -> Option<Vec<PathBuf>> {
    let out = Command::new("git")
        .arg("-C")
        .arg(folder)
        .args([
            "ls-files",
            "-z",
            "--cached",
            "--others",
            "--exclude-standard",
            "--deduplicate",
        ])
        .stderr(Stdio::null())
        .output()
        .ok()
        .filter(|o| o.status.success())?;
    let mut found = Vec::new();
    for name in String::from_utf8(out.stdout).ok()?.split_terminator('\0') {
        let path = folder.join(name);
        // A tracked file may be deleted here. A folder is a submodule or a repository inside this one.
        match path.symlink_metadata() {
            Ok(m) if m.is_dir() => found.extend(walk(&path).ok()?),
            Ok(_) if !name.starts_with("open-runner-out/") => found.push(path),
            _ => {}
        }
    }
    Some(found)
}

fn walk(folder: &Path) -> Result<Vec<PathBuf>> {
    let walk = WalkBuilder::new(folder)
        .hidden(false)
        .require_git(false)
        .filter_entry(|e| {
            e.depth() == 0 || (e.file_name() != ".git" && !(e.depth() == 1 && e.file_name() == "open-runner-out"))
        })
        .build();
    let mut found = Vec::new();
    for entry in walk {
        let entry = entry?;
        if entry.depth() > 0 {
            found.push(entry.into_path());
        }
    }
    Ok(found)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(target_os = "linux")]
    #[test]
    fn completed_receipt_is_recorded_in_an_isolated_home() {
        let home = tempfile::tempdir().unwrap();
        let source = tempfile::tempdir().unwrap();
        std::fs::write(source.path().join("file.txt"), b"tiny source").unwrap();
        let mut bytes = Vec::new();
        pack(&mut bytes, Some(source.path()), false, &[("meta", "metadata")]).unwrap();
        let mut child = Command::new("sh")
            .args(["-c", &receive_script("fixture-job")])
            .env("HOME", home.path())
            .stdin(Stdio::piped())
            .spawn()
            .unwrap();
        child.stdin.take().unwrap().write_all(&bytes).unwrap();
        assert!(child.wait().unwrap().success());
        let job = home.path().join(".open-runner/jobs/fixture-job");
        assert_eq!(std::fs::read(job.join("work/file.txt")).unwrap(), b"tiny source");
        let phase = std::fs::read_to_string(job.join("phases")).unwrap();
        assert!(
            phase
                .strip_prefix("source_receive_s\t")
                .unwrap()
                .trim()
                .parse::<u64>()
                .is_ok()
        );
    }

    #[test]
    fn raw_tar_count_matches_actual_stream_without_changing_content() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("file.txt"), b"ordinary source").unwrap();
        let mut bytes = Vec::new();
        let sent = pack(&mut bytes, Some(dir.path()), false, &[("meta", "metadata")]).unwrap();
        assert_eq!(sent.files, 1);
        assert_eq!(sent.bytes, b"ordinary source".len() as u64);
        assert_eq!(sent.tar_bytes, bytes.len() as u64);
        assert!(sent.tar_bytes > sent.bytes);
        let names: Vec<_> = tar::Archive::new(&bytes[..])
            .entries()
            .unwrap()
            .map(|entry| entry.unwrap().path().unwrap().into_owned())
            .collect();
        assert_eq!(names, [PathBuf::from("meta"), PathBuf::from("work/file.txt")]);
    }

    #[test]
    fn ignored_files_and_git_stay_here() {
        let dir = tempfile::tempdir().unwrap();
        let write = |p: &str| {
            let p = dir.path().join(p);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, "x").unwrap();
        };
        for f in [
            "src/a.rs",
            ".cargo/config.toml",
            ".env",
            "target/big",
            ".git/config",
            "open-runner-out/1/x",
        ] {
            write(f);
        }
        std::fs::write(dir.path().join(".gitignore"), "target\n.env\n").unwrap();
        let names = |git| {
            let mut buf = Vec::new();
            pack(&mut buf, Some(dir.path()), git, &[("meta", "m")]).unwrap();
            let mut names: Vec<String> = tar::Archive::new(&buf[..])
                .entries()
                .unwrap()
                .map(|e| e.unwrap())
                .filter(|e| e.header().entry_type().is_file())
                .map(|e| e.path().unwrap().display().to_string())
                .collect();
            names.sort();
            names
        };
        assert_eq!(
            names(false),
            ["meta", "work/.cargo/config.toml", "work/.gitignore", "work/src/a.rs"]
        );
        assert!(names(true).contains(&"work/.git/config".to_string()));
    }

    #[test]
    fn tracked_files_are_sent_even_when_ignored() {
        let dir = tempfile::tempdir().unwrap();
        for f in ["kept.lock", "other.lock", "gone", "ÃƒÆ’Ã‚Â© new"] {
            std::fs::write(dir.path().join(f), "x").unwrap();
        }
        std::fs::write(dir.path().join(".gitignore"), "*.lock\n").unwrap();
        for args in [&["init", "-q"][..], &["add", "-f", "kept.lock", "gone"]] {
            assert!(
                Command::new("git")
                    .arg("-C")
                    .arg(dir.path())
                    .args(args)
                    .status()
                    .unwrap()
                    .success()
            );
        }
        std::fs::remove_file(dir.path().join("gone")).unwrap();
        let mut names: Vec<_> = files(dir.path(), false).unwrap();
        names.sort();
        assert_eq!(
            names,
            [".gitignore", "kept.lock", "ÃƒÆ’Ã‚Â© new"].map(|f| dir.path().join(f))
        );
    }
}
