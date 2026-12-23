//! run.rs -- the public face of the process substrate (F-2): argv lists
//! only, explicit cwd, allowlisted env, whole-tree kill on cancel. Every
//! wait ends on an EVENT (child status line, EOF, or cancel); there are
//! no timeouts, no polls, no sleeps in the wait itself (D-015). A hung
//! operation is visible (last progress event) and ended by explicit
//! cancel, never by a clock.
//!
//! The completion signal is a status line the wrapper writes to a fifo as
//! its last act (EXIT:<code>), never the process waiter: under this proot,
//! waiting on the child misses deaths of setsid-wrapped children that exit
//! fast, while direct children are fine. The wrapper opens the fifo first
//! and writes last, so the line cannot be missed; death before the open
//! strands only the opener thread, which a cancel makes irrelevant. Exit
//! codes come from the parsed line (setsid itself exits 0). Pipe EOF
//! starvation is handled by redirect mode, whose files always reach EOF.
//!
//! This module is the ENTRY POINT and the facade: the composition of the
//! process substrate. The two modes (pipes and files) differ only in where
//! the output comes from, so both read the same prelude, the same wait door
//! and the same refusal. The START/END records stay here because they
//! narrate the run as a whole.

use std::collections::VecDeque;
use std::env;
use std::fmt;
use std::fs::{self, File, OpenOptions};
use std::io::{self, BufRead, BufReader, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{mpsc, Arc, Condvar, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// Lines of tail output kept per stream when nothing else is configured.
pub const DEFAULT_CAPTURED_LINES: usize = 20;

/// The shell prelude every child runs. It opens the status fifo first and
/// writes the exit code to it last, so a reader can never miss the line:
///
/// * `$1` is the status fifo, `$2` the program and the rest its argv.
/// * `exec 3>"$fifo"` blocks until a reader is present (the opener thread).
/// * the code is the wrapper's own exit status, which setsid forwards.
const STATUS_SCRIPT: &str = r#"fifo=$1
shift
exec 3>"$fifo"
"$@"
code=$?
echo "EXIT:$code" >&3
exit "$code"
"#;

/// How long the optional live tail waits at EOF before looking again.
const LIVE_TAIL_PAUSE: Duration = Duration::from_millis(300);

// ---------------------------------------------------------------------------
// Parameters. Racket parameters become process-wide settings here: the
// captured-line bound is an atomic and the run log is a shared port.

static CAPTURED_LINES: AtomicUsize = AtomicUsize::new(DEFAULT_CAPTURED_LINES);

/// Lines of tail output kept per stream; default 20.
pub fn current_captured_lines() -> usize {
    CAPTURED_LINES.load(Ordering::SeqCst)
}

/// Set the captured-line bound (must be positive).
pub fn set_current_captured_lines(lines: usize) {
    assert!(lines > 0, "captured lines must be positive");
    CAPTURED_LINES.store(lines, Ordering::SeqCst);
}

/// A shared writer, the Rust equivalent of a Racket output port.
pub type OutputPort = Arc<Mutex<Box<dyn Write + Send>>>;
/// The run log port: when set, full output streams here line by line.
pub type LogPort = OutputPort;

static RUN_LOG: Mutex<Option<LogPort>> = Mutex::new(None);

/// When set, full output streams here line by line (bounded memory).
pub fn current_run_log_port() -> Option<LogPort> {
    RUN_LOG.lock().ok().and_then(|guard| guard.clone())
}

/// Set or clear the run log port.
pub fn set_current_run_log_port(port: Option<LogPort>) {
    if let Ok(mut guard) = RUN_LOG.lock() {
        *guard = port;
    }
}

static ERROR_PORT: Mutex<Option<OutputPort>> = Mutex::new(None);

struct StderrWriter;

impl Write for StderrWriter {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        io::stderr().write(buf)
    }
    fn flush(&mut self) -> io::Result<()> {
        io::stderr().flush()
    }
}

fn current_error_port() -> OutputPort {
    match ERROR_PORT.lock() {
        Ok(guard) => match guard.as_ref() {
            Some(port) => port.clone(),
            None => Arc::new(Mutex::new(Box::new(StderrWriter) as Box<dyn Write + Send>)),
        },
        Err(_) => Arc::new(Mutex::new(Box::new(StderrWriter) as Box<dyn Write + Send>)),
    }
}

/// Set or clear the error port (the equivalent of parameterizing
/// `current-error-port`).
pub fn set_current_error_port(port: Option<OutputPort>) {
    if let Ok(mut guard) = ERROR_PORT.lock() {
        *guard = port;
    }
}

fn write_error_line(line: &str) {
    let port = current_error_port();
    let locked = port.lock();
    if let Ok(mut writer) = locked {
        let _ = writeln!(writer, "{line}");
        let _ = writer.flush();
    }
}

fn display_result_to(port: &OutputPort, lines: &[String]) {
    if let Ok(mut writer) = port.lock() {
        for line in lines {
            let _ = writeln!(writer, "{line}");
        }
        let _ = writer.flush();
    }
}

// ---------------------------------------------------------------------------
// Results and errors.

/// The outcome of a finished run.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RunResult {
    /// Process exit code.
    pub exit: i32,
    /// Last N lines of stdout, oldest first.
    pub stdout_lines: Vec<String>,
    /// Last N lines of stderr, oldest first.
    pub stderr_lines: Vec<String>,
}

impl RunResult {
    pub fn exit(&self) -> i32 {
        self.exit
    }
    pub fn stdout_lines(&self) -> &[String] {
        &self.stdout_lines
    }
    pub fn stderr_lines(&self) -> &[String] {
        &self.stderr_lines
    }
}

/// The kind of a state failure (Racket's `state-kind/c`). A newtype over a
/// string keeps the vocabulary open without inventing variants.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StateKind(pub &'static str);

impl StateKind {
    pub const CONFIG: StateKind = StateKind("config");
    pub const INTERNAL: StateKind = StateKind("internal");
    pub const FETCH: StateKind = StateKind("fetch");
    pub const CANCELLED: StateKind = StateKind("cancelled");
}

impl fmt::Display for StateKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.0)
    }
}

/// A value attached to a state error field: either one line of text or a
/// list of lines (the Racket code puts both strings and lists there).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FieldValue {
    Text(String),
    List(Vec<String>),
}

impl FieldValue {
    pub fn as_text(&self) -> Option<&str> {
        match self {
            FieldValue::Text(text) => Some(text),
            FieldValue::List(_) => None,
        }
    }
    pub fn as_list(&self) -> Option<&[String]> {
        match self {
            FieldValue::List(items) => Some(items),
            FieldValue::Text(_) => None,
        }
    }
}

impl fmt::Display for FieldValue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            FieldValue::Text(text) => f.write_str(text),
            FieldValue::List(items) => {
                f.write_str("(")?;
                for (index, item) in items.iter().enumerate() {
                    if index > 0 {
                        f.write_str(" ")?;
                    }
                    write!(f, "{item:?}")?;
                }
                f.write_str(")")
            }
        }
    }
}

/// A named failure of the package manager, the Rust equivalent of
/// `exn:fail:state`.
#[derive(Clone, Debug)]
pub struct StateError {
    pub kind: StateKind,
    pub location: String,
    pub message: String,
    pub fields: Vec<(String, FieldValue)>,
    /// True for a cancellation (Racket's `cancelled-error?`).
    pub cancelled: bool,
}

impl StateError {
    pub fn field(&self, name: &str) -> Option<&FieldValue> {
        self.fields
            .iter()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value)
    }
    pub fn is_cancelled(&self) -> bool {
        self.cancelled
    }
}

