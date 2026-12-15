//! Rust translation of `machine/run.rkt`.

use std::fmt::Display;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

// From directories-shared.rkt; that module is translated separately.
use crate::directories_shared::{ensure_dir, state_dir};

/// The shell used to run programs.
pub const SHELL: &str = "/bin/sh";

/// The hash returned by `run-program`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunResult {
    pub out: String,
    pub err: String,
    pub code: i64,
    pub broke: bool,
}

/// Runs `command` through the shell under `timeout`, capturing its output.
pub fn run_program(command: &str, seconds: impl Display) -> RunResult {
    let dir = state_dir();
    let out_file: PathBuf = dir.join("run-out");
    let err_file: PathBuf = dir.join("run-err");
    let code_file: PathBuf = dir.join("run-code");

    ensure_dir(&dir);
    for file in [&out_file, &err_file, &code_file] {
        if file.exists() {
            let _ = fs::remove_file(file);
        }
    }

    let script = format!(
        "timeout {seconds} {command} < /dev/null > '{}' 2> '{}'; echo -n $? > '{}'",
        out_file.display(),
        err_file.display(),
        code_file.display()
    );

    // stays in Racket: with-handlers on exn:break? catches Ctrl-C; std has no break-signal API.
    let broke = false;
    let _ = Command::new(SHELL).arg("-c").arg(&script).status();

    RunResult {
        out: read_text(&out_file),
        err: read_text(&err_file),
        code: read_code(&code_file),
        broke,
    }
}

fn read_text(path: &Path) -> String {
    if path.exists() {
        fs::read_to_string(path).unwrap_or_default()
    } else {
        String::new()
    }
}

fn read_code(path: &Path) -> i64 {
    if path.exists() {
        fs::read_to_string(path)
            .ok()
            .and_then(|text| text.trim().parse::<i64>().ok())
            .unwrap_or(-1)
    } else {
        -1
    }
}

/// Quotes `text` for safe use as one shell word.
pub fn shell_quote(text: &str) -> String {
    format!("'{}'", text.replace('\'', "'\\''"))
}
