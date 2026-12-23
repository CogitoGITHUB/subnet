//! event-text.rs -- the single logger; the debug log always gets the full exception.
//!
//! Rust port of `narration/event-text.rkt`: the state logger, the file log sink,
//! the structured trace records and the screen receiver. std only, no crates.

use std::any::Any;
use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::fmt;
use std::fs::File;
use std::io::{self, Write};
use std::panic::{self, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::time::Instant;

// ---------------------------------------------------------------------------
// Logger
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Level {
    Debug,
    Info,
    Warning,
    Error,
}

impl fmt::Display for Level {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Level::Debug => "debug",
            Level::Info => "info",
            Level::Warning => "warning",
            Level::Error => "error",
        })
    }
}

/// One record as the logger emits it.
#[derive(Clone, Debug)]
pub struct LogRecord {
    pub level: Level,
    pub message: String,
}

/// The logger itself: a handle with no per-instance state.
#[derive(Clone, Copy, Debug, Default)]
pub struct StateLogger;

impl StateLogger {
    pub fn log(&self, level: Level, message: impl fmt::Display) {
        emit(level, &message.to_string());
    }
}

pub fn state_logger() -> StateLogger {
    StateLogger
}

pub fn log_state_debug(message: impl fmt::Display) {
    state_logger().log(Level::Debug, message);
}

pub fn log_state_info(message: impl fmt::Display) {
    state_logger().log(Level::Info, message);
}

pub fn log_state_warning(message: impl fmt::Display) {
    state_logger().log(Level::Warning, message);
}

pub fn log_state_error(message: impl fmt::Display) {
    state_logger().log(Level::Error, message);
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn log_files() -> &'static Mutex<Vec<(u64, File)>> {
    static FILES: OnceLock<Mutex<Vec<(u64, File)>>> = OnceLock::new();
    FILES.get_or_init(|| Mutex::new(Vec::new()))
}

fn screen_queue() -> &'static Mutex<VecDeque<LogRecord>> {
    static QUEUE: OnceLock<Mutex<VecDeque<LogRecord>>> = OnceLock::new();
    QUEUE.get_or_init(|| Mutex::new(VecDeque::new()))
}

/// Deliver one record to every attached sink. The screen sink is detached
/// while tracing is off; the log files still get the record.
fn emit(level: Level, message: &str) {
    {
        let mut files = lock(log_files());
        for (_, file) in files.iter_mut() {
            let _ = writeln!(file, "[{}] {}", level, message);
        }
    }
    if trace_on() {
        lock(screen_queue()).push_back(LogRecord {
            level,
            message: message.to_owned(),
        });
    }
}

// ---------------------------------------------------------------------------
// File logging (E-8, E-10)
// ---------------------------------------------------------------------------

static NEXT_LOG_FILE: AtomicU64 = AtomicU64::new(0);

struct LogFileGuard(u64);

impl Drop for LogFileGuard {
    fn drop(&mut self) {
        let mut files = lock(log_files());
        if let Some(index) = files.iter().position(|(id, _)| *id == self.0) {
            let (_, mut file) = files.remove(index);
            let _ = file.flush();
        }
    }
}

/// Run `thunk` with state debug events written to `path` (truncated first).
///
/// The sink stays attached until `thunk` returns or unwinds, so nothing is lost.
pub fn call_with_log_file<T>(path: impl AsRef<Path>, thunk: impl FnOnce() -> T) -> io::Result<T> {
    let file = File::create(path)?;
    let id = NEXT_LOG_FILE.fetch_add(1, Ordering::Relaxed);
    lock(log_files()).push((id, file));
    let _guard = LogFileGuard(id);
    Ok(thunk())
}

