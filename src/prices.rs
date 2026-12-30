//! The price that "Costs" counts with, as set in the web page: what a minute of a runner costs and how many CPUs that
//! runner has. It is kept in prices.toml in the settings folder.

use std::path::Path;

use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};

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

/// The price until another is saved: 1.5 times GitHub's, for a machine whose threads are faster than those of its
/// runners. See the README for how that factor was chosen.
pub const DEFAULT: Prices = Prices {
    per_minute: 0.009,
    vcpus: 2.0,
};

/// Heads a saved file. A file without it that holds GitHub's price is from when that was the default: it was not chosen.
const CHOSEN: &str = "# chosen on the Costs page\n";

impl Prices {
    fn check(self) -> Result<Self> {
        ensure!(
            self.per_minute.is_finite() && self.per_minute >= 0.0 && self.vcpus.is_finite() && self.vcpus > 0.0,
            "a price is 0 or more, for more than 0 CPUs"
        );
        Ok(self)
    }

    /// The default until a price has been saved.
    pub fn load(path: &Path) -> Result<Self> {
        match std::fs::read_to_string(path) {
            Ok(text) => {
                let saved = toml::from_str::<Self>(&text)
                    .with_context(|| format!("{} is not right", path.display()))?
                    .check()?;
                let old_default = saved == GITHUB_LINUX && !text.starts_with(CHOSEN);
                Ok(if old_default { DEFAULT } else { saved })
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(DEFAULT),
            Err(e) => Err(e).with_context(|| format!("can't read {}", path.display())),
        }
    }

    pub fn save(self, path: &Path) -> Result<()> {
        self.check()?;
        std::fs::create_dir_all(path.parent().context("not a file")?)?;
        std::fs::write(path, format!("{CHOSEN}{}", toml::to_string(&self)?))
            .with_context(|| format!("can't write {}", path.display()))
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
        let mine = Prices {
            per_minute: 0.01,
            vcpus: 4.0,
        };
        mine.save(&path).unwrap();
        assert_eq!(Prices::load(&path).unwrap(), mine);
        std::fs::write(&path, "per_minute = 0.006\nvcpus = 2.0\n").unwrap();
        assert_eq!(Prices::load(&path).unwrap(), DEFAULT);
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
