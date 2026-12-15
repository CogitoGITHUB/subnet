// Translation of last-good.rkt.
//
// The Racket file requires ../machine/directories-shared.rkt for state-dir and
// ensure-dir. That module is outside this file, so the two helpers are left as
// placeholders instead of being reimplemented here.
//
// Racket raises on I/O errors; the Rust versions return io::Result so callers
// can propagate them.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

fn state_dir() -> PathBuf {
    todo!("machine/directories-shared.rkt: state-dir")
}

fn ensure_dir(path: &Path) -> io::Result<()> {
    todo!("machine/directories-shared.rkt: ensure-dir")
}

/// `last-good-file`: the state file holding the last known good path.
pub fn last_good_file() -> PathBuf {
    state_dir().join("last-good")
}

/// `(last-good)`: the trimmed contents of the state file, or `None` when the
/// file is missing or blank.
pub fn last_good() -> io::Result<Option<String>> {
    let file = last_good_file();
    if !file.exists() {
        return Ok(None);
    }
    let text = fs::read_to_string(&file)?.trim().to_string();
    Ok(if text.is_empty() { None } else { Some(text) })
}

/// `(keep-last-good path)`: record `path` as the last good one and return it.
pub fn keep_last_good(path: &Path) -> io::Result<&Path> {
    ensure_dir(&state_dir())?;
    fs::write(last_good_file(), path)?;
    Ok(path)
}

/// `(good-answers? answers expected)`: whether `answers` is a non-empty list
/// whose first element equals `expected`.
pub fn good_answers<T: PartialEq>(answers: &[T], expected: &T) -> bool {
    answers.first().is_some_and(|answer| answer == expected)
}
