//! narration.rs -- the ONE narration path (D-036). Every operation says
//! what it is doing, why, how, when (UTC) and how long (monotonic), and
//! every event goes to three places: the screen line, a JSON Lines file
//! under `<state>/events/`, and the AI feed, which is that same JSON Lines
//! file. There is no fourth format and no second copy.
//!
//! Hard rules, enforced here rather than by convention:
//!   - why is MANDATORY for step, decide, skip and a failing with-op.
//!     No reason is a bug, and it is an error.
//!   - nothing can switch this off. D-021's PM_TRACE=0 silenced the
//!     screen; D-036 supersedes that. The flag below exists for tests
//!     only and is never read from the environment.
//!   - the package manager NEVER waits for a reader. The feed is a file;
//!     a missing AI changes nothing.
//!
//! Pure except for emitting: with_op returns whatever its thunk returned,
//! and the only effect is the three destinations. No timers, no polling,
//! no hidden discards.

use std::cell::{Cell, RefCell};
use std::fmt;
use std::fs::{self, File, OpenOptions};
use std::io::{self, BufWriter, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

// ---------------------------------------------------------------------------
// Errors

/// The error a narrating verb raises: a state error carries the kind, the
/// verb that raised it, and the fields and hint that explain it.
#[derive(Debug, Clone)]
pub struct StateError {
    pub kind: String,
    pub verb: String,
    pub message: String,
    pub fields: Vec<(String, String)>,
    pub hint: Option<String>,
}

impl StateError {
    pub fn new(
        kind: impl Into<String>,
        verb: impl Into<String>,
        message: impl Into<String>,
        fields: Vec<(String, String)>,
        hint: Option<String>,
    ) -> Self {
        StateError {
            kind: kind.into(),
            verb: verb.into(),
            message: message.into(),
            fields,
            hint,
        }
    }
}

impl fmt::Display for StateError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.kind, self.message)?;
        write!(f, " [{}]", self.verb)?;
        for (key, value) in &self.fields {
            write!(f, " {}={}", key, value)?;
        }
        if let Some(hint) = &self.hint {
            write!(f, " (hint: {})", hint)?;
        }
        Ok(())
    }
}

impl std::error::Error for StateError {}

/// Any failure a narrating verb can hand back: a state error, an I/O error
/// on the feed, or whatever the thunk itself failed with.
/// The family of an operation, as the `who` field names it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OpKind {
    Query,
    Verify,
}

impl OpKind {
    pub fn as_str(self) -> &'static str {
        match self {
            OpKind::Query => "query",
            OpKind::Verify => "verify",
        }
    }
}

impl std::fmt::Display for OpKind {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

pub type OpError = Box<dyn std::error::Error + Send + Sync>;

pub type OpResult<T> = Result<T, OpError>;

// ---------------------------------------------------------------------------
// Run state

/// One open narration run. `seq` is shared by every nested run, so a child
/// event keeps the run's sequence instead of restarting at zero, and `port`
/// is the feed file every event is appended to.
#[derive(Clone)]
pub struct VerboseRun {
    pub id: String,
    pub seq: Arc<AtomicU64>,
    pub parent: Option<String>,
    pub depth: u64,
    pub start_ms: u128,
    pub port: Option<Arc<Mutex<BufWriter<File>>>>,
}

thread_local! {
    /// The active run, `None` before begin_run, or in code that never
    /// opened one; events still reach the screen, because nothing is silent.
    static CURRENT_VERBOSE_RUN: RefCell<Option<VerboseRun>> = RefCell::new(None);

    /// Tests may silence the SCREEN only. The feed is never silenced: a
    /// test that wants no file points begin_run at a temp dir.
    static VERBOSE_SCREEN: Cell<bool> = Cell::new(true);

    /// Tests only: prove a blocking path really narrated rather than
    /// merely seeming to.
    static WAIT_NARRATED: Cell<bool> = Cell::new(true);

    /// The in-flight wait. `None` when nothing is waiting, which is the
    /// normal state.
    static WAIT_IN_FLIGHT: RefCell<Option<Event>> = RefCell::new(None);

    /// The current error port for narration lines: `None` means stderr.
    static SCREEN_SINK: RefCell<Option<Vec<u8>>> = RefCell::new(None);
}

fn current_verbose_run() -> Option<VerboseRun> {
    CURRENT_VERBOSE_RUN.with(|slot| slot.borrow().clone())
}

fn set_current_verbose_run(run: Option<VerboseRun>) {
    CURRENT_VERBOSE_RUN.with(|slot| *slot.borrow_mut() = run);
}

fn replace_current_verbose_run(run: Option<VerboseRun>) -> Option<VerboseRun> {
    CURRENT_VERBOSE_RUN.with(|slot| std::mem::replace(&mut *slot.borrow_mut(), run))
}

/// Puts the previous run back when a scoped operation ends, on success,
/// failure or panic: the Rust form of Racket's `parameterize`.
struct CurrentRunGuard(Option<VerboseRun>);

impl Drop for CurrentRunGuard {
    fn drop(&mut self) {
        set_current_verbose_run(self.0.take());
    }
}

/// -> boolean, is a run open? Callers that have their own plain stderr
/// record use this to decide between narrating into the feed and printing
/// their legacy line, never to print both.
pub fn run_open() -> bool {
    current_verbose_run().is_some()
}

/// -> string or None, the active run id.
pub fn current_run_id() -> Option<String> {
    current_verbose_run().map(|run| run.id)
}

/// -> boolean, the screen flag (tests only; never read from the environment).
pub fn verbose_screen() -> bool {
    VERBOSE_SCREEN.with(Cell::get)
}

pub fn set_verbose_screen(value: bool) {
    VERBOSE_SCREEN.with(|flag| flag.set(value));
}

/// Scoped form of `set_verbose_screen`, the Rust equivalent of
/// `(parameterize ([verbose-screen? v]) ...)`.
pub fn with_verbose_screen<T>(value: bool, body: impl FnOnce() -> T) -> T {
    let previous = verbose_screen();
    set_verbose_screen(value);
    let result = body();
    set_verbose_screen(previous);
    result
}

/// -> boolean, the wait-narration flag (tests only).
pub fn wait_narrated() -> bool {
    WAIT_NARRATED.with(Cell::get)
}

pub fn set_wait_narrated(value: bool) {
    WAIT_NARRATED.with(|flag| flag.set(value));
}

/// Scoped form of `set_wait_narrated`.
pub fn with_wait_narrated<T>(value: bool, body: impl FnOnce() -> T) -> T {
    let previous = wait_narrated();
    set_wait_narrated(value);
    let result = body();
    set_wait_narrated(previous);
    result
}

#[allow(dead_code)]
fn wait_in_flight() -> Option<Event> {
    WAIT_IN_FLIGHT.with(|slot| slot.borrow().clone())
}

fn set_wait_in_flight(event: Option<Event>) {
    WAIT_IN_FLIGHT.with(|slot| *slot.borrow_mut() = event);
}

fn write_screen(text: &str) -> io::Result<()> {
    SCREEN_SINK.with(|sink| {
        let mut sink = sink.borrow_mut();
        match sink.as_mut() {
            Some(buffer) => {
                buffer.extend_from_slice(text.as_bytes());
                Ok(())
            }
            None => {
                let mut stderr = io::stderr();
                stderr.write_all(text.as_bytes())?;
                stderr.flush()
            }
        }
    })
}

// ---------------------------------------------------------------------------
// Clocks. Two of them, each read once per event.

fn mono_origin() -> Instant {
    static ORIGIN: OnceLock<Instant> = OnceLock::new();
    *ORIGIN.get_or_init(Instant::now)
}

/// -> whole milliseconds off the monotonic clock, never wall time: a clock
/// change cannot make a duration wrong.
fn mono_ms() -> u128 {
    mono_origin().elapsed().as_millis()
}

fn current_seconds() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_secs())
        .unwrap_or(0)
}