impl fmt::Display for StateError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {} ({})", self.kind, self.message, self.location)?;
        for (key, value) in &self.fields {
            write!(f, " {key}={value}")?;
        }
        Ok(())
    }
}

impl std::error::Error for StateError {}

/// Construct a state failure (the Racket code raises it; here it is
/// returned).
pub fn raise_state_error(
    kind: StateKind,
    location: &str,
    what: &str,
    fields: Vec<(String, FieldValue)>,
) -> StateError {
    StateError {
        kind,
        location: location.to_string(),
        message: what.to_string(),
        fields,
        cancelled: false,
    }
}

/// Construct a cancellation failure.
pub fn raise_cancelled(operation: &str, completed: Vec<String>, rest: Vec<String>) -> StateError {
    StateError {
        kind: StateKind::CANCELLED,
        location: "spawn-and-wait".to_string(),
        message: format!("cancelled: {operation}"),
        fields: vec![
            (
                "operation".to_string(),
                FieldValue::Text(operation.to_string()),
            ),
            ("completed".to_string(), FieldValue::List(completed)),
            ("result".to_string(), FieldValue::List(rest)),
        ],
        cancelled: true,
    }
}

fn command_failed(
    kind: StateKind,
    operation: &str,
    exe: &Path,
    argv: &[String],
    what: &str,
) -> StateError {
    raise_state_error(
        kind,
        "spawn-and-wait",
        what,
        vec![
            (
                "operation".to_string(),
                FieldValue::Text(operation.to_string()),
            ),
            (
                "command".to_string(),
                FieldValue::Text(command_text(exe, argv)),
            ),
        ],
    )
}

fn state_io_error(
    kind: StateKind,
    operation: &str,
    exe: &Path,
    argv: &[String],
    context: &str,
    error: &io::Error,
) -> StateError {
    raise_state_error(
        kind,
        "spawn-and-wait",
        &format!("{context}: {error}"),
        vec![
            (
                "operation".to_string(),
                FieldValue::Text(operation.to_string()),
            ),
            (
                "command".to_string(),
                FieldValue::Text(command_text(exe, argv)),
            ),
        ],
    )
}

// ---------------------------------------------------------------------------
// Cancellation. Racket cancels with an event; the nearest std equivalent is
// a shared flag with a condition variable, so a cancel waiter blocks instead
// of polling.

#[derive(Clone, Default)]
pub struct CancelSource {
    inner: Arc<CancelInner>,
}

#[derive(Default)]
struct CancelInner {
    fired: Mutex<bool>,
    cond: Condvar,
}

impl CancelSource {
    pub fn new() -> Self {
        Self::default()
    }

    /// Fire the source; every waiter wakes.
    pub fn trigger(&self) {
        if let Ok(mut fired) = self.inner.fired.lock() {
            *fired = true;
            self.inner.cond.notify_all();
        }
    }

    pub fn is_fired(&self) -> bool {
        self.inner
            .fired
            .lock()
            .map(|fired| *fired)
            .unwrap_or(false)
    }

    /// Block until the source fires or `done` is set.
    fn wait_until_fired_or(&self, done: &AtomicBool) {
        let Ok(mut fired) = self.inner.fired.lock() else {
            return;
        };
        while !*fired && !done.load(Ordering::SeqCst) {
            match self.inner.cond.wait(fired) {
                Ok(guard) => fired = guard,
                Err(_) => return,
            }
        }
    }

    fn wake_waiters(&self) {
        self.inner.cond.notify_all();
    }
}

/// A progress callback, called once per captured output line.
pub type ProgressFn = Arc<dyn Fn(&str) + Send + Sync>;

/// Options shared by both run modes.
#[derive(Clone)]
pub struct RunOptions {
    pub cwd: PathBuf,
    pub kind: StateKind,
    pub operation: String,
    pub env: Vec<(String, String)>,
    pub cancel: Option<CancelSource>,
    pub on_progress: Option<ProgressFn>,
}

impl RunOptions {
    pub fn new(cwd: impl Into<PathBuf>, kind: StateKind, operation: impl Into<String>) -> Self {
        RunOptions {
            cwd: cwd.into(),
            kind,
            operation: operation.into(),
            env: Vec::new(),
            cancel: None,
            on_progress: None,
        }
    }

    pub fn with_env(mut self, name: impl Into<String>, value: impl Into<String>) -> Self {
        self.env.push((name.into(), value.into()));
        self
    }

    pub fn with_cancel(mut self, cancel: CancelSource) -> Self {
        self.cancel = Some(cancel);
        self
    }

    pub fn with_progress<F>(mut self, on_progress: F) -> Self
    where
        F: Fn(&str) + Send + Sync + 'static,
    {
        self.on_progress = Some(Arc::new(on_progress));
        self
    }
}

// ---------------------------------------------------------------------------
// Redaction and small formatting helpers.

const SENSITIVE_KEYS: &[&str] = &[
    "token",
    "secret",
    "password",
    "passwd",
    "api_key",
    "apikey",
    "credential",
    "authorization",
    "auth",
];

const REDACTED: &str = "<redacted>";

/// Remove credentials from a line before it reaches a tail, the log or the
/// console: URL userinfo and `key=value` pairs with a sensitive key.
fn redact_credentials(line: &str) -> String {
    let urls = redact_urls(line);
    redact_assignments(&urls)
}

fn redact_urls(input: &str) -> String {
    let mut result = String::new();
    let mut rest = input;
    while let Some(index) = rest.find("://") {
        let (before, after) = rest.split_at(index + 3);
        result.push_str(before);
        let stop = after.find(|c: char| c == '@' || c == '/' || c == '?' || c == '#' || c.is_whitespace());
        match stop {
            Some(position) if after.as_bytes().get(position) == Some(&b'@') => {
                result.push_str(REDACTED);
                rest = &after[position..];
            }
            _ => {
                rest = after;
            }
        }
    }
    result.push_str(rest);
    result
}

fn redact_assignments(input: &str) -> String {
    let mut words = Vec::new();
    for word in input.split(' ') {
        if let Some(equals) = word.find('=') {
            let (key, value) = word.split_at(equals);
            let lower = key.to_ascii_lowercase();
            if !value.is_empty() && SENSITIVE_KEYS.iter().any(|needle| lower.contains(needle)) {
                words.push(format!("{key}={REDACTED}"));
                continue;
            }
        }
        words.push(word.to_string());
    }
    words.join(" ")
}

fn trace_arg_string(value: &str) -> String {
    redact_credentials(value)
}

fn trace_redact(value: &str) -> String {
    redact_credentials(value)
}

fn command_text(exe: &Path, argv: &[String]) -> String {
    let mut parts = vec![trace_arg_string(&exe.to_string_lossy())];
    parts.extend(argv.iter().map(|arg| trace_arg_string(arg)));
    parts.join(" ")
}

/// string -> string, two digits, zero-padded
fn two_digits(n: u32) -> String {
    if n < 10 {
        format!("0{n}")
    } else {
        n.to_string()
    }
}

/// -> string, UTC stamp for START lines (display only, D-015)
fn utc_stamp() -> String {
    let seconds = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs() as i64)
        .unwrap_or(0);
    let days = seconds.div_euclid(86_400);
    let rest = seconds.rem_euclid(86_400);
    let (year, month, day) = civil_from_days(days);
    format!(
        "{}-{}-{}T{}:{}:{}Z",
        year,
        two_digits(month as u32),
        two_digits(day as u32),
        two_digits((rest / 3600) as u32),
        two_digits(((rest % 3600) / 60) as u32),
        two_digits((rest % 60) as u32)
    )
}

