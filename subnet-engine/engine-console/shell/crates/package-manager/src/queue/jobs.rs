//! jobs.rs -- timer-free job queue, no daemon (docs/VAULT-SPEC.org).
//!
//! Operations are a closed set of enums. Job files are `.rktd` datums
//! written with [`datum_to_string`]; the worker re-validates every field
//! on load (name, git-url, git-id). Job ids come from atomic exclusive
//! create. Liveness is a file lock per job held for the worker's whole
//! life: acquirable means dead, which means interrupted. [`job_wait`]
//! blocks on the fifo the lock protects (lock release is a D-015 event);
//! cancel arrives by FIFO, SIGTERM is the documented fallback. One-shot
//! setsid worker, strictly serial.

use std::env;
use std::fmt;
use std::fs::{self, File, OpenOptions};
use std::io::{self, BufRead, BufReader, Write};
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Condvar, Mutex};
use std::thread;
use std::time::{SystemTime, UNIX_EPOCH};

// ---------------------------------------------------------------------------
// Errors

/// What went wrong, mirroring the kinds the state error carries.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ErrorKind {
    Config,
    Internal,
    Cancelled,
}

/// The error every fallible function in this module returns.
#[derive(Debug)]
pub struct StateError {
    pub kind: ErrorKind,
    pub context: String,
    pub message: String,
    pub fields: Vec<(String, String)>,
    pub hint: Option<String>,
    pub cause: Option<Box<dyn std::error::Error + Send + Sync>>,
}

impl StateError {
    pub fn new(
        kind: ErrorKind,
        context: impl Into<String>,
        message: impl Into<String>,
    ) -> StateError {
        StateError {
            kind,
            context: context.into(),
            message: message.into(),
            fields: Vec::new(),
            hint: None,
            cause: None,
        }
    }

    pub fn config(context: impl Into<String>, message: impl Into<String>) -> StateError {
        StateError::new(ErrorKind::Config, context, message)
    }

    pub fn internal(context: impl Into<String>, message: impl Into<String>) -> StateError {
        StateError::new(ErrorKind::Internal, context, message)
    }

    pub fn cancelled(context: impl Into<String>, message: impl Into<String>) -> StateError {
        StateError::new(ErrorKind::Cancelled, context, message)
    }

    pub fn with_field(mut self, name: impl Into<String>, value: impl Into<String>) -> StateError {
        self.fields.push((name.into(), value.into()));
        self
    }

    pub fn with_hint(mut self, hint: impl Into<String>) -> StateError {
        self.hint = Some(hint.into());
        self
    }

    pub fn with_cause(
        mut self,
        cause: impl std::error::Error + Send + Sync + 'static,
    ) -> StateError {
        self.cause = Some(Box::new(cause));
        self
    }

    pub fn is_cancelled(&self) -> bool {
        self.kind == ErrorKind::Cancelled
    }
}

impl fmt::Display for StateError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.context, self.message)?;
        for (name, value) in &self.fields {
            write!(f, " {name}={value}")?;
        }
        if let Some(hint) = &self.hint {
            write!(f, " ({hint})")?;
        }
        Ok(())
    }
}

impl std::error::Error for StateError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        self.cause
            .as_ref()
            .map(|cause| cause.as_ref() as &(dyn std::error::Error + 'static))
    }
}

impl From<io::Error> for StateError {
    fn from(e: io::Error) -> StateError {
        StateError::internal("io", e.to_string()).with_cause(e)
    }
}

fn fs_error(context: &str, path: &Path, e: io::Error) -> StateError {
    StateError::internal(context, format!("{}: {e}", path.display())).with_cause(e)
}

fn cancelled_error(context: &str, id: &str) -> StateError {
    StateError::cancelled(context, "wait cancelled").with_field("id", id)
}

// ---------------------------------------------------------------------------
// Datums (the on-disk wire format)

/// One datum of the job files: booleans, numbers, strings, symbols, lists.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Datum {
    Bool(bool),
    Int(i64),
    Str(String),
    Symbol(String),
    List(Vec<Datum>),
}

impl fmt::Display for Datum {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&datum_to_string(self))
    }
}

/// datum -> string, the text written to job files
pub fn datum_to_string(d: &Datum) -> String {
    let mut out = String::new();
    format_datum(d, &mut out);
    out
}

fn format_datum(d: &Datum, out: &mut String) {
    match d {
        Datum::Bool(true) => out.push_str("#t"),
        Datum::Bool(false) => out.push_str("#f"),
        Datum::Int(n) => out.push_str(&n.to_string()),
        Datum::Symbol(s) => out.push_str(s),
        Datum::Str(s) => format_string(s, out),
        Datum::List(items) => {
            out.push('(');
            for (i, item) in items.iter().enumerate() {
                if i > 0 {
                    out.push(' ');
                }
                format_datum(item, out);
            }
            out.push(')');
        }
    }
}

fn format_string(s: &str, out: &mut String) {
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            '\r' => out.push_str("\\r"),
            c => out.push(c),
        }
    }
    out.push('"');
}

/// A malformed datum in a state file.
#[derive(Debug)]
pub struct DatumError {
    message: String,
}

impl fmt::Display for DatumError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for DatumError {}

/// string -> datum, the first datum in the text
pub fn read_datum(text: &str) -> Result<Datum, DatumError> {
    let mut parser = DatumParser {
        chars: text.chars().collect(),
        pos: 0,
    };
    parser.skip_space();
    parser.datum()
}

struct DatumParser {
    chars: Vec<char>,
    pos: usize,
}

impl DatumParser {
    fn peek(&self) -> Option<char> {
        self.chars.get(self.pos).copied()
    }

    fn bump(&mut self) -> Option<char> {
        let c = self.peek();
        if c.is_some() {
            self.pos += 1;
        }
        c
    }

    fn skip_space(&mut self) {
        while matches!(self.peek(), Some(c) if c.is_whitespace()) {
            self.pos += 1;
        }
    }

    fn fail(&self, what: &str) -> DatumError {
        DatumError {
            message: format!("{what} at byte {}{}", self.pos, self.peek().map_or(String::new(), |c| format!(" (near {c:?})"))),
        }
    }

    fn datum(&mut self) -> Result<Datum, DatumError> {
        self.skip_space();
        match self.peek() {
            Some('(') => {
                self.pos += 1;
                self.list()
            }
            Some('"') => {
                self.pos += 1;
                self.string()
            }
            Some('#') => self.boolean(),
            Some(c) if c == '-' || c == '+' || c.is_ascii_digit() => self.number_or_symbol(),
            Some(_) => self.symbol(),
            None => Err(self.fail("unexpected end of datum")),
        }
    }

    fn list(&mut self) -> Result<Datum, DatumError> {
        let mut items = Vec::new();
        loop {
            self.skip_space();
            match self.peek() {
                Some(')') => {
                    self.pos += 1;
                    return Ok(Datum::List(items));
                }
                None => return Err(self.fail("unterminated list")),
                _ => items.push(self.datum()?),
            }
        }
    }

    fn string(&mut self) -> Result<Datum, DatumError> {
        let mut out = String::new();
        loop {
            match self.bump() {
                Some('"') => return Ok(Datum::Str(out)),
                Some('\\') => match self.bump() {
                    Some('"') => out.push('"'),
                    Some('\\') => out.push('\\'),
                    Some('n') => out.push('\n'),
                    Some('t') => out.push('\t'),
                    Some('r') => out.push('\r'),
                    Some(other) => out.push(other),
                    None => return Err(self.fail("unterminated string escape")),
                },
                Some(c) => out.push(c),
                None => return Err(self.fail("unterminated string")),
            }
        }
    }

    fn boolean(&mut self) -> Result<Datum, DatumError> {
        let rest: String = self.chars[self.pos..].iter().collect();
        if rest.starts_with("#t") || rest.starts_with("#true") {
            let n = if rest.starts_with("#true") { 5 } else { 2 };
            self.pos += n;
            Ok(Datum::Bool(true))
        } else if rest.starts_with("#f") || rest.starts_with("#false") {
            let n = if rest.starts_with("#false") { 6 } else { 2 };
            self.pos += n;
            Ok(Datum::Bool(false))
        } else {
            Err(self.fail("bad boolean"))
        }
    }

    fn number_or_symbol(&mut self) -> Result<Datum, DatumError> {
        let start = self.pos;
        while matches!(self.peek(), Some(c) if c.is_ascii_digit() || c == '-' || c == '+') {
            self.pos += 1;
        }
        let next_is_symbol = matches!(self.peek(), Some(c) if !c.is_whitespace() && c != '(' && c != ')');
        if next_is_symbol {
            return self.symbol_continue(start);
        }
        let token: String = self.chars[start..self.pos].iter().collect();
        match token.parse::<i64>() {
            Ok(n) => Ok(Datum::Int(n)),
            Err(_) => self.symbol_continue(start),
        }
    }

