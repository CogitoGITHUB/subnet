//! Test driver entry points: run one test file through the editor, judge the
//! screen it drew, and run a batch of tests in parallel.

use std::any::Any;
use std::cell::RefCell;
use std::collections::VecDeque;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{SystemTime, UNIX_EPOCH};

// The modules that keep the helpers this file calls.
#[allow(dead_code)]
#[path = "update-drive-live.rs"]
mod update_drive_live;
#[allow(dead_code)]
#[path = "update-drive-pty.rs"]
mod update_drive_pty;
#[allow(dead_code)]
#[path = "update-drive-why.rs"]
mod update_drive_why;
#[allow(dead_code)]
#[path = "update-evidence.rs"]
mod update_evidence;
#[allow(dead_code)]
#[path = "update-module.rs"]
mod update_module;
#[allow(dead_code)]
#[path = "update-screen.rs"]
mod update_screen;

/// The result of one test: its name, how long it took, whether it passed, and
/// the detail lines describing what happened.
#[derive(Clone, Debug)]
pub struct TestOutcome {
    pub name: String,
    pub seconds: f64,
    pub ok: bool,
    pub details: Vec<String>,
}

type Verdict = (bool, String);

/// Evidence from the most recent test, shared between the driver entry points.
static LAST_EVIDENCE: Mutex<Vec<String>> = Mutex::new(Vec::new());

thread_local! {
    // Trace log of the test running on this thread, if any.
    static CURRENT_TRACE_FILE: RefCell<Option<PathBuf>> = const { RefCell::new(None) };
}

/// Puts a trace file in place for the duration of a test and restores the
/// previous one afterwards, including when the test panics.
struct TraceScope {
    previous: Option<PathBuf>,
}

impl TraceScope {
    fn enter(path: PathBuf) -> Self {
        let previous = CURRENT_TRACE_FILE.with(|current| current.borrow_mut().replace(path));
        Self { previous }
    }
}

impl Drop for TraceScope {
    fn drop(&mut self) {
        let previous = self.previous.take();
        CURRENT_TRACE_FILE.with(|current| *current.borrow_mut() = previous);
    }
}

// ---------------------------------------------------------------------------
// Entry points
// ---------------------------------------------------------------------------

pub fn run_test(path: &Path) -> TestOutcome {
    if !line_values(&test_lines(path), "module").is_empty() {
        run_module_test(path)
    } else {
        run_key_test(path)
    }
}