/// Days since the Unix epoch -> (year, month, day) in the proleptic
/// Gregorian calendar (Howard Hinnant's civil_from_days).
fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let day_of_era = (z - era * 146_097) as u64;
    let year_of_era =
        (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let year = year_of_era as i64 + era * 400;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let mp = (5 * day_of_year + 2) / 153;
    let day = (day_of_year - (153 * mp + 2) / 5 + 1) as u32;
    let month = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if month <= 2 { year + 1 } else { year }, month, day)
}

// ---------------------------------------------------------------------------
// Narration. A run can be open (the verbose feed) or not (plain stderr for
// the dev scripts); never both.

static RUN_OPEN: AtomicBool = AtomicBool::new(false);

pub fn run_open() -> bool {
    RUN_OPEN.load(Ordering::SeqCst)
}

pub fn set_run_open(open: bool) {
    RUN_OPEN.store(open, Ordering::SeqCst);
}

fn step(kind: &str, title: &str, why: &str, how: Option<&str>, inputs: Option<&[String]>) {
    let mut text = format!("{kind}: {title} -- {why}");
    if let Some(how) = how {
        text.push_str(&format!(" [{how}]"));
    }
    if let Some(inputs) = inputs {
        if !inputs.is_empty() {
            text.push_str(&format!(" inputs: {}", inputs.join(" ")));
        }
    }
    write_error_line(&text);
}

fn note(kind: &str, text: &str) {
    write_error_line(&format!("{kind}: {text}"));
}

/// START event plus the start time.
fn print_run_start(exe: &Path, argv: &[String], cwd: &Path, pgid: i32) -> Instant {
    let exe_text = exe.to_string_lossy();
    if run_open() {
        let inputs: Vec<String> = argv.iter().map(|arg| trace_redact(arg)).collect();
        step(
            "run",
            &format!("spawn {}", trace_arg_string(&exe_text)),
            "a build step runs an external program",
            Some(&format!(
                "cwd={} pid={}",
                trace_arg_string(&cwd.to_string_lossy()),
                pgid
            )),
            Some(&inputs),
        );
    } else {
        let joined = argv
            .iter()
            .map(|arg| trace_redact(arg))
            .collect::<Vec<_>>()
            .join(" ");
        display_result_to(
            &current_error_port(),
            &[format!(
                "state-run-start {} cwd={} pid={} {} {}",
                utc_stamp(),
                trace_arg_string(&cwd.to_string_lossy()),
                pgid,
                trace_arg_string(&exe_text),
                joined
            )],
        );
    }
    Instant::now()
}

/// END event.
fn print_run_end(exe: &Path, outcome: &str, start: Instant) {
    let millis = (start.elapsed().as_secs_f64() * 1000.0).round() as u64;
    let exe_text = exe.to_string_lossy();
    if run_open() {
        note(
            "run",
            &format!("{} -> {} in {}ms", trace_arg_string(&exe_text), outcome, millis),
        );
    } else {
        display_result_to(
            &current_error_port(),
            &[format!(
                "state-run-end {} after={}ms {}",
                outcome,
                millis,
                trace_arg_string(&exe_text)
            )],
        );
    }
}

// ---------------------------------------------------------------------------
// Capture: bounded tail, optional log, optional progress callback.

fn capture_line(
    line: &str,
    log_port: &Option<LogPort>,
    tail: &Arc<Mutex<VecDeque<String>>>,
    limit: usize,
    on_progress: Option<&(dyn Fn(&str) + Send + Sync)>,
) {
    let redacted = redact_credentials(line);
    if let Some(port) = log_port {
        if let Ok(mut writer) = port.lock() {
            let _ = writeln!(writer, "{redacted}");
        }
    }
    {
        let mut lines = tail.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        if limit > 0 {
            lines.push_back(redacted.clone());
            while lines.len() > limit {
                lines.pop_front();
            }
        }
    }
    if let Some(callback) = on_progress {
        callback(&redacted);
    }
}

fn drain_thread<R>(
    port: R,
    log_port: Option<LogPort>,
    tail: Arc<Mutex<VecDeque<String>>>,
    limit: usize,
    on_progress: Option<ProgressFn>,
) -> JoinHandle<()>
where
    R: Read + Send + 'static,
{
    thread::spawn(move || {
        let mut reader = BufReader::new(port);
        let mut line = String::new();
        loop {
            line.clear();
            match reader.read_line(&mut line) {
                Ok(0) => break,
                Ok(_) => {
                    let text = line
                        .trim_end_matches(|c| c == '\n' || c == '\r')
                        .to_string();
                    capture_line(
                        &text,
                        &log_port,
                        &tail,
                        limit,
                        on_progress.as_deref(),
                    );
                }
                Err(_) => break,
            }
        }
    })
}

fn collect_lines<R: Read>(
    port: R,
    log_port: Option<LogPort>,
    limit: usize,
    on_progress: Option<ProgressFn>,
) -> Vec<String> {
    let tail = Arc::new(Mutex::new(VecDeque::new()));
    let mut reader = BufReader::new(port);
    let mut line = String::new();
    loop {
        line.clear();
        match reader.read_line(&mut line) {
            Ok(0) => break,
            Ok(_) => {
                let text = line
                    .trim_end_matches(|c| c == '\n' || c == '\r')
                    .to_string();
                capture_line(&text, &log_port, &tail, limit, on_progress.as_deref());
            }
            Err(_) => break,
        }
    }
    tail.lock()
        .map(|lines| lines.iter().cloned().collect())
        .unwrap_or_default()
}

fn tail_to_vec(tail: &Arc<Mutex<VecDeque<String>>>) -> Vec<String> {
    tail.lock()
        .map(|lines| lines.iter().cloned().collect())
        .unwrap_or_default()
}

fn flush_log(port: &Option<LogPort>) {
    if let Some(port) = port {
        if let Ok(mut writer) = port.lock() {
            let _ = writer.flush();
        }
    }
}

/// Tail a file while a run is in progress (only with RUNPM_LIVE set).
fn live_tail(path: PathBuf, done: Arc<AtomicBool>) -> JoinHandle<()> {
    thread::spawn(move || {
        if env::var_os("RUNPM_LIVE").is_none() {
            return;
        }
        let mut offset: u64 = 0;
        loop {
            if let Ok(mut file) = File::open(&path) {
                let _ = file.seek(SeekFrom::Start(offset));
                let mut reader = BufReader::new(file);
                let mut line = String::new();
                loop {
                    line.clear();
                    match reader.read_line(&mut line) {
                        Ok(0) => break,
                        Ok(read) => {
                            offset += read as u64;
                            write_error_line(
                                &redact_credentials(
                                    line.trim_end_matches(|c| c == '\n' || c == '\r'),
                                ),
                            );
                        }
                        Err(_) => break,
                    }
                }
            }
            if done.load(Ordering::SeqCst) {
                break;
            }
            thread::sleep(LIVE_TAIL_PAUSE);
        }
    })
}

// ---------------------------------------------------------------------------
// Spawn prelude: resolve the tools, refuse a bad cwd early, make a unique
// temp dir and the status fifo.

struct Prelude {
    setsid_exe: PathBuf,
    pkill_exe: PathBuf,
    env_exe: PathBuf,
    sh_exe: PathBuf,
    exe_string: String,
    temp_dir: PathBuf,
    status_path: PathBuf,
}

struct TempDirGuard {
    path: PathBuf,
}

impl TempDirGuard {
    fn new(path: PathBuf) -> Self {
        TempDirGuard { path }
    }
}

impl Drop for TempDirGuard {
    fn drop(&mut self) {
        if self.path.is_dir() {
            let _ = fs::remove_dir_all(&self.path);
        }
    }
}