    fn symbol(&mut self) -> Result<Datum, DatumError> {
        let start = self.pos;
        self.symbol_continue(start)
    }

    fn symbol_continue(&mut self, start: usize) -> Result<Datum, DatumError> {
        while matches!(self.peek(), Some(c) if !c.is_whitespace() && c != '(' && c != ')') {
            self.pos += 1;
        }
        if self.pos == start {
            return Err(self.fail("bad symbol"));
        }
        let token: String = self.chars[start..self.pos].iter().collect();
        Ok(Datum::Symbol(token))
    }
}

// ---------------------------------------------------------------------------
// Closed operation set (enums carry data only; validated on load)

/// One queued operation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Op {
    Add {
        package: String,
        url: String,
        pin: Option<String>,
        fsck_allow: Vec<String>,
    },
    Fetch {
        package: String,
        url: String,
        fsck_allow: Vec<String>,
    },
    Verify {
        full: bool,
    },
    Gc,
    BackupPush {
        package: String,
        allow_large: bool,
    },
    Restore {
        package: String,
    },
}

impl fmt::Display for Op {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&datum_to_string(&op_to_datum(self)))
    }
}

/// any value -> is it a job op
pub fn job_op(v: &Op) -> bool {
    matches!(
        v,
        Op::Add { .. }
            | Op::Fetch { .. }
            | Op::Verify { .. }
            | Op::Gc
            | Op::BackupPush { .. }
            | Op::Restore { .. }
    )
}

/// The job record.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Job {
    pub id: String,
    pub package: String,
    pub op: Op,
    pub state: JobState,
    pub phase: String,
    pub percent: u64,
    pub bytes: u64,
    pub started: u64,
    pub updated: u64,
    pub error: Option<String>,
}

/// Where a job is in its life.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum JobState {
    Queued,
    Running,
    Done,
    Failed,
    Cancelled,
    Interrupted,
}

impl JobState {
    pub fn as_symbol(self) -> &'static str {
        match self {
            JobState::Queued => "queued",
            JobState::Running => "running",
            JobState::Done => "done",
            JobState::Failed => "failed",
            JobState::Cancelled => "cancelled",
            JobState::Interrupted => "interrupted",
        }
    }

    pub fn from_symbol(s: &str) -> Option<JobState> {
        match s {
            "queued" => Some(JobState::Queued),
            "running" => Some(JobState::Running),
            "done" => Some(JobState::Done),
            "failed" => Some(JobState::Failed),
            "cancelled" => Some(JobState::Cancelled),
            "interrupted" => Some(JobState::Interrupted),
            _ => None,
        }
    }

    /// States a stored record may carry; interrupted is derived, never stored.
    pub fn loadable(self) -> bool {
        self != JobState::Interrupted
    }
}

impl fmt::Display for JobState {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_symbol())
    }
}

/// The answer to a cancel request.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct JobCancelResult {
    pub id: String,
    pub accepted: bool,
    pub note: String,
}

// ---------------------------------------------------------------------------
// Paths (all under <state>/jobs/)

/// path -> path, the jobs directory
pub fn jobs_dir(state_dir: &Path) -> PathBuf {
    state_dir.join("jobs")
}

/// path string -> path, the job record file
pub fn job_file(state_dir: &Path, id: &str) -> PathBuf {
    jobs_dir(state_dir).join(format!("{id}.rktd"))
}

/// path string -> path, liveness lock held by the worker
pub fn job_lock_path(state_dir: &Path, id: &str) -> PathBuf {
    jobs_dir(state_dir).join(format!("{id}.lock"))
}

/// path string -> path, cancel fifo, opened read-write at both ends
pub fn job_fifo_path(state_dir: &Path, id: &str) -> PathBuf {
    jobs_dir(state_dir).join(format!("{id}.fifo"))
}

/// path -> path, pending id list
pub fn job_queue_path(state_dir: &Path) -> PathBuf {
    jobs_dir(state_dir).join("queue.rktd")
}

/// path -> path, worker election lock
pub fn worker_lock_path(state_dir: &Path) -> PathBuf {
    jobs_dir(state_dir).join("worker.lock")
}

fn staging_path(p: &Path) -> PathBuf {
    let mut name = p.as_os_str().to_owned();
    name.push(".tmp");
    PathBuf::from(name)
}

// ---------------------------------------------------------------------------
// Spec helpers (package names, git urls, git ids)

/// A package name: non-empty, starts alphanumeric, then alphanumerics or -._+
pub fn package_name(name: &str) -> bool {
    let mut chars = name.chars();
    match chars.next() {
        Some(c) if c.is_ascii_alphanumeric() => {}
        _ => return false,
    }
    name.len() <= 100
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | '+'))
}

/// A git object id: hexadecimal, abbreviated or full.
pub fn git_id(id: &str) -> bool {
    (7..=64).contains(&id.len()) && id.chars().all(|c| c.is_ascii_hexdigit())
}

static ALLOW_FILE_URLS: AtomicBool = AtomicBool::new(false);

/// Are file:// urls accepted right now (test-only allowance).
pub fn allow_file_urls() -> bool {
    ALLOW_FILE_URLS.load(Ordering::SeqCst)
}

/// Sets the file:// allowance for as long as it lives, restoring on drop.
pub struct AllowFileUrlsGuard {
    previous: bool,
}

impl AllowFileUrlsGuard {
    pub fn new(allow: bool) -> AllowFileUrlsGuard {
        AllowFileUrlsGuard {
            previous: ALLOW_FILE_URLS.swap(allow, Ordering::SeqCst),
        }
    }
}

impl Drop for AllowFileUrlsGuard {
    fn drop(&mut self) {
        ALLOW_FILE_URLS.store(self.previous, Ordering::SeqCst);
    }
}

/// string -> void or raises kind 'config
pub fn check_git_url(url: &str) -> Result<(), StateError> {
    let bad = |why: &str| {
        StateError::config("git-url", format!("bad git url {url:?}: {why}")).with_field("value", url)
    };
    if url.is_empty() {
        return Err(bad("empty"));
    }
    if url.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return Err(bad("contains whitespace or control characters"));
    }
    if url.contains("::") {
        return Err(bad("remote helper syntax is not allowed"));
    }
    if url.starts_with("file://") {
        return if allow_file_urls() {
            Ok(())
        } else {
            Err(bad("file:// urls are not allowed"))
        };
    }
    for scheme in [
        "https://",
        "http://",
        "ssh://",
        "git://",
        "git+https://",
        "git+ssh://",
    ] {
        if url.starts_with(scheme) {
            return Ok(());
        }
    }
    if ssh_like_url(url) {
        return Ok(());
    }
    Err(bad("unrecognised url shape"))
}

/// string -> boolean, ssh urls always carry the host-key hint
pub fn ssh_like_url(url: &str) -> bool {
    if url.starts_with("ssh://") {
        return true;
    }
    match url.find(':') {
        Some(colon) => match url[..colon].split_once('@') {
            Some((user, host)) => {
                !user.is_empty()
                    && !host.is_empty()
                    && !user.contains('/')
                    && !host.contains('/')
                    && !host.contains('@')
            }
            None => false,
        },
        None => false,
    }
}

// ---------------------------------------------------------------------------
// Validation on load (every field re-checked, hostile files refused)

/// datum -> package-name string or kind 'config
pub fn check_job_package(v: &Datum) -> Result<String, StateError> {
    match v {
        Datum::Str(s) if package_name(s) => Ok(s.clone()),
        _ => Err(StateError::config("job-load", "bad package name")
            .with_field("value", v.to_string())),
    }
}

/// datum -> string, package name or kind 'config
pub fn check_job_name(v: &Datum) -> Result<String, StateError> {
    match v {
        Datum::Str(s) if package_name(s) => Ok(s.clone()),
        _ => Err(StateError::config("job-load", "bad package name")
            .with_field("value", v.to_string())),
    }
}

/// datum -> git URL or kind 'config
pub fn check_job_url(v: &Datum) -> Result<String, StateError> {
    let url = match v {
        Datum::Str(s) => s.clone(),
        _ => {
            return Err(
                StateError::config("job-load", "url must be a string").with_field("value", v.to_string()),
            )
        }
    };
    check_git_url(&url).map_err(|bad| {
        StateError::config("job-load", "bad package url")
            .with_field("value", v.to_string())
            .with_cause(bad)
    })?;
    Ok(url)
}

