//! Rust port of `update-gate.rkt`.
//!
//! The editor-facing hooks are implemented with the standard library: roots
//! come from the process environment, progress goes to stderr, and commands
//! run through `std::process`.

use std::ffi::OsStr;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::mpsc;
use std::sync::LazyLock;
use std::thread;

// ---------------------------------------------------------------------------
// Values from the running editor
// ---------------------------------------------------------------------------

/// The directory that holds the gate scripts.
///
/// A Racket parameter is dynamic process configuration, so its nearest Rust
/// equivalent here is an environment variable, with the process's working
/// directory as the fallback.
fn gate_root() -> PathBuf {
    std::env::var_os("GATE_ROOT")
        .map(PathBuf::from)
        .or_else(|| std::env::current_dir().ok())
        .unwrap_or_else(|| PathBuf::from("."))
}

/// The editor's install directory, used as the child process's working
/// directory.
fn editor_root() -> PathBuf {
    std::env::var_os("EDITOR_ROOT")
        .map(PathBuf::from)
        .or_else(|| std::env::current_dir().ok())
        .unwrap_or_else(|| PathBuf::from("."))
}

/// Refreshes the editor's progress display. In a terminal editor the closest
/// standard-library equivalent is a flushed line on stderr.
fn live(message: &str) {
    let mut stderr = std::io::stderr().lock();
    let _ = writeln!(stderr, "{message}");
    let _ = stderr.flush();
}

/// Runs a command as a subprocess and returns `(code, stdout)`.
///
/// `nu` is the command to run (the Nushell executable), `root` is its working
/// directory, and `args` are the script path and its arguments.
fn capture<N: AsRef<OsStr> + ?Sized>(root: &Path, nu: &N, args: &[String]) -> (i32, String) {
    match Command::new(nu.as_ref())
        .current_dir(root)
        .args(args)
        .output()
    {
        Ok(output) => {
            let code = output.status.code().unwrap_or(1);
            let text = String::from_utf8_lossy(&output.stdout).into_owned();
            (code, text)
        }
        Err(error) => (
            1,
            format!(
                "could not run {}: {error}\n",
                Path::new(nu.as_ref()).display()
            ),
        ),
    }
}

// ---------------------------------------------------------------------------
// Time parsing
// ---------------------------------------------------------------------------

/// Matches `^TIME \S+ [0-9]+$` and returns the stage name and its milliseconds.
fn time_line(line: &str) -> Option<(&str, &str)> {
    let rest = line.trim().strip_prefix("TIME ")?;
    let (name, milliseconds) = rest.split_once(' ')?;
    if name.is_empty()
        || name.chars().any(char::is_whitespace)
        || milliseconds.is_empty()
        || !milliseconds.bytes().all(|b| b.is_ascii_digit())
    {
        return None;
    }
    Some((name, milliseconds))
}

/// `parse-times`: turns `TIME <stage> <ms>` lines into `(stage, seconds)` pairs.
pub fn parse_times(text: &str) -> Vec<(String, f64)> {
    text.split('\n')
        .filter_map(time_line)
        .map(|(name, milliseconds)| {
            let milliseconds = milliseconds.parse::<f64>().unwrap_or(0.0);
            // `round_ties_even` is Racket's `round` (banker's rounding).
            (name.to_string(), (milliseconds / 100.0).round_ties_even() / 10.0)
        })
        .collect()
}

// ---------------------------------------------------------------------------
// Levels
// ---------------------------------------------------------------------------

/// Matches the leading `^[0-9]+ ` of a levels.txt line.
fn starts_with_digits_space(line: &str) -> bool {
    let digits = line.bytes().take_while(u8::is_ascii_digit).count();
    digits > 0 && line.as_bytes().get(digits) == Some(&b' ')
}

fn level_stages_text(n: u32) -> String {
    let file = gate_root().join("levels.txt");
    if !file.exists() {
        return String::new();
    }
    let text = fs::read_to_string(&file).unwrap_or_default();
    text.lines()
        .filter(|line| starts_with_digits_space(line))
        .filter_map(|line| {
            let mut parts = line.split_whitespace();
            let level = parts.next()?.parse::<u32>().ok()?;
            if level > n {
                return None;
            }
            parts.next().map(str::to_string)
        })
        .collect::<Vec<_>>()
        .join(",")
}

/// `level-1-stages`: the level-1 stages from levels.txt, comma separated.
///
/// Lazy because, unlike Racket's module-level `define`, a Rust `static`
/// cannot read a file during initialization.
pub static LEVEL_1_STAGES: LazyLock<String> = LazyLock::new(|| level_stages_text(1));

/// `level-2-stages`: the level-1 and level-2 stages, comma separated.
pub static LEVEL_2_STAGES: LazyLock<String> = LazyLock::new(|| level_stages_text(2));

/// `stage-args`: extra `--only <stages>` arguments for a level.
pub fn stage_args(level: u32) -> Vec<String> {
    match level {
        1 => vec!["--only".to_string(), (*LEVEL_1_STAGES).clone()],
        2 => vec!["--only".to_string(), (*LEVEL_2_STAGES).clone()],
        _ => Vec::new(),
    }
}

/// `stage-label`: human-readable name of a level.
pub fn stage_label(level: u32) -> String {
    match level {
        1 => "quick stages".to_string(),
        2 => "quick and medium stages".to_string(),
        _ => format!(
            "all {} stages",
            level_stages_text(3)
                .split(',')
                .filter(|stage| !stage.is_empty())
                .count()
        ),
    }
}

// ---------------------------------------------------------------------------
// Stage output parsing
// ---------------------------------------------------------------------------