fn which(name: &str) -> Option<PathBuf> {
    let paths = env::var_os("PATH")?;
    env::split_paths(&paths).find_map(|dir| {
        let candidate = dir.join(name);
        if candidate.is_file() {
            Some(candidate)
        } else {
            None
        }
    })
}

fn resolve_executable(exe: &Path) -> Option<PathBuf> {
    let text = exe.to_string_lossy();
    if text.contains('/') {
        if exe.is_file() {
            Some(exe.to_path_buf())
        } else {
            None
        }
    } else {
        which(&text)
    }
}

fn validate_env(
    extras: &[(String, String)],
    operation: &str,
    exe: &Path,
    argv: &[String],
) -> Result<(), StateError> {
    for (name, _) in extras {
        let valid = !name.is_empty()
            && !name.contains('=')
            && name
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '.');
        if !valid {
            return Err(raise_state_error(
                StateKind::INTERNAL,
                "spawn-and-wait",
                &format!("invalid environment variable name: {name:?}"),
                vec![
                    (
                        "operation".to_string(),
                        FieldValue::Text(operation.to_string()),
                    ),
                    (
                        "command".to_string(),
                        FieldValue::Text(command_text(exe, argv)),
                    ),
                ],
            ));
        }
    }
    Ok(())
}

static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

fn make_temp_dir() -> io::Result<PathBuf> {
    let base = env::temp_dir();
    loop {
        let counter = TEMP_COUNTER.fetch_add(1, Ordering::SeqCst);
        let candidate = base.join(format!("state-run{}-{}", std::process::id(), counter));
        match fs::create_dir(&candidate) {
            Ok(()) => return Ok(candidate),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(error),
        }
    }
}

fn spawn_prelude(
    exe: &Path,
    argv: &[String],
    cwd: &Path,
    kind: StateKind,
    operation: &str,
    extras: &[(String, String)],
) -> Result<Prelude, StateError> {
    if !cwd.is_dir() {
        return Err(raise_state_error(
            kind,
            "spawn-and-wait",
            "working directory does not exist",
            vec![
                (
                    "operation".to_string(),
                    FieldValue::Text(operation.to_string()),
                ),
                (
                    "command".to_string(),
                    FieldValue::Text(command_text(exe, argv)),
                ),
                (
                    "cwd".to_string(),
                    FieldValue::Text(cwd.to_string_lossy().into_owned()),
                ),
            ],
        ));
    }
    validate_env(extras, operation, exe, argv)?;

    let resolved_exe = resolve_executable(exe).ok_or_else(|| {
        raise_state_error(
            StateKind::CONFIG,
            "spawn-and-wait",
            &format!("executable not found: {}", exe.to_string_lossy()),
            vec![
                (
                    "operation".to_string(),
                    FieldValue::Text(operation.to_string()),
                ),
                (
                    "command".to_string(),
                    FieldValue::Text(command_text(exe, argv)),
                ),
            ],
        )
    })?;

    let tool = |name: &str| -> Result<PathBuf, StateError> {
        which(name).ok_or_else(|| {
            raise_state_error(
                StateKind::INTERNAL,
                "spawn-and-wait",
                &format!("required tool not found: {name}"),
                vec![(
                    "operation".to_string(),
                    FieldValue::Text(operation.to_string()),
                )],
            )
        })
    };

    let setsid_exe = tool("setsid")?;
    let pkill_exe = tool("pkill")?;
    let env_exe = tool("env")?;
    let sh_exe = tool("sh")?;

    let mkfifo_exe = tool("mkfifo")?;
    let temp_dir = make_temp_dir().map_err(|error| {
        state_io_error(kind, operation, exe, argv, "could not create temp dir", &error)
    })?;
    let status_path = temp_dir.join("status.fifo");
    let status = Command::new(&mkfifo_exe).arg(&status_path).status();
    let ok = matches!(&status, Ok(status) if status.success());
    if !ok {
        let _ = fs::remove_dir_all(&temp_dir);
        let detail = match status {
            Ok(status) => format!("mkfifo exited with {status}"),
            Err(error) => format!("mkfifo failed: {error}"),
        };
        return Err(raise_state_error(
            kind,
            "spawn-and-wait",
            &detail,
            vec![
                (
                    "operation".to_string(),
                    FieldValue::Text(operation.to_string()),
                ),
                (
                    "command".to_string(),
                    FieldValue::Text(command_text(exe, argv)),
                ),
            ],
        ));
    }

    Ok(Prelude {
        setsid_exe,
        pkill_exe,
        env_exe,
        sh_exe,
        exe_string: resolved_exe.to_string_lossy().into_owned(),
        temp_dir,
        status_path,
    })
}

// ---------------------------------------------------------------------------
// The child: wrapper command line, spawn, and the whole-tree killer.

fn wrapper_command(
    prelude: &Prelude,
    argv: &[String],
    cwd: &Path,
    extras: &[(String, String)],
) -> Command {
    let mut command = Command::new(&prelude.setsid_exe);
    command.arg(&prelude.env_exe).arg("-i");
    for (name, value) in extras {
        command.arg(format!("{name}={value}"));
    }
    command
        .arg(&prelude.sh_exe)
        .arg("-c")
        .arg(STATUS_SCRIPT)
        .arg("sh")
        .arg(&prelude.status_path)
        .arg(&prelude.exe_string)
        .args(argv)
        .current_dir(cwd);
    command
}

struct WrappedChild {
    child: Child,
    stdin: Option<std::process::ChildStdin>,
    stdout: Option<std::process::ChildStdout>,
    stderr: Option<std::process::ChildStderr>,
    pgid: i32,
}

fn spawn_wrapped(
    prelude: &Prelude,
    argv: &[String],
    cwd: &Path,
    extras: &[(String, String)],
    kind: StateKind,
    operation: &str,
    exe: &Path,
) -> Result<WrappedChild, StateError> {
    let mut command = wrapper_command(prelude, argv, cwd, extras);
    command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = command.spawn().map_err(|error| {
        state_io_error(kind, operation, exe, argv, "could not spawn child", &error)
    })?;
    let pgid = child.id() as i32;
    let stdin = child.stdin.take();
    let stdout = child.stdout.take();
    let stderr = child.stderr.take();
    Ok(WrappedChild {
        child,
        stdin,
        stdout,
        stderr,
        pgid,
    })
}

fn spawn_redirected(
    prelude: &Prelude,
    argv: &[String],
    cwd: &Path,
    extras: &[(String, String)],
    out: File,
    err: File,
    kind: StateKind,
    operation: &str,
    exe: &Path,
) -> Result<Child, StateError> {
    let mut command = wrapper_command(prelude, argv, cwd, extras);
    command
        .stdin(Stdio::null())
        .stdout(Stdio::from(out))
        .stderr(Stdio::from(err));
    command.spawn().map_err(|error| {
        state_io_error(kind, operation, exe, argv, "could not spawn child", &error)
    })
}

/// Kills an entire process group, then reaps the killer.
#[derive(Clone)]
pub struct KillTree {
    pkill_exe: PathBuf,
}

impl KillTree {
    pub fn kill(&self, pgid: i32) {
        let status = Command::new(&self.pkill_exe)
            .arg("-KILL")
            .arg("-g")
            .arg(pgid.to_string())
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
        let _ = status;
    }
}

fn make_killer(pkill_exe: PathBuf) -> KillTree {
    KillTree { pkill_exe }
}

fn reap_in_background(mut child: Child) {
    thread::spawn(move || {
        let _ = child.wait();
    });
}

// ---------------------------------------------------------------------------
// The wait door: status line, EOF, or cancel.

