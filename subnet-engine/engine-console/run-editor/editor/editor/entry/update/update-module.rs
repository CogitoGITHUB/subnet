//! Rust port of `entry/update/update-module.rkt`.
//!
//! `std` only, no crates. The Racket original pulls the editor runtime from
//! `update-table.rkt` and `update-screen.rkt`; the runtime objects it uses are
//! written with their nearest `std` equivalents here: the `editor-root`
//! parameter is a cached global path, `capture` is `std::process`, `emit`
//! writes to `std::io::Stdout`, and the recorded test file goes through a
//! `std::fs::File` instead of an output port.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus, Output};
use std::sync::OnceLock;
use std::time::Instant;

// ---------------------------------------------------------------------------
// The editor runtime (Racket: update-table.rkt, update-screen.rkt)
// ---------------------------------------------------------------------------

/// The editor's root directory (Racket: the `editor-root` parameter).
///
/// A Racket parameter is a mutable global, so it becomes one cached path here:
/// `EDITOR_ROOT` when it is set, the working directory otherwise.
fn editor_root() -> PathBuf {
    static ROOT: OnceLock<PathBuf> = OnceLock::new();
    ROOT.get_or_init(|| {
        std::env::var_os("EDITOR_ROOT")
            .map(PathBuf::from)
            .unwrap_or_else(|| std::env::current_dir().unwrap_or_default())
    })
    .clone()
}

/// A failing exit status for a program that could not be started at all.
#[cfg(unix)]
fn failed_status(code: i32) -> ExitStatus {
    use std::os::unix::process::ExitStatusExt;
    ExitStatus::from_raw(code << 8)
}

#[cfg(windows)]
fn failed_status(code: i32) -> ExitStatus {
    use std::os::windows::process::ExitStatusExt;
    ExitStatus::from_raw(code as u32)
}

#[cfg(not(any(unix, windows)))]
fn failed_status(_code: i32) -> ExitStatus {
    panic!("subprocesses are not available on this platform")
}

/// `capture`: run `program` with `args` and collect what it printed.
///
/// Racket runs it in the editor root and reads its output port; `Command`
/// does the same with `current_dir` and `Output`.
fn capture(root: &Path, program: &Path, args: &[String]) -> Output {
    let mut command = Command::new(program);
    command.args(args);
    if !root.as_os_str().is_empty() {
        command.current_dir(root);
    }
    match command.output() {
        Ok(output) => output,
        Err(err) => {
            eprintln!("cannot run {}: {err}", program.display());
            Output {
                status: failed_status(127),
                stdout: Vec::new(),
                stderr: format!("{err}\n").into_bytes(),
            }
        }
    }
}

/// `emit`: write one RUNT line to the editor's terminal.
fn emit(head: &[&str], body: &[String]) {
    let stdout = std::io::stdout();
    let mut out = stdout.lock();
    let _ = writeln!(out, "{}", head.join(" "));
    for line in body {
        let _ = writeln!(out, "{line}");
    }
    let _ = out.flush();
}

/// `test-lines` from update-table.rkt: the lines of a test file.
fn test_lines(path: &Path) -> Vec<String> {
    fs::read_to_string(path)
        .map(|text| text.lines().map(str::to_owned).collect())
        .unwrap_or_default()
}

/// `line-values` from update-table.rkt: the values written after `key`.
fn line_values(lines: &[String], key: &str) -> Vec<String> {
    lines
        .iter()
        .filter_map(|line| line.strip_prefix(key)?.strip_prefix(' ').map(str::to_owned))
        .collect()
}

/// `secs` from update-screen.rkt: seconds elapsed since `t0`.
fn secs(t0: Instant) -> f64 {
    t0.elapsed().as_secs_f64()
}

// ---------------------------------------------------------------------------
// Helpers standing in for Racket library calls
// ---------------------------------------------------------------------------

/// `find-system-path 'home-dir`.
fn home_dir() -> PathBuf {
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_default()
}

/// `last-n` from racket/list.
fn last_n<T>(items: &[T], n: usize) -> &[T] {
    &items[items.len().saturating_sub(n)..]
}

/// The `(?s:RESULT:(.*))$` match: everything after the first `RESULT:`.
fn result_tail(out: &str) -> Option<&str> {
    let at = out.find("RESULT:")?;
    Some(&out[at + "RESULT:".len()..])
}

/// The `^expect seconds-under ([0-9.]+)$` match.
fn seconds_under(line: &str) -> Option<f64> {
    let value = line.strip_prefix("expect seconds-under ")?;
    if value.is_empty() || !value.chars().all(|c| c.is_ascii_digit() || c == '.') {
        return None;
    }
    value.parse().ok()
}

