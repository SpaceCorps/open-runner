//! The username and password of the web page. Only a hash of the password is kept, in this computer's settings folder.

use std::io::{BufRead, IsTerminal, Write};
use std::path::PathBuf;

use anyhow::{Context, Result, anyhow, ensure};
use argon2::Argon2;
use argon2::password_hash::{PasswordHash, PasswordHasher, PasswordVerifier, SaltString};
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize)]
pub struct Login {
    username: String,
    password_hash: String,
}

impl Login {
    pub fn new(username: &str, password: &str) -> Result<Self> {
        ensure!(!username.trim().is_empty(), "the username is empty");
        ensure!(password.chars().count() >= 4, "the password needs 4 or more characters");
        let mut salt = [0u8; 16];
        getrandom::fill(&mut salt).map_err(|e| anyhow!("no random numbers: {e}"))?;
        let salt = SaltString::encode_b64(&salt).map_err(|e| anyhow!("{e}"))?;
        let hash = Argon2::default()
            .hash_password(password.as_bytes(), &salt)
            .map_err(|e| anyhow!("{e}"))?;
        Ok(Self {
            username: username.into(),
            password_hash: hash.to_string(),
        })
    }

    pub fn load() -> Result<Self> {
        let path = path()?;
        let text = std::fs::read_to_string(&path)
            .context("the web page has no login yet; set one with: open-runner set-login <username>")?;
        toml::from_str(&text).with_context(|| format!("{} is not right", path.display()))
    }

    pub fn save(&self) -> Result<PathBuf> {
        let path = path()?;
        let dir = path.parent().context("no settings folder")?;
        std::fs::create_dir_all(dir)?;
        // Written next to it first (a temporary file is readable by its owner only), so that it is never half there.
        let mut file = tempfile::NamedTempFile::new_in(dir)?;
        file.write_all(toml::to_string(self)?.as_bytes())?;
        file.persist(&path)?;
        Ok(path)
    }

    /// Changes with every "set-login", even to the same password, as the salt is new.
    pub fn mark(&self) -> String {
        crate::sessions::hash(&self.password_hash)
    }

    /// Checks the password even when the username is wrong, so that the time taken doesn't tell which it was.
    pub fn fits(&self, username: &str, password: &str) -> bool {
        let hash = PasswordHash::new(&self.password_hash);
        let right = hash.is_ok_and(|h| Argon2::default().verify_password(password.as_bytes(), &h).is_ok());
        right && self.username == username
    }
}

fn path() -> Result<PathBuf> {
    Ok(crate::config::folder()
        .context("there is no home folder for the settings")?
        .join("login.toml"))
}

/// Asks for a new password twice, or reads one line when the input is not a terminal.
pub fn ask_password() -> Result<String> {
    let stdin = std::io::stdin();
    if !stdin.is_terminal() {
        let mut line = String::new();
        stdin.lock().read_line(&mut line)?;
        return Ok(line.trim_end_matches(['\r', '\n']).into());
    }
    let first = rpassword::prompt_password("New password: ")?;
    ensure!(
        first == rpassword::prompt_password("Again: ")?,
        "those were two different passwords"
    );
    Ok(first)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_right_pair_fits() {
        let l = Login::new("ada", "correct horse").unwrap();
        assert!(l.fits("ada", "correct horse"));
        assert!(!l.fits("ada", "correct horsf") && !l.fits("bob", "correct horse"));
        assert!(!toml::to_string(&l).unwrap().contains("correct"));
        assert!(Login::new("ada", "abc").is_err() && Login::new("ada", "abcd").is_ok());
    }
}
