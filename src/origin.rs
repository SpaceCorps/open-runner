//! Where a job was sent from: the computer, the folder, and the GitHub repository that folder belongs to. It is only
//! for people to read: what a job's caches and limits go by is its project's name.

use std::path::Path;
use std::process::{Command, Stdio};

#[derive(Debug, Default)]
pub struct Origin {
    /// The computer, or "web page".
    pub sender: String,
    /// The full path on that computer. Empty when the job was not sent from a folder.
    pub folder: String,
    /// "owner/name" on GitHub. Empty when the folder is in no repository that has a remote there.
    pub repository: String,
}

impl Origin {
    pub fn of_folder(sender: String, folder: &Path) -> Self {
        Self {
            sender: one_line(&sender),
            folder: one_line(&folder.to_string_lossy()),
            repository: repository(folder).unwrap_or_default(),
        }
    }

    /// A job from the web page: a browser does not tell where its files are.
    pub fn web_page() -> Self {
        Self {
            sender: "web page".into(),
            ..Self::default()
        }
    }
}

/// The box lists a job on one line with tabs between the fields, and a folder's name may hold either.
fn one_line(text: &str) -> String {
    text.replace(|c: char| c.is_control(), " ")
}

/// The GitHub repository of the remote "origin", or else of the first remote that is on GitHub. Git looks upwards, so a
/// folder inside a repository and a linked worktree have it too.
fn repository(folder: &Path) -> Option<String> {
    let git = |args: &[&str]| {
        let out = Command::new("git")
            .arg("-C")
            .arg(folder)
            .args(args)
            .stderr(Stdio::null())
            .output()
            .ok()
            .filter(|o| o.status.success())?;
        String::from_utf8(out.stdout).ok()
    };
    let mut remotes: Vec<String> = git(&["remote"])?.lines().map(String::from).collect();
    remotes.sort_by_key(|r| r != "origin");
    remotes
        .iter()
        .find_map(|r| github(git(&["remote", "get-url", "--", r])?.trim()))
}

/// "owner/name" from the address of a repository on GitHub. Whatever else the address holds, such as a token, is left
/// out.
pub fn github(url: &str) -> Option<String> {
    let (host, path) = match url.split_once("://") {
        Some(("https" | "http" | "ssh" | "git" | "git+ssh", rest)) => rest.split_once('/')?,
        Some(_) => return None,
        // The short form of ssh: user@host:path.
        None => url.split_once(':')?,
    };
    let host = host.rsplit('@').next()?.split(':').next()?.to_ascii_lowercase();
    if !matches!(host.as_str(), "github.com" | "www.github.com" | "ssh.github.com") {
        return None;
    }
    let path = path.trim_matches('/');
    slug(path.strip_suffix(".git").unwrap_or(path))
}

/// The text itself, if it reads as "owner/name".
pub fn slug(text: &str) -> Option<String> {
    let part = |p: &str| {
        !p.is_empty() && p != "." && p != ".." && p.chars().all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c))
    };
    let (owner, name) = text.split_once('/')?;
    (part(owner) && part(name)).then(|| text.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn github_addresses() {
        for url in [
            "https://github.com/Space-Corps/open.runner",
            "https://github.com/Space-Corps/open.runner.git",
            "https://user:token@github.com/Space-Corps/open.runner/",
            "git@github.com:Space-Corps/open.runner.git",
            "ssh://git@github.com/Space-Corps/open.runner.git",
            "ssh://git@ssh.github.com:443/Space-Corps/open.runner",
            "git://GitHub.com/Space-Corps/open.runner",
        ] {
            assert_eq!(github(url).as_deref(), Some("Space-Corps/open.runner"), "{url}");
        }
        for url in [
            "",
            "../other",
            "/srv/git/a/b.git",
            r"C:\git\a\b",
            "file:///github.com/a/b",
            "https://gitlab.com/a/b",
            "https://github.com.evil.example/a/b",
            "https://evil.example/github.com/a/b",
            "git@github.com:a",
            "https://github.com/a/b/c",
            "https://github.com/a/..",
            "https://github.com/a/$(id)",
        ] {
            assert_eq!(github(url), None, "{url}");
        }
    }

    #[test]
    fn a_folder_its_subfolders_and_its_worktrees_know_the_repository() {
        let dir = tempfile::tempdir().unwrap();
        let repo = dir.path().join("re po");
        std::fs::create_dir_all(repo.join("a/b")).unwrap();
        let git = |args: &[&str]| {
            let config = [
                "-c",
                "user.name=t",
                "-c",
                "user.email=t@t",
                "-c",
                "commit.gpgsign=false",
            ];
            let ran = Command::new("git")
                .arg("-C")
                .arg(&repo)
                .args(config)
                .args(args)
                .status();
            assert!(ran.unwrap().success(), "{args:?}");
        };
        git(&["init", "-q"]);
        assert_eq!(repository(&repo), None);
        git(&["remote", "add", "aaa", "https://github.com/other/fork"]);
        assert_eq!(repository(&repo).as_deref(), Some("other/fork"));
        git(&["remote", "add", "origin", "git@github.com:owner/name.git"]);
        git(&["commit", "-q", "--allow-empty", "-m", "c"]);
        git(&["worktree", "add", "-q", "../tree"]);
        for folder in [repo.clone(), repo.join("a/b"), dir.path().join("tree")] {
            assert_eq!(
                repository(&folder).as_deref(),
                Some("owner/name"),
                "{}",
                folder.display()
            );
        }
    }

    #[test]
    fn a_folder_name_stays_on_one_line() {
        let origin = Origin::of_folder("PC".into(), Path::new("/no such/a\nb\tc 'd' $(e)"));
        assert_eq!(origin.folder, "/no such/a b c 'd' $(e)");
        assert_eq!(origin.repository, "");
    }
}
