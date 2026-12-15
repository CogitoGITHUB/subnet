//! Rust port of `stop-switch.rkt` (`#lang racket/base`).
//!
//! Name mapping:
//! `stop-file`    -> `stop_file`
//! `stopped?`     -> `stopped`
//! `throw-switch` -> `throw_switch`
//! `clear-switch` -> `clear_switch`

use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

/// Name of the stop file inside the state directory.
pub const STOP_FILE_NAME: &str = "stop";

/// Path of the stop switch.
///
/// In Racket `stop-file` is a value built once from `(state-dir)`. The state
/// directory comes from `directories-shared.rkt`, which was not read, so it is
/// passed in here instead of being guessed.
pub fn stop_file(state_dir: &Path) -> PathBuf {
    state_dir.join(STOP_FILE_NAME)
}

/// Whether the stop switch is thrown (`stopped?`).
pub fn stopped(state_dir: &Path) -> bool {
    stop_file(state_dir).exists()
}

/// Throw the switch; returns `true` like the Racket version.
pub fn throw_switch(state_dir: &Path) -> io::Result<bool> {
    // ensure-dir: make the state directory (and its parents) if missing.
    fs::create_dir_all(state_dir)?;
    // call-with-output-file #:exists 'truncate: File::create truncates too.
    // stays in Racket: the output port is a Racket runtime object; std::fs::File is the nearest Rust type.
    let mut file = fs::File::create(stop_file(state_dir))?;
    file.write_all(b"the stop switch is thrown\n")?;
    Ok(true)
}

/// Clear the switch; returns `false` like the Racket version.
pub fn clear_switch(state_dir: &Path) -> io::Result<bool> {
    let path = stop_file(state_dir);
    if path.exists() {
        fs::remove_file(path)?;
    }
    Ok(false)
}