/// exact-nonnegative-integer -> "HH:MM:SSZ". UTC has second resolution
/// here; the sub-second detail lives in mono-ms and duration-ms, which come
/// off the monotonic clock instead.
fn utc_stamp(secs: u64) -> String {
    let day = secs % 86_400;
    format!(
        "{:02}:{:02}:{:02}Z",
        day / 3_600,
        (day % 3_600) / 60,
        day % 60
    )
}

// ---------------------------------------------------------------------------
// Redaction. ONE path, applied to every field BEFORE any destination, so a
// password cannot leak through the screen, the feed or the log by three
// different routes.

/// any -> string, the ONE redaction path: credentials in a URL's userinfo
/// (`scheme://user:secret@host/...`) become `scheme://***@host/...`.
fn trace_redact(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(index) = rest.find("://") {
        let (head, tail) = rest.split_at(index + 3);
        out.push_str(head);
        let at = tail.find('@');
        let boundary = tail.find(|c: char| c == '/' || c == '?' || c == '#' || c.is_whitespace());
        match at {
            Some(at) if boundary.map_or(true, |boundary| at < boundary) => {
                out.push_str("***");
                rest = &tail[at..];
            }
            _ => rest = tail,
        }
    }
    out.push_str(rest);
    out
}

fn safe<V: fmt::Display + ?Sized>(value: &V) -> String {
    trace_redact(&value.to_string())
}

/// (listof any) -> string, short redacted summary for an event field.
fn summary(values: &[String]) -> String {
    let joined = values
        .iter()
        .map(|value| safe(value))
        .collect::<Vec<_>>()
        .join(" ");
    if joined.chars().count() > 120 {
        let truncated: String = joined.chars().take(120).collect();
        format!("{}...", truncated)
    } else {
        joined
    }
}

// ---------------------------------------------------------------------------
// Why is mandatory. A blank reason is a caller bug, not a default.

fn require_why(verb: &'static str, why: &str) -> Result<(), StateError> {
    if why.trim().is_empty() {
        return Err(StateError::new(
            "internal",
            "verbose",
            "a reason is required",
            vec![
                ("verb".to_string(), verb.to_string()),
                ("why".to_string(), format!("{:?}", why)),
            ],
            Some("every step, decide, skip and failure names why it happened".to_string()),
        ));
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// The event record

/// One narration event: the JSON Lines record, and the source of the screen
/// line.
#[derive(Clone, Debug)]
pub struct Event {
    pub run_id: String,
    pub seq: u64,
    pub parent_id: Option<String>,
    pub kind: String,
    pub depth: u64,
    pub who: String,
    pub what: String,
    pub why: String,
    pub how: Option<String>,
    pub inputs: Vec<String>,
    pub outputs: Vec<String>,
    pub result: Option<String>,
    pub utc: String,
    pub mono_ms: u128,
    pub duration_ms: u128,
}

fn json_string(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 2);
    out.push('"');
    for ch in text.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{08}' => out.push_str("\\b"),
            '\u{0c}' => out.push_str("\\f"),
            ch if (ch as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", ch as u32)),
            ch => out.push(ch),
        }
    }
    out.push('"');
    out
}