fn run_key_test(path: &Path) -> TestOutcome {
    let lines = test_lines(path);

    let name = line_values(&lines, "test")
        .into_iter()
        .next()
        .unwrap_or_else(|| "unnamed".to_string());
    let page = line_values(&lines, "file")
        .into_iter()
        .next()
        .unwrap_or_else(|| "test.run".to_string());

    let input: String = lines
        .iter()
        .map(|line| {
            if let Some(rest) = line.strip_prefix("keys ") {
                rest.split_whitespace().map(key_bytes).collect()
            } else if let Some(rest) = line.strip_prefix("type ") {
                rest.to_string()
            } else {
                String::new()
            }
        })
        .collect();

    let dir = make_temp_dir("runtd-test");
    let copy = dir.join(&page);
    fs::copy(editor_root().join(&page), &copy).expect("copy test page");

    let keys_file = path_to_string(&dir.join("keys.bin"));
    let out = path_to_string(&dir.join("out.bin"));
    let out1 = path_to_string(&dir.join("mid.bin"));
    fs::write(&keys_file, &input).expect("write keys");

    if has_line(&lines, "repo git") {
        let git = find_executable_path("git");
        let _ = capture(&dir, git.as_deref(), &["init", "-q"]);
        let _ = capture(&dir, git.as_deref(), &["add", "-A"]);
        let _ = capture(
            &dir,
            git.as_deref(),
            &[
                "-c",
                "user.name=t",
                "-c",
                "user.email=t@t",
                "commit",
                "-q",
                "-m",
                "init",
            ],
        );
    }

    let trace_start = trace_size();
    let t0 = now_ms();

    let chunks: Vec<String> = lines
        .iter()
        .flat_map(|line| {
            if let Some(rest) = line.strip_prefix("keys ") {
                rest.split_whitespace().map(key_bytes).collect::<Vec<_>>()
            } else if let Some(rest) = line.strip_prefix("type ") {
                vec![rest.to_string()]
            } else {
                Vec::new()
            }
        })
        .collect();

    let code_file = path_to_string(&dir.join("code.txt"));
    drive_editor(
        &dir,
        &path_to_string(&copy),
        &chunks,
        &out,
        &out1,
        &code_file,
    );

    live("driver returned");
    let seconds = secs(t0);

    let raw = if Path::new(&out).exists() {
        fs::read(&out).unwrap_or_default()
    } else {
        Vec::new()
    };

    live("plain screen");
    let rawf = last_frame(&bytes_to_string_utf8(&raw, '?'));
    let screen = plain_screen(&rawf);
    let file_text = fs::read_to_string(&copy).unwrap_or_default();

    live("judging");
    let verdicts: Vec<Verdict> = lines
        .iter()
        .filter(|line| line.starts_with("expect "))
        .map(|line| judge(line, &screen, &file_text, seconds, &rawf))
        .collect();

    let ok = !verdicts.is_empty() && verdicts.iter().all(|(passed, _)| *passed);

    live("diagnosing");
    let evidence = if !ok || has_line(&lines, "record") {
        evidence_lines(&dir, &out, &lines, &verdicts, &screen, trace_start)
    } else {
        Vec::new()
    };
    *LAST_EVIDENCE.lock().unwrap() = evidence.clone();

    let mut why_full = Vec::new();
    if !ok {
        let mut diagnoses = diagnose(&code_file, &out, &out1);
        diagnoses.extend(err_where(&screen));
        why_full.extend(
            diagnoses
                .into_iter()
                .filter(|line| !line.starts_with("    >")),
        );

        why_full.extend(trace_since(trace_start));

        why_full.push("    mode after each key:".to_string());
        let keys = line_values(&lines, "keys").join(" ");
        let key_words: Vec<String> = keys.split_whitespace().map(str::to_string).collect();
        why_full.extend(
            key_modes(&dir, &key_words)
                .into_iter()
                .map(|line| line.split(" | ").next().unwrap_or("").to_string()),
        );

        if has_line(&lines, "repo git") {
            why_full.push("    undo commits of the temp repo:".to_string());
            let git = find_executable_path("git");
            let (_, log) = capture(&dir, git.as_deref(), &["log", "--format=%h %s", "run-undo"]);
            let log_lines: Vec<&str> = log.split('\n').collect();
            for line in first_n(&log_lines, 6) {
                why_full.push(format!("    c {}", line));
            }
        }

        why_full.push("    file head, first 6 lines:".to_string());
        let visible_text = visible(&file_text);
        let head_lines: Vec<&str> = visible_text.split('\n').collect();
        for line in first_n(&head_lines, 6) {
            for wrapped in wrap_text(line) {
                why_full.push(format!("    f {}", wrapped));
            }
        }
    }

    let _ = fs::write(
        home_dir().join(format!(".run-last-test-{}.txt", name)),
        &screen,
    );

    let why: Vec<String> = why_full
        .into_iter()
        .filter(|line| {
            line.starts_with("    error ")
                || line.starts_with("    e ")
                || (line.contains("cause:") && !line.contains("exit code 0"))
        })
        .collect();

    if has_line(&lines, "record") {
        let _ = fs::write(home_dir().join(".run-record-screen.txt"), &screen);
        let _ = fs::write(home_dir().join(".run-record-raw.txt"), &rawf);
        let _ = fs::write(home_dir().join(".run-record-file.txt"), &file_text);
    }

    if env::var_os("CONSOLE_FRAMES").is_some() {
        let all = if Path::new(&out).exists() {
            bytes_to_string_utf8(&fs::read(&out).unwrap_or_default(), '?')
        } else {
            String::new()
        };
        let rows: Vec<String> = all
            .split("\u{1b}[?2026h")
            .enumerate()
            .map(|(i, part)| {
                let text = plain_screen(part);
                format!(
                    "frame {} len {} visual-general {} modes-popup {} grey {} white {}",
                    i,
                    text.chars().count(),
                    text.contains("visual general"),
                    modes_switch(&text),
                    part.matches("\u{1b}[90m").count(),
                    part.matches("\u{1b}[97m").count()
                )
            })
            .collect();
        let _ = fs::write(home_dir().join("run-frames-summary.txt"), rows.join("\n"));
    }

    live("deleting temp folder");
    remove_tree(&dir);

    live("building report");
    let shown: Vec<String> = screen.split('\n').take(24).map(str::to_string).collect();

    let mut details = Vec::new();
    details.push(format!(
        "    keys {}",
        line_values(&lines, "keys").join(" ")
    ));
    for (passed, message) in &verdicts {
        if !passed {
            details.push(format!(
                "    {}{}",
                if *passed { "ok   " } else { "FAIL " },
                message
            ));
        }
    }
    if !ok {
        details.extend(seen_lines(&shown, &verdicts, &file_text));
        details.extend(evidence);
    }
    details.extend(why);

    TestOutcome {
        name,
        seconds,
        ok,
        details,
    }
}

