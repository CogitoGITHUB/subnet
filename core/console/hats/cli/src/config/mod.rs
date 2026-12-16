//! Configuration: one machine-local file, `~/.profiles/config.yaml`.
//!
//! There is no repo manifest any more: the dotfiles engine that needed one is
//! `bosun`, a sibling tool. Everything profiles reads lives on this machine.

pub mod local;
pub mod profile;

use std::collections::BTreeSet;

use indexmap::IndexMap;

use crate::error::ConfigError;
use crate::paths::ProfilesPaths;
use local::LocalConfig;
use profile::{ProfileSpec, ResolvedProfile};

/// The machine configuration every command sees.
#[derive(Debug, Clone)]
pub struct Config {
    pub local: LocalConfig,
}

impl Config {
    pub fn load(paths: &ProfilesPaths) -> Result<Self, ConfigError> {
        let local = LocalConfig::load(&paths.config)?;
        Ok(Self { local })
    }

    pub fn profiles(&self) -> &IndexMap<String, ProfileSpec> {
        &self.local.profiles
    }

    pub fn profile_names(&self) -> Vec<String> {
        self.local.profiles.keys().cloned().collect()
    }

    /// Fold a profile's inheritance chain, filling gaps from the machine
    /// identity.
    pub fn resolve_profile(&self, name: &str) -> Result<ResolvedProfile, ConfigError> {
        profile::resolve(name, &self.local.profiles, self.local.identity.as_ref())
    }

    /// The unset list emitted before every profile switch: the union of every
    /// profile's variables, so the previous profile cannot leak into the next.
    pub fn all_env_keys(&self) -> BTreeSet<String> {
        profile::all_env_keys(&self.local.profiles, self.local.identity.as_ref())
    }

    /// Per-profile ssh files: scaffolds under ~/.ssh/config.d and the
    /// CODER_SSH_CONFIG_FILE isolation.
    pub fn ssh_enabled(&self) -> bool {
        self.local.features.ssh
    }

    /// Per-profile VS Code profiles and the `code()` shell wrapper.
    pub fn vscode_enabled(&self) -> bool {
        self.local.features.vscode
    }

    /// Every problem `profiles doctor` should report about the configuration.
    pub fn problems(&self) -> Vec<String> {
        let mut problems = Vec::new();

        for name in self.local.profiles.keys() {
            if let Err(e) = self.resolve_profile(name) {
                problems.push(e.to_string());
            }
        }

        if let Some(default) = &self.local.meta.default_profile
            && !self.local.profiles.contains_key(default)
        {
            problems.push(format!(
                "default_profile is `{default}`, which is not a declared profile"
            ));
        }

        problems
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn config(local_yaml: &str) -> Config {
        Config {
            local: serde_yaml_ng::from_str(local_yaml).unwrap(),
        }
    }

    #[test]
    fn features_default_to_ssh_on_and_vscode_off() {
        let c = config("profiles:\n  normal: {}\n");
        assert!(c.ssh_enabled());
        assert!(!c.vscode_enabled());
    }

    #[test]
    fn features_can_be_turned_by_the_config() {
        let c = config("features: { ssh: false, vscode: true }\nprofiles:\n  normal: {}\n");
        assert!(!c.ssh_enabled());
        assert!(c.vscode_enabled());
    }

    #[test]
    fn problems_report_a_bad_default_profile() {
        let c = config("meta: { default_profile: ghost }\nprofiles:\n  normal: {}\n");
        let problems = c.problems();
        assert!(problems.iter().any(|p| p.contains("ghost")), "{problems:?}");
    }

    #[test]
    fn problems_report_a_profile_cycle() {
        let c = config("profiles:\n  a: { inherits: b }\n  b: { inherits: a }\n");
        assert!(
            c.problems()
                .iter()
                .any(|p| p.contains("inherits from itself"))
        );
    }

    #[test]
    fn a_clean_config_has_no_problems() {
        let c = config("profiles:\n  normal: {}\n  work: { inherits: normal }\n");
        assert_eq!(c.problems(), Vec::<String>::new());
    }

    #[test]
    fn resolve_and_env_keys_reach_through_the_config() {
        let c = config(
            "identity: { name: Jane, email: r@e.com }\nprofiles:\n  normal: {}\n  work:\n    inherits: normal\n    env: { TOK: x }\n",
        );
        let work = c.resolve_profile("work").unwrap();
        assert_eq!(work.identity.name.as_deref(), Some("Jane"));
        assert!(c.all_env_keys().contains("TOK"));
        assert_eq!(c.profile_names(), vec!["normal", "work"]);
    }

    #[test]
    fn stale_keys_from_before_the_bosun_split_still_parse() {
        // groups: and meta.repo used to exist; serde ignores them rather than
        // failing the whole config.
        let c = config(
            "meta: { repo: 'https://example.com/x.git' }\ngroups: { shell: true }\nprofiles:\n  normal: {}\n",
        );
        assert_eq!(c.profile_names(), vec!["normal"]);
    }
}
