// One job: the one place HOME / XDG is read.
// No other file reads HOME or XDG; if a
// file needs a path, it asks here.

use std::env;
use std::fs;
use std::path::{Path, PathBuf};

/// home_dir reads HOME once per call and says so plainly when it is missing,
/// because a package that guesses a home directory is a package that writes
/// files where nobody can find them.
pub fn home_dir() -> String {
    match env::var("HOME") {
        Ok(h) if !h.is_empty() => h,
        _ => raise_err("directories", "directories.rkt", "HOME is not set; refusing to guess"),
    }
}

/// The nearest equivalent of the package's raise-err: an unrecoverable
/// error carrying the module and file it came from.
fn raise_err(module: &str, file: &str, message: &str) -> ! {
    panic!("{}: {}: {}", module, file, message)
}

/// xdg_dir reads one XDG variable, falling back to the spec's default under
/// the home directory. The variable name is an argument so no other file has to
/// spell an environment name.
pub fn xdg_dir(name: &str, fallback: &str) -> PathBuf {
    match env::var(name) {
        Ok(v) if !v.is_empty() => PathBuf::from(v),
        _ => Path::new(&home_dir()).join(fallback),
    }
}

/// runfile_data_dir is where this package keeps what it caches: the XDG data
/// directory, then "runfile".
pub fn runfile_data_dir() -> PathBuf {
    xdg_dir("XDG_DATA_HOME", ".local/share").join("runfile")
}

/// ensure_dir creates a directory and its parents, then returns the path.
/// Creating is a write, so it says what it is about to do first.
pub fn ensure_dir<P: AsRef<Path>>(path: P) -> PathBuf {
    let path = path.as_ref();
    if !path.is_dir() {
        fs::create_dir_all(path).unwrap_or_else(|e| {
            panic!(
                "directories: directories.rkt: cannot create {}: {}",
                path.display(),
                e
            )
        });
    }
    path.to_path_buf()
}

/// runfile_state_dir is where a run's own state lives: the XDG state
/// directory, then "runfile".
pub fn runfile_state_dir() -> PathBuf {
    ensure_dir(xdg_dir("XDG_STATE_HOME", ".local/state").join("runfile"))
}