/// datum -> pin or kind 'config
pub fn check_job_pin(v: &Datum) -> Result<Option<String>, StateError> {
    match v {
        Datum::Bool(false) => Ok(None),
        Datum::Str(s) if git_id(s) => Ok(Some(s.clone())),
        _ => Err(StateError::config("job-load", "bad pin").with_field("value", v.to_string())),
    }
}

/// datum -> fsck ids or kind 'config
pub fn check_job_fsck(v: &Datum) -> Result<Vec<String>, StateError> {
    match v {
        Datum::List(items) => {
            let mut ids = Vec::new();
            for item in items {
                match item {
                    Datum::Str(s) => ids.push(s.clone()),
                    _ => {
                        return Err(StateError::config("job-load", "bad fsck-allow")
                            .with_field("value", v.to_string()))
                    }
                }
            }
            Ok(ids)
        }
        _ => Err(StateError::config("job-load", "bad fsck-allow").with_field("value", v.to_string())),
    }
}

// ---------------------------------------------------------------------------
// Op wire format (datums; every field re-validated on the way in)

fn string_list(items: &[String]) -> Datum {
    Datum::List(items.iter().map(|s| Datum::Str(s.clone())).collect())
}

fn optional_string(value: &Option<String>) -> Datum {
    match value {
        Some(s) => Datum::Str(s.clone()),
        None => Datum::Bool(false),
    }
}

/// job-op -> datum, plain data for writing
pub fn op_to_datum(op: &Op) -> Datum {
    match op {
        Op::Add {
            package,
            url,
            pin,
            fsck_allow,
        } => Datum::List(vec![
            Datum::Symbol("add".to_string()),
            Datum::Str(package.clone()),
            Datum::Str(url.clone()),
            optional_string(pin),
            string_list(fsck_allow),
        ]),
        Op::Fetch {
            package,
            url,
            fsck_allow,
        } => Datum::List(vec![
            Datum::Symbol("fetch".to_string()),
            Datum::Str(package.clone()),
            Datum::Str(url.clone()),
            string_list(fsck_allow),
        ]),
        Op::Verify { full } => Datum::List(vec![
            Datum::Symbol("verify".to_string()),
            Datum::Bool(*full),
        ]),
        Op::Gc => Datum::List(vec![Datum::Symbol("gc".to_string())]),
        Op::BackupPush {
            package,
            allow_large,
        } => Datum::List(vec![
            Datum::Symbol("backup-push".to_string()),
            Datum::Str(package.clone()),
            Datum::Bool(*allow_large),
        ]),
        Op::Restore { package } => Datum::List(vec![
            Datum::Symbol("restore".to_string()),
            Datum::Str(package.clone()),
        ]),
    }
}

/// datum -> job-op, validated or kind 'config
pub fn datum_to_op(d: &Datum) -> Result<Op, StateError> {
    let items = match d {
        Datum::List(items) if !items.is_empty() => items,
        _ => {
            return Err(StateError::config("job-load", "bad op datum").with_field("datum", d.to_string()))
        }
    };
    let head = match &items[0] {
        Datum::Symbol(s) => s.as_str(),
        _ => {
            return Err(StateError::config("job-load", "bad op datum").with_field("datum", d.to_string()))
        }
    };
    match head {
        "add" => {
            if items.len() != 5 {
                return Err(StateError::config("job-load", "bad add op")
                    .with_field("datum", d.to_string()));
            }
            Ok(Op::Add {
                package: check_job_package(&items[1])?,
                url: check_job_url(&items[2])?,
                pin: check_job_pin(&items[3])?,
                fsck_allow: check_job_fsck(&items[4])?,
            })
        }
        "fetch" => {
            if items.len() != 4 {
                return Err(StateError::config("job-load", "bad fetch op")
                    .with_field("datum", d.to_string()));
            }
            Ok(Op::Fetch {
                package: check_job_package(&items[1])?,
                url: check_job_url(&items[2])?,
                fsck_allow: check_job_fsck(&items[3])?,
            })
        }
        "verify" => {
            if items.len() != 2 {
                return Err(StateError::config("job-load", "bad verify op")
                    .with_field("datum", d.to_string()));
            }
            match &items[1] {
                Datum::Bool(full) => Ok(Op::Verify { full: *full }),
                _ => Err(StateError::config("job-load", "bad verify op")
                    .with_field("datum", d.to_string())),
            }
        }
        "gc" => {
            if items.len() != 1 {
                return Err(StateError::config("job-load", "bad gc op")
                    .with_field("datum", d.to_string()));
            }
            Ok(Op::Gc)
        }
        "backup-push" => {
            if items.len() != 3 {
                return Err(StateError::config("job-load", "bad backup-push op")
                    .with_field("datum", d.to_string()));
            }
            match &items[2] {
                Datum::Bool(allow_large) => Ok(Op::BackupPush {
                    package: check_job_package(&items[1])?,
                    allow_large: *allow_large,
                }),
                _ => Err(StateError::config("job-load", "bad backup-push op")
                    .with_field("datum", d.to_string())),
            }
        }
        "restore" => {
            if items.len() != 2 {
                return Err(StateError::config("job-load", "bad restore op")
                    .with_field("datum", d.to_string()));
            }
            Ok(Op::Restore {
                package: check_job_package(&items[1])?,
            })
        }
        _ => Err(StateError::config("job-load", "unknown op").with_field("datum", d.to_string())),
    }
}

/// job -> datum, the stored record
pub fn job_to_datum(j: &Job) -> Datum {
    Datum::List(vec![
        Datum::Symbol("job".to_string()),
        Datum::Str(j.id.clone()),
        Datum::Str(j.package.clone()),
        op_to_datum(&j.op),
        Datum::Symbol(j.state.as_symbol().to_string()),
        Datum::Str(j.phase.clone()),
        Datum::Int(j.percent as i64),
        Datum::Int(j.bytes as i64),
        Datum::Int(j.started as i64),
        Datum::Int(j.updated as i64),
        match &j.error {
            Some(error) => Datum::Str(error.clone()),
            None => Datum::Bool(false),
        },
    ])
}

fn as_count(d: &Datum) -> Option<u64> {
    match d {
        Datum::Int(n) if *n >= 0 => Some(*n as u64),
        _ => None,
    }
}

/// datum -> job, validated or kind 'config
pub fn datum_to_job(d: &Datum) -> Result<Job, StateError> {
    let bad = || StateError::config("job-load", "bad job datum").with_field("datum", d.to_string());
    let items = match d {
        Datum::List(items) if items.len() == 11 => items,
        _ => return Err(bad()),
    };
    if items[0] != Datum::Symbol("job".to_string()) {
        return Err(bad());
    }
    let r = &items[1..];
    let (id, package) = match (&r[0], &r[1]) {
        (Datum::Str(id), Datum::Str(package)) => (id.clone(), package.clone()),
        _ => {
            return Err(StateError::config("job-load", "bad job id or package")
                .with_field("datum", d.to_string()))
        }
    };
    check_job_name(&r[1])?;
    let state = match &r[3] {
        Datum::Symbol(s) => JobState::from_symbol(s).filter(|state| state.loadable()),
        _ => None,
    };
    let state = match state {
        Some(state) => state,
        None => {
            return Err(StateError::config("job-load", "bad job state")
                .with_field("datum", d.to_string()))
        }
    };
    let phase = match &r[4] {
        Datum::Str(s) => s.clone(),
        _ => return Err(bad()),
    };
    let percent = as_count(&r[5]).ok_or_else(bad)?;
    let bytes = as_count(&r[6]).ok_or_else(bad)?;
    let started = as_count(&r[7]).ok_or_else(bad)?;
    let updated = as_count(&r[8]).ok_or_else(bad)?;
    let error = match &r[9] {
        Datum::Bool(false) => None,
        Datum::Str(s) => Some(s.clone()),
        _ => return Err(bad()),
    };
    Ok(Job {
        id,
        package,
        op: datum_to_op(&r[2])?,
        state,
        phase,
        percent,
        bytes,
        started,
        updated,
        error,
    })
}

// ---------------------------------------------------------------------------
// Persistence (atomic writes; queue is a plain id list)

/// path -> void, jobs dir exists
pub fn ensure_jobs_dir(state_dir: &Path) -> Result<(), StateError> {
    fs::create_dir_all(jobs_dir(state_dir))
        .map_err(|e| fs_error("ensure-jobs-dir", &jobs_dir(state_dir), e))
}

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn now_millis() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0)
}