/// Report an error at debug level with its full message and cause chain.
pub fn log_state_exn(error: &(dyn std::error::Error + 'static)) {
    log_state_debug(format!("{}\n  context: {:?}", error, error_context(error)));
}

fn error_context(error: &(dyn std::error::Error + 'static)) -> Vec<String> {
    let mut context = Vec::new();
    let mut source = error.source();
    while let Some(cause) = source {
        context.push(cause.to_string());
        source = cause.source();
    }
    context
}

// ---------------------------------------------------------------------------
// Tracing (D-021): choke points and test boundaries.
//
// ONE structured record per IN / OUT / THW. The record goes through the
// state logger like every other observability record, so whatever drains
// the log sees it unchanged. The screen is a second sink on the same
// logger: detaching it silences the screen only, the record is still
// written.
//
// Record shape, pipe-free and space-delimited so a reader needs no parser:
//   TRACE <IN|OUT|THW> <depth> <name> ms=<int> <payload>
// payload is args=..., values=..., or exn=...
// ---------------------------------------------------------------------------

/// Monotonic origin; milliseconds are integers and never go backwards.
fn trace_origin_ms() -> Instant {
    static ORIGIN: OnceLock<Instant> = OnceLock::new();
    *ORIGIN.get_or_init(Instant::now)
}

/// Milliseconds since module load, monotonic.
pub fn trace_ms() -> u128 {
    trace_origin_ms().elapsed().as_millis()
}

thread_local! {
    static TRACE_DEPTH: Cell<usize> = const { Cell::new(0) };
}

pub fn current_trace_depth() -> usize {
    TRACE_DEPTH.with(Cell::get)
}

fn set_trace_depth(depth: usize) {
    TRACE_DEPTH.with(|cell| cell.set(depth));
}

/// Anything a trace payload can hold.
///
/// `&str`, `String`, paths, the primitive scalars and tuples of these are
/// covered; `Displayed` wraps any other `Display` type.
pub trait TraceArg {
    fn trace_arg_string(&self) -> String;
}

impl<T: TraceArg + ?Sized> TraceArg for &T {
    fn trace_arg_string(&self) -> String {
        (**self).trace_arg_string()
    }
}

impl TraceArg for str {
    fn trace_arg_string(&self) -> String {
        self.to_owned()
    }
}

impl TraceArg for String {
    fn trace_arg_string(&self) -> String {
        self.clone()
    }
}

impl TraceArg for Path {
    fn trace_arg_string(&self) -> String {
        self.to_string_lossy().into_owned()
    }
}

impl TraceArg for PathBuf {
    fn trace_arg_string(&self) -> String {
        self.as_path().trace_arg_string()
    }
}

impl TraceArg for () {
    fn trace_arg_string(&self) -> String {
        String::new()
    }
}

/// A value that can only be rendered through its `Display` impl.
pub struct Displayed<T>(pub T);

impl<T: fmt::Display> TraceArg for Displayed<T> {
    fn trace_arg_string(&self) -> String {
        self.0.to_string()
    }
}

macro_rules! impl_trace_arg_display {
    ($($ty:ty),* $(,)?) => {
        $(
            impl TraceArg for $ty {
                fn trace_arg_string(&self) -> String {
                    self.to_string()
                }
            }
        )*
    };
}

impl_trace_arg_display!(
    bool, char, i8, i16, i32, i64, i128, isize, u8, u16, u32, u64, u128, usize, f32, f64
);

macro_rules! impl_trace_arg_tuple {
    ($($name:ident),+) => {
        impl<$($name: TraceArg),+> TraceArg for ($($name,)+) {
            fn trace_arg_string(&self) -> String {
                let ($($name,)+) = self;
                vec![$($name.trace_arg_string()),+].join(" ")
            }
        }
    };
}

impl_trace_arg_tuple!(A, B);
impl_trace_arg_tuple!(A, B, C);
impl_trace_arg_tuple!(A, B, C, D);

/// The single rendering every trace payload goes through.
pub fn trace_arg_string(a: impl TraceArg) -> String {
    a.trace_arg_string()
}

/// Passwords in URLs become `***` (S-8).
pub fn trace_redact(a: impl TraceArg) -> String {
    redact_password_urls(&trace_arg_string(a))
}

fn redact_password_urls(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = String::with_capacity(input.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index..].starts_with(b"://") {
            if let Some(end) = password_match_end(bytes, index + 3) {
                out.push_str("://***@");
                index = end;
                continue;
            }
        }
        let ch = input[index..]
            .chars()
            .next()
            .expect("index is always on a char boundary");
        out.push(ch);
        index += ch.len_utf8();
    }
    out
}

/// Matches `[^/:@ \t]+:[^/@ \t]+@` starting at `start`; returns the index after `@`.
fn password_match_end(bytes: &[u8], start: usize) -> Option<usize> {
    let mut index = start;
    let user_start = index;
    while index < bytes.len() && !matches!(bytes[index], b'/' | b':' | b'@' | b' ' | b'\t') {
        index += 1;
    }
    if index == user_start || bytes.get(index) != Some(&b':') {
        return None;
    }
    index += 1;
    let password_start = index;
    while index < bytes.len() && !matches!(bytes[index], b'/' | b'@' | b' ' | b'\t') {
        index += 1;
    }
    if index == password_start || bytes.get(index) != Some(&b'@') {
        return None;
    }
    Some(index + 1)
}

/// Redacted, then bounded so one record cannot flood the log.
pub fn trace_render(v: impl TraceArg) -> String {
    let rendered = trace_redact(v);
    if rendered.chars().count() > 200 {
        let mut bounded: String = rendered.chars().take(200).collect();
        bounded.push_str("...");
        bounded
    } else {
        rendered
    }
}

/// `"a b c"` of redacted, bounded items.
pub fn trace_render_list<S: TraceArg>(vs: &[S]) -> String {
    vs.iter()
        .map(|v| trace_render(v))
        .collect::<Vec<_>>()
        .join(" ")
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    In,
    Out,
    Thw,
}

impl fmt::Display for Kind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Kind::In => "IN",
            Kind::Out => "OUT",
            Kind::Thw => "THW",
        })
    }
}