impl Event {
    /// The event as one JSON object, in the fixed field order of the feed.
    pub fn to_json(&self) -> String {
        let parent_id = match &self.parent_id {
            Some(parent) => json_string(parent),
            None => "false".to_string(),
        };
        let how = match &self.how {
            Some(how) => json_string(how),
            None => "false".to_string(),
        };
        let result = match &self.result {
            Some(result) => json_string(result),
            None => "false".to_string(),
        };
        let inputs = self
            .inputs
            .iter()
            .map(|value| json_string(value))
            .collect::<Vec<_>>()
            .join(",");
        let outputs = self
            .outputs
            .iter()
            .map(|value| json_string(value))
            .collect::<Vec<_>>()
            .join(",");
        format!(
            concat!(
                "{{",
                "\"run-id\":{},",
                "\"seq\":{},",
                "\"parent-id\":{},",
                "\"kind\":{},",
                "\"depth\":{},",
                "\"who\":{},",
                "\"what\":{},",
                "\"why\":{},",
                "\"how\":{},",
                "\"inputs\":[{}],",
                "\"outputs\":[{}],",
                "\"result\":{},",
                "\"utc\":{},",
                "\"mono-ms\":{},",
                "\"duration-ms\":{}",
                "}}"
            ),
            json_string(&self.run_id),
            self.seq,
            parent_id,
            json_string(&self.kind),
            self.depth,
            json_string(&self.who),
            json_string(&self.what),
            json_string(&self.why),
            how,
            inputs,
            outputs,
            result,
            json_string(&self.utc),
            self.mono_ms,
            self.duration_ms,
        )
    }
}

impl fmt::Display for Event {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.to_json())
    }
}

fn make_event(
    kind: &str,
    who: &str,
    what: &str,
    why: &str,
    how: Option<&str>,
    inputs: &[String],
    outputs: &[String],
    result: Option<&str>,
    run: &VerboseRun,
    seq: u64,
) -> Event {
    let now = mono_ms();
    Event {
        run_id: run.id.clone(),
        seq,
        parent_id: run.parent.clone(),
        kind: kind.to_string(),
        depth: run.depth,
        who: who.to_string(),
        what: safe(what),
        why: safe(why),
        how: how.map(|value| safe(value)),
        inputs: inputs.iter().map(|value| safe(value)).collect(),
        outputs: outputs.iter().map(|value| safe(value)).collect(),
        result: result.map(|value| safe(value)),
        utc: utc_stamp(current_seconds()),
        mono_ms: now,
        duration_ms: now.saturating_sub(run.start_ms),
    }
}

/// hash -> string, the screen line. Two spaces per depth level.
fn event_to_screen_line(event: &Event) -> String {
    let indent = " ".repeat(2 * event.depth as usize);
    let end = event
        .utc
        .len()
        .saturating_sub(1)
        .max(1)
        .min(event.utc.len());
    let clock = &event.utc[..end];
    let secs = format!("{:.3}", event.duration_ms as f64 / 1000.0);
    let how = event.how.as_deref().unwrap_or("-");
    format!(
        "{}[{} +{}s] {} {} | what: {} | why: {} | how: {}",
        indent, clock, secs, event.kind, event.who, event.what, event.why, how
    )
}

// ---------------------------------------------------------------------------
// emit: the one place an event leaves. Screen first (a human sees it even if
// the file is unwritable), then the feed, flushed per event.

fn adhoc_run() -> VerboseRun {
    VerboseRun {
        id: "adhoc".to_string(),
        seq: Arc::new(AtomicU64::new(0)),
        parent: None,
        depth: 0,
        start_ms: mono_ms(),
        port: None,
    }
}

/// Emit one event to the screen and to the feed; returns the event emitted.
fn emit(
    kind: &str,
    who: &str,
    what: &str,
    why: &str,
    how: Option<&str>,
    inputs: &[String],
    outputs: &[String],
    result: Option<&str>,
) -> io::Result<Event> {
    let run = current_verbose_run().unwrap_or_else(adhoc_run);
    let seq = run.seq.load(Ordering::SeqCst);
    let event = make_event(kind, who, what, why, how, inputs, outputs, result, &run, seq);
    if verbose_screen() {
        write_screen(&format!("{}\n", event_to_screen_line(&event)))?;
    }
    if let Some(port) = &run.port {
        let mut writer = port
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        writeln!(writer, "{}", event)?;
        writer.flush()?;
    }
    run.seq.fetch_add(1, Ordering::SeqCst);
    Ok(event)
}

/// -> string or None, "RUN#SEQ": the event a child should point at.
#[allow(dead_code)]
fn here_id() -> Option<String> {
    current_verbose_run().map(|run| format!("{}#{}", run.id, run.seq.load(Ordering::SeqCst)))
}

// ---------------------------------------------------------------------------
// The verbs

/// who what why how inputs -> (), STEP. WHY is not optional and a blank one
/// is an error.
pub fn step(
    who: &str,
    what: impl AsRef<str>,
    why: impl AsRef<str>,
    how: Option<&str>,
    inputs: &[String],
) -> OpResult<()> {
    let what = what.as_ref();
    let why = why.as_ref();
    require_why("step", why)?;
    emit("STEP", who, what, why, how, inputs, &[], None)?;
    Ok(())
}

