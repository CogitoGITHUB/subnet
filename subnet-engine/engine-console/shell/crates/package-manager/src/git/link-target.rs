//! link-target.rs -- the TARGET TEXT of a symbolic link: what the link
//! points at, as text, without following it.
//!
//! It lives in git/ for two reasons. A link's target is what git records
//! for a link, so the shape belongs here; and the area law (D-044) says
//! git/ may reach process/ and store/ may reach git/, so the one spawn
//! this needs sits BELOW the store that asks for it. The store must stay
//! pure: it hashes a tree, and it never starts a process to do it.
//!
//! WHY A SPAWN: readlink answers the link's own text without following
//! it. Resolving the path follows the link, so a dangling link cannot be
//! read at all; and opening the link as a file hashes it as if it were a
//! regular file, which is not what the link IS.
//!
//! The read is never silent: a link that cannot be read is a refusal
//! with its path and its reason, not an empty target.

use std::env;
use std::fmt;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus};

/// The program that answers a link's target.
const READLINK: &str = "readlink";

/// The kind of a state error: what sort of state the run was in when it
/// refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ErrorKind {
    Config,
}

/// A refusal: a message, the fields that identify what was refused, and
/// an optional hint about what the caller can do.
#[derive(Debug)]
pub struct StateError {
    pub kind: ErrorKind,
    pub what: &'static str,
    pub message: String,
    pub fields: Vec<(String, String)>,
    pub hint: Option<String>,
}

impl fmt::Display for StateError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:?}/{}: {}", self.kind, self.what, self.message)?;
        for (key, value) in &self.fields {
            write!(f, " [{key}={value}]")?;
        }
        if let Some(hint) = &self.hint {
            write!(f, " (hint: {hint})")?;
        }
        Ok(())
    }
}

impl std::error::Error for StateError {}

/// Build a [`StateError`].
pub fn raise_state_error(
    kind: ErrorKind,
    what: &'static str,
    message: impl Into<String>,
    fields: Vec<(String, String)>,
    hint: Option<String>,
) -> StateError {
    StateError {
        kind,
        what,
        message: message.into(),
        fields,
        hint,
    }
}

/// What a finished spawn left behind: its status and its standard
/// output.
#[derive(Debug)]
pub struct SpawnResult {
    status: ExitStatus,
    stdout: Vec<u8>,
}

/// The exit code of a finished spawn.
pub fn result_exit(res: &SpawnResult) -> i32 {
    res.status.code().unwrap_or(-1)
}

/// The lines of a finished spawn's standard output, without their
/// line terminators.
pub fn result_stdout_lines(res: &SpawnResult) -> Vec<String> {
    String::from_utf8_lossy(&res.stdout)
        .lines()
        .map(str::to_owned)
        .collect()
}

/// The directory part of a path, as a directory to run in.
pub fn path_only(path: &Path) -> PathBuf {
    match path.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent.to_path_buf(),
        _ => PathBuf::from("."),
    }
}

/// A path as text, for the fields of a refusal.
pub fn path_to_string(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

fn is_executable_file(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;

    match std::fs::metadata(path) {
        Ok(meta) => meta.is_file() && meta.permissions().mode() & 0o111 != 0,
        Err(_) => false,
    }
}

/// Find an executable the way a shell would: a name with a directory
/// part is checked as given, a bare name is searched for on `PATH`.
pub fn find_executable_path(name: &str) -> Option<PathBuf> {
    let candidate = Path::new(name);
    if candidate.is_absolute() || candidate.components().count() > 1 {
        return is_executable_file(candidate).then(|| candidate.to_path_buf());
    }
    let paths = env::var_os("PATH")?;
    env::split_paths(&paths)
        .map(|dir| dir.join(name))
        .find(|path| is_executable_file(path))
}

/// Spawn a program, wait for it, and collect its standard output.
pub fn spawn_and_wait(
    exe: &Path,
    args: &[&Path],
    cwd: &Path,
    kind: ErrorKind,
    operation: &str,
) -> Result<SpawnResult, StateError> {
    let mut command = Command::new(exe);
    for arg in args {
        command.arg(arg.as_os_str());
    }
    command.current_dir(cwd);

    let output = command.output().map_err(|err| {
        raise_state_error(
            kind,
            "tree-hash",
            format!("{operation} could not run: {err}"),
            vec![("path".to_owned(), path_to_string(cwd))],
            Some("the link cannot be read, so the address cannot be computed".to_owned()),
        )
    })?;

    Ok(SpawnResult {
        status: output.status,
        stdout: output.stdout,
    })
}

/// The target text of the link at `path`.
///
/// A path that is not a link, and a link whose target cannot be read,
/// are refusals: the caller hashes a tree, and a tree it cannot read has
/// no address.
pub fn read_link_target(path: &Path) -> Result<String, StateError> {
    let exe = match find_executable_path(READLINK) {
        Some(exe) => exe,
        None => {
            return Err(raise_state_error(
                ErrorKind::Config,
                "tree-hash",
                "readlink is not on PATH",
                vec![("path".to_owned(), path_to_string(path))],
                Some("the link cannot be read, so the address cannot be computed".to_owned()),
            ))
        }
    };

    let res = spawn_and_wait(
        &exe,
        &[path],
        &path_only(path),
        ErrorKind::Config,
        "read-link",
    )?;

    if result_exit(&res) != 0 {
        return Err(raise_state_error(
            ErrorKind::Config,
            "tree-hash",
            "link target is unreadable",
            vec![("path".to_owned(), path_to_string(path))],
            Some("the address cannot be computed, so the build must run".to_owned()),
        ));
    }

    Ok(result_stdout_lines(&res).join("\n").trim().to_owned())
}
