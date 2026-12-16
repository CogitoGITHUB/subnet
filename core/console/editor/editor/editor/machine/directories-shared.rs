//! Directories and programs the editor looks for, and the small path helpers
//! shared by the rest of the machine layer.

use std::env;
use std::ffi::OsString;
use std::fmt;
use std::path::{Component, Path, PathBuf};

/// An error with the same shape as the editor's raised errors: a code, the
/// part of the editor it came from, the thing it was working on, what went
/// wrong, and what the user can do about it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EditorError {
    pub code: &'static str,
    pub who: String,
    pub what: String,
    pub message: String,
    pub hint: String,
}

impl EditorError {
    pub fn code(&self) -> &'static str {
        self.code
    }
}

impl fmt::Display for EditorError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}: {}", self.who, self.what, self.message)?;
        if !self.hint.is_empty() {
            write!(f, "\nhint: {}", self.hint)?;
        }
        Ok(())
    }
}

impl std::error::Error for EditorError {}

impl From<std::io::Error> for EditorError {
    fn from(error: std::io::Error) -> Self {
        EditorError {
            code: "err-io",
            who: String::from("the editor"),
            what: String::from("the file system"),
            message: error.to_string(),
            hint: String::from("check the path and its permissions"),
        }
    }
}

fn error_of(
    code: &'static str,
    who: impl Into<String>,
    what: impl Into<String>,
    message: impl Into<String>,
    hint: impl Into<String>,
) -> EditorError {
    EditorError {
        code,
        who: who.into(),
        what: what.into(),
        message: message.into(),
        hint: hint.into(),
    }
}

fn non_empty_env(name: &str) -> Option<OsString> {
    match env::var_os(name) {
        Some(value) if !value.is_empty() => Some(value),
        _ => None,
    }
}

/// A path made absolute against the current directory, the way
/// `path->complete-path` does.
fn complete_path(path: &Path) -> Result<PathBuf, EditorError> {
    if path.is_absolute() {
        Ok(path.to_path_buf())
    } else {
        Ok(env::current_dir()?.join(path))
    }
}

/// Resolves `.` and `..` textually, without touching the file system.
fn simplify_path(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for component in path.components() {
        match component {
            Component::Prefix(prefix) => out.push(prefix.as_os_str()),
            Component::RootDir => out.push(Component::RootDir.as_os_str()),
            Component::CurDir => {}
            Component::ParentDir => {
                if !out.pop() && !out.has_root() {
                    out.push("..");
                }
            }
            Component::Normal(part) => out.push(part),
        }
    }
    out
}

fn file_exists(path: &Path) -> bool {
    std::fs::metadata(path)
        .map(|metadata| !metadata.is_dir())
        .unwrap_or(false)
}

pub fn home_dir() -> Result<PathBuf, EditorError> {
    match non_empty_env("HOME") {
        Some(home) => complete_path(Path::new(&home)),
        None => Err(error_of(
            "err-no-home",
            "the editor",
            "the home directory",
            "HOME is not set",
            "set HOME to the home directory and run again",
        )),
    }
}

pub fn xdg_dir(kind: &str, fallback: &[&str]) -> Result<PathBuf, EditorError> {
    let variable = format!("XDG_{}_HOME", kind.to_uppercase());
    match non_empty_env(&variable) {
        Some(value) => complete_path(Path::new(&value)),
        None => {
            let mut path = home_dir()?;
            for part in fallback {
                path.push(part);
            }
            Ok(path)
        }
    }
}

pub fn config_dir() -> Result<PathBuf, EditorError> {
    Ok(xdg_dir("config", &[".config"])?.join("editor"))
}

pub fn state_dir() -> Result<PathBuf, EditorError> {
    Ok(xdg_dir("state", &[".local", "share"])?.join("editor"))
}

pub fn cache_dir() -> Result<PathBuf, EditorError> {
    Ok(xdg_dir("cache", &[".cache"])?.join("editor"))
}

pub fn racket_bin() -> Result<PathBuf, EditorError> {
    let bin = match non_empty_env("CONSOLE_RACKET_BIN") {
        Some(named) => complete_path(Path::new(&named))?,
        None => home_dir()?
            .join("opt")
            .join("racket-full")
            .join("bin")
            .join("racket"),
    };
    if file_exists(&bin) {
        Ok(bin)
    } else {
        Err(error_of(
            "err-no-racket",
            "the editor",
            bin.display().to_string(),
            "the Racket program is not there",
            "set CONSOLE_RACKET_BIN to the racket program, or put Racket under the home directory",
        ))
    }
}

pub fn git_bin() -> Result<PathBuf, EditorError> {
    let bin = match non_empty_env("CONSOLE_GIT_BIN") {
        Some(named) => complete_path(Path::new(&named))?,
        None => PathBuf::from("/usr/bin/git"),
    };
    if file_exists(&bin) {
        Ok(bin)
    } else {
        Err(error_of(
            "err-no-git",
            "the editor",
            bin.display().to_string(),
            "the git program is not there",
            "set CONSOLE_GIT_BIN to the git program, or put git where the editor looks",
        ))
    }
}

pub fn hot_path_bin() -> Result<PathBuf, EditorError> {
    let bin = match non_empty_env("CONSOLE_HOT_PATH_BIN") {
        Some(named) => complete_path(Path::new(&named))?,
        None => home_dir()?
            .join("run-cargo-target")
            .join("debug")
            .join("hot-path"),
    };
    if file_exists(&bin) {
        Ok(bin)
    } else {
        Err(error_of(
            "err-no-hot-path",
            "the editor",
            bin.display().to_string(),
            "the hot path program is not there",
            "build the editor crate, or set CONSOLE_HOT_PATH_BIN to the hot path program",
        ))
    }
}

pub fn crate_dir() -> Result<PathBuf, EditorError> {
    if let Some(named) = non_empty_env("CONSOLE_EDITOR_CRATE") {
        return complete_path(Path::new(&named));
    }
    let mut at = simplify_path(&env::current_dir()?);
    loop {
        let up = simplify_path(&at.join(".."));
        let candidates = [at.join("editor"), at.clone()];
        if let Some(found) = candidates
            .iter()
            .find(|candidate| file_exists(&candidate.join("Cargo.toml")))
        {
            return Ok(found.clone());
        }
        if at == up {
            return Ok(candidates[0].clone());
        }
        at = up;
    }
}

pub fn target_dir() -> Result<PathBuf, EditorError> {
    match non_empty_env("CONSOLE_CARGO_TARGET_DIR") {
        Some(named) => complete_path(Path::new(&named)),
        None => Ok(simplify_path(&hot_path_bin()?.join("../.."))),
    }
}

fn path_key(path: &Path) -> String {
    let sum: u64 = path
        .to_string_lossy()
        .chars()
        .map(|character| character as u64)
        .sum();
    format!("{}", sum % 100_000)
}

pub fn journal_path_for(path: &Path) -> Result<PathBuf, EditorError> {
    let name = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| String::from("#f"));
    Ok(state_dir()?
        .join("journal")
        .join(format!("{}-{}.journal", name, path_key(path))))
}

pub fn ensure_dir(directory: &Path) -> Result<PathBuf, EditorError> {
    if directory.is_dir() {
        return Ok(directory.to_path_buf());
    }
    std::fs::create_dir_all(directory).map_err(|_| {
        error_of(
            "err-no-directory",
            "the editor",
            directory.display().to_string(),
            "the directory could not be created",
            "check the permissions of the directory above it",
        )
    })?;
    Ok(directory.to_path_buf())
}