/// with-op: push depth and parent, emit START, run the thunk, emit END with
/// the result or FAIL with the error, then hand the error back. Returns the
/// thunk's value.
pub fn with_op<T, E, F>(
    who: &str,
    what: impl AsRef<str>,
    why: impl AsRef<str>,
    how: Option<&str>,
    inputs: &[String],
    thunk: F,
) -> OpResult<T>
where
    T: fmt::Debug,
    E: Into<OpError>,
    F: FnOnce() -> Result<T, E>,
{
    let what = what.as_ref();
    let why = why.as_ref();
    require_why("with-op", why)?;
    let outer = current_verbose_run();
    let start = emit("START", who, what, why, how, inputs, &[], None)?;
    let inner = VerboseRun {
        id: outer
            .as_ref()
            .map(|run| run.id.clone())
            .unwrap_or_else(|| "adhoc".to_string()),
        // the SAME counter, so a nested event keeps the run's sequence
        // instead of restarting at zero
        seq: outer
            .as_ref()
            .map(|run| Arc::clone(&run.seq))
            .unwrap_or_else(|| Arc::new(AtomicU64::new(0))),
        parent: Some(format!("{}#{}", start.run_id, start.seq)),
        depth: start.depth + 1,
        start_ms: mono_ms(),
        port: outer.as_ref().and_then(|run| run.port.clone()),
    };
    let guard = CurrentRunGuard(replace_current_verbose_run(Some(inner)));
    let outcome = thunk().map_err(Into::into);
    drop(guard);
    match outcome {
        Ok(value) => {
            let values = vec![format!("{:?}", value)];
            let result = summary(&values);
            emit(
                "END",
                who,
                what,
                why,
                how,
                inputs,
                &values,
                Some(result.as_str()),
            )?;
            Ok(value)
        }
        Err(error) => {
            let message = error.to_string();
            emit(
                "FAIL",
                who,
                what,
                why,
                how,
                inputs,
                &[],
                Some(message.as_str()),
            )?;
            Err(error)
        }
    }
}

/// symbol string -> (), INFO.
pub fn note(who: &str, what: &str) -> OpResult<()> {
    emit("INFO", who, what, "record", None, &[], &[], None)?;
    Ok(())
}

/// symbol string string any (listof any) -> (), DECIDE.
pub fn decide(
    who: &str,
    what: &str,
    why: &str,
    chosen: &str,
    alternatives: &[String],
) -> OpResult<()> {
    require_why("decide", why)?;
    let how = format!(
        "chose {} over {}",
        safe(chosen),
        alternatives
            .iter()
            .map(|alternative| safe(alternative))
            .collect::<Vec<_>>()
            .join(" ")
    );
    emit(
        "DECIDE",
        who,
        what,
        why,
        Some(how.as_str()),
        &[chosen.to_string()],
        alternatives,
        Some(chosen),
    )?;
    Ok(())
}

/// symbol string string -> (), SKIP.
pub fn skip(who: &str, what: &str, why: &str) -> OpResult<()> {
    require_why("skip", why)?;
    emit("SKIP", who, what, why, None, &[], &[], None)?;
    Ok(())
}

/// symbol string -> (), WARN.
pub fn warn(who: &str, what: &str) -> OpResult<()> {
    emit("WARN", who, what, "attention", None, &[], &[], None)?;
    Ok(())
}

/// symbol string done total -> (), PROGRESS.
pub fn progress(who: &str, what: &str, done: Option<u64>, total: Option<u64>) -> OpResult<()> {
    let how = match (done, total) {
        (Some(done), Some(total)) => Some(format!("{}/{}", done, total)),
        (Some(done), None) => Some(done.to_string()),
        (None, Some(total)) => Some(format!("of {}", total)),
        (None, None) => None,
    };
    let inputs: Vec<String> = done.map(|done| vec![done.to_string()]).unwrap_or_default();
    let outputs: Vec<String> = total.map(|total| vec![total.to_string()]).unwrap_or_default();
    let result = total.map(|total| total.to_string());
    emit(
        "PROGRESS",
        who,
        what,
        "progress",
        how.as_deref(),
        &inputs,
        &outputs,
        result.as_deref(),
    )?;
    Ok(())
}

// ---------------------------------------------------------------------------
// Wait narration (D-041)
//
// The law: a process that blocks says so first. A silent region is
// indistinguishable from a hang, and a hang that left no record cost a
// 41-minute bisect in the apply suite. Every blocking primitive goes through
// here, so the last line of the feed always names the thing that never came
// back.
//
// wait_for pushes the depth/parent of the blocking operation for the
// duration of the call, so a thread-wait nested inside a spawn-and-wait
// reports as a child of that spawn-and-wait rather than of the whole run.
//
// wait_done closes the pair. Its duration-ms is the measured wait, taken off
// the monotonic clock, so a slow block is visible as a slow block and not as
// a fast one.

/// who what why how inputs [thunk] -> the thunk's value. `why` is mandatory
/// for the same reason it is mandatory for a step: a wait with no reason is
/// a hang with no explanation.
pub fn wait_for<T, E, F>(
    who: &str,
    what: impl AsRef<str>,
    why: impl AsRef<str>,
    how: Option<&str>,
    inputs: &[String],
    thunk: F,
) -> OpResult<T>
where
    T: fmt::Debug,
    E: Into<OpError>,
    F: FnOnce() -> Result<T, E>,
{
    let what = what.as_ref();
    let why = why.as_ref();
    require_why("wait-for", why)?;
    if !wait_narrated() {
        return thunk().map_err(Into::into);
    }
    let outer = current_verbose_run();
    let start = emit("WAIT", who, what, why, how, inputs, &[], None)?;
    let inner = VerboseRun {
        id: outer
            .as_ref()
            .map(|run| run.id.clone())
            .unwrap_or_else(|| "adhoc".to_string()),
        seq: outer
            .as_ref()
            .map(|run| Arc::clone(&run.seq))
            .unwrap_or_else(|| Arc::new(AtomicU64::new(0))),
        parent: Some(format!("{}#{}", start.run_id, start.seq)),
        depth: start.depth + 1,
        start_ms: mono_ms(),
        port: outer.as_ref().and_then(|run| run.port.clone()),
    };
    set_wait_in_flight(Some(start));
    let guard = CurrentRunGuard(replace_current_verbose_run(Some(inner)));
    let outcome = thunk().map_err(Into::into);
    drop(guard);
    match outcome {
        Ok(value) => {
            set_wait_in_flight(None);
            let values = vec![format!("{:?}", value)];
            let result = summary(&values);
            emit(
                "WAIT-DONE",
                who,
                what,
                why,
                how,
                inputs,
                &values,
                Some(result.as_str()),
            )?;
            Ok(value)
        }
        Err(error) => {
            let message = error.to_string();
            emit(
                "FAIL",
                who,
                what,
                why,
                how,
                inputs,
                &[],
                Some(message.as_str()),
            )?;
            Err(error)
        }
    }
}

