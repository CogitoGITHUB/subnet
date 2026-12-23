//! Where this package keeps its state: one folder, under the data home.
//!
//! Why: every record lives under one root, so a backup, a wipe or a move is
//! one path. `$CONSOLE_ORCHESTRATOR_HOME` wins when set, for tests and for a
//! second machine.
//! Called by: store.rs, cli.rs.

use std::path::PathBuf;

/// The one folder this package writes to.
pub fn state_root() -> PathBuf {
    if let Some(home) = std::env::var_os("CONSOLE_ORCHESTRATOR_HOME") {
        return PathBuf::from(home);
    }
    let data = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".local/share")
        });
    data.join("console-orchestrator")
}
