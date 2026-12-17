//! Per-profile git config.
//!
//! Identity already travels in environment variables. Anything else a client
//! needs from git (a `url.insteadOf`, a `core.sshCommand`, a credential
//! helper) goes in `~/.gitconfig.d/<profile>`, which every shell wearing the profile
//! includes through git's `GIT_CONFIG_KEY_n`/`GIT_CONFIG_VALUE_n` variables.
//! git skips an include that does not exist, so a profile with no file costs
//! nothing.

use std::path::{Path, PathBuf};

/// Where a profile's own git config lives.
pub fn config_path(home: &Path, profile: &str) -> PathBuf {
    home.join(".gitconfig.d").join(profile)
}

/// What `profiles profile sync` writes into a profile's git config the one time it creates it.
pub fn scaffold_text(profile: &str) -> String {
    format!(
        "# git config for profile {profile}, read by shells wearing it. Machine-local; \
         profiles created this file and will not touch it again.\n"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_profile_gets_its_own_path() {
        assert_eq!(
            config_path(Path::new("/home/t"), "acme"),
            PathBuf::from("/home/t/.gitconfig.d/acme")
        );
    }

    #[test]
    fn the_scaffold_is_a_single_comment_line() {
        let text = scaffold_text("acme");
        assert_eq!(text.lines().count(), 1);
        assert!(text.starts_with("# git config for profile acme"));
    }
}