/// Standalone close, for a wait narrated by hand across several statements
/// rather than one expression.
pub fn wait_done(who: &str, what: &str, how: Option<&str>, inputs: &[String]) -> OpResult<()> {
    emit(
        "WAIT-DONE",
        who,
        what,
        "the wait returned",
        how,
        inputs,
        &[],
        None,
    )?;
    set_wait_in_flight(None);
    Ok(())
}

// ---------------------------------------------------------------------------
// Run lifecycle

/// Write-then-rename is atomic enough here: same directory, so the reader
/// either sees the old `current` or the new one, never a half written file.
/// Falls back to a copy when rename is refused.
fn replace_file(from: &Path, to: &Path) -> io::Result<()> {
    // The target usually EXISTS: a second run in the same state dir
    // rewrites `current`. The old one goes first; if rename then fails the
    // copy still lands.
    if to.exists() {
        fs::remove_file(to)?;
    }
    if fs::rename(from, to).is_err() {
        fs::copy(from, to)?;
    }
    Ok(())
}

/// symbol -> string, the run id: the WHO label plus the monotonic start in
/// whole milliseconds. Not a wall clock we would have to poll and not
/// random, so a run id is reproducible from the process state.
fn make_run_id(who: &str) -> String {
    format!("{}-{}", who, mono_ms())
}

/// path string -> path, the feed file for RUN-ID under DIR. The DIRECTORY is
/// given, never resolved here: where the feed lives is filesystem location,
/// owned by the machine layer through the one HOME/XDG seam.
fn feed_file(dir: &Path, run_id: &str) -> PathBuf {
    dir.join(format!("{}.jsonl", run_id))
}

/// Opens the feed, writes `current` atomically, makes this the active run.
/// A second begin_run while one is open is a caller bug and fails, so two
/// runs never share a file. `events_dir` is the feed's directory and the
/// caller MUST name it: a run with no file would be the silent one.
pub fn begin_run(who: &str, events_dir: Option<&Path>) -> OpResult<String> {
    if let Some(run) = current_verbose_run() {
        return Err(Box::new(StateError::new(
            "internal",
            "begin-run!",
            "a run is already open",
            vec![("run".to_string(), run.id)],
            None,
        )));
    }
    let dir = match events_dir {
        Some(dir) => dir.to_path_buf(),
        None => {
            return Err(Box::new(StateError::new(
                "config",
                "begin-run!",
                "no events directory was given: pass #:events-dir, or compute one",
                vec![("where".to_string(), "machine/events-dir.rkt".to_string())],
                None,
            )))
        }
    };
    fs::create_dir_all(&dir)?;
    let run_id = make_run_id(who);
    let file = OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .open(feed_file(&dir, &run_id))?;
    let port = Arc::new(Mutex::new(BufWriter::new(file)));
    set_current_verbose_run(Some(VerboseRun {
        id: run_id.clone(),
        seq: Arc::new(AtomicU64::new(0)),
        parent: None,
        depth: 0,
        start_ms: mono_ms(),
        port: Some(port),
    }));
    // current: the active run id, written then renamed, never half-written
    let current_staging = dir.join("current.tmp");
    fs::write(&current_staging, format!("{}\n", run_id))?;
    replace_file(&current_staging, &dir.join("current"))?;
    emit(
        "START",
        who,
        "run",
        "session start",
        None,
        &[],
        &[],
        Some(run_id.as_str()),
    )?;
    Ok(run_id)
}

/// any -> (), emit END for the run and close the feed.
pub fn end_run<R: fmt::Display>(result: R) -> OpResult<()> {
    let run = match current_verbose_run() {
        Some(run) => run,
        None => {
            return Err(Box::new(StateError::new(
                "internal",
                "end-run!",
                "no run is open",
                Vec::new(),
                None,
            )))
        }
    };
    let result = result.to_string();
    emit(
        "END",
        "run",
        "run",
        "session end",
        None,
        &[],
        &[result.clone()],
        Some(result.as_str()),
    )?;
    if let Some(port) = &run.port {
        port.lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .flush()?;
    }
    // Dropping the last handle closes the feed file.
    drop(run);
    set_current_verbose_run(None);
    Ok(())
}

// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::{
        begin_run, current_run_id, decide, end_run, note, progress, skip, step, warn, with_op,
        with_verbose_screen, OpResult, StateError,
    };
    use std::cell::Cell;
    use std::collections::BTreeMap;
    use std::fs;
    use std::path::{Path, PathBuf};

    // --- a tiny JSON reader for the feed --------------------------------

    #[allow(dead_code)]
    #[derive(Debug, Clone)]
    enum Json {
        Null,
        Bool(bool),
        Number(f64),
        Text(String),
        Array(Vec<Json>),
        Object(BTreeMap<String, Json>),
    }

    impl Json {
        fn get(&self, key: &str) -> Option<&Json> {
            match self {
                Json::Object(fields) => fields.get(key),
                _ => None,
            }
        }

        fn as_str(&self) -> Option<&str> {
            match self {
                Json::Text(text) => Some(text),
                _ => None,
            }
        }

        fn as_f64(&self) -> Option<f64> {
            match self {
                Json::Number(number) => Some(*number),
                _ => None,
            }
        }
    }

    struct JsonParser<'a> {
        bytes: &'a [u8],
        pos: usize,
    }

    fn parse_json(input: &str) -> Json {
        let mut parser = JsonParser {
            bytes: input.as_bytes(),
            pos: 0,
        };
        parser.value()
    }

    impl<'a> JsonParser<'a> {
        fn peek(&self) -> Option<u8> {
            self.bytes.get(self.pos).copied()
        }

        fn skip_whitespace(&mut self) {
            while let Some(byte) = self.peek() {
                if byte == b' ' || byte == b'\t' || byte == b'\n' || byte == b'\r' {
                    self.pos += 1;
                } else {
                    break;
                }
            }
        }

        fn value(&mut self) -> Json {
            self.skip_whitespace();
            match self.peek() {
                Some(b'{') => self.object(),
                Some(b'[') => self.array(),
                Some(b'"') => Json::Text(self.string()),
                Some(b't') => {
                    self.pos += 4;
                    Json::Bool(true)
                }
                Some(b'f') => {
                    self.pos += 5;
                    Json::Bool(false)
                }
                Some(b'n') => {
                    self.pos += 4;
                    Json::Null
                }
                _ => self.number(),
            }
        }

        fn object(&mut self) -> Json {
            self.pos += 1;
            let mut fields = BTreeMap::new();
            self.skip_whitespace();
            if self.peek() == Some(b'}') {
                self.pos += 1;
                return Json::Object(fields);
            }
            loop {
                self.skip_whitespace();
                let key = self.string();
                self.skip_whitespace();
                assert_eq!(self.peek(), Some(b':'), "expected ':' in a JSON object");
                self.pos += 1;
                let value = self.value();
                fields.insert(key, value);
                self.skip_whitespace();
                match self.peek() {
                    Some(b',') => self.pos += 1,
                    Some(b'}') => {
                        self.pos += 1;
                        break;
                    }
                    other => panic!("expected ',' or '}}' in a JSON object, got {:?}", other),
                }
            }
            Json::Object(fields)
        }

        fn array(&mut self) -> Json {
            self.pos += 1;
            let mut items = Vec::new();
            self.skip_whitespace();
            if self.peek() == Some(b']') {
                self.pos += 1;
                return Json::Array(items);
            }
            loop {
                items.push(self.value());
                self.skip_whitespace();
                match self.peek() {
                    Some(b',') => self.pos += 1,
                    Some(b']') => {
                        self.pos += 1;
                        break;
                    }
                    other => panic!("expected ',' or ']' in a JSON array, got {:?}", other),
                }
            }
            Json::Array(items)
        }

        fn string(&mut self) -> String {
            assert_eq!(self.peek(), Some(b'"'), "expected a JSON string");
            self.pos += 1;
            let mut out = String::new();
            loop {
                let byte = self.bytes[self.pos];
                self.pos += 1;
                match byte {
                    b'"' => break,
                    b'\\' => {
                        let escape = self.bytes[self.pos];
                        self.pos += 1;
                        match escape {
                            b'"' => out.push('"'),
                            b'\\' => out.push('\\'),
                            b'/' => out.push('/'),
                            b'b' => out.push('\u{08}'),
                            b'f' => out.push('\u{0c}'),
                            b'n' => out.push('\n'),
                            b'r' => out.push('\r'),
                            b't' => out.push('\t'),
                            b'u' => {
                                let hex =
                                    std::str::from_utf8(&self.bytes[self.pos..self.pos + 4]).unwrap();
                                let code = u32::from_str_radix(hex, 16).unwrap();
                                self.pos += 4;
                                out.push(char::from_u32(code).unwrap());
                            }
                            other => panic!("unknown JSON escape \\{}", other as char),
                        }
                    }
                    byte if byte < 0x80 => out.push(byte as char),
                    byte => {
                        let start = self.pos - 1;
                        let width = if byte >= 0xf0 {
                            4
                        } else if byte >= 0xe0 {
                            3
                        } else {
                            2
                        };
                        let chunk =
                            std::str::from_utf8(&self.bytes[start..start + width]).unwrap();
                        out.push(chunk.chars().next().unwrap());
                        self.pos = start + width;
                    }
                }
            }
            out
        }

        fn number(&mut self) -> Json {
            let start = self.pos;
            while let Some(byte) = self.peek() {
                if byte.is_ascii_digit()
                    || byte == b'-'
                    || byte == b'+'
                    || byte == b'.'
                    || byte == b'e'
                    || byte == b'E'
                {
                    self.pos += 1;
                } else {
                    break;
                }
            }
            let text = std::str::from_utf8(&self.bytes[start..self.pos]).unwrap();
            Json::Number(text.parse::<f64>().unwrap())
        }
    }

    // --- feed and screen helpers ---------------------------------------

    /// Every feed file in DIR, concatenated.
    fn feed_text(dir: &Path) -> String {
        let mut paths: Vec<PathBuf> = fs::read_dir(dir)
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .collect();
        paths.sort();
        let mut text = String::new();
        for path in paths {
            if path.extension().and_then(|extension| extension.to_str()) == Some("jsonl") {
                text.push_str(&fs::read_to_string(&path).unwrap());
            }
        }
        text
    }

    /// Every event parsed back from the feed.
    fn feed_events(dir: &Path) -> Vec<Json> {
        feed_text(dir)
            .lines()
            .filter(|line| !line.trim().is_empty())
            .map(parse_json)
            .collect()
    }

    /// The kinds in order.
    fn feed_kinds(dir: &Path) -> Vec<String> {
        feed_events(dir)
            .iter()
            .map(|event| event.get("kind").and_then(Json::as_str).unwrap().to_string())
            .collect()
    }

    fn parent_id(event: &Json) -> Option<&str> {
        event.get("parent-id").and_then(Json::as_str)
    }

    fn begin_screen_capture() {
        super::SCREEN_SINK.with(|sink| *sink.borrow_mut() = Some(Vec::new()));
    }

    fn take_screen_capture() -> String {
        super::SCREEN_SINK.with(|sink| {
            sink.borrow_mut()
                .take()
                .map(|bytes| String::from_utf8(bytes).unwrap())
                .unwrap_or_default()
        })
    }

    fn indent_of(line: &str) -> usize {
        line.chars().take_while(|ch| *ch == ' ').count()
    }

    fn fresh_dir(root: &Path, counter: &Cell<u32>) -> PathBuf {
        let next = counter.get() + 1;
        counter.set(next);
        let dir = root.join(format!("run-{}", next));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn assert_state_error<T>(result: OpResult<T>) {
        match result {
            Ok(_) => panic!("expected a state error, got a value"),
            Err(error) => assert!(
                error.downcast_ref::<StateError>().is_some(),
                "not a state error: {}",
                error
            ),
        }
    }

    // --- the cases -----------------------------------------------------

    #[test]
    fn narration() {
        let root = std::env::temp_dir().join("state-verbose-test");

        if root.is_dir() {
            let shared = root.join("shared");
            fs::create_dir_all(&shared).unwrap();
            with_verbose_screen(false, || {
                let _id1 = begin_run("test", Some(shared.as_path())).unwrap();
                end_run("first").unwrap();
                let id2 = begin_run("test", Some(shared.as_path())).unwrap();
                end_run("second").unwrap();
                assert!(id2.starts_with("test-"));
                assert_eq!(fs::read_to_string(shared.join("current")).unwrap().trim(), id2);
            });
        }

        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();

        let counter = Cell::new(0u32);

        // --- START before END, nothing lost ----------------------------
        let d1 = fresh_dir(&root, &counter);
        let v1 = with_verbose_screen(false, || {
            begin_run("test", Some(d1.as_path())).unwrap();
            let value = with_op(
                "fetch",
                "pkg-alpha",
                "to test start and end",
                None,
                &["pkg-alpha".to_string()],
                || -> OpResult<String> {
                    note("fetch", "midway")?;
                    Ok("fetched".to_string())
                },
            )
            .unwrap();
            end_run("done").unwrap();
            value
        });
        assert_eq!(v1, "fetched");
        let kinds1 = feed_kinds(&d1);
        assert_eq!(kinds1.first().unwrap().as_str(), "START");
        assert_eq!(kinds1.last().unwrap().as_str(), "END");
        assert!(kinds1.iter().any(|kind| kind.as_str() == "INFO"));
        // every JSON line parsed: feed_events would have panicked otherwise
        assert_eq!(
            feed_events(&d1).len(),
            feed_text(&d1)
                .lines()
                .filter(|line| !line.trim().is_empty())
                .count()
        );

        // --- a failing op emits FAIL and re-raises ----------------------
        let d2 = fresh_dir(&root, &counter);
        let caught = with_verbose_screen(false, || {
            begin_run("test", Some(d2.as_path())).unwrap();
            let caught = with_op(
                "build",
                "compile",
                "to test failure",
                None,
                &[],
                || -> OpResult<()> {
                    Err(Box::new(StateError::new(
                        "internal",
                        "build",
                        "boom",
                        Vec::new(),
                        None,
                    )))
                },
            );
            end_run("failed on purpose").unwrap();
            caught
        });
        assert!(caught.is_err());
        let fail_event = feed_events(&d2)
            .into_iter()
            .find(|event| event.get("kind").and_then(Json::as_str) == Some("FAIL"));
        assert!(fail_event.is_some());
        let fail_event = fail_event.unwrap();
        assert!(fail_event
            .get("result")
            .and_then(Json::as_str)
            .map(|result| result.contains("boom"))
            .unwrap_or(false));
        assert_eq!(feed_kinds(&d2).last().unwrap().as_str(), "END");

        // --- why is required, and a blank one raises --------------------
        let d3 = fresh_dir(&root, &counter);
        with_verbose_screen(false, || {
            begin_run("test", Some(d3.as_path())).unwrap();
            assert_state_error(step("plan", "x", "", None, &[]));
            assert_state_error(step("plan", "x", "   ", None, &[]));
            assert_state_error(skip("plan", "x", ""));
            assert_state_error(decide("plan", "x", "", "a", &[]));
            assert_state_error(with_op("plan", "x", "", None, &[], || Ok::<i32, super::OpError>(1)));
            end_run("done").unwrap();
        });
        assert_eq!(feed_kinds(&d3).last().unwrap().as_str(), "END");

        // --- redaction: the secret reaches no destination ---------------
        let d4 = fresh_dir(&root, &counter);
        with_verbose_screen(false, || {
            begin_run("test", Some(d4.as_path())).unwrap();
            step(
                "fetch",
                "url",
                "redaction check",
                Some("https://user:s3cret@example.invalid/a.tgz"),
                &["https://user:s3cret@example.invalid/a.tgz".to_string()],
            )
            .unwrap();
            end_run("done").unwrap();
        });
        let text4 = feed_text(&d4);
        assert!(!text4.contains("s3cret"));
        assert!(text4.contains("://***@"));

        begin_screen_capture();
        with_verbose_screen(true, || {
            begin_run("test", Some(fresh_dir(&root, &counter).as_path())).unwrap();
            step(
                "fetch",
                "url",
                "screen redaction",
                Some("https://user:s3cret@example.invalid/a.tgz"),
                &[],
            )
            .unwrap();
            end_run("done").unwrap();
        });
        let err4 = take_screen_capture();
        assert!(!err4.contains("s3cret"));

        // --- nesting depth and parent ids -------------------------------
        let d5 = fresh_dir(&root, &counter);
        with_verbose_screen(false, || {
            begin_run("test", Some(d5.as_path())).unwrap();
            with_op("apply", "outer", "nesting check", None, &[], || {
                with_op("build", "inner", "nested operation", None, &[], || {
                    step("build", "leaf", "leaf step", None, &[])
                })
            })
            .unwrap();
            end_run("done").unwrap();
        });
        let ev5 = feed_events(&d5);
        let depths5: Vec<f64> = ev5
            .iter()
            .map(|event| event.get("depth").and_then(Json::as_f64).unwrap())
            .collect();
        assert!(depths5.contains(&0.0));
        assert!(depths5.contains(&1.0));
        assert!(depths5.contains(&2.0));
        let nested_start = ev5
            .iter()
            .find(|event| {
                event.get("kind").and_then(Json::as_str) == Some("START")
                    && event.get("depth").and_then(Json::as_f64) == Some(1.0)
            })
            .unwrap();
        assert!(parent_id(nested_start).is_some());
        let leaf = ev5
            .iter()
            .find(|event| {
                event.get("kind").and_then(Json::as_str) == Some("STEP")
                    && event.get("depth").and_then(Json::as_f64) == Some(2.0)
            })
            .unwrap();
        assert!(parent_id(leaf).is_some());
        assert_ne!(parent_id(leaf), parent_id(nested_start));
        // nested events keep the run's sequence, not a fresh counter
        let seqs5: Vec<f64> = ev5
            .iter()
            .map(|event| event.get("seq").and_then(Json::as_f64).unwrap())
            .collect();
        let mut sorted_seqs = seqs5.clone();
        sorted_seqs.sort_by(|a, b| a.partial_cmp(b).unwrap());
        assert_eq!(seqs5, sorted_seqs);

        // --- every event carries the full field set ---------------------
        let required_keys = [
            "run-id",
            "seq",
            "parent-id",
            "kind",
            "depth",
            "who",
            "what",
            "why",
            "how",
            "inputs",
            "outputs",
            "result",
            "utc",
            "mono-ms",
            "duration-ms",
        ];
        for event in &ev5 {
            for key in required_keys {
                assert!(event.get(key).is_some(), "event missing {}", key);
            }
        }

        // --- an exception passing through still closes the run ----------
        let d6 = fresh_dir(&root, &counter);
        with_verbose_screen(false, || {
            begin_run("test", Some(d6.as_path())).unwrap();
            let _ignored = with_op(
                "update",
                "all",
                "throws on purpose",
                None,
                &[],
                || -> OpResult<()> {
                    Err(Box::new(StateError::new(
                        "internal",
                        "update",
                        "mid-fail",
                        Vec::new(),
                        None,
                    )))
                },
            );
            end_run("done").unwrap();
        });
        assert!(feed_kinds(&d6).iter().any(|kind| kind.as_str() == "FAIL"));
        assert_eq!(feed_kinds(&d6).last().unwrap().as_str(), "END");
        assert!(current_run_id().is_none());

        // --- progress, decide, skip and warn all land -------------------
        let d7 = fresh_dir(&root, &counter);
        with_verbose_screen(false, || {
            begin_run("test", Some(d7.as_path())).unwrap();
            decide(
                "resolve",
                "source",
                "the spec pins a commit",
                "git+commit",
                &["tarball".to_string()],
            )
            .unwrap();
            progress("fetch", "bytes", Some(3), Some(9)).unwrap();
            warn("fetch", "slow mirror").unwrap();
            skip("build", "configure", "no configure step in the spec").unwrap();
            end_run("done").unwrap();
        });
        let kinds7 = feed_kinds(&d7);
        for kind in ["DECIDE", "PROGRESS", "WARN", "SKIP"] {
            assert!(
                kinds7.iter().any(|seen| seen.as_str() == kind),
                "{} missing",
                kind
            );
        }

        // --- the screen line is golden-comparable -----------------------
        // Narration goes to the ERROR port, so that is what is captured
        // here; capturing stdout would silently see nothing.
        begin_screen_capture();
        with_verbose_screen(true, || {
            begin_run("test", Some(fresh_dir(&root, &counter).as_path())).unwrap();
            with_op("plan", "specs", "golden check", None, &[], || -> OpResult<i32> {
                step("plan", "read", "reading specs", None, &[])?;
                Ok(1)
            })
            .unwrap();
            end_run("done").unwrap();
        });
        let screen = take_screen_capture();
        let lines: Vec<&str> = screen
            .lines()
            .filter(|line| line.trim_start().starts_with('['))
            .collect();
        // plain string assertions: no regex escaping to get wrong
        assert_eq!(lines.len(), 5);
        assert!(lines[0].contains("START test"));
        assert!(lines[0].contains("why: session start"));
        let start_line = lines
            .iter()
            .find(|line| line.contains("what: specs"))
            .unwrap();
        let step_line = lines.iter().find(|line| line.contains("what: read")).unwrap();
        assert!(start_line.contains("why: golden check"));
        assert!(step_line.contains("why: reading specs"));
        // a nested event is indented two spaces more than its parent
        assert_eq!(indent_of(step_line), indent_of(start_line) + 2);

        // Regression: `current` already exists on the SECOND run in the same
        // state dir, and a rename refuses an existing destination. Both runs
        // must succeed and `current` must name the newer one.
        let shared = root.join("shared");
        fs::create_dir_all(&shared).unwrap();
        with_verbose_screen(false, || {
            let _id1 = begin_run("test", Some(shared.as_path())).unwrap();
            end_run("first").unwrap();
            let id2 = begin_run("test", Some(shared.as_path())).unwrap();
            end_run("second").unwrap();
            assert!(id2.starts_with("test-"));
            assert_eq!(fs::read_to_string(shared.join("current")).unwrap().trim(), id2);
        });

        fs::remove_dir_all(&root).unwrap();
    }
}
