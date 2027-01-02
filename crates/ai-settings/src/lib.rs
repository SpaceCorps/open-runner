//! The API key and the model for the analysis, kept in one file that only its owner can read. The key is never given
//! out, except to the caller that sends it to the API.

use std::io::Write;
use std::path::Path;

use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Empty until one is given.
    pub key: String,
    /// Empty until one is chosen.
    pub model: String,
}

impl Settings {
    /// The last 4 characters of the key, or "" when there is none.
    pub fn hint(&self) -> &str {
        match self.key.len() {
            0..8 => "",
            n => self.key.get(n - 4..).unwrap_or_default(),
        }
    }
}

/// Empty settings until something has been saved.
pub fn load(path: &Path) -> Result<Settings> {
    match std::fs::read_to_string(path) {
        // The parser's own words could quote the file, and with it the key.
        Ok(text) => serde_json::from_str(&text)
            .ok()
            .with_context(|| format!("{} is not right", path.display())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Settings::default()),
        Err(e) => Err(e).with_context(|| format!("can't read {}", path.display())),
    }
}

/// Saves the model, and the key when one is given: without one, the saved key stays.
pub fn save(path: &Path, key: Option<&str>, model: &str) -> Result<()> {
    let mut settings = load(path)?;
    settings.model = model.into();
    if let Some(key) = key.map(str::trim).filter(|k| !k.is_empty()) {
        // It is written into curl's settings, so only the characters that keys have.
        ensure!(
            (8..=500).contains(&key.len()) && key.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_".contains(&b)),
            "that is not an API key"
        );
        settings.key = key.into();
    }
    let dir = path.parent().context("not a file")?;
    std::fs::create_dir_all(dir)?;
    // A new file of this kind is readable by its owner alone from the start.
    let mut new = tempfile::NamedTempFile::new_in(dir)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        new.as_file().set_permissions(std::fs::Permissions::from_mode(0o600))?;
    }
    new.write_all(serde_json::to_string(&settings)?.as_bytes())?;
    new.persist(path)
        .with_context(|| format!("can't write {}", path.display()))?;
    Ok(())
}

/// Forgets the key and the model.
pub fn remove(path: &Path) -> Result<()> {
    match std::fs::remove_file(path) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.into()),
        _ => Ok(()),
    }
}
