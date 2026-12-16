//! Entry point for the `update` verb of the runtd command.
//!
//! The command discovers `.test` files below `editor`, runs them in parallel,
//! and reports the results.

use std::env;
use std::ffi::{OsStr, OsString};
use std::fs::{self, File};
use std::io::{self, BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::thread;
use std::time::Instant;

const TEST_SUFFIX: &str = ".test";
const LEVEL_FLAG: &str = "--level";
const ONLY_FLAG: &str = "--only";
const REPEAT_FLAG: &str = "--repeat";

/// The outcome of running one test file.
#[derive(Debug, Clone)]
struct TestResult {
    name: String,
    seconds: f64,
    ok: bool,
    details: Vec<String>,
}

impl TestResult {
    fn failed(name: String, message: &str) -> Self {
        Self {
            name,
            seconds: 0.0,
            ok: false,
            details: vec![message.to_string()],
        }
    }
}

/// Root of the editor tree, taken from `EDITOR_ROOT` and otherwise the
/// current directory.
fn editor_root() -> Option<PathBuf> {
    env::var_os("EDITOR_ROOT")
        .map(PathBuf::from)
        .or_else(|| env::current_dir().ok())
}

fn is_test_file(path: &Path) -> bool {
    path.file_name()
        .and_then(OsStr::to_str)
        .map_or(false, |name| name.ends_with(TEST_SUFFIX))
}

/// All regular files below `dir` for which `matches` holds, recursively.
fn find_files(dir: &Path, matches: &dyn Fn(&Path) -> bool) -> Vec<PathBuf> {
    let mut found = Vec::new();
    collect_files(dir, matches, &mut found);
    found
}

fn collect_files(dir: &Path, matches: &dyn Fn(&Path) -> bool, found: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        if kind.is_dir() {
            collect_files(&path, matches, found);
        } else if kind.is_file() && matches(&path) {
            found.push(path);
        }
    }
}

fn basename(path: &Path) -> String {
    path.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default()
}

fn display_name(path: &Path) -> String {
    editor_root()
        .and_then(|root| path.strip_prefix(root).ok().map(Path::to_path_buf))
        .unwrap_or_else(|| path.to_path_buf())
        .display()
        .to_string()
}

/// Level of a test file: a `level-<n>` path component, a `level<n>` file
/// stem, or a `level: <n>` header near the top of the file. Defaults to 0.
fn test_level(path: &Path) -> u32 {
    level_from_path(path)
        .or_else(|| level_from_contents(path))
        .unwrap_or(0)
}

fn level_from_path(path: &Path) -> Option<u32> {
    for component in path.components() {
        let text = component.as_os_str().to_string_lossy();
        let rest = text
            .strip_prefix("level-")
            .or_else(|| text.strip_prefix("level_"));
        if let Some(rest) = rest {
            if let Ok(level) = rest.parse() {
                return Some(level);
            }
        }
    }
    let stem = path.file_stem()?.to_string_lossy();
    let rest = stem.strip_prefix("level")?;
    let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
    digits.parse().ok()
}

fn level_from_contents(path: &Path) -> Option<u32> {
    let file = File::open(path).ok()?;
    let reader = BufReader::new(file);
    for line in reader.lines().take(40).flatten() {
        let line = line.trim();
        let line = line
            .trim_start_matches(|c: char| matches!(c, '#' | ';' | '/' | ' '))
            .trim();
        let rest = line
            .strip_prefix("level:")
            .or_else(|| line.strip_prefix("level "));
        if let Some(rest) = rest {
            let digits: String = rest
                .trim()
                .chars()
                .take_while(|c| c.is_ascii_digit())
                .collect();
            if let Ok(level) = digits.parse() {
                return Some(level);
            }
        }
    }
    None
}

/// Seconds elapsed since `start`.
fn secs(start: Instant) -> f64 {
    start.elapsed().as_secs_f64()
}