/// The single record path.
pub fn trace_event(kind: Kind, name: &str, payload: &str) {
    log_state_debug(format!(
        "TRACE {} {} {} ms={} {}",
        kind,
        current_trace_depth(),
        name,
        trace_ms(),
        payload
    ));
}

/// Whether the screen shows traces; defaults from `PM_TRACE` (`0` = off).
pub fn trace_on_default() -> bool {
    std::env::var("PM_TRACE").map_or(true, |value| value != "0")
}

thread_local! {
    static TRACE_ON: Cell<bool> = Cell::new(trace_on_default());
}

/// Whether the screen sink is attached. Tests and callers flip it without
/// touching the process environment.
pub fn trace_on() -> bool {
    TRACE_ON.with(Cell::get)
}

pub fn set_trace_on(on: bool) {
    TRACE_ON.with(|cell| cell.set(on));
}

/// Scoped `trace_on`, the nearest equivalent of `(parameterize ([trace-on? on]) ...)`.
pub fn with_trace_on<R>(on: bool, f: impl FnOnce() -> R) -> R {
    struct Restore(bool);

    impl Drop for Restore {
        fn drop(&mut self) {
            set_trace_on(self.0);
        }
    }

    let _guard = Restore(trace_on());
    set_trace_on(on);
    f()
}

/// Drops the `"state: "` prefix the logger prepends.
pub fn trace_strip_prefix(message: &str) -> String {
    let bytes = message.as_bytes();
    if bytes.first().is_some_and(u8::is_ascii_alphabetic) {
        let mut index = 1;
        while index < bytes.len()
            && (bytes[index].is_ascii_alphanumeric() || bytes[index] == b'_' || bytes[index] == b'-')
        {
            index += 1;
        }
        if message[index..].starts_with(": ") {
            return message[index + 2..].to_owned();
        }
    }
    message.to_owned()
}

// ---------------------------------------------------------------------------
// Screen sink: the nearest equivalent of Racket's current-error-port.
// ---------------------------------------------------------------------------

/// Where the trace screen writes.
#[derive(Clone)]
pub struct ErrorPort(Arc<Mutex<Box<dyn Write + Send>>>);

impl ErrorPort {
    pub fn stderr() -> Self {
        ErrorPort(Arc::new(Mutex::new(Box::new(io::stderr()))))
    }

    pub fn from_writer(writer: impl Write + Send + 'static) -> Self {
        ErrorPort(Arc::new(Mutex::new(Box::new(writer))))
    }

    pub fn write_line(&self, line: &str) {
        let mut writer = lock(&self.0);
        let _ = writer.write_all(line.as_bytes());
        let _ = writer.write_all(b"\n");
    }
}

impl Default for ErrorPort {
    fn default() -> Self {
        Self::stderr()
    }
}