#[derive(Debug)]
enum StatusEvent {
    Line(String),
    Cancelled,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum WaitOutcome {
    Status(String),
    Cancelled,
    NoStatus,
}

/// Open the status fifo on a thread and forward what it says. The open blocks
/// until the wrapper opens its write end; doing it off the waiting thread is
/// what lets a cancel end a run whose child died before opening the fifo.
fn open_status_line(path: PathBuf, sender: mpsc::Sender<StatusEvent>) {
    thread::spawn(move || {
        let Ok(file) = File::open(&path) else {
            return;
        };
        let mut reader = BufReader::new(file);
        let mut line = String::new();
        if let Ok(read) = reader.read_line(&mut line) {
            if read > 0 {
                let text = line
                    .trim_end_matches(|c| c == '\n' || c == '\r')
                    .to_string();
                // Close the fifo before handing the line over, so a caller
                // that counts descriptors never sees this one.
                drop(reader);
                let _ = sender.send(StatusEvent::Line(text));
            }
        }
    });
}

/// What a status line may say: the exit code after `EXIT:`.
fn status_line_exit_code(line: &str) -> Result<i32, String> {
    line.split_whitespace()
        .find_map(|part| part.strip_prefix("EXIT:"))
        .and_then(|code| code.parse::<i32>().ok())
        .ok_or_else(|| format!("malformed status line: {line:?}"))
}

fn await_status_line(
    cancel: Option<CancelSource>,
    kill_tree: &KillTree,
    pgid: i32,
    receiver: mpsc::Receiver<StatusEvent>,
    sender: mpsc::Sender<StatusEvent>,
) -> WaitOutcome {
    let done = Arc::new(AtomicBool::new(false));
    let watcher = cancel.clone().map(|cancel| {
        let done = done.clone();
        let kill_tree = kill_tree.clone();
        thread::spawn(move || {
            cancel.wait_until_fired_or(&done);
            if cancel.is_fired() && !done.load(Ordering::SeqCst) {
                kill_tree.kill(pgid);
                let _ = sender.send(StatusEvent::Cancelled);
            }
        })
    });

    let fired = |cancel: &Option<CancelSource>| {
        cancel
            .as_ref()
            .map(CancelSource::is_fired)
            .unwrap_or(false)
    };
    let outcome = match receiver.recv() {
        // A fired cancel wins over a status line that raced with the kill:
        // the tree is being torn down, so there is no result to report.
        Ok(StatusEvent::Line(line)) => {
            if fired(&cancel) {
                WaitOutcome::Cancelled
            } else {
                WaitOutcome::Status(line)
            }
        }
        Ok(StatusEvent::Cancelled) => WaitOutcome::Cancelled,
        Err(_) => {
            if fired(&cancel) {
                WaitOutcome::Cancelled
            } else {
                WaitOutcome::NoStatus
            }
        }
    };

    done.store(true, Ordering::SeqCst);
    if let Some(cancel) = &cancel {
        cancel.wake_waiters();
    }
    if let Some(watcher) = watcher {
        let _ = watcher.join();
    }
    outcome
}

// ---------------------------------------------------------------------------
// Pipe mode (default): concurrent drain threads. PRECONDITION: the child
// must not orphan pipe holders (a daemonized grandchild keeps our pipes open
// past the EXIT line and the drainers would never finish). Tools that fork
// like that use redirect mode instead.

/// exe argv cwd kind operation extras cancel on-progress -> result
pub fn spawn_and_wait(
    exe: &Path,
    argv: &[String],
    options: &RunOptions,
) -> Result<RunResult, StateError> {
    let prelude = spawn_prelude(
        exe,
        argv,
        &options.cwd,
        options.kind,
        &options.operation,
        &options.env,
    )?;
    let _cleanup = TempDirGuard::new(prelude.temp_dir.clone());

    let limit = current_captured_lines();
    let log_port = current_run_log_port();
    let out_tail = Arc::new(Mutex::new(VecDeque::new()));
    let err_tail = Arc::new(Mutex::new(VecDeque::new()));
    let kill_tree = make_killer(prelude.pkill_exe.clone());

    let mut wrapped = spawn_wrapped(
        &prelude,
        argv,
        &options.cwd,
        &options.env,
        options.kind,
        &options.operation,
        exe,
    )?;
    drop(wrapped.stdin.take());
    let stdout = wrapped.stdout.take().expect("stdout is piped");
    let stderr = wrapped.stderr.take().expect("stderr is piped");
    let pgid = wrapped.pgid;

    let start = print_run_start(exe, argv, &options.cwd, pgid);
    let out_drainer = drain_thread(
        stdout,
        log_port.clone(),
        out_tail.clone(),
        limit,
        options.on_progress.clone(),
    );
    let err_drainer = drain_thread(
        stderr,
        log_port.clone(),
        err_tail.clone(),
        limit,
        options.on_progress.clone(),
    );

    let (line_sender, line_receiver) = mpsc::channel();
    open_status_line(prelude.status_path.clone(), line_sender.clone());
    let outcome = await_status_line(
        options.cancel.clone(),
        &kill_tree,
        pgid,
        line_receiver,
        line_sender,
    );

    match outcome {
        WaitOutcome::Status(line) => {
            let code = status_line_exit_code(&line).map_err(|what| {
                command_failed(options.kind, &options.operation, exe, argv, &what)
            })?;
            let _ = out_drainer.join();
            let _ = err_drainer.join();
            flush_log(&log_port);
            let _ = wrapped.child.wait();
            print_run_end(exe, &format!("exit:{code}"), start);
            Ok(RunResult {
                exit: code,
                stdout_lines: tail_to_vec(&out_tail),
                stderr_lines: tail_to_vec(&err_tail),
            })
        }
        WaitOutcome::Cancelled => {
            let _ = wrapped.child.kill();
            kill_tree.kill(pgid);
            reap_in_background(wrapped.child);
            print_run_end(exe, "cancelled", start);
            Err(raise_cancelled(
                &options.operation,
                vec!["spawned".to_string(), "tree killed".to_string()],
                vec!["no result".to_string(), "pipes closed".to_string()],
            ))
        }
        WaitOutcome::NoStatus => {
            reap_in_background(wrapped.child);
            print_run_end(exe, "no-status", start);
            Err(command_failed(
                options.kind,
                &options.operation,
                exe,
                argv,
                "child died without status line",
            ))
        }
    }
}

// ---------------------------------------------------------------------------
// File redirect mode: same wait logic, output collected from files at the
// end (immune to pipe-EOF starvation). Temp files die on every exit path;
// tails stay bounded; secrets stay redacted.

/// path-string (listof string) -> result, batch tools via files
pub fn spawn_and_wait_redirect(
    exe: &Path,
    argv: &[String],
    options: &RunOptions,
) -> Result<RunResult, StateError> {
    let prelude = spawn_prelude(
        exe,
        argv,
        &options.cwd,
        options.kind,
        &options.operation,
        &options.env,
    )?;
    let _cleanup = TempDirGuard::new(prelude.temp_dir.clone());

    let limit = current_captured_lines();
    let log_port = current_run_log_port();
    let out_path = prelude.temp_dir.join("out.log");
    let err_path = prelude.temp_dir.join("err.log");
    let kill_tree = make_killer(prelude.pkill_exe.clone());

    let out_file = OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .open(&out_path)
        .map_err(|error| {
            state_io_error(
                options.kind,
                &options.operation,
                exe,
                argv,
                "could not open output file",
                &error,
            )
        })?;
    let err_file = OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .open(&err_path)
        .map_err(|error| {
            state_io_error(
                options.kind,
                &options.operation,
                exe,
                argv,
                "could not open error file",
                &error,
            )
        })?;

    let mut child = spawn_redirected(
        &prelude,
        argv,
        &options.cwd,
        &options.env,
        out_file,
        err_file,
        options.kind,
        &options.operation,
        exe,
    )?;
    let pgid = child.id() as i32;

    let done = Arc::new(AtomicBool::new(false));
    let out_tail = live_tail(out_path.clone(), done.clone());
    let err_tail = live_tail(err_path.clone(), done.clone());

    let start = print_run_start(exe, argv, &options.cwd, pgid);
    let (line_sender, line_receiver) = mpsc::channel();
    open_status_line(prelude.status_path.clone(), line_sender.clone());
    let outcome = await_status_line(
        options.cancel.clone(),
        &kill_tree,
        pgid,
        line_receiver,
        line_sender,
    );

    match outcome {
        WaitOutcome::Status(line) => {
            let code = status_line_exit_code(&line).map_err(|what| {
                command_failed(options.kind, &options.operation, exe, argv, &what)
            })?;
            done.store(true, Ordering::SeqCst);
            let _ = out_tail.join();
            let _ = err_tail.join();
            let _ = child.wait();
            print_run_end(exe, &format!("exit:{code}"), start);

            let stdout = File::open(&out_path).map_err(|error| {
                state_io_error(
                    options.kind,
                    &options.operation,
                    exe,
                    argv,
                    "could not read output file",
                    &error,
                )
            })?;
            let stderr = File::open(&err_path).map_err(|error| {
                state_io_error(
                    options.kind,
                    &options.operation,
                    exe,
                    argv,
                    "could not read error file",
                    &error,
                )
            })?;
            let stdout_lines = collect_lines(
                stdout,
                log_port.clone(),
                limit,
                options.on_progress.clone(),
            );
            let stderr_lines =
                collect_lines(stderr, log_port.clone(), limit, options.on_progress.clone());
            flush_log(&log_port);
            Ok(RunResult {
                exit: code,
                stdout_lines,
                stderr_lines,
            })
        }
        WaitOutcome::Cancelled => {
            done.store(true, Ordering::SeqCst);
            let _ = child.kill();
            kill_tree.kill(pgid);
            reap_in_background(child);
            print_run_end(exe, "cancelled", start);
            Err(raise_cancelled(
                &options.operation,
                vec!["spawned".to_string(), "tree killed".to_string()],
                vec![
                    "no result".to_string(),
                    "temp files removed".to_string(),
                ],
            ))
        }
        WaitOutcome::NoStatus => {
            done.store(true, Ordering::SeqCst);
            reap_in_background(child);
            print_run_end(exe, "no-status", start);
            Err(command_failed(
                options.kind,
                &options.operation,
                exe,
                argv,
                "child died without status line",
            ))
        }
    }
}

// ---------------------------------------------------------------------------
#[cfg(test)]
mod tests {
    use super::*;
    use std::env;
    use std::fs::{self, File, OpenOptions};
    use std::io::{self, BufRead, BufReader, Write};
    use std::path::{Path, PathBuf};
    use std::process::Command;
    use std::sync::{mpsc, Arc, Mutex, MutexGuard};
    use std::thread;
    use std::time::Duration;