fn write_atomic(path: &Path, text: &str) -> Result<(), StateError> {
    let staging = staging_path(path);
    {
        let mut out = File::create(&staging).map_err(|e| fs_error("write", &staging, e))?;
        out.write_all(text.as_bytes())
            .map_err(|e| fs_error("write", &staging, e))?;
        out.flush().map_err(|e| fs_error("write", &staging, e))?;
    }
    fs::rename(&staging, path).map_err(|e| fs_error("rename", path, e))
}

/// path string job -> void, staging+rename record write
pub fn job_write(state_dir: &Path, id: &str, j: &Job) -> Result<(), StateError> {
    ensure_jobs_dir(state_dir)?;
    let p = job_file(state_dir, id);
    write_atomic(&p, &format!("{}\n", datum_to_string(&job_to_datum(j))))
}

/// path string -> job, validated on load
pub fn job_read(state_dir: &Path, id: &str) -> Result<Job, StateError> {
    let p = job_file(state_dir, id);
    if !p.is_file() {
        return Err(StateError::config("job-read", "unknown job id").with_field("id", id));
    }
    let text = fs::read_to_string(&p).map_err(|e| {
        StateError::config("job-read", "cannot read job")
            .with_field("id", id)
            .with_cause(e)
    })?;
    let d = read_datum(&text).map_err(|e| {
        StateError::config("job-read", "cannot read job")
            .with_field("id", id)
            .with_cause(e)
    })?;
    datum_to_job(&d)
}

/// path -> (listof string), pending ids in order
pub fn queue_read(state_dir: &Path) -> Result<Vec<String>, StateError> {
    let p = job_queue_path(state_dir);
    if !p.is_file() {
        return Ok(Vec::new());
    }
    let text = fs::read_to_string(&p).map_err(|e| {
        StateError::config("queue-read", "cannot read queue")
            .with_field("state", state_dir.display().to_string())
            .with_cause(e)
    })?;
    let d = read_datum(&text).map_err(|e| {
        StateError::config("queue-read", "cannot read queue")
            .with_field("state", state_dir.display().to_string())
            .with_cause(e)
    })?;
    match d {
        Datum::List(items) => {
            let mut ids = Vec::new();
            for item in items {
                match item {
                    Datum::Str(s) => ids.push(s),
                    _ => {
                        return Err(StateError::config("queue-read", "bad queue")
                            .with_field("state", "jobs"))
                    }
                }
            }
            Ok(ids)
        }
        _ => Err(StateError::config("queue-read", "bad queue").with_field("state", "jobs")),
    }
}

/// path (listof string) -> void, staging+rename queue write
pub fn queue_write(state_dir: &Path, ids: &[String]) -> Result<(), StateError> {
    ensure_jobs_dir(state_dir)?;
    let p = job_queue_path(state_dir);
    write_atomic(&p, &format!("{}\n", datum_to_string(&string_list(ids))))
}

/// -> string, fresh id from atomic exclusive create (count-bounded)
pub fn fresh_job_id(state_dir: &Path) -> Result<String, StateError> {
    ensure_jobs_dir(state_dir)?;
    let base = now_millis();
    for n in 0..=1000u32 {
        let id = format!("job-{base}-{n}");
        let p = job_file(state_dir, &id);
        match OpenOptions::new().write(true).create_new(true).open(&p) {
            Ok(mut out) => {
                let reserved = Datum::List(vec![
                    Datum::Symbol("job-reserved".to_string()),
                    Datum::Str(id.clone()),
                ]);
                let _ = writeln!(out, "{}", datum_to_string(&reserved));
                return Ok(id);
            }
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(_) => continue,
        }
    }
    Err(StateError::internal("fresh-job-id", "id space exhausted").with_field("state", "jobs"))
}

// ---------------------------------------------------------------------------
// Liveness (the lock is the truth; the record is just data)

/// Holds an acquired lock for as long as it lives.
struct FileLock {
    _file: File,
}

fn with_file_lock<T>(
    path: &Path,
    body: impl FnOnce() -> T,
    on_locked: impl FnOnce() -> T,
) -> Result<T, StateError> {
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .open(path)
        .map_err(|e| fs_error("file-lock", path, e))?;
    match file.try_lock() {
        Ok(()) => {
            let guard = FileLock { _file: file };
            let out = body();
            drop(guard);
            Ok(out)
        }
        Err(std::fs::TryLockError::WouldBlock) => Ok(on_locked()),
        Err(std::fs::TryLockError::Error(e)) => Err(fs_error("file-lock", path, e)),
    }
}

/// path string -> boolean, true while a worker holds the job
pub fn job_live(state_dir: &Path, id: &str) -> Result<bool, StateError> {
    with_file_lock(&job_lock_path(state_dir, id), || false, || true)
}

/// path string -> job, interrupted derived when lock is free
pub fn job_status(state_dir: &Path, id: &str) -> Result<Job, StateError> {
    let mut j = job_read(state_dir, id)?;
    if j.state == JobState::Running && !job_live(state_dir, id)? {
        j.state = JobState::Interrupted;
    }
    Ok(j)
}

/// path -> (listof string), every job id on disk, sorted
pub fn queue_all_ids(state_dir: &Path) -> Result<Vec<String>, StateError> {
    ensure_jobs_dir(state_dir)?;
    let dir = jobs_dir(state_dir);
    let mut ids = Vec::new();
    for entry in fs::read_dir(&dir).map_err(|e| fs_error("queue-all-ids", &dir, e))? {
        let entry = entry.map_err(|e| fs_error("queue-all-ids", &dir, e))?;
        let name = entry.file_name().to_string_lossy().into_owned();
        if name == "queue.rktd" {
            continue;
        }
        if let Some(id) = name.strip_suffix(".rktd") {
            ids.push(id.to_string());
        }
    }
    ids.sort();
    Ok(ids)
}

/// path -> (listof job), every stored record with liveness applied
pub fn job_list(state_dir: &Path) -> Result<Vec<Job>, StateError> {
    queue_all_ids(state_dir)?
        .iter()
        .map(|id| job_status(state_dir, id))
        .collect()
}

/// path -> (listof job), interrupted work requeued, done skipped
pub fn queue_resume(state_dir: &Path) -> Result<Vec<Job>, StateError> {
    ensure_jobs_dir(state_dir)?;
    let mut visible = Vec::new();
    for id in queue_all_ids(state_dir)? {
        let j = job_read(state_dir, &id)?;
        match j.state {
            JobState::Done => {}
            JobState::Running => {
                if job_live(state_dir, &id)? {
                    visible.push(j);
                } else {
                    let mut back = j;
                    back.state = JobState::Queued;
                    job_write(state_dir, &id, &back)?;
                    visible.push(back);
                }
            }
            _ => visible.push(j),
        }
    }
    Ok(visible)
}

// ---------------------------------------------------------------------------
// Starting work (enqueue plus elect a worker)

/// job-op -> string, package the op concerns ("" when none)
pub fn op_package(op: &Op) -> &str {
    match op {
        Op::Add { package, .. }
        | Op::Fetch { package, .. }
        | Op::BackupPush { package, .. }
        | Op::Restore { package } => package,
        _ => "",
    }
}

/// job-op -> url the op concerns, for the ssh hint
pub fn op_url(op: &Op) -> Option<&str> {
    match op {
        Op::Add { url, .. } | Op::Fetch { url, .. } => Some(url),
        _ => None,
    }
}

fn find_executable(name: &str) -> Option<PathBuf> {
    let path = env::var_os("PATH")?;
    for dir in env::split_paths(&path) {
        let candidate = dir.join(name);
        match fs::metadata(&candidate) {
            Ok(meta) if meta.is_file() && meta.permissions().mode() & 0o111 != 0 => {
                return Some(candidate)
            }
            _ => {}
        }
    }
    None
}

/// path -> boolean, a worker already holds the election lock
pub fn worker_running(state_dir: &Path) -> Result<bool, StateError> {
    with_file_lock(&worker_lock_path(state_dir), || false, || true)
}

/// The argument that turns the process into a jobs worker.
pub const WORKER_ARG: &str = "jobs-worker";

