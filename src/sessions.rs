//! Who is signed in on the web page. It is kept in the settings folder, so that a restart or an update of the server
//! signs nobody out. The browser has a random token; the file has only its hash, and only its owner can read it.

use std::io::Write;
use std::path::PathBuf;
use std::sync::Mutex;

use anyhow::{Context, Result};
use blake2::{Blake2b512, Digest};
use serde::{Deserialize, Serialize};

/// How long a session lasts, in seconds, from the last time it was renewed.
pub const LASTS: u64 = 90 * DAY;
const DAY: u64 = 24 * 60 * 60;
/// The ones used longest ago make room for new ones.
const MOST: usize = 100;

pub fn hash(secret: &str) -> String {
    Blake2b512::digest(secret.as_bytes())
        .iter()
        .take(32)
        .map(|b| format!("{b:02x}"))
        .collect()
}

#[derive(Serialize, Deserialize)]
struct Session {
    token_hash: String,
    /// The mark of the login it was made with: after "set-login" no old session fits.
    login: String,
    ends: u64,
}

impl Session {
    fn is(&self, token_hash: &str, login: &str, now: u64) -> bool {
        self.token_hash == token_hash && self.login == login && self.ends > now
    }
}

#[derive(Default, Serialize, Deserialize)]
struct Kept {
    #[serde(default)]
    session: Vec<Session>,
}

pub struct Sessions {
    file: PathBuf,
    /// Held while the file is changed.
    changing: Mutex<()>,
}

impl Sessions {
    pub fn new(file: PathBuf) -> Self {
        Self {
            file,
            changing: Mutex::default(),
        }
    }

    /// A file that is missing or damaged means that nobody is signed in.
    fn read(&self) -> Kept {
        let text = std::fs::read_to_string(&self.file).unwrap_or_default();
        toml::from_str(&text).unwrap_or_default()
    }

    fn write(&self, kept: &Kept) -> Result<()> {
        let dir = self.file.parent().context("no settings folder")?;
        std::fs::create_dir_all(dir)?;
        // A temporary file is readable by its owner only, and takes the place of the old one in one step.
        let mut file = tempfile::NamedTempFile::new_in(dir)?;
        file.write_all(toml::to_string(kept)?.as_bytes())?;
        file.persist(&self.file)?;
        Ok(())
    }

    pub fn add(&self, token: &str, login: &str, now: u64) -> Result<()> {
        let _changing = self.changing.lock().expect("no thread panics with the lock");
        let mut kept = self.read();
        kept.session.retain(|s| s.login == login && s.ends > now);
        kept.session.sort_by_key(|s| s.ends);
        let over = (kept.session.len() + 1).saturating_sub(MOST);
        kept.session.drain(..over);
        kept.session.push(Session {
            token_hash: hash(token),
            login: login.into(),
            ends: now + LASTS,
        });
        self.write(&kept)
    }

    pub fn holds(&self, token: &str, login: &str, now: u64) -> bool {
        let token = hash(token);
        self.read().session.iter().any(|s| s.is(&token, login, now))
    }

    /// Gives a session in use its full time again, at most once a day. True when it did, so that the cookie follows.
    pub fn renew(&self, token: &str, login: &str, now: u64) -> Result<bool> {
        let _changing = self.changing.lock().expect("no thread panics with the lock");
        let token = hash(token);
        let mut kept = self.read();
        let Some(session) = kept.session.iter_mut().find(|s| s.is(&token, login, now)) else {
            return Ok(false);
        };
        if session.ends + DAY > now + LASTS {
            return Ok(false);
        }
        session.ends = now + LASTS;
        self.write(&kept)?;
        Ok(true)
    }

    pub fn remove(&self, token: &str) -> Result<()> {
        let _changing = self.changing.lock().expect("no thread panics with the lock");
        let token = hash(token);
        let mut kept = self.read();
        kept.session.retain(|s| s.token_hash != token);
        self.write(&kept)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn in_folder() -> (tempfile::TempDir, Sessions) {
        let dir = tempfile::TempDir::new().unwrap();
        let sessions = Sessions::new(dir.path().join("sessions.toml"));
        (dir, sessions)
    }

    #[test]
    fn a_session_outlives_the_server_and_only_its_hash_is_kept() {
        let (dir, sessions) = in_folder();
        sessions.add("token", "login", 0).unwrap();
        let file = dir.path().join("sessions.toml");
        assert!(!std::fs::read_to_string(&file).unwrap().contains("\"token\""));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(&file).unwrap().permissions().mode() & 0o777, 0o600);
        }
        let again = Sessions::new(file);
        assert!(again.holds("token", "login", LASTS - 1));
        assert!(!again.holds("token", "login", LASTS), "it ends");
        assert!(!again.holds("other", "login", 1));
        assert!(!again.holds("token", "new login", 1));
        again.remove("token").unwrap();
        assert!(!sessions.holds("token", "login", 1));
    }

    #[test]
    fn use_renews_once_a_day() {
        let (_dir, sessions) = in_folder();
        sessions.add("token", "login", 0).unwrap();
        assert!(!sessions.renew("token", "login", DAY - 1).unwrap());
        assert!(sessions.renew("token", "login", DAY + 1).unwrap());
        assert!(sessions.holds("token", "login", LASTS + DAY));
        assert!(
            !sessions.renew("token", "login", 200 * DAY).unwrap(),
            "an ended one stays ended"
        );
    }

    #[test]
    fn the_oldest_make_room() {
        let (_dir, sessions) = in_folder();
        for i in 0..=MOST {
            sessions.add(&i.to_string(), "login", i as u64).unwrap();
        }
        assert_eq!(sessions.read().session.len(), MOST);
        assert!(!sessions.holds("0", "login", 200));
        assert!(sessions.holds("1", "login", 200) && sessions.holds(&MOST.to_string(), "login", 200));
    }
}