    static TEST_LOCK: Mutex<()> = Mutex::new(());

    fn serial() -> MutexGuard<'static, ()> {
        TEST_LOCK
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn cwd() -> PathBuf {
        env::current_dir().expect("current directory")
    }

    fn exe(name: &str) -> PathBuf {
        which(name).unwrap_or_else(|| panic!("{name} not found on PATH"))
    }

    fn argv(args: &[&str]) -> Vec<String> {
        args.iter().map(|arg| arg.to_string()).collect()
    }

    fn run(exe: &Path, args: &[&str], options: RunOptions) -> Result<RunResult, StateError> {
        spawn_and_wait(exe, &argv(args), &options)
    }

    fn run_ok(exe: &Path, args: &[&str]) -> RunResult {
        run(exe, args, RunOptions::new(cwd(), StateKind::FETCH, "test")).unwrap()
    }

    fn run_redirect_ok(exe: &Path, args: &[&str]) -> RunResult {
        spawn_and_wait_redirect(
            exe,
            &argv(args),
            &RunOptions::new(cwd(), StateKind::FETCH, "test-redirect"),
        )
        .unwrap()
    }

    #[derive(Clone)]
    struct SharedBuffer(Arc<Mutex<Vec<u8>>>);

    impl SharedBuffer {
        fn new() -> Self {
            SharedBuffer(Arc::new(Mutex::new(Vec::new())))
        }
        fn as_port(&self) -> OutputPort {
            Arc::new(Mutex::new(
                Box::new(self.clone()) as Box<dyn Write + Send>
            ))
        }
        fn contents(&self) -> Vec<u8> {
            self.0.lock().unwrap().clone()
        }
        fn text(&self) -> String {
            String::from_utf8_lossy(&self.contents()).into_owned()
        }
    }

    impl Write for SharedBuffer {
        fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
            self.0.lock().unwrap().extend_from_slice(buf);
            Ok(buf.len())
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    fn temp_root() -> PathBuf {
        make_temp_dir().expect("temp root")
    }

    fn make_fifo(dir: &Path, name: &str) -> PathBuf {
        let path = dir.join(name);
        let status = Command::new(exe("mkfifo"))
            .arg(&path)
            .status()
            .expect("mkfifo runs");
        assert!(status.success(), "mkfifo failed");
        assert!(path.exists(), "fifo missing");
        path
    }

    fn hold_fifo(path: &Path) -> File {
        OpenOptions::new()
            .read(true)
            .write(true)
            .open(path)
            .expect("open fifo")
    }

    fn read_line_from(file: File) -> String {
        let mut reader = BufReader::new(file);
        let mut line = String::new();
        reader.read_line(&mut line).expect("read line");
        line.trim_end_matches(|c| c == '\n' || c == '\r').to_string()
    }

    // Basic success: exit code and split streams.
    #[test]
    fn basic_success_splits_streams() {
        let _guard = serial();
        let basic = run_ok(&exe("echo"), &["hi"]);
        assert_eq!(basic.exit, 0);
        assert_eq!(basic.stdout_lines, vec!["hi".to_string()]);
        assert!(basic.stderr_lines.is_empty());
    }

    // REGRESSION: spawn-and-wait must not park for ever when the cwd names a
    // directory that does not exist. The test bounds itself.
    #[test]
    fn missing_cwd_is_refused() {
        let _guard = serial();
        let missing = cwd().join("no-such-dir-regression");
        let (sender, receiver) = mpsc::channel();
        let echo = exe("echo");
        thread::spawn(move || {
            let outcome = spawn_and_wait(
                &echo,
                &argv(&["unreachable"]),
                &RunOptions::new(
                    missing.as_path(),
                    StateKind::FETCH,
                    "nonexistent cwd regression",
                ),
            );
            let _ = sender.send(outcome);
        });
        let outcome = receiver.recv_timeout(Duration::from_secs(20));
        assert!(
            outcome.is_ok(),
            "spawn-and-wait parked for ever on a nonexistent cwd"
        );
        let outcome = outcome.unwrap();
        assert!(
            outcome.is_err(),
            "expected a named refusal, got {outcome:?}"
        );
    }

    // Large output must arrive whole: the drainers read while the parent
    // waits, so a full pipe buffer cannot deadlock the child.
    #[test]
    fn large_output_arrives_whole() {
        let _guard = serial();
        let previous = current_captured_lines();
        set_current_captured_lines(40000);
        let big = run_ok(&exe("sh"), &["-c", "yes ABCDEFGHIJ | head -n 30000"]);
        set_current_captured_lines(previous);
        assert_eq!(big.exit, 0);
        assert_eq!(big.stdout_lines.len(), 30000);
        let total: usize = big.stdout_lines.iter().map(|line| line.len() + 1).sum();
        assert_eq!(total, 330000);
    }