/// path -> void, one-shot setsid worker when none runs
pub fn ensure_worker(state_dir: &Path) -> Result<(), StateError> {
    ensure_jobs_dir(state_dir)?;
    if worker_running(state_dir)? {
        return Ok(());
    }
    let setsid = find_executable("setsid").ok_or_else(|| {
        StateError::config("ensure-worker", "setsid not found")
            .with_hint("install util-linux so workers detach")
    })?;
    let exe = env::current_exe().map_err(|e| fs_error("ensure-worker", Path::new("."), e))?;
    let mut command = Command::new(setsid);
    command.arg(exe);
    // The front end says how to reach the package manager again: `pm` when
    // this code runs inside the console binary, nothing for runpm itself.
    if let Ok(prefix) = env::var("SUBNET_PM_REEXEC_PREFIX") {
        if !prefix.is_empty() {
            command.arg(prefix);
        }
    }
    command
        .arg(WORKER_ARG)
        .arg(state_dir)
        .spawn()
        .map_err(|e| fs_error("ensure-worker", Path::new("setsid"), e))?;
    // Spawn and return: callers wait on the job's own fifo, never on
    // the worker process.
    Ok(())
}

/// path job-op -> job, rate-limited enqueue plus worker
pub fn job_start(state_dir: &Path, op: Op) -> Result<Job, StateError> {
    ensure_jobs_dir(state_dir)?;
    let mut pending = Vec::new();
    for id in queue_all_ids(state_dir)? {
        let state = job_read(state_dir, &id)?.state;
        if matches!(state, JobState::Queued | JobState::Running) {
            pending.push(id);
        }
    }
    if pending.len() >= 64 {
        return Err(StateError::config("job-start", "too many pending jobs")
            .with_field("pending", format!("{pending:?}")));
    }
    let id = fresh_job_id(state_dir)?;
    let now = now_secs();
    let j = Job {
        id: id.clone(),
        package: op_package(&op).to_string(),
        op,
        state: JobState::Queued,
        phase: String::new(),
        percent: 0,
        bytes: 0,
        started: now,
        updated: now,
        error: None,
    };
    job_write(state_dir, &id, &j)?;
    let mut ids = queue_read(state_dir)?;
    ids.push(id);
    queue_write(state_dir, &ids)?;
    ensure_worker(state_dir)?;
    Ok(j)
}

/// path string -> job-cancel-result, FIFO or refusal
pub fn job_cancel(state_dir: &Path, id: &str) -> Result<JobCancelResult, StateError> {
    ensure_jobs_dir(state_dir)?;
    let j = job_read(state_dir, id)?;
    if !matches!(j.state, JobState::Queued | JobState::Running) {
        return Ok(JobCancelResult {
            id: id.to_string(),
            accepted: false,
            note: "job is not running".to_string(),
        });
    }
    if !job_live(state_dir, id)? {
        return Ok(JobCancelResult {
            id: id.to_string(),
            accepted: false,
            note: "worker is gone".to_string(),
        });
    }
    // The fifo may not exist yet (the holder has not reached its
    // barrier). mkfifo + read-write open never blocks: we hold both
    // ends, so the write is a signal or a buffered no-op.
    job_make_fifo(state_dir, id)?;
    let fifo = job_fifo_path(state_dir, id);
    let mut out = OpenOptions::new()
        .read(true)
        .write(true)
        .open(&fifo)
        .map_err(|e| fs_error("job-cancel", &fifo, e))?;
    writeln!(out, "cancel").map_err(|e| fs_error("job-cancel", &fifo, e))?;
    out.flush().map_err(|e| fs_error("job-cancel", &fifo, e))?;
    Ok(JobCancelResult {
        id: id.to_string(),
        accepted: true,
        note: "cancel requested".to_string(),
    })
}

/// One of the things a waiting job can hear.
enum WaitEvent {
    Line(String),
    Failed(io::Error),
    Cancelled,
}

/// path string cancel -> job, completion or kind 'cancelled.
/// Fast paths first (file done, or worker gone); only a live running
/// job blocks, on the fifo line, which is an event wait (D-015).
pub fn job_wait(
    state_dir: &Path,
    id: &str,
    cancel: Option<&CancelToken>,
) -> Result<Job, StateError> {
    let j = job_read(state_dir, id)?;
    if matches!(j.state, JobState::Done | JobState::Failed | JobState::Cancelled) {
        return Ok(j);
    }
    if !job_live(state_dir, id)? {
        return job_status(state_dir, id);
    }
    let fifo = job_fifo_path(state_dir, id);
    let file = File::open(&fifo).map_err(|e| fs_error("job-wait", &fifo, e))?;
    let mut reader = BufReader::new(file);
    let line = match cancel {
        None => read_one_line(&mut reader)?,
        Some(token) => {
            if token.is_cancelled() {
                return Err(cancelled_error("job-wait", id));
            }
            let (tx, rx) = mpsc::channel::<WaitEvent>();
            let tx_line = tx.clone();
            thread::spawn(move || {
                let mut line = String::new();
                let event = match reader.read_line(&mut line) {
                    Ok(_) => WaitEvent::Line(line),
                    Err(e) => WaitEvent::Failed(e),
                };
                let _ = tx_line.send(event);
            });
            token.on_cancel(move || {
                let _ = tx.send(WaitEvent::Cancelled);
            });
            match rx.recv() {
                Ok(WaitEvent::Line(line)) => line,
                Ok(WaitEvent::Failed(e)) => {
                    return Err(StateError::internal("job-wait", e.to_string()).with_cause(e))
                }
                _ => return Err(cancelled_error("job-wait", id)),
            }
        }
    };
    match line.trim_end() {
        "done" => job_status(state_dir, id),
        "cancel" => Err(cancelled_error("job-wait", id)),
        _ => job_status(state_dir, id),
    }
}

fn read_one_line(reader: &mut impl BufRead) -> Result<String, StateError> {
    let mut line = String::new();
    reader
        .read_line(&mut line)
        .map_err(|e| StateError::internal("read-line", e.to_string()).with_cause(e))?;
    Ok(line)
}

// ---------------------------------------------------------------------------
// Cancellation (an event a token waits on, a trigger that fires it)

struct CancelInner {
    cancelled: bool,
    callbacks: Vec<Box<dyn FnOnce() + Send>>,
}

struct CancelState {
    inner: Mutex<CancelInner>,
    cv: Condvar,
}

/// The event side: waits for the cancellation.
#[derive(Clone)]
pub struct CancelToken(Arc<CancelState>);

/// The firing side: triggers the cancellation once.
#[derive(Clone)]
pub struct CancelTrigger(Arc<CancelState>);

/// -> (cancel event, trigger)
pub fn make_cancel_source() -> (CancelToken, CancelTrigger) {
    let state = Arc::new(CancelState {
        inner: Mutex::new(CancelInner {
            cancelled: false,
            callbacks: Vec::new(),
        }),
        cv: Condvar::new(),
    });
    (CancelToken(state.clone()), CancelTrigger(state))
}

fn lock_cancel<'a>(state: &'a CancelState) -> std::sync::MutexGuard<'a, CancelInner> {
    state.inner.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

impl CancelTrigger {
    pub fn trigger(&self) {
        let callbacks = {
            let mut inner = lock_cancel(&self.0);
            if inner.cancelled {
                return;
            }
            inner.cancelled = true;
            self.0.cv.notify_all();
            std::mem::take(&mut inner.callbacks)
        };
        for callback in callbacks {
            callback();
        }
    }
}

impl CancelToken {
    pub fn is_cancelled(&self) -> bool {
        lock_cancel(&self.0).cancelled
    }

    /// Blocks until the cancellation fires.
    pub fn wait(&self) {
        let mut inner = lock_cancel(&self.0);
        while !inner.cancelled {
            inner = self
                .0
                .cv
                .wait(inner)
                .unwrap_or_else(|poisoned| poisoned.into_inner());
        }
    }

    /// Runs the callback when the cancellation fires (now if it already did).
    pub fn on_cancel(&self, callback: impl FnOnce() + Send + 'static) {
        let mut inner = lock_cancel(&self.0);
        if inner.cancelled {
            drop(inner);
            callback();
        } else {
            inner.callbacks.push(Box::new(callback));
        }
    }
}

// ---------------------------------------------------------------------------
// The worker (one-shot, serial, rechecks the queue once when empty)

/// path -> path, vault beside the state dir (D-016 layout)
pub fn worker_vault_root(state_dir: &Path) -> PathBuf {
    state_dir.join("vault.git")
}

/// path -> path, manifest beside the state dir
pub fn worker_manifest_path(state_dir: &Path) -> PathBuf {
    state_dir.join("manifest.rktd")
}

/// Progress reported while a fetch runs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FetchProgress {
    pub phase: String,
    pub percent: Option<u64>,
    pub bytes: Option<u64>,
}

/// -> fetch progress
pub fn fetch_progress(
    phase: impl Into<String>,
    percent: Option<u64>,
    bytes: Option<u64>,
) -> FetchProgress {
    FetchProgress {
        phase: phase.into(),
        percent,
        bytes,
    }
}