/// Tests at or below `level`, optionally narrowed to names containing `only`.
fn discover_tests(level: u32, only: Option<&str>) -> Vec<PathBuf> {
    let Some(root) = editor_root() else {
        return Vec::new();
    };
    let mut files = find_files(&root.join("editor"), &is_test_file);
    files.sort_by(|a, b| a.to_string_lossy().cmp(&b.to_string_lossy()));
    let wanted: Vec<PathBuf> = files
        .into_iter()
        .filter(|path| test_level(path) <= level)
        .collect();
    match only {
        Some(only) => wanted
            .into_iter()
            .filter(|path| basename(path).contains(only))
            .collect(),
        None => wanted,
    }
}

#[cfg(unix)]
fn is_executable(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    fs::metadata(path)
        .map(|metadata| metadata.is_file() && metadata.permissions().mode() & 0o111 != 0)
        .unwrap_or(false)
}

#[cfg(not(unix))]
fn is_executable(_path: &Path) -> bool {
    false
}

fn shebang(path: &Path) -> Option<(OsString, Option<OsString>)> {
    let file = File::open(path).ok()?;
    let mut line = String::new();
    BufReader::new(file).read_line(&mut line).ok()?;
    let rest = line.trim().strip_prefix("#!")?.trim();
    let mut parts = rest.split_whitespace();
    let interpreter = parts.next()?;
    let argument = parts.next();
    Some((OsString::from(interpreter), argument.map(OsString::from)))
}

fn test_command(path: &Path) -> Command {
    let mut command = if is_executable(path) {
        Command::new(path)
    } else if let Some((interpreter, argument)) = shebang(path) {
        let mut command = Command::new(interpreter);
        if let Some(argument) = argument {
            command.arg(argument);
        }
        command.arg(path);
        command
    } else {
        let mut command = Command::new("sh");
        command.arg(path);
        command
    };
    if let Some(parent) = path.parent() {
        command.current_dir(parent);
    }
    command
}

fn run_one_test(path: &Path) -> TestResult {
    let start = Instant::now();
    let name = display_name(path);
    let mut command = test_command(path);
    command.stdin(Stdio::null());
    match command.output() {
        Ok(output) => {
            let mut details = Vec::new();
            for line in String::from_utf8_lossy(&output.stdout).lines() {
                if !line.trim().is_empty() {
                    details.push(line.to_string());
                }
            }
            for line in String::from_utf8_lossy(&output.stderr).lines() {
                if !line.trim().is_empty() {
                    details.push(line.to_string());
                }
            }
            TestResult {
                name,
                seconds: secs(start),
                ok: output.status.success(),
                details,
            }
        }
        Err(err) => TestResult {
            name,
            seconds: secs(start),
            ok: false,
            details: vec![format!("failed to run: {err}")],
        },
    }
}

/// Runs every test file on its own thread and returns results in input order.
fn run_tests_parallel(files: &[PathBuf]) -> Vec<TestResult> {
    thread::scope(|scope| {
        let handles: Vec<_> = files
            .iter()
            .map(|path| scope.spawn(move || run_one_test(path)))
            .collect();
        files
            .iter()
            .zip(handles)
            .map(|(path, handle)| match handle.join() {
                Ok(result) => result,
                Err(_) => TestResult::failed(display_name(path), "test thread panicked"),
            })
            .collect()
    })
}

/// Runs the picked tests `repeat` times, stopping early after a failed batch
/// when repeating.
fn run_repeated(files: &[PathBuf], repeat: usize) -> Vec<TestResult> {
    let mut results: Vec<TestResult> = Vec::new();
    let mut i = 0;
    while i < repeat {
        if repeat > 1 && results.iter().any(|result| !result.ok) {
            break;
        }
        results.extend(run_tests_parallel(files));
        i += 1;
    }
    results
}

fn step_line(key: &str, seconds: f64, ok: bool) -> String {
    format!(
        "  {key:<48} {seconds:>8.2}s  {}",
        if ok { "ok" } else { "FAIL" }
    )
}

