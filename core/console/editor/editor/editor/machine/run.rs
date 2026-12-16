//! Rust translation of `machine/run.rkt`.

use std::fmt::Display;
use std::fs;
use std::os::unix::process::ExitStatusExt;
use std::path::{Path, PathBuf};
use std::process::Command;

// From directories-shared.rkt; that module is translated separately.
use crate::directories_shared::{ensure_dir, state_dir};

/// The shell used to run programs.
pub const SHELL: &str = "/bin/sh";

/// Signal number of Ctrl-C (SIGINT) on Unix.
const SIGINT: i32 = 2;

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
    let dir = match state_dir().and_then(|dir| ensure_dir(&dir)) {
        Ok(dir) => dir,
        Err(error) => {
            return RunResult {
                out: String::new(),
                err: error.to_string(),
                code: -1,
                broke: false,
            };
        }
    };
    let out_file: PathBuf = dir.join("run-out");
    let err_file: PathBuf = dir.join("run-err");
    let code_file: PathBuf = dir.join("run-code");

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

    // The Racket `with-handlers` on `exn:break?` turns Ctrl-C into `broke? = #t`.
    // std has no signal handler API, but a child killed by SIGINT reports it in
    // its exit status, which is the equivalent observable.
    let status = Command::new(SHELL).arg("-c").arg(&script).status();
    let broke = matches!(status, Ok(status) if status.signal() == Some(SIGINT));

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