/// path string -> void, one status field rewrite
pub fn job_progress(
    state_dir: &Path,
    id: &str,
    phase: &str,
    percent: Option<u64>,
    bytes: Option<u64>,
) -> Result<(), StateError> {
    let mut j = job_read(state_dir, id)?;
    j.phase = phase.to_string();
    if let Some(percent) = percent {
        j.percent = percent;
    }
    if let Some(bytes) = bytes {
        j.bytes = bytes;
    }
    j.updated = now_secs();
    job_write(state_dir, id, &j)
}

/// path string -> (progress -> void), status relay
pub fn job_progress_sink<'a>(
    state_dir: &'a Path,
    id: &'a str,
) -> impl Fn(&FetchProgress) + 'a {
    move |p: &FetchProgress| {
        if let Err(e) = job_progress(state_dir, id, &p.phase, p.percent, p.bytes) {
            eprintln!("jobs: cannot record progress for {id}: {e}");
        }
    }
}

// ---------------------------------------------------------------------------
// Running one job (worker side; fifo cancel, status relay, manifest)

/// path string -> void, fifo exists
pub fn job_make_fifo(state_dir: &Path, id: &str) -> Result<(), StateError> {
    let fifo = job_fifo_path(state_dir, id);
    if fifo.exists() {
        return Ok(());
    }
    let mkfifo = find_executable("mkfifo").ok_or_else(|| {
        StateError::config("worker", "mkfifo not found")
            .with_hint("install coreutils for job fifos")
    })?;
    Command::new(mkfifo)
        .arg(&fifo)
        .status()
        .map_err(|e| fs_error("worker", &fifo, e))?;
    Ok(())
}

/// Linux's O_NONBLOCK, needed to peek at a fifo without blocking.
const O_NONBLOCK: i32 = 0o4000;

/// path -> void, drop stale lines left by dead runs
pub fn fifo_drain(fifo: &Path) -> Result<(), StateError> {
    let file = match OpenOptions::new()
        .read(true)
        .write(true)
        .custom_flags(O_NONBLOCK)
        .open(fifo)
    {
        Ok(file) => file,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(fs_error("worker", fifo, e)),
    };
    let mut reader = BufReader::new(file);
    for _ in 0..100 {
        let mut line = String::new();
        match reader.read_line(&mut line) {
            Ok(0) => break,
            Ok(_) => {}
            Err(_) => break,
        }
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Vault (the git object store) and manifest (the package inventory)

fn run_git(root: &Path, args: &[&str]) -> Result<std::process::Output, StateError> {
    Command::new("git")
        .arg("--git-dir")
        .arg(root)
        .args(args)
        .output()
        .map_err(|e| StateError::config("vault", format!("cannot run git: {e}")).with_cause(e))
}

fn git_failed(context: &str, args: &[&str], out: &std::process::Output) -> StateError {
    StateError::config(
        context,
        format!(
            "git {} failed: {}",
            args.join(" "),
            String::from_utf8_lossy(&out.stderr).trim()
        ),
    )
}

fn vault_ensure(root: &Path) -> Result<(), StateError> {
    if root.join("HEAD").is_file() {
        return Ok(());
    }
    fs::create_dir_all(root).map_err(|e| fs_error("vault", root, e))?;
    let out = Command::new("git")
        .arg("init")
        .arg("--bare")
        .arg("--quiet")
        .arg(root)
        .output()
        .map_err(|e| StateError::config("vault", format!("cannot run git: {e}")).with_cause(e))?;
    if !out.status.success() {
        return Err(git_failed("vault", &["init", "--bare"], &out));
    }
    Ok(())
}

fn check_cancel(cancel: &CancelToken) -> Result<(), StateError> {
    if cancel.is_cancelled() {
        Err(StateError::cancelled("vault", "operation cancelled"))
    } else {
        Ok(())
    }
}

fn vault_fsck(root: &Path, fsck_allow: &[String]) -> Result<(), StateError> {
    let args = ["fsck", "--no-progress"];
    let out = run_git(root, &args)?;
    if out.status.success() {
        return Ok(());
    }
    let stderr = String::from_utf8_lossy(&out.stderr);
    let unallowed: Vec<&str> = stderr
        .lines()
        .filter(|line| !fsck_allow.iter().any(|id| line.contains(id.as_str())))
        .collect();
    if unallowed.is_empty() {
        return Ok(());
    }
    Err(StateError::config("vault-fsck", "repository check failed")
        .with_field("detail", unallowed.join("; ")))
}

/// root package url pin fsck-allow cancel progress holder -> void
pub fn vault_add(
    root: &Path,
    package: &str,
    url: &str,
    pin: Option<&str>,
    fsck_allow: &[String],
    cancel: &CancelToken,
    on_progress: &dyn Fn(&FetchProgress),
    holder: &str,
) -> Result<(), StateError> {
    vault_ensure(root)?;
    check_cancel(cancel)?;
    on_progress(&fetch_progress("receiving", None, None));
    let dest = format!("refs/vault/{package}");
    match pin {
        Some(id) => {
            let out = run_git(root, &["fetch", "--force", url, id])?;
            if !out.status.success() {
                return Err(git_failed("vault-add", &["fetch", url, id], &out));
            }
            let probe = format!("{id}^{{commit}}");
            let out = run_git(root, &["cat-file", "-e", &probe])?;
            if !out.status.success() {
                return Err(StateError::config("vault-add", format!("pin {id} is not in {url}"))
                    .with_field("holder", holder));
            }
            let out = run_git(root, &["update-ref", &dest, id])?;
            if !out.status.success() {
                return Err(git_failed("vault-add", &["update-ref", dest.as_str(), id], &out));
            }
        }
        None => {
            let refspec = format!("+HEAD:{dest}");
            let out = run_git(root, &["fetch", "--force", url, refspec.as_str()])?;
            if !out.status.success() {
                return Err(git_failed(
                    "vault-add",
                    &["fetch", url, refspec.as_str()],
                    &out,
                ));
            }
        }
    }
    check_cancel(cancel)?;
    on_progress(&fetch_progress("verifying", None, None));
    vault_fsck(root, fsck_allow)?;
    on_progress(&fetch_progress("done", Some(100), None));
    Ok(())
}

/// root package url fsck-allow cancel progress holder -> void
pub fn vault_fetch_namespace(
    root: &Path,
    package: &str,
    url: &str,
    fsck_allow: &[String],
    cancel: &CancelToken,
    on_progress: &dyn Fn(&FetchProgress),
    holder: &str,
) -> Result<(), StateError> {
    vault_add(root, package, url, None, fsck_allow, cancel, on_progress, holder)
}

/// root full -> void
pub fn vault_verify(root: &Path, full: bool) -> Result<(), StateError> {
    vault_ensure(root)?;
    let args: &[&str] = if full {
        &["fsck", "--no-progress", "--full"]
    } else {
        &["fsck", "--no-progress", "--connectivity-only"]
    };
    let out = run_git(root, args)?;
    if !out.status.success() {
        return Err(git_failed("vault-verify", args, &out));
    }
    Ok(())
}

/// root cancel progress holder -> void
pub fn vault_gc(
    root: &Path,
    cancel: &CancelToken,
    on_progress: &dyn Fn(&FetchProgress),
    _holder: &str,
) -> Result<(), StateError> {
    vault_ensure(root)?;
    check_cancel(cancel)?;
    on_progress(&fetch_progress("gc", None, None));
    let args = ["gc", "--quiet", "--prune=now"];
    let out = run_git(root, &args)?;
    if !out.status.success() {
        return Err(git_failed("vault-gc", &args, &out));
    }
    on_progress(&fetch_progress("done", Some(100), None));
    Ok(())
}

/// One package in the inventory.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ManifestEntry {
    pub name: String,
    pub url: String,
    pub git_ref: String,
    pub added: u64,
    pub updated: u64,
    pub fsck_allow: Vec<String>,
}

/// -> manifest entry
pub fn manifest_entry(
    name: impl Into<String>,
    url: impl Into<String>,
    git_ref: impl Into<String>,
    added: u64,
    updated: u64,
    fsck_allow: Vec<String>,
) -> ManifestEntry {
    ManifestEntry {
        name: name.into(),
        url: url.into(),
        git_ref: git_ref.into(),
        added,
        updated,
        fsck_allow,
    }
}

/// The package inventory, in file order.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Manifest {
    pub entries: Vec<ManifestEntry>,
}

