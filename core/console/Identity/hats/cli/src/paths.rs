//! Every path profiles owns on the machine, resolved once and passed around.
//!
//! Layout (overridable in full with `PROFILES_HOME`):
//!
//! ```text
//! ~/.profiles/
//! ├── config.yaml    machine-local wizard answers: identity, features, profiles
//! ├── secrets.yaml   0600, values fetched from the secrets provider
//! ├── envelope.age   0600, provider credentials encrypted to the YubiKey
//! ├── identity.txt   age-plugin-yubikey identity stub (public)
//! └── backups/<ts>/  files a deleted profile owned, and replaced configs
//! ```

use std::path::{Path, PathBuf};

use anyhow::{Context, Result};

/// Resolved locations of everything under the profiles home directory.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProfilesPaths {
    pub root: PathBuf,
    pub config: PathBuf,
    pub secrets: PathBuf,
    pub envelope: PathBuf,
    pub identity: PathBuf,
    pub backups: PathBuf,
}

impl ProfilesPaths {
    /// Derive every path from a profiles home directory.
    pub fn with_root(root: impl Into<PathBuf>) -> Self {
        let root = root.into();
        Self {
            config: root.join("config.yaml"),
            secrets: root.join("secrets.yaml"),
            envelope: root.join("envelope.age"),
            identity: root.join("identity.txt"),
            backups: root.join("backups"),
            root,
        }
    }

    /// `--profiles-home`, else `$PROFILES_HOME`, else `~/.profiles`.
    ///
    /// The home directory itself is resolved through `directories`, which
    /// honours `$HOME` on unix, so tests can point a whole run at a tempdir.
    pub fn resolve(override_root: Option<&Path>) -> Result<Self> {
        if let Some(root) = override_root {
            return Ok(Self::with_root(root));
        }
        let home = directories::UserDirs::new()
            .context("could not determine the home directory (is $HOME set?)")?
            .home_dir()
            .to_path_buf();
        Ok(Self::with_root(home.join(".profiles")))
    }

    /// Create the directories profiles writes into. Files are created on demand.
    pub fn ensure_dirs(&self) -> Result<()> {
        for dir in [&self.root, &self.backups] {
            std::fs::create_dir_all(dir).with_context(|| format!("creating {}", dir.display()))?;
        }
        Ok(())
    }

    /// True once `profiles init` has written a config file.
    pub fn is_initialised(&self) -> bool {
        self.config.is_file()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn derives_every_path_from_the_root() {
        let p = ProfilesPaths::with_root("/tmp/h");
        assert_eq!(p.config, PathBuf::from("/tmp/h/config.yaml"));
        assert_eq!(p.secrets, PathBuf::from("/tmp/h/secrets.yaml"));
        assert_eq!(p.backups, PathBuf::from("/tmp/h/backups"));
    }

    #[test]
    fn override_wins_over_home() {
        let p = ProfilesPaths::resolve(Some(Path::new("/custom"))).unwrap();
        assert_eq!(p.root, PathBuf::from("/custom"));
    }

    #[test]
    fn ensure_dirs_is_idempotent() {
        let tmp = tempfile::tempdir().unwrap();
        let p = ProfilesPaths::with_root(tmp.path().join("profiles"));
        p.ensure_dirs().unwrap();
        p.ensure_dirs().unwrap();
        assert!(p.backups.is_dir());
        assert!(!p.is_initialised());
    }
}