/// One parsed `--- ...` block of the gate output.
#[derive(Debug, Clone, PartialEq)]
pub struct Stage {
    pub name: String,
    pub seconds: f64,
    pub code: u32,
    pub body: Vec<String>,
}

/// Matches `^<tag> [^ ]+ ([0-9]+)$` on a trimmed line.
fn field(lines: &[String], tag: &str) -> Option<u32> {
    lines.iter().find_map(|line| {
        let line = line.trim();
        let rest = line.strip_prefix(tag)?.strip_prefix(' ')?;
        let (name, number) = rest.split_once(' ')?;
        if name.is_empty()
            || name.contains(' ')
            || number.is_empty()
            || !number.bytes().all(|b| b.is_ascii_digit())
        {
            return None;
        }
        number.parse().ok()
    })
}

/// Matches the `tail-rx` lines that end a block's interesting body.
fn is_tail(line: &str) -> bool {
    line.starts_with("stages that checked nothing")
        || line.starts_with("NOTHING-TO-CHECK above")
        || line.starts_with("light gate:")
}

/// Splits the output into `--- ...` blocks, each with its header first.
fn split_blocks(text: &str) -> Vec<Vec<String>> {
    let mut blocks = Vec::new();
    let mut current: Option<Vec<String>> = None;
    for line in text.split('\n').filter(|line| !line.is_empty()) {
        if line.starts_with("--- ") {
            if let Some(block) = current.take() {
                blocks.push(block);
            }
            current = Some(vec![line.to_string()]);
        } else if let Some(block) = current.as_mut() {
            block.push(line.to_string());
        }
    }
    if let Some(block) = current {
        blocks.push(block);
    }
    blocks
}

/// `parse-stages`: one `Stage` per `--- ...` block of the gate output.
pub fn parse_stages(text: &str) -> Vec<Stage> {
    split_blocks(text)
        .into_iter()
        .map(|block| {
            let milliseconds = field(&block[1..], "TIME").unwrap_or(0) as f64;
            let code = field(&block[1..], "CODE").unwrap_or(1);
            let body = block[1..]
                .iter()
                .filter(|line| {
                    let trimmed = line.trim();
                    !trimmed.is_empty()
                        && !trimmed.starts_with("TIME ")
                        && !trimmed.starts_with("CODE ")
                        && !is_tail(line)
                })
                .cloned()
                .collect();
            Stage {
                name: block[0][4..].to_string(),
                seconds: (milliseconds / 100.0).round_ties_even() / 10.0,
                code,
                body,
            }
        })
        .collect()
}

// ---------------------------------------------------------------------------
// Running the gate
// ---------------------------------------------------------------------------

/// `check_nu`: the path of the gate's check.nu.
fn check_nu_path() -> String {
    gate_root().join("check.nu").to_string_lossy().into_owned()
}

/// Matches `(?m:^CODE [^ ]+ [1-9][0-9]*$)`: a stage that reported a failing code.
fn has_code_error(text: &str) -> bool {
    text.split('\n').any(|line| {
        let Some(rest) = line.strip_prefix("CODE ") else {
            return false;
        };
        let Some((name, number)) = rest.split_once(' ') else {
            return false;
        };
        !name.is_empty()
            && !name.contains(' ')
            && !number.is_empty()
            && number.bytes().all(|b| b.is_ascii_digit())
            && number.as_bytes()[0] != b'0'
    })
}

/// `gate-run`: runs check.nu for a level and returns `(code, output)`.
///
/// `nu` is the Nushell command that `capture` runs. Threads and channels use
/// std's `thread::scope` and `mpsc`.
pub fn gate_run<N: AsRef<OsStr> + Sync>(nu: &N, level: u32) -> (i32, String) {
    let stages: Option<Vec<&str>> = match level {
        1 => Some(LEVEL_1_STAGES.split(',').filter(|s| !s.is_empty()).collect()),
        2 => Some(LEVEL_2_STAGES.split(',').filter(|s| !s.is_empty()).collect()),
        _ => None,
    };

    match stages {
        None => {
            live("gate all stages start");
            let mut args = vec![check_nu_path()];
            args.extend(stage_args(level));
            let (code, text) = capture(&editor_root(), nu, &args);
            live(&format!("gate all stages done code {}", code));
            (code, text)
        }
        Some(stages) => {
            let results: Vec<(i32, String)> = thread::scope(|scope| {
                let started: Vec<mpsc::Receiver<(i32, String)>> = stages
                    .iter()
                    .map(|stage| {
                        let (sender, receiver) = mpsc::channel();
                        scope.spawn(move || {
                            let (code, text) = capture(
                                &editor_root(),
                                nu,
                                &[
                                    check_nu_path(),
                                    "--only".to_string(),
                                    (*stage).to_string(),
                                ],
                            );
                            let _ = sender.send((code, text));
                        });
                        receiver
                    })
                    .collect();

                stages
                    .iter()
                    .map(|stage| {
                        live(&format!("gate {} start", stage));
                        // Mirrors `(index-of stages s)`: a repeated stage reads the first channel.
                        let index = stages.iter().position(|s| s == stage).unwrap();
                        let (code, text) = started[index].recv().unwrap();
                        live(&format!("gate {} done code {}", stage, code));
                        (code, text)
                    })
                    .collect()
            });

            let all_ok = results
                .iter()
                .all(|(code, text)| *code == 0 && !has_code_error(text));
            let mut output: String = results
                .iter()
                .map(|(_, text)| format!("{}\n", text))
                .collect();
            output.push_str(if all_ok {
                "light gate: green\n"
            } else {
                "light gate: red\n"
            });
            (if all_ok { 0 } else { 1 }, output)
        }
    }
}
