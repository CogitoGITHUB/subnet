// events-dir.rs -- WHERE the run feed lives: <state>/events for one
// scope, and the feed file one run writes inside it. This is filesystem
// location, so it belongs beside the ONE seam that reads HOME or XDG
// (machine/directories.rs, D-029) rather than in narration/, which
// sits BELOW machine and may not reach up for it: the one-way law
// (plan/ARCHITECTURE.org, D-044).
//
// The direction that replaced the illegal reach is the same inversion
// build/build-cache.rs uses for its tree hash: the caller that may see
// both areas answers the where, and narration/ takes the answer as an
// argument. One place names the path, so the CLI run and the MCP feed
// reader can never drift onto different roots.

use std::path::{Path, PathBuf};

use super::directories::{roots_data, scope_roots};

// ---------------------------------------------------------------------------
// The one place the path is written down

/// The directory holding the run feed for `scope`: `<state>/events`,
/// exactly as the roots say.
pub fn events_dir(scope: &str) -> PathBuf {
    roots_data(&scope_roots(scope)).join("state").join("events")
}

/// The feed file for `run_id` under `dir`.
pub fn events_file(dir: &Path, run_id: &str) -> PathBuf {
    dir.join(format!("{run_id}.jsonl"))
}