thread_local! {
    static ERROR_PORT: RefCell<ErrorPort> = RefCell::new(ErrorPort::stderr());
}

pub fn current_error_port() -> ErrorPort {
    ERROR_PORT.with(|port| port.borrow().clone())
}

/// Scoped `current_error_port`, the nearest equivalent of `parameterize`.
pub fn with_error_port<R>(port: ErrorPort, f: impl FnOnce() -> R) -> R {
    struct Restore(Option<ErrorPort>);

    impl Drop for Restore {
        fn drop(&mut self) {
            let previous = self.0.take().expect("restore runs once");
            ERROR_PORT.with(|slot| *slot.borrow_mut() = previous);
        }
    }

    let previous = ERROR_PORT.with(|slot| std::mem::replace(&mut *slot.borrow_mut(), port));
    let _guard = Restore(Some(previous));
    f()
}

/// Drains queued records to the screen; never blocks.
///
/// Screen line: `[TRACE] <2*(depth-1) spaces> IN|OUT|THW name ms=N ...`.
/// Records that do not start with `TRACE ` are shown as `[LOG]` so the two
/// never mix.
pub fn trace_screen_drain() {
    let records: Vec<LogRecord> = {
        let mut queue = lock(screen_queue());
        queue.drain(..).collect()
    };
    if !trace_on() {
        return;
    }
    let port = current_error_port();
    for record in records {
        let bare = trace_strip_prefix(&record.message);
        match bare.strip_prefix("TRACE ") {
            Some(rest) => {
                let indent = " ".repeat(2 * current_trace_depth().saturating_sub(1));
                port.write_line(&format!("[TRACE] {indent}{rest}"));
            }
            None => port.write_line(&format!("[LOG] {bare}")),
        }
    }
}

/// One IN / OUT / THW record plus its screen line.
pub fn trace_record(kind: Kind, name: &str, values: &[String]) {
    let field = match kind {
        Kind::Out => "values",
        Kind::In => "args",
        Kind::Thw => "exn",
    };
    trace_event(kind, name, &format!("{}={}", field, trace_render_list(values)));
    trace_screen_drain();
}

/// Records IN, then OUT with the body's value, or THW and re-raises.
pub fn call_with_trace<T, A, B>(name: &str, arg_thunk: A, body_thunk: B) -> T
where
    T: TraceArg,
    A: FnOnce() -> Vec<String>,
    B: FnOnce() -> T,
{
    struct RestoreDepth(usize);

    impl Drop for RestoreDepth {
        fn drop(&mut self) {
            set_trace_depth(self.0);
        }
    }

    let _guard = RestoreDepth(current_trace_depth());
    set_trace_depth(current_trace_depth() + 1);

    trace_record(Kind::In, name, &arg_thunk());

    match panic::catch_unwind(AssertUnwindSafe(body_thunk)) {
        Ok(value) => {
            trace_record(Kind::Out, name, &[trace_arg_string(&value)]);
            value
        }
        Err(payload) => {
            trace_record(Kind::Thw, name, &[panic_message(payload.as_ref())]);
            panic::resume_unwind(payload);
        }
    }
}

fn panic_message(payload: &(dyn Any + Send)) -> String {
    if let Some(message) = payload.downcast_ref::<&str>() {
        (*message).to_owned()
    } else if let Some(message) = payload.downcast_ref::<String>() {
        message.clone()
    } else {
        "panic".to_owned()
    }
}

