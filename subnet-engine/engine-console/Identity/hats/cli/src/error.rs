//! Typed errors for the parts of profiles where callers branch on the failure.
//!
//! Commands use `anyhow` for reporting; the engine and config layers return
//! these so tests can assert on the variant rather than on message text.

use std::path::PathBuf;

/// Something wrong with `~/.profiles/config.yaml`.
#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    #[error("no profile named `{name}` (known profiles: {})", known.join(", "))]
    UnknownProfile { name: String, known: Vec<String> },

    #[error("profile `{profile}` inherits from `{parent}`, which does not exist")]
    UnknownParent { profile: String, parent: String },

    #[error("profile `{profile}` inherits from itself: {chain}")]
    ProfileCycle { profile: String, chain: String },

    #[error("{path} is not valid YAML")]
    Parse {
        path: PathBuf,
        #[source]
        source: serde_yaml_ng::Error,
    },

    #[error("could not read {path}")]
    Read {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },

    #[error("could not write {path}")]
    Write {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },

    #[error("profiles is not initialised on this machine. Run `profiles init` first.")]
    NotInitialised,
}