/// Remove a file or a directory tree, ignoring errors.
pub fn remove_tree<P: AsRef<Path>>(path: P) {
    let path = path.as_ref();
    if path.is_dir() {
        let _ = fs::remove_dir_all(path);
    } else {
        let _ = fs::remove_file(path);
    }
}

/// How many test workers this machine can run at once.
pub fn cores() -> usize {
    let fallback = thread::available_parallelism()
        .map(|count| count.get())
        .unwrap_or(1);
    Command::new("nproc")
        .output()
        .ok()
        .and_then(|output| {
            String::from_utf8_lossy(&output.stdout)
                .trim()
                .parse::<usize>()
                .ok()
        })
        .unwrap_or(fallback)
}

pub fn run_tests_parallel(paths: &[PathBuf]) -> Vec<Option<TestOutcome>> {
    let slots: Arc<Mutex<Vec<Option<TestOutcome>>>> = Arc::new(Mutex::new(vec![None; paths.len()]));

    let is_module = |path: &Path| !line_values(&test_lines(path), "module").is_empty();
    let (mods, keys): (Vec<(usize, PathBuf)>, Vec<(usize, PathBuf)>) = paths
        .iter()
        .cloned()
        .enumerate()
        .partition(|(_, path)| is_module(path));

    let todo: Arc<Mutex<VecDeque<(usize, PathBuf)>>> =
        Arc::new(Mutex::new(keys.into_iter().chain(mods).collect()));

    let workers = env::var("CONSOLE_JOBS")
        .ok()
        .and_then(|value| value.parse::<usize>().ok())
        .unwrap_or_else(|| 2 * cores())
        .max(1);

    let mut pool = Vec::with_capacity(workers);
    for _ in 0..workers {
        let todo = Arc::clone(&todo);
        let slots = Arc::clone(&slots);
        pool.push(thread::spawn(move || loop {
            let next = todo.lock().unwrap().pop_front();
            let Some((index, path)) = next else {
                break;
            };
            let outcome = run_one_test(index, &path);
            slots.lock().unwrap()[index] = Some(outcome);
        }));
    }

    for handle in pool {
        let _ = handle.join();
    }

    let slots = Arc::try_unwrap(slots).unwrap_or_else(|_| unreachable!());
    slots.into_inner().unwrap()
}