fn emit(header: &[String], lines: &[String]) {
    let mut out = io::stdout().lock();
    let _ = writeln!(out, "{}", header.join(" "));
    for line in lines {
        let _ = writeln!(out, "{line}");
    }
    let _ = out.flush();
}

/// Prints and summarises a batch of results. Returns whether every result
/// passed and at least one ran.
fn emit_results(
    title: &str,
    level: u32,
    results: &[TestResult],
    total: f64,
    with_details: bool,
) -> bool {
    let label = title.to_lowercase();
    let ok = !results.is_empty() && results.iter().all(|result| result.ok);

    let header = vec![
        format!("RUNTD {title}"),
        format!(
            "LEVEL {level}  {}  {total:.3} s",
            if ok { "GREEN" } else { "RED" }
        ),
    ];
    let mut lines = Vec::new();
    if results.is_empty() {
        lines.push("no test files at this level".to_string());
    } else {
        for result in results {
            lines.push(step_line(
                &format!("{label}:{}", result.name),
                result.seconds,
                result.ok,
            ));
            if with_details {
                lines.extend(result.details.iter().cloned());
            }
        }
    }
    emit(&header, &lines);

    let failed = results.iter().filter(|result| !result.ok).count();
    println!("runs {}  failed {}", results.len(), failed);
    ok
}

/// Runs the test files at or below `level`, optionally only names containing
/// `only`, and repeats the suite.
fn do_test(level: u32, only: Option<&str>, repeat: usize) -> i32 {
    let picked = discover_tests(level, only);
    let start = Instant::now();
    let results = run_repeated(&picked, repeat);
    let total = secs(start);
    if emit_results("TEST", level, &results, total, true) {
        0
    } else {
        1
    }
}

/// Re-runs the tests at or below `level`.
fn do_update(level: u32) -> i32 {
    let picked = discover_tests(level, None);
    let start = Instant::now();
    let results = run_repeated(&picked, 1);
    let total = secs(start);
    if emit_results("UPDATE", level, &results, total, false) {
        0
    } else {
        1
    }
}

/// The value following `flag`, or after `flag=` in a single argument.
fn arg_value<'a>(args: &'a [String], flag: &str) -> Option<&'a str> {
    let mut iter = args.iter();
    while let Some(arg) = iter.next() {
        if arg == flag {
            return iter.next().map(String::as_str);
        }
        if let Some(value) = arg
            .strip_prefix(flag)
            .and_then(|rest| rest.strip_prefix('='))
        {
            return Some(value);
        }
    }
    None
}

/// The level argument: `--level N` first, then the first positional number.
fn level_of(args: &[String]) -> u32 {
    if let Some(value) = arg_value(args, LEVEL_FLAG) {
        if let Ok(level) = value.parse() {
            return level;
        }
    }
    let mut i = 1;
    while i < args.len() {
        let arg = &args[i];
        if arg.starts_with("--") {
            if !arg.contains('=') {
                i += 1;
            }
        } else if let Ok(level) = arg.parse() {
            return level;
        }
        i += 1;
    }
    0
}

/// Runs one runtd verb and returns the process exit code.
pub fn run(args: &[String]) -> i32 {
    let Some(verb) = args.first() else {
        emit(
            &["RUNTD".to_string(), "RED".to_string()],
            &["usage: runtd <verb> [args...]".to_string()],
        );
        return 1;
    };
    match verb.as_str() {
        "update" => do_update(level_of(args)),
        "test" => {
            let repeat = arg_value(args, REPEAT_FLAG)
                .and_then(|value| value.parse::<f64>().ok())
                .map(|n| n.max(1.0).ceil() as usize)
                .unwrap_or(1);
            do_test(level_of(args), arg_value(args, ONLY_FLAG), repeat)
        }
        other => {
            emit(
                &[format!("RUNTD {}", other.to_uppercase())],
                &["not built yet".to_string()],
            );
            0
        }
    }
}