    // The status fifo must not leak descriptors: the count may not grow with
    // the number of calls.
    #[test]
    fn status_fifo_does_not_leak_fds() {
        let _guard = serial();
        let fd_count = || fs::read_dir("/proc/self/fd").expect("fd table").count();
        let before = fd_count();
        for i in 0..6 {
            let arg = i.to_string();
            run_ok(&exe("echo"), &[arg.as_str()]);
        }
        assert_eq!(fd_count(), before);
    }

    // Observability: START/END lines on the error port, flushed.
    #[test]
    fn start_and_end_lines_are_flushed() {
        let _guard = serial();
        let buffer = SharedBuffer::new();
        set_current_error_port(Some(buffer.as_port()));
        let _ = run_ok(&exe("echo"), &["watched"]);
        set_current_error_port(None);
        let text = buffer.text();
        assert!(text.contains("state-run-start"), "{text}");
        assert!(text.contains("echo watched"), "{text}");
        assert!(text.contains("state-run-end exit:0 after="), "{text}");
        assert!(text.contains("ms"), "{text}");
    }

    // on-progress fires once per output line received.
    #[test]
    fn progress_fires_once_per_line() {
        let _guard = serial();
        let lines = Arc::new(Mutex::new(Vec::new()));
        let collected = lines.clone();
        let _ = run(
            &exe("echo"),
            &["one"],
            RunOptions::new(cwd(), StateKind::FETCH, "test-progress")
                .with_progress(move |line| collected.lock().unwrap().push(line.to_string())),
        );
        assert_eq!(lines.lock().unwrap().len(), 1);
    }

    // File redirect mode: same shapes without pipes.
    #[test]
    fn redirect_basic_splits_streams() {
        let _guard = serial();
        let basic = run_redirect_ok(&exe("echo"), &["hi-redirect"]);
        assert_eq!(basic.exit, 0);
        assert_eq!(basic.stdout_lines, vec!["hi-redirect".to_string()]);
        assert!(basic.stderr_lines.is_empty());
    }

    // Redirect on-progress fires per collected line.
    #[test]
    fn redirect_progress_fires_per_collected_line() {
        let _guard = serial();
        let lines = Arc::new(Mutex::new(Vec::new()));
        let collected = lines.clone();
        let _ = spawn_and_wait_redirect(
            &exe("echo"),
            &argv(&["a", "b"]),
            &RunOptions::new(cwd(), StateKind::FETCH, "test-redirect-progress")
                .with_progress(move |line| collected.lock().unwrap().push(line.to_string())),
        );
        assert_eq!(lines.lock().unwrap().len(), 1);
    }

    // Cancel before start: a fired source ends a fifo-blocked child at once.
    #[test]
    fn cancel_before_start_ends_the_wait() {
        let _guard = serial();
        let dir = temp_root();
        let block_path = make_fifo(&dir, "block.fifo");
        let _block_held = hold_fifo(&block_path);
        let cancel = CancelSource::new();
        cancel.trigger();
        let script = format!("read x < {}", block_path.display());
        let outcome = run(
            &exe("sh"),
            &["-c", script.as_str()],
            RunOptions::new(cwd(), StateKind::FETCH, "test-cancel-now").with_cancel(cancel),
        );
        let error = outcome.expect_err("cancel must end the run");
        assert!(error.is_cancelled());
        assert!(error.message.contains("test-cancel-now"), "{error}");
        assert_eq!(
            error.field("operation").and_then(|value| value.as_text()),
            Some("test-cancel-now")
        );
        assert_eq!(
            error.field("completed").and_then(|value| value.as_list()),
            Some(&["spawned".to_string(), "tree killed".to_string()][..])
        );
        let _ = fs::remove_dir_all(dir);
    }

    // Cancel mid-flight through a barrier fifo: the child signals started, the
    // parent fires cancel, the tree dies, the error names the operation.
    #[test]
    fn cancel_mid_flight_kills_the_tree() {
        let _guard = serial();
        let dir = temp_root();
        let block_path = make_fifo(&dir, "block.fifo");
        let _block_held = hold_fifo(&block_path);
        let up_path = make_fifo(&dir, "up.fifo");
        let up_held = hold_fifo(&up_path);
        let up_in = File::open(&up_path).expect("open up fifo");

        let cancel = CancelSource::new();
        let trigger = cancel.clone();
        let block = block_path.clone();
        let up = up_path.clone();
        let worker = thread::spawn(move || {
            let script = format!("echo up > {}; read x < {}", up.display(), block.display());
            spawn_and_wait(
                &exe("sh"),
                &argv(&["-c", script.as_str()]),
                &RunOptions::new(cwd(), StateKind::FETCH, "test-cancel-mid").with_cancel(cancel),
            )
        });

        assert_eq!(read_line_from(up_in), "up");
        drop(up_held);
        trigger.trigger();
        let outcome = worker.join().expect("worker");
        let error = outcome.expect_err("cancel must end the run");
        assert!(error.is_cancelled());
        assert!(error.message.contains("test-cancel-mid"), "{error}");
        let _ = fs::remove_dir_all(dir);
    }

    // The cancelled tree is really dead: recorded pids are gone from ps.
    #[test]
    fn cancelled_tree_is_really_dead() {
        let _guard = serial();
        let dir = temp_root();
        let block_path = make_fifo(&dir, "dead-block.fifo");
        let _block_held = hold_fifo(&block_path);
        let pids_path = dir.join("pids");
        let up_path = make_fifo(&dir, "dead-up.fifo");
        let up_held = hold_fifo(&up_path);
        let up_in = File::open(&up_path).expect("open up fifo");

        let cancel = CancelSource::new();
        let trigger = cancel.clone();
        let block = block_path.clone();
        let up = up_path.clone();
        let pids = pids_path.clone();
        let worker = thread::spawn(move || {
            let script = format!(
                "echo $$ > {pids}; sleep 60 & echo $! >> {pids}; echo up > {up}; read x < {block}",
                pids = pids.display(),
                up = up.display(),
                block = block.display()
            );
            spawn_and_wait(
                &exe("sh"),
                &argv(&["-c", script.as_str()]),
                &RunOptions::new(cwd(), StateKind::FETCH, "test-cancel-dead").with_cancel(cancel),
            )
        });

        assert_eq!(read_line_from(up_in), "up");
        drop(up_held);
        trigger.trigger();
        let outcome = worker.join().expect("worker");
        assert!(outcome.expect_err("cancel must end the run").is_cancelled());

        let pids: Vec<String> = fs::read_to_string(&pids_path)
            .expect("pids file")
            .split('\n')
            .map(str::trim)
            .filter(|pid| !pid.is_empty())
            .map(|pid| pid.to_string())
            .collect();
        let live = run_ok(&exe("ps"), &["-eo", "pid="]).stdout_lines;
        for pid in pids {
            assert!(
                !live.iter().any(|line| line.trim() == pid.as_str()),
                "survivor: {pid}"
            );
        }
        let _ = fs::remove_dir_all(dir);
    }