fn run_one_test(index: usize, path: &Path) -> TestOutcome {
    let name = path_to_string(path);
    live(&format!("test {} start", name));

    let trace_file = home_dir().join(format!(".run-trace-{}.log", index));
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let _ = fs::remove_file(&trace_file);
        let _scope = TraceScope::enter(trace_file.clone());
        run_test(path)
    }));

    let outcome = result.unwrap_or_else(|payload| TestOutcome {
        name: name.clone(),
        seconds: 0.0,
        ok: false,
        details: vec![format!("    the test crashed: {}", panic_message(payload))],
    });

    live(&format!("test {} done", outcome.name));
    outcome
}

// ---------------------------------------------------------------------------
// Small std-only helpers
// ---------------------------------------------------------------------------

fn has_line(lines: &[String], needle: &str) -> bool {
    lines.iter().any(|line| line == needle)
}

fn first_n<T: Clone>(items: &[T], n: usize) -> Vec<T> {
    items.iter().take(n).cloned().collect()
}

fn path_to_string(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

fn home_dir() -> PathBuf {
    env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."))
}

fn make_temp_dir(prefix: &str) -> PathBuf {
    static COUNTER: AtomicUsize = AtomicUsize::new(0);
    let counter = COUNTER.fetch_add(1, Ordering::Relaxed);
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let dir = env::temp_dir().join(format!(
        "{}-{}-{}-{}",
        prefix,
        std::process::id(),
        stamp,
        counter
    ));
    fs::create_dir_all(&dir).expect("create temp directory");
    dir
}

fn now_ms() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs_f64()
        * 1000.0
}

fn secs(t0: f64) -> f64 {
    (now_ms() - t0) / 1000.0
}

fn find_executable_path(name: &str) -> Option<PathBuf> {
    if name.contains('/') {
        let path = PathBuf::from(name);
        return path.is_file().then_some(path);
    }
    env::var_os("PATH").and_then(|paths| {
        env::split_paths(&paths)
            .map(|dir| dir.join(name))
            .find(|candidate| candidate.is_file())
    })
}

/// Run a program in `dir` and return its exit code and standard output.
fn capture(dir: &Path, exe: Option<&Path>, args: &[&str]) -> (i32, String) {
    let Some(exe) = exe else {
        return (-1, String::new());
    };
    match Command::new(exe).args(args).current_dir(dir).output() {
        Ok(output) => (
            output.status.code().unwrap_or(-1),
            String::from_utf8_lossy(&output.stdout).into_owned(),
        ),
        Err(_) => (-1, String::new()),
    }
}

/// `bytes->string/utf-8` with an explicit replacement character.
fn bytes_to_string_utf8(bytes: &[u8], replacement: char) -> String {
    let mut text = String::new();
    let mut rest = bytes;
    loop {
        match std::str::from_utf8(rest) {
            Ok(valid) => {
                text.push_str(valid);
                break;
            }
            Err(error) => {
                let valid = error.valid_up_to();
                text.push_str(std::str::from_utf8(&rest[..valid]).unwrap_or(""));
                text.push(replacement);
                let skip = error.error_len().unwrap_or(rest.len() - valid);
                rest = &rest[valid + skip..];
            }
        }
    }
    text
}

/// Whether `text` contains `modes <one char> switch`.
fn modes_switch(text: &str) -> bool {
    text.match_indices("modes ").any(|(index, _)| {
        let rest = &text[index + "modes ".len()..];
        let mut chars = rest.chars();
        matches!(chars.next(), Some(c) if c != '\n') && chars.as_str().starts_with(" switch")
    })
}

fn panic_message(payload: Box<dyn Any + Send>) -> String {
    if let Some(message) = payload.downcast_ref::<&str>() {
        (*message).to_string()
    } else if let Some(message) = payload.downcast_ref::<String>() {
        message.clone()
    } else {
        "unknown".to_string()
    }
}

