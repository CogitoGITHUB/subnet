//! build-systems/configure.rs -- the configure word: the step dir's own
//! `./configure` script with its flags. It builds the command only;
//! `build_executor.rs` spawns it.

use std::path::{Path, PathBuf};

/// The arguments of the `configure` word.
///
/// This is the Rust equivalent of the Racket keyword list accepted by the
/// original: `#:dir` and `#:args`, both optional.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct ConfigureArgs {
    /// `#:dir`: the directory holding `./configure`, relative to the step
    /// directory or, failing that, to the source tree.
    pub dir: Option<String>,
    /// `#:args`: extra flags handed to `./configure`.
    pub args: Vec<String>,
}

/// Builds the configure command: the path of the script, the flags to pass
/// it and the directory it runs in.
pub fn configure_command(
    args: &ConfigureArgs,
    work: &Path,
    source: &Path,
) -> (String, Vec<String>, PathBuf) {
    let dir = resolve_dir(args.dir.as_deref().unwrap_or("."), work, source);
    let flags = args.args.clone();
    let command = dir.join("configure").to_string_lossy().into_owned();
    (command, flags, dir)
}

/// Resolves `dir` against the step directory and the source tree: an
/// absolute path is taken as given, a relative one is looked up in `work`
/// first and in `source` second.
fn resolve_dir(dir: &str, work: &Path, source: &Path) -> PathBuf {
    let dir = Path::new(dir);
    if dir.is_absolute() {
        return dir.to_path_buf();
    }
    let in_work = work.join(dir);
    if in_work.exists() {
        in_work
    } else {
        source.join(dir)
    }
}