/// The tracing form callers write: `with_trace!(name(args), { body })` or
/// `with_trace!("name", [args], { body })`. Wraps the body, so it works
/// around internal statements and needs no restructuring of the function.
#[macro_export]
macro_rules! with_trace {
    ($name:ident ( $($arg:expr),* $(,)? ) $(,)? $body:block) => {
        $crate::narration::event_text::call_with_trace(
            stringify!($name),
            || {
                let args: Vec<String> = vec![
                    $($crate::narration::event_text::trace_arg_string(&$arg)),*
                ];
                args
            },
            || $body,
        )
    };
    ($name:expr, [ $($arg:expr),* $(,)? ] $(,)? $body:block) => {
        $crate::narration::event_text::call_with_trace(
            $name,
            || {
                let args: Vec<String> = vec![
                    $($crate::narration::event_text::trace_arg_string(&$arg)),*
                ];
                args
            },
            || $body,
        )
    };
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::io;
    use std::io::Write;
    use std::panic::AssertUnwindSafe;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::sync::{Arc, Mutex, MutexGuard};

    static COUNTER: AtomicU64 = AtomicU64::new(0);
    static TEST_LOCK: Mutex<()> = Mutex::new(());

    fn test_guard() -> MutexGuard<'static, ()> {
        TEST_LOCK
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn temp_file(name: &str) -> PathBuf {
        let n = COUNTER.fetch_add(1, Ordering::Relaxed);
        std::env::temp_dir().join(format!("{name}-{}-{n}", std::process::id()))
    }

    fn lines_containing(text: &str, needle: &str) -> Vec<String> {
        text.lines()
            .filter(|line| line.contains(needle))
            .map(str::to_owned)
            .collect()
    }

    struct SharedSink(Arc<Mutex<Vec<u8>>>);

    impl Write for SharedSink {
        fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
            self.0
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .extend_from_slice(buf);
            Ok(buf.len())
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    fn buffer_port() -> (ErrorPort, Arc<Mutex<Vec<u8>>>) {
        let buffer = Arc::new(Mutex::new(Vec::new()));
        (ErrorPort::from_writer(SharedSink(buffer.clone())), buffer)
    }

    fn buffer_text(buffer: &Arc<Mutex<Vec<u8>>>) -> String {
        let bytes = buffer
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone();
        String::from_utf8(bytes).unwrap()
    }

    #[test]
    fn log_file_captures_debug_output() {
        let _guard = test_guard();
        let path = temp_file("state-log-test");
        let value = call_with_log_file(&path, || {
            log_state_debug(format_args!("hello {}", 42));
            "done-res"
        })
        .unwrap();
        assert_eq!(value, "done-res");
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.contains("hello 42"));
        fs::remove_file(&path).unwrap();
    }

    #[test]
    fn log_file_captures_exception_context() {
        let _guard = test_guard();
        let path = temp_file("state-log-exn");
        call_with_log_file(&path, || {
            let error = io::Error::new(io::ErrorKind::Other, "kaboom");
            log_state_exn(&error);
        })
        .unwrap();
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.contains("kaboom"));
        assert!(text.contains("context:"));
        fs::remove_file(&path).unwrap();
    }

    #[test]
    fn trace_records_in_then_out() {
        let _guard = test_guard();
        let path = temp_file("state-trace-order");
        let value = call_with_log_file(&path, || {
            with_trace!("pkg-alpha-build", [1, "b"], { "built" })
        })
        .unwrap();
        assert_eq!(value, "built");
        let text = fs::read_to_string(&path).unwrap();
        let lines = lines_containing(&text, "TRACE ");
        assert_eq!(lines.len(), 2);
        assert!(lines[0].contains("TRACE IN 1 pkg-alpha-build ms="));
        assert!(lines[0].ends_with("args=1 b"));
        assert!(lines[1].contains("TRACE OUT 1 pkg-alpha-build ms="));
        assert!(lines[1].ends_with("values=built"));
        fs::remove_file(&path).unwrap();
    }

    #[test]
    fn trace_records_throw_and_rethrows() {
        let _guard = test_guard();
        let path = temp_file("state-trace-throw");
        let caught = std::panic::catch_unwind(AssertUnwindSafe(|| {
            let _: () = call_with_log_file(&path, || {
                with_trace!("pkg-beta-fetch", ["boom"], { panic!("no such ref") })
            })
            .unwrap();
        }));
        let payload = caught.expect_err("the panic propagates");
        assert_eq!(panic_message(payload.as_ref()), "no such ref");
        let text = fs::read_to_string(&path).unwrap();
        let lines = lines_containing(&text, "TRACE ");
        assert_eq!(lines.len(), 2);
        assert!(lines[0].contains("TRACE IN 1 pkg-beta-fetch"));
        assert!(lines[1].contains("TRACE THW 1 pkg-beta-fetch"));
        assert!(!text.contains("TRACE OUT"));
        fs::remove_file(&path).unwrap();
    }

    #[test]
    fn trace_redacts_passwords_on_the_record_path() {
        let _guard = test_guard();
        let path = temp_file("state-trace-redact");
        call_with_log_file(&path, || {
            with_trace!(
                "pkg-gamma-clone",
                ["https://user:s3cret@example.org/p.git"],
                { "ok" }
            )
        })
        .unwrap();
        let text = fs::read_to_string(&path).unwrap();
        assert!(!text.contains("s3cret"));
        assert!(text.contains("://***@"));
        fs::remove_file(&path).unwrap();
    }

    #[test]
    fn redaction_masks_only_url_passwords() {
        assert_eq!(
            trace_redact("https://example.org/p.git"),
            "https://example.org/p.git"
        );
        assert_eq!(
            trace_redact("https://user:s3cret@example.org/p.git"),
            "https://***@example.org/p.git"
        );
    }

    #[test]
    fn strip_prefix_drops_the_logger_name() {
        assert_eq!(trace_strip_prefix("state: TRACE IN 1 f"), "TRACE IN 1 f");
        assert_eq!(trace_strip_prefix("TRACE IN 1 f"), "TRACE IN 1 f");
    }

    #[test]
    fn nesting_raises_depth_for_inner_records() {
        let _guard = test_guard();
        let path = temp_file("state-trace-depth");
        call_with_log_file(&path, || {
            with_trace!("pkg-delta-outer", [], {
                with_trace!("pkg-delta-inner", [], { "deep" })
            })
        })
        .unwrap();
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.contains("TRACE IN 1 pkg-delta-outer"));
        assert!(text.contains("TRACE IN 2 pkg-delta-inner"));
        fs::remove_file(&path).unwrap();
    }

    #[test]
    fn traced_values_are_kept() {
        let _guard = test_guard();
        let path = temp_file("state-trace-multi");
        let values: (i32, i32, i32) = call_with_log_file(&path, || {
            with_trace!("pkg-cycle-a-split", [], { (1, 2, 3) })
        })
        .unwrap();
        assert_eq!(values, (1, 2, 3));
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.contains("TRACE OUT 1 pkg-cycle-a-split ms="));
        assert!(text.contains("values=1 2 3"));
        fs::remove_file(&path).unwrap();
    }

    #[test]
    fn screen_shows_depth_indented_records() {
        let _guard = test_guard();
        let (port, buffer) = buffer_port();
        with_error_port(port, || {
            let _ = call_with_trace("pkg-screen-probe", || vec!["a".to_string()], || "r");
        });
        let text = buffer_text(&buffer);
        let lines: Vec<&str> = text
            .lines()
            .filter(|line| line.starts_with("[TRACE]"))
            .collect();
        assert_eq!(lines.len(), 2);
        assert!(lines[0].starts_with("[TRACE] IN 1 pkg-screen-probe ms="));
        assert!(lines[0].ends_with("args=a"));
        assert!(lines[1].starts_with("[TRACE] OUT 1 pkg-screen-probe ms="));
        assert!(lines[1].ends_with("values=r"));
    }

    #[test]
    fn screen_indents_nested_records_by_two_spaces() {
        let _guard = test_guard();
        let (port, buffer) = buffer_port();
        with_error_port(port, || {
            let _ = call_with_trace("pkg-nest-outer", Vec::<String>::new, || {
                call_with_trace("pkg-nest-inner", Vec::<String>::new, || "v")
            });
        });
        let text = buffer_text(&buffer);
        assert!(text
            .lines()
            .any(|line| line.starts_with("[TRACE]   IN 2 pkg-nest-inner ms=")));
    }

    #[test]
    fn trace_off_silences_screen_but_keeps_record() {
        let _guard = test_guard();
        let path = temp_file("state-trace-quiet");
        let (port, buffer) = buffer_port();
        with_error_port(port, || {
            with_trace_on(false, || {
                call_with_log_file(&path, || {
                    let _ = call_with_trace("pkg-quiet-probe", || vec!["x".to_string()], || "y");
                })
                .unwrap();
            });
        });
        assert_eq!(buffer_text(&buffer), "");
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.contains("TRACE IN 1 pkg-quiet-probe"));
        fs::remove_file(&path).unwrap();
    }
}