// ---------------------------------------------------------------------------
// Helpers provided by the other update modules
//
// These are the call shapes this file uses. Each one is implemented in its own
// module; nothing here is wired into the editor.
// ---------------------------------------------------------------------------

fn test_lines(path: &Path) -> Vec<String> {
    update_screen::test_lines(path).unwrap_or_default()
}

fn line_values(lines: &[String], key: &str) -> Vec<String> {
    update_screen::line_values(lines, key)
}

fn run_module_test(path: &Path) -> TestOutcome {
    let result = update_module::run_module_test(path);
    TestOutcome {
        name: result.name,
        seconds: result.seconds,
        ok: result.ok,
        details: result.messages,
    }
}

fn drive_editor(dir: &Path, copy: &str, chunks: &[String], out: &str, out1: &str, code_file: &str) {
    update_drive_pty::drive_editor(
        dir,
        copy,
        chunks,
        Path::new(out),
        Path::new(out1),
        Path::new(code_file),
    );
}

fn live(message: &str) {
    let console_live = std::env::var_os("CONSOLE_LIVE").is_some();
    if update_drive_live::wanted(console_live, message) {
        live_print(message);
    }
}

/// Prints one live line with the time since the previous one.
fn live_print(message: &str) {
    use std::io::Write;
    use std::sync::OnceLock;

    static LIVE_LAST: OnceLock<Mutex<f64>> = OnceLock::new();
    let last = LIVE_LAST.get_or_init(|| Mutex::new(now_ms()));
    let now = now_ms();
    let mut previous = last.lock().unwrap();
    let elapsed = (now - *previous) / 1000.0;
    *previous = now;

    let mut err = std::io::stderr().lock();
    let _ = writeln!(err, "  live +{:.1}s {}", elapsed, message);
    let _ = err.flush();
}

fn last_frame(raw: &str) -> String {
    update_screen::last_frame(raw).to_string()
}

fn plain_screen(raw: &str) -> String {
    update_screen::plain_screen(raw)
}

fn judge(line: &str, screen: &str, file_text: &str, seconds: f64, rawf: &str) -> Verdict {
    update_screen::judge(line, screen, file_text, seconds, rawf)
}

fn evidence_lines(
    dir: &Path,
    out: &str,
    lines: &[String],
    verdicts: &[Verdict],
    screen: &str,
    trace_start: usize,
) -> Vec<String> {
    update_evidence::evidence_lines(
        dir,
        Path::new(out),
        lines,
        verdicts,
        screen,
        trace_start as u64,
    )
}

fn diagnose(code_file: &str, out: &str, out1: &str) -> Vec<String> {
    update_drive_why::diagnose(Path::new(code_file), Path::new(out), Path::new(out1))
}

fn err_where(screen: &str) -> Vec<String> {
    update_drive_why::err_where(screen)
}

fn key_modes(dir: &Path, keys: &[String]) -> Vec<String> {
    let refs: Vec<&str> = keys.iter().map(String::as_str).collect();
    update_screen::key_modes(dir, &refs)
}

fn trace_size() -> usize {
    update_screen::trace_size() as usize
}

fn trace_since(start: usize) -> Vec<String> {
    update_screen::trace_since(start as u64)
}

fn seen_lines(shown: &[String], verdicts: &[Verdict], file_text: &str) -> Vec<String> {
    update_drive_why::seen_lines(shown, verdicts, file_text)
}

fn wrap_text(text: &str) -> Vec<String> {
    update_drive_why::wrap_text(text)
}

fn visible(text: &str) -> String {
    update_screen::visible(text)
}

fn key_bytes(key: &str) -> String {
    update_screen::key_bytes(key).to_string()
}

fn editor_root() -> PathBuf {
    std::env::var_os("EDITOR_ROOT")
        .map(PathBuf::from)
        .or_else(|| std::env::current_dir().ok())
        .unwrap_or_else(|| PathBuf::from("."))
}