/// The `^[a-z0-9-]+$` check.
fn valid_module_name(name: &str) -> bool {
    !name.is_empty()
        && name
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

/// The `#rx"[.]rkt$"` replacement with ".test".
fn test_path_for(modpath: &str) -> String {
    match modpath.strip_suffix(".rkt") {
        Some(stem) => format!("{stem}.test"),
        None => modpath.to_owned(),
    }
}

/// Run the module in a fresh Racket and read the `RESULT:` line it printed.
fn module_answer(modpath: &str, expr: &str) -> (Option<String>, String) {
    let racket = home_dir().join("opt/racket-full/bin/racket");
    let args = [
        "-l".to_owned(),
        "racket/base".to_owned(),
        "-e".to_owned(),
        // Racket's `~s` writes a string literal; `{:?}` is Rust's nearest form.
        format!("(require (file {modpath:?}))"),
        "-e".to_owned(),
        "(display \"RESULT:\")".to_owned(),
        "-e".to_owned(),
        format!("(write {expr})"),
    ];
    let output = capture(&editor_root(), &racket, &args);
    let out = String::from_utf8_lossy(&output.stdout).into_owned();
    let answer = if output.status.success() {
        result_tail(&out).map(|tail| tail.trim().to_owned())
    } else {
        None
    };
    (answer, out)
}

/// Shorten a line so it fits in the report.
fn indent_cut(l: &str) -> String {
    let cut: String = l.chars().take(100).collect();
    format!("    {cut}")
}

/// The result of one module test: Racket's `(list name seconds ok? message ...)`.
#[derive(Debug, Clone, PartialEq)]
pub struct ModuleTest {
    pub name: String,
    pub seconds: f64,
    pub ok: bool,
    pub messages: Vec<String>,
}

/// Run one test file and describe the result.
pub fn run_module_test(path: &Path) -> ModuleTest {
    let lines = test_lines(path);
    let one = |key: &str| -> String {
        line_values(&lines, key)
            .into_iter()
            .next()
            .unwrap_or_default()
    };
    let name = line_values(&lines, "test")
        .into_iter()
        .next()
        .unwrap_or_else(|| "unnamed".to_owned());
    let t0 = Instant::now();
    let (got, out) = module_answer(&one("module"), &one("call"));
    let seconds = secs(t0);
    let wanted: Vec<String> = lines
        .iter()
        .filter_map(|line| {
            line.strip_prefix("expect result equals ")
                .map(str::to_owned)
        })
        .collect();
    let limit = lines.iter().find_map(|line| seconds_under(line));
    let equal_ok = match (&got, wanted.first()) {
        (Some(got), Some(wanted)) => got == wanted,
        _ => false,
    };
    let time_ok = limit.map_or(true, |limit| seconds < limit);
    let ok = equal_ok && time_ok;

    let mut messages = vec![format!("    call {}", one("call"))];
    if !ok {
        match &got {
            Some(got) => {
                messages.push(format!(
                    "    expected {}",
                    wanted.first().map(String::as_str).unwrap_or("nothing")
                ));
                messages.push(format!("    got      {got}"));
            }
            None => {
                messages.push("    the call did not answer:".to_owned());
                let out_lines: Vec<&str> = out.split('\n').collect();
                messages.extend(last_n(&out_lines, 8).iter().map(|line| indent_cut(line)));
            }
        }
    }
    if let (Some(limit), false) = (limit, time_ok) {
        messages.push(format!("    took {seconds} s, the limit is {limit} s"));
    }

    ModuleTest {
        name,
        seconds,
        ok,
        messages,
    }
}

/// Record the answer of one call as a test, if it is a stable one.
pub fn do_record_module(name: &str, modpath: &str, expr: &str) -> i32 {
    let root = editor_root();
    let tpath = root.join(test_path_for(modpath));

    let red = |lines: &[String]| -> i32 {
        emit(&["RUNTD RECORD-MODULE", "RED"], lines);
        1
    };

    if !valid_module_name(name) {
        return red(&["the name holds only lower case letters, digits and minus signs".to_owned()]);
    }
    if tpath.exists() {
        return red(&[format!(
            "{} exists already; a recorded test is never overwritten",
            tpath.display()
        )]);
    }
    if !root.join(modpath).exists() {
        return red(&[format!("no such module: {modpath}")]);
    }

    let (first, out_a) = module_answer(modpath, expr);
    let (second, _) = module_answer(modpath, expr);

    let Some(a) = first else {
        let out_lines: Vec<&str> = out_a.split('\n').collect();
        let mut lines = vec!["the call did not answer:".to_owned()];
        lines.extend(last_n(&out_lines, 8).iter().map(|line| indent_cut(line)));
        return red(&lines);
    };
    if Some(&a) != second.as_ref() {
        return red(&[
            "the two runs answered differently, so the call is not a test:".to_owned(),
            indent_cut(&a),
            indent_cut(second.as_deref().unwrap_or("")),
        ]);
    }
    if a.starts_with("#<") || a.contains('\n') {
        return red(&[
            "the answer cannot be written as a stable line:".to_owned(),
            indent_cut(&a),
        ]);
    }

    let contents = format!(
        "test mod-{name}\nlevel 2\nmodule {modpath}\ncall {expr}\nexpect result equals {a}\nexpect seconds-under 20\n"
    );
    // Racket writes this through an output port with `#:exists 'truncate`;
    // `File::create` truncates and `write_all` writes the same bytes.
    let mut test_file = fs::File::create(&tpath).expect("create the recorded test");
    test_file
        .write_all(contents.as_bytes())
        .expect("write the recorded test");
    drop(test_file);

    let result = run_module_test(&tpath);
    if result.ok {
        emit(
            &["RUNTD RECORD-MODULE", "GREEN"],
            &[
                format!("    wrote {}", tpath.display()),
                format!("    answer {}", indent_cut(&a)),
            ],
        );
        0
    } else {
        fs::remove_file(&tpath).expect("remove the test that did not pass");
        let mut lines = vec!["the new test did not pass, so it was not kept:".to_owned()];
        lines.extend(result.messages);
        red(&lines)
    }
}