    // A daemonized grandchild is no longer special: completion is the EXIT
    // line, which arrives however long grandchildren live.
    #[test]
    fn daemonized_grandchild_does_not_delay_completion() {
        let _guard = serial();
        let dir = temp_root();
        let gp_fifo = make_fifo(&dir, "gp.fifo");
        let gp_held = hold_fifo(&gp_fifo);
        let gp_in = File::open(&gp_fifo).expect("open gp fifo");
        let script = format!(
            "setsid sh -c 'echo $$ > {}; exec sleep 60 </dev/null >/dev/null 2>&1' & exit 7",
            gp_fifo.display()
        );
        let done = spawn_and_wait_redirect(
            &exe("sh"),
            &argv(&["-c", script.as_str()]),
            &RunOptions::new(cwd(), StateKind::FETCH, "test-daemon"),
        )
        .expect("redirect run");
        assert_eq!(done.exit, 7);
        let grandchild = read_line_from(gp_in);
        drop(gp_held);
        let status = Command::new(exe("sh"))
            .arg("-c")
            .arg(format!("kill -9 {grandchild}"))
            .status()
            .expect("kill grandchild");
        assert!(status.success());
        let _ = fs::remove_dir_all(dir);
    }

    // An external interruption must end a blocked run and kill the tree.
    // Rust has no break-thread; an external cancel source is the nearest
    // equivalent of an asynchronous interruption.
    #[test]
    fn external_interrupt_kills_the_tree() {
        let _guard = serial();
        let dir = temp_root();
        let block_path = make_fifo(&dir, "break-block.fifo");
        let _block_held = hold_fifo(&block_path);
        let up_path = make_fifo(&dir, "break-up.fifo");
        let up_held = hold_fifo(&up_path);
        let up_in = File::open(&up_path).expect("open up fifo");
        let pid_file = dir.join("break.pid");

        let cancel = CancelSource::new();
        let trigger = cancel.clone();
        let block = block_path.clone();
        let up = up_path.clone();
        let pid_file_child = pid_file.clone();
        let worker = thread::spawn(move || {
            let script = format!(
                "echo $$ > {}; echo up > {}; read x < {}",
                pid_file_child.display(),
                up.display(),
                block.display()
            );
            spawn_and_wait(
                &exe("sh"),
                &argv(&["-c", script.as_str()]),
                &RunOptions::new(cwd(), StateKind::FETCH, "test-break").with_cancel(cancel),
            )
        });

        assert_eq!(read_line_from(up_in), "up");
        drop(up_held);
        trigger.trigger();
        let outcome = worker.join().expect("worker");
        assert!(outcome.expect_err("interrupt must end the run").is_cancelled());

        let pid = fs::read_to_string(&pid_file).expect("pid file");
        let pid = pid.trim().to_string();
        let live = run_ok(&exe("ps"), &["-eo", "pid="]).stdout_lines;
        assert!(
            !live.iter().any(|line| line.trim() == pid.as_str()),
            "break survivor: {pid}"
        );
        let _ = fs::remove_dir_all(dir);
    }

    // Exit codes pass through.
    #[test]
    fn exit_codes_pass_through() {
        let _guard = serial();
        assert_eq!(run_ok(&exe("sh"), &["-c", "exit 3"]).exit, 3);
    }

    // Stdin is always empty: read gets EOF at once.
    #[test]
    fn stdin_is_always_empty() {
        let _guard = serial();
        assert_eq!(
            run_ok(&exe("sh"), &["-c", "read x || echo got-eof"]).stdout_lines,
            vec!["got-eof".to_string()]
        );
    }

    // Missing executable is kind 'config'.
    #[test]
    fn missing_executable_is_a_config_error() {
        let _guard = serial();
        let error = run(
            Path::new("/nonexistent/state-test-exe"),
            &[],
            RunOptions::new(cwd(), StateKind::FETCH, "test"),
        )
        .expect_err("missing executable");
        assert_eq!(error.kind, StateKind::CONFIG);
    }

    // Bad env names are our bug: kind 'internal'.
    #[test]
    fn bad_env_names_are_internal_errors() {
        let _guard = serial();
        let error = run(
            &exe("echo"),
            &["hi"],
            RunOptions::new(cwd(), StateKind::FETCH, "test").with_env("HAS SPACE", "x"),
        )
        .expect_err("bad env name");
        assert_eq!(error.kind, StateKind::INTERNAL);
    }

    // Spawn failure is reported as a config error.
    #[test]
    fn spawn_failure_is_a_config_error() {
        let _guard = serial();
        let target = cwd().join("is-a-directory");
        let error = run(
            &target,
            &[],
            RunOptions::new(cwd(), StateKind::FETCH, "test-spawn-fail"),
        )
        .expect_err("spawn failure");
        assert_eq!(error.kind, StateKind::CONFIG);
    }

    // Secrets never reach tails or the log (S-8).
    #[test]
    fn secrets_never_reach_tails_or_the_log() {
        let _guard = serial();
        let secret_url = "https://user:s3cret@example.com/x";
        let buffer = SharedBuffer::new();
        set_current_run_log_port(Some(buffer.as_port()));
        let outcome = run_ok(&exe("echo"), &[secret_url, "token=abc123"]);
        set_current_run_log_port(None);

        for line in &outcome.stdout_lines {
            assert!(!line.contains("s3cret"), "{line}");
            assert!(!line.contains("abc123"), "{line}");
        }
        let logged = buffer.text();
        assert!(!logged.contains("s3cret"), "{logged}");
        assert!(!logged.contains("abc123"), "{logged}");
        assert!(logged.contains("<redacted>"), "{logged}");
    }

    // Stress: >1MB on each stream, no hang, bounded tails, full log.
    #[test]
    fn stress_streams_stay_bounded() {
        let _guard = serial();
        let buffer = SharedBuffer::new();
        let previous_lines = current_captured_lines();
        set_current_run_log_port(Some(buffer.as_port()));
        set_current_captured_lines(20);
        let big_loop = concat!(
            "pad=$(printf '%348s' ''); i=0; while [ $i -lt 3000 ];",
            " do echo \"out-$i$pad\";",
            " echo \"err-$i$pad\" >&2; i=$((i+1)); done"
        );
        let big = run_ok(&exe("sh"), &["-c", big_loop]);
        set_current_captured_lines(previous_lines);
        set_current_run_log_port(None);

        assert_eq!(big.exit, 0);
        assert!(big.stdout_lines.len() <= 20);
        assert!(big.stderr_lines.len() <= 20);
        assert!(buffer.contents().len() > 1024 * 1024);
    }

    // Temp dirs are unique per call without any clock: two parallel mktemp
    // children print their temp dir through a barrier fifo; the paths differ.
    #[test]
    fn temp_dirs_are_unique_without_a_clock() {
        let _guard = serial();
        let dir = temp_root();
        let fifo = make_fifo(&dir, "uniq.fifo");
        let out = dir.join("uniq.out");
        let sh = exe("sh");
        let script = format!(
            "read x < {}; mktemp -d -t state-u.XXXXXX >> {}",
            fifo.display(),
            out.display()
        );
        let spawn_printer = || {
            Command::new(&sh)
                .arg("-c")
                .arg(&script)
                .spawn()
                .expect("spawn printer")
        };
        let mut first = spawn_printer();
        let mut second = spawn_printer();
        let mut held = hold_fifo(&fifo);
        writeln!(held, "go").expect("write go");
        writeln!(held, "go").expect("write go");
        held.flush().expect("flush");
        first.wait().expect("first printer");
        second.wait().expect("second printer");
        drop(held);

        let text = fs::read_to_string(&out).expect("unique output");
        let lines: Vec<&str> = text.trim().split('\n').collect();
        assert_eq!(lines.len(), 2);
        assert_ne!(lines[0], lines[1]);
        for line in lines {
            let _ = fs::remove_dir_all(line);
        }
        let _ = fs::remove_dir_all(dir);
    }
}