/// path -> manifest, empty when the file is absent
pub fn manifest_read(path: &Path) -> Result<Manifest, StateError> {
    let text = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Manifest::default()),
        Err(e) => return Err(fs_error("manifest-read", path, e)),
    };
    let d = read_datum(&text).map_err(|e| {
        StateError::config("manifest-read", "cannot read manifest").with_cause(e)
    })?;
    let items = match d {
        Datum::List(items) => items,
        _ => {
            return Err(StateError::config("manifest-read", "bad manifest")
                .with_field("value", d.to_string()))
        }
    };
    let mut entries = Vec::new();
    for item in items {
        entries.push(manifest_entry_from_datum(&item)?);
    }
    Ok(Manifest { entries })
}

fn manifest_entry_from_datum(d: &Datum) -> Result<ManifestEntry, StateError> {
    let bad =
        || StateError::config("manifest-read", "bad manifest entry").with_field("datum", d.to_string());
    let items = match d {
        Datum::List(items) if items.len() == 7 => items,
        _ => return Err(bad()),
    };
    if items[0] != Datum::Symbol("entry".to_string()) {
        return Err(bad());
    }
    let (name, url, git_ref) = match (&items[1], &items[2], &items[3]) {
        (Datum::Str(name), Datum::Str(url), Datum::Str(git_ref)) => {
            (name.clone(), url.clone(), git_ref.clone())
        }
        _ => return Err(bad()),
    };
    let added = as_count(&items[4]).ok_or_else(|| bad())?;
    let updated = as_count(&items[5]).ok_or_else(|| bad())?;
    let fsck_allow = match &items[6] {
        Datum::List(ids) => {
            let mut out = Vec::new();
            for id in ids {
                match id {
                    Datum::Str(s) => out.push(s.clone()),
                    _ => return Err(bad()),
                }
            }
            out
        }
        _ => return Err(bad()),
    };
    Ok(ManifestEntry {
        name,
        url,
        git_ref,
        added,
        updated,
        fsck_allow,
    })
}

/// path manifest -> void
pub fn manifest_write(path: &Path, manifest: &Manifest) -> Result<(), StateError> {
    let entries = manifest
        .entries
        .iter()
        .map(|entry| {
            Datum::List(vec![
                Datum::Symbol("entry".to_string()),
                Datum::Str(entry.name.clone()),
                Datum::Str(entry.url.clone()),
                Datum::Str(entry.git_ref.clone()),
                Datum::Int(entry.added as i64),
                Datum::Int(entry.updated as i64),
                string_list(&entry.fsck_allow),
            ])
        })
        .collect();
    write_atomic(path, &format!("{}\n", datum_to_string(&Datum::List(entries))))
}

/// manifest name -> entry or none
pub fn manifest_get<'a>(manifest: &'a Manifest, name: &str) -> Option<&'a ManifestEntry> {
    manifest.entries.iter().find(|entry| entry.name == name)
}

/// manifest entry -> manifest, replacing an entry of the same name
pub fn manifest_upsert(mut manifest: Manifest, entry: ManifestEntry) -> Manifest {
    match manifest.entries.iter_mut().find(|old| old.name == entry.name) {
        Some(old) => *old = entry,
        None => manifest.entries.push(entry),
    }
    manifest
}

/// path job-op -> void, inventory upsert after add/fetch
pub fn worker_manifest_touch(state_dir: &Path, op: &Op) -> Result<(), StateError> {
    let mfile = worker_manifest_path(state_dir);
    let (name, url, allow) = match op {
        Op::Add {
            package,
            url,
            fsck_allow,
            ..
        } => (package.clone(), url.clone(), fsck_allow.clone()),
        Op::Fetch {
            package,
            url,
            fsck_allow,
        } => (package.clone(), url.clone(), fsck_allow.clone()),
        _ => {
            return Err(StateError::internal("worker-manifest-touch", "op has no package")
                .with_field("op", op.to_string()))
        }
    };
    let manifest = manifest_read(&mfile)?;
    let added = manifest_get(&manifest, &name).map_or_else(now_secs, |old| old.added);
    let now = now_secs();
    let entry = manifest_entry(name.clone(), url, format!("refs/vault/{name}"), added, now, allow);
    manifest_write(&mfile, &manifest_upsert(manifest, entry))
}

// ---------------------------------------------------------------------------
// The worker's pass

/// path job (progress -> void) cancel -> void, one op
pub fn worker_run_op(
    state_dir: &Path,
    j: &Job,
    sink: &dyn Fn(&FetchProgress),
    cancel: &CancelToken,
) -> Result<(), StateError> {
    let vault_root = worker_vault_root(state_dir);
    let holder = format!("job {}", j.id);
    match &j.op {
        Op::Add {
            package,
            url,
            pin,
            fsck_allow,
        } => {
            vault_add(
                &vault_root,
                package,
                url,
                pin.as_deref(),
                fsck_allow,
                cancel,
                sink,
                &holder,
            )?;
            worker_manifest_touch(state_dir, &j.op)?;
        }
        Op::Fetch {
            package,
            url,
            fsck_allow,
        } => {
            vault_fetch_namespace(&vault_root, package, url, fsck_allow, cancel, sink, &holder)?;
            worker_manifest_touch(state_dir, &j.op)?;
        }
        Op::Verify { full } => vault_verify(&vault_root, *full)?,
        Op::Gc => vault_gc(&vault_root, cancel, sink, &holder)?,
        _ => {
            return Err(StateError::config("worker-run-op", "op not in this stage")
                .with_field("op", j.op.to_string()))
        }
    }
    Ok(())
}

/// path string -> void, run one queued job to completion.
/// The fifo opens before the lock: whenever the lock is held, a write
/// end already exists and job-wait never strands on open.
pub fn worker_run_one(state_dir: &Path, id: &str) -> Result<(), StateError> {
    let j = job_read(state_dir, id)?;
    if j.state != JobState::Queued {
        return Ok(());
    }
    job_make_fifo(state_dir, id)?;
    let fifo = job_fifo_path(state_dir, id);
    // Read port is the one the waiter blocks on; write port is how the
    // holder signals completion.
    let io = OpenOptions::new()
        .read(true)
        .write(true)
        .open(&fifo)
        .map_err(|e| fs_error("worker", &fifo, e))?;
    fifo_drain(&fifo)?;
    let lock = job_lock_path(state_dir, id);
    let outcome = with_file_lock(
        &lock,
        move || worker_run_held(state_dir, id, io),
        || Ok::<(), StateError>(()),
    )?;
    outcome
}

/// path string file -> void, body with the job lock held.
pub fn worker_run_held(state_dir: &Path, id: &str, io: File) -> Result<(), StateError> {
    let mut j = job_read(state_dir, id)?;
    j.state = JobState::Running;
    j.phase = "start".to_string();
    j.updated = now_secs();
    job_write(state_dir, id, &j)?;

    let (cancel, trigger) = make_cancel_source();
    let fifo = job_fifo_path(state_dir, id);
    thread::spawn(move || {
        // The watcher owns a read end of its own, so closing the holder's
        // write end still delivers EOF to everyone waiting.
        if let Ok(file) = File::open(&fifo) {
            let mut reader = BufReader::new(file);
            let mut line = String::new();
            if let Ok(n) = reader.read_line(&mut line) {
                if n > 0 && line.trim_end() == "cancel" {
                    trigger.trigger();
                }
            }
        }
    });

    let j = job_read(state_dir, id)?;
    let sink = job_progress_sink(state_dir, id);
    let result = worker_run_op(state_dir, &j, &sink, &cancel);

    let (state, phase, error) = match result {
        Ok(()) => (JobState::Done, "done", None),
        Err(ref e) if e.is_cancelled() => (JobState::Cancelled, "cancelled", None),
        Err(e) => (
            JobState::Failed,
            "failed",
            Some(worker_error_text(&j.op, &e.to_string())),
        ),
    };
    {
        let mut out = &io;
        match state {
            JobState::Done => {
                let _ = writeln!(out, "done");
                let _ = out.flush();
            }
            JobState::Failed => {
                let _ = writeln!(out, "failed");
                let _ = out.flush();
            }
            _ => {}
        }
    }
    let record = (|| -> Result<(), StateError> {
        let mut rec = job_read(state_dir, id)?;
        rec.state = state;
        rec.phase = phase.to_string();
        rec.error = error;
        rec.updated = now_secs();
        job_write(state_dir, id, &rec)?;
        let ids: Vec<String> = queue_read(state_dir)?
            .into_iter()
            .filter(|q| q != id)
            .collect();
        queue_write(state_dir, &ids)
    })();
    // Closing the last write end wakes the waiter with EOF, which makes
    // it derive the state from the record just written.
    drop(io);
    record
}

