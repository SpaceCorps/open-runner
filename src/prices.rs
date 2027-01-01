//! The price that "Costs" counts with, as set in the web page: what a minute of a runner costs and how many CPUs that
//! runner has. It is kept in prices.toml in the settings folder.

use std::path::Path;

use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};

pub const VERSION: u32 = obop_metrics::PRICE_MODEL_VERSION;

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Prices {
    /// US dollars.
    pub per_minute: f64,
    pub vcpus: f64,
}

/// GitHub's hosted Linux x64 runner with 2 CPUs, as listed on 2026-12-30 at
/// https://docs.github.com/en/billing/reference/actions-runner-pricing
pub const GITHUB_LINUX: Prices = Prices {
    per_minute: 0.006,
    vcpus: 2.0,
};

/// The provisional commercial reference rate until another is chosen: 2x GitHub. Not a guaranteed speedup.
pub const DEFAULT: Prices = Prices {
    per_minute: 0.012,
    vcpus: 2.0,
};

/// Heads a saved file. A file without it that holds GitHub's price is from when that was the default: it was not chosen.
const CHOSEN: &str = "# chosen on the Costs page\n";

// Keep the API payload compatible; version the on-disk rate separately.
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct SavedPrices {
    #[serde(default)]
    version: Option<u32>,
    per_minute: f64,
    vcpus: f64,
}

impl Prices {
    fn check(self) -> Result<Self> {
        ensure!(
            self.per_minute.is_finite()
                && self.per_minute >= 0.0
                && self.vcpus.is_finite()
                && self.vcpus > 0.0
                && (self.per_minute / self.vcpus / 60.0).is_finite(),
            "a price is 0 or more, for more than 0 CPUs"
        );
        Ok(self)
    }

    /// The default until a price has been saved.
    pub fn load(path: &Path) -> Result<Self> {
        match std::fs::read_to_string(path) {
            Ok(text) => {
                let config =
                    toml::from_str::<SavedPrices>(&text).with_context(|| format!("{} is not right", path.display()))?;
                ensure!(
                    config.version.is_none_or(|v| v == VERSION),
                    "unsupported price schema version"
                );
                let saved = Self {
                    per_minute: config.per_minute,
                    vcpus: config.vcpus,
                }
                .check()?;
                // Only the known automatic pre-choice GitHub default is migrated; preserve all explicit rates.
                let old_default =
                    config.version.is_none() && saved == GITHUB_LINUX && text.lines().next() != Some(CHOSEN.trim_end());
                Ok(if old_default { DEFAULT } else { saved })
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(DEFAULT),
            Err(e) => Err(e).with_context(|| format!("can't read {}", path.display())),
        }
    }

    pub fn save(self, path: &Path) -> Result<()> {
        self.check()?;
        std::fs::create_dir_all(path.parent().context("not a file")?)?;
        let config = SavedPrices {
            version: Some(VERSION),
            per_minute: self.per_minute,
            vcpus: self.vcpus,
        };
        let mut file = tempfile::NamedTempFile::new_in(path.parent().context("not a file")?)?;
        use std::io::Write;
        write!(file, "{CHOSEN}{}", toml::to_string(&config)?)?;
        file.persist(path)
            .with_context(|| format!("can't write {}", path.display()))?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prices_are_kept_and_checked() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("new/prices.toml");
        assert_eq!(Prices::load(&path).unwrap(), DEFAULT);
        assert_eq!(DEFAULT.per_minute, 2.0 * GITHUB_LINUX.per_minute);
        let mine = Prices {
            per_minute: 0.01,
            vcpus: 4.0,
        };
        mine.save(&path).unwrap();
        assert!(std::fs::read_to_string(&path).unwrap().contains("version = 2"));
        assert_eq!(Prices::load(&path).unwrap(), mine);
        std::fs::write(&path, "per_minute = 0.006\nvcpus = 2.0\n").unwrap();
        assert_eq!(Prices::load(&path).unwrap(), DEFAULT);
        std::fs::write(&path, "# chosen on the Costs page\nper_minute = 0.009\nvcpus = 2.0\n").unwrap();
        assert_eq!(Prices::load(&path).unwrap().per_minute, 0.009);
        std::fs::write(&path, "version = 99\nper_minute = 0.012\nvcpus = 2.0\n").unwrap();
        assert!(Prices::load(&path).is_err());
        GITHUB_LINUX.save(&path).unwrap();
        assert_eq!(Prices::load(&path).unwrap(), GITHUB_LINUX);
        assert!(Prices { vcpus: 0.0, ..mine }.save(&path).is_err());
        assert!(
            Prices {
                per_minute: f64::NAN,
                ..mine
            }
            .save(&path)
            .is_err()
        );
    }
}