/// job-op string -> string, static ssh hint on ssh failures
pub fn worker_error_text(op: &Op, message: &str) -> String {
    match op_url(op) {
        Some(url) if ssh_like_url(url) => format!(
            "{message} (ssh may be waiting at a prompt; connect once manually to accept the host key)"
        ),
        _ => message.to_string(),
    }
}

/// path -> void, serial pass over the queue
pub fn worker_pass(state_dir: &Path) -> Result<(), StateError> {
    for id in queue_read(state_dir)? {
        let _ = worker_run_one(state_dir, &id);
    }
    Ok(())
}

/// path -> exit code, one-shot worker entry for the child
pub fn worker_entry(state_dir: &Path) -> i32 {
    match worker_pass_all(state_dir) {
        Ok(()) => 0,
        Err(_) => {
            // A raise here would otherwise kill the worker in silence,
            // leaving the job queued forever. Record a terminal state
            // instead, then exit non-zero in the worker process only.
            if let Ok(ids) = queue_all_ids(state_dir) {
                for id in ids {
                    if let Ok(mut j) = job_read(state_dir, &id) {
                        if j.state == JobState::Queued {
                            j.state = JobState::Failed;
                            let _ = job_write(state_dir, &id, &j);
                        }
                    }
                }
            }
            1
        }
    }
}

/// path -> void, elect, pass, resume, recheck once
pub fn worker_pass_all(state_dir: &Path) -> Result<(), StateError> {
    ensure_jobs_dir(state_dir)?;
    let lock = worker_lock_path(state_dir);
    let first = with_file_lock(
        &lock,
        || -> Result<(), StateError> {
            worker_pass(state_dir)?;
            queue_resume(state_dir)?;
            Ok(())
        },
        || Ok::<(), StateError>(()),
    )?;
    first?;
    // Released above; recheck once so no enqueue is stranded.
    if !queue_read(state_dir)?.is_empty() {
        let again = with_file_lock(
            &lock,
            || -> Result<(), StateError> { worker_pass(state_dir) },
            || Ok::<(), StateError>(()),
        )?;
        again?;
    }
    Ok(())
}

/// Entry point for the detached worker: `jobs-worker <state-dir>`.
pub fn worker_main(args: &[String]) -> i32 {
    if args.len() != 2 || args[0].as_str() != WORKER_ARG {
        eprintln!(
            "jobs.rs: worker entry point needs exactly one argument: the jobs state dir (got {args:?})"
        );
        return 2;
    }
    worker_entry(Path::new(&args[1]))
}

// ---------------------------------------------------------------------------
// Tests

#[cfg(test)]
mod tests {
    use super::*;
    use std::env;
    use std::fs;
    use std::path::PathBuf;
    use std::sync::{Arc, Condvar, Mutex};
    use std::thread;

    fn temp_state_dir(tag: &str) -> PathBuf {
        let base = env::temp_dir().join(format!(
            "state-jobs-{tag}-{}-{}",
            std::process::id(),
            now_millis()
        ));
        fs::create_dir_all(&base).unwrap();
        base
    }

    fn demo_job(id: &str, state: JobState) -> Job {
        Job {
            id: id.to_string(),
            package: "demo".to_string(),
            op: Op::Gc,
            state,
            phase: String::new(),
            percent: 0,
            bytes: 0,
            started: 1,
            updated: 2,
            error: None,
        }
    }

    fn config_refused<T>(result: Result<T, StateError>) -> bool {
        matches!(result, Err(e) if e.kind == ErrorKind::Config)
    }

    // Op round trip through datums, all six kinds.
    #[test]
    fn op_datums_round_trip() {
        let ops = vec![
            Op::Add {
                package: "demo".to_string(),
                url: "https://example.org/a.git".to_string(),
                pin: None,
                fsck_allow: Vec::new(),
            },
            Op::Fetch {
                package: "demo".to_string(),
                url: "https://example.org/a.git".to_string(),
                fsck_allow: vec!["badDate".to_string()],
            },
            Op::Verify { full: true },
            Op::Gc,
            Op::BackupPush {
                package: "demo".to_string(),
                allow_large: false,
            },
            Op::Restore {
                package: "demo".to_string(),
            },
        ];
        for op in ops {
            assert_eq!(datum_to_op(&op_to_datum(&op)).unwrap(), op);
        }
    }

    // Hostile job files are refused with kind 'config.
    #[test]
    fn hostile_job_datums_are_refused() {
        let bad_name = read_datum(r#"(job "x" "Bad!" (gc) queued "" 0 0 1 2 #f)"#).unwrap();
        assert!(config_refused(datum_to_job(&bad_name)));
        let bad_url = read_datum(
            r#"(job "x" "demo" (add "demo" "ext::sh -c true" #f ()) queued "" 0 0 1 2 #f)"#,
        )
        .unwrap();
        assert!(config_refused(datum_to_job(&bad_url)));
        let bogus = read_datum("(bogus)").unwrap();
        assert!(config_refused(datum_to_job(&bogus)));
    }

    // Queue round trip plus resume semantics, no processes.
    #[test]
    fn queue_resume_requeues_interrupted_work() {
        let root = temp_state_dir("resume");
        let state = root.join("state");
        fs::create_dir_all(&state).unwrap();
        job_write(&state, "job-1", &demo_job("job-1", JobState::Done)).unwrap();
        job_write(&state, "job-2", &demo_job("job-2", JobState::Running)).unwrap();
        job_write(&state, "job-3", &demo_job("job-3", JobState::Queued)).unwrap();
        queue_write(
            &state,
            &[
                "job-1".to_string(),
                "job-2".to_string(),
                "job-3".to_string(),
            ],
        )
        .unwrap();
        assert_eq!(job_status(&state, "job-2").unwrap().state, JobState::Interrupted);
        assert_eq!(job_read(&state, "job-2").unwrap().state, JobState::Running);
        let resumed: Vec<String> = queue_resume(&state)
            .unwrap()
            .into_iter()
            .map(|j| j.id)
            .collect();
        assert_eq!(resumed, vec!["job-2".to_string(), "job-3".to_string()]);
        assert_eq!(job_read(&state, "job-2").unwrap().state, JobState::Queued);
        assert_eq!(job_read(&state, "job-1").unwrap().state, JobState::Done);
        assert!(!job_cancel(&state, "job-1").unwrap().accepted);
        fs::remove_dir_all(root).unwrap();
    }

    // Cancel on a live holder is accepted; rendezvous by condvar.
    #[test]
    fn cancel_on_live_holder_is_accepted() {
        let root = temp_state_dir("cancel");
        let state = root.join("state");
        fs::create_dir_all(&state).unwrap();
        let id = "job-held";
        job_write(&state, id, &demo_job(id, JobState::Running)).unwrap();
        let acquired = Arc::new((Mutex::new(false), Condvar::new()));
        let release = Arc::new((Mutex::new(false), Condvar::new()));
        let lock_path = job_lock_path(&state, id);
        let acquired_holder = Arc::clone(&acquired);
        let release_holder = Arc::clone(&release);
        let holder = thread::spawn(move || {
            let file = OpenOptions::new()
                .read(true)
                .write(true)
                .create(true)
                .open(&lock_path)
                .unwrap();
            file.try_lock().unwrap();
            let (lock, cv) = &*acquired_holder;
            *lock.lock().unwrap() = true;
            cv.notify_all();
            let (lock, cv) = &*release_holder;
            let mut released = lock.lock().unwrap();
            while !*released {
                released = cv.wait(released).unwrap();
            }
        });
        let (lock, cv) = &*acquired;
        let mut ready = lock.lock().unwrap();
        while !*ready {
            ready = cv.wait(ready).unwrap();
        }
        drop(ready);
        assert!(job_cancel(&state, id).unwrap().accepted);
        let (lock, cv) = &*release;
        *lock.lock().unwrap() = true;
        cv.notify_all();
        holder.join().unwrap();
        fs::remove_dir_all(root).unwrap();
    }

    // Progress relay writes status fields.
    #[test]
    fn progress_sink_updates_the_record() {
        let root = temp_state_dir("relay");
        let state = root.join("state");
        fs::create_dir_all(&state).unwrap();
        let id = "job-relay";
        job_write(&state, id, &demo_job(id, JobState::Running)).unwrap();
        let sink = job_progress_sink(&state, id);
        sink(&fetch_progress("receiving", Some(45), Some(1024)));
        let back = job_read(&state, id).unwrap();
        assert_eq!(back.phase, "receiving");
        assert_eq!(back.percent, 45);
        assert_eq!(back.bytes, 1024);
        fs::remove_dir_all(root).unwrap();
    }
}
