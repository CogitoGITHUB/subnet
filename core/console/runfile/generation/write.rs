// One job: write through security, into declared targets only.
//
// This is the only place in the package that writes a document's content, and
// it writes one thing: the text of a planned send, into the target the
// document declared. Four things are refused before a byte moves, and each
// refusal names what the reader may do:
//   - a target that is not a declared one: the targets door already refused
//     an absolute path, a directory and a path that climbs out with "..".
//   - a target that is the document itself, which would cost the source.
//   - a target file that exists and that this document's store holds nothing
//     sent to it, so no run of this document ever wrote it. Replacing a file
//     nobody sent is how work is lost, and the way out is a human's: delete it
//     yourself, or point the target at a file of its own.
//   - a step that is a load. A load is written nowhere by definition.
//
// The security area (output-safe? and state-changing?) does not exist yet and
// is named in the README. These four refusals are this file's own door while
// that is true; when the area lands they are replaced by its answers, not added
// to. These four refusals are this file's own door while that is true; when
// the area lands they are replaced by its answers, not added to.
//
// A write is never a half-written file: the text goes to a .new file beside
// the target and is renamed over it in one step. A crash costs the new file
// and never the old one, and the rename leaves nothing behind.
//
// Narration and waits: the writer lock, the write itself and the store entry
// are all blocks on a disk that may be slow, full or gone, so each says what
// it is about to do and why before it blocks and again when it is through.
// The refusal reasons and the per-step reason come from the decision the plan
// already holds, so a send is never explained twice in two wordings.

use std::collections::{HashMap, HashSet};
use std::fmt;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::{Component, Path, PathBuf};

// What one send step did: the chunk, the file it went to, and what happened.
// Written means the file now holds the text; Skipped means the store matched
// the content hash and the file was left alone; NotSent means the step was
// a load, which is written nowhere.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SendOutcome {
    Written,
    Skipped,
    NotSent,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SendResult {
    pub chunk_name: String,
    pub target_path: PathBuf,
    pub outcome: SendOutcome,
}

impl SendResult {
    pub fn new(
        chunk_name: impl Into<String>,
        target_path: impl Into<PathBuf>,
        outcome: SendOutcome,
    ) -> Self {
        Self {
            chunk_name: chunk_name.into(),
            target_path: target_path.into(),
            outcome,
        }
    }
}

// send_wrote answers whether a result means a file was written.
pub fn send_wrote(result: &SendResult) -> bool {
    result.outcome == SendOutcome::Written
}

// The action a plan step carries out. Only Send writes anything.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StepAction {
    Send,
    Load,
}

// The decision the plan already made for a step. This file explains it, but
// never makes it a second time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Decision {
    pub sends: bool,
}

// One step of a plan, as much of it as this file reads.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlanStep {
    pub action: StepAction,
    pub chunk_name: String,
    pub target_path: PathBuf,
    pub decision: Decision,
    pub reason: String,
    pub text: String,
    pub hash: String,
}

fn plan_step_action(step: &PlanStep) -> StepAction {
    step.action
}

fn plan_step_chunk_name(step: &PlanStep) -> &str {
    &step.chunk_name
}

fn plan_step_target_path(step: &PlanStep) -> &Path {
    &step.target_path
}

fn decision_sends(decision: &Decision) -> bool {
    decision.sends
}

fn plan_step_reason(step: &PlanStep) -> &str {
    &step.reason
}

fn plan_step_text(step: &PlanStep) -> &str {
    &step.text
}

fn plan_step_hash(step: &PlanStep) -> &str {
    &step.hash
}

// What the store remembers about one target: the content hash that was sent
// there and the text it held.
#[derive(Clone, Debug)]
pub struct Sent {
    pub hash: String,
    pub text: String,
}

// The document's store of sends. It is keyed by the simplified target path so
// one target spelled two ways is still one entry.
#[derive(Clone, Debug, Default)]
pub struct Store {
    sends: HashMap<PathBuf, Sent>,
}

impl Store {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn sends(&self) -> &HashMap<PathBuf, Sent> {
        &self.sends
    }

    /// Records that this document already sent something to `target`, so a
    /// file that is there may be replaced.
    pub fn own(&mut self, target: impl Into<PathBuf>) {
        let target = simplify_path(&target.into());
        self.sends.entry(target).or_insert(Sent {
            hash: String::new(),
            text: String::new(),
        });
    }
}

// forget_sent drops every entry no planned chunk needs any more, so the store
// stays the size of the document instead of growing with every run.
fn forget_sent(store: &mut Store, hashes: &[String]) {
    let wanted: HashSet<&str> = hashes.iter().map(String::as_str).collect();
    store
        .sends
        .retain(|_, sent| wanted.contains(sent.hash.as_str()));
}

// store_owns_target says whether this document's store holds something that
// was sent to the target.
fn store_owns_target(store: &Store, target: &Path) -> bool {
    store.sends.contains_key(&simplify_path(target))
}

// record_send leaves the store standing for what was written.
fn record_send(store: &mut Store, target: &Path, hash: &str, text: &str) {
    store.sends.insert(
        simplify_path(target),
        Sent {
            hash: hash.to_string(),
            text: text.to_string(),
        },
    );
}

// The kind of failure a raise names. Only writing raises here.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ErrorKind {
    Write,
}

#[derive(Debug)]
pub enum WriteError {
    Io(io::Error),
    Raised {
        kind: ErrorKind,
        file: String,
        message: String,
    },
}

impl From<io::Error> for WriteError {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

impl fmt::Display for WriteError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(error) => write!(formatter, "{error}"),
            Self::Raised {
                kind,
                file,
                message,
            } => write!(formatter, "{kind:?} in {file}: {message}"),
        }
    }
}

impl std::error::Error for WriteError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(error) => Some(error),
            Self::Raised { .. } => None,
        }
    }
}

// raise_err builds the error a refusal answers with. In Rust the raise is a
// Result, so the caller decides where it stops.
fn raise_err(kind: ErrorKind, file: &str, message: String) -> WriteError {
    WriteError::Raised {
        kind,
        file: file.to_string(),
        message,
    }
}

// send_plans carries out a plan and answers what happened, one result per
// step. It also forgets the store entries no planned chunk needs any more, so
// the store stays the size of the document instead of growing with every run.
pub fn send_plans(
    document_path: &Path,
    steps: &[PlanStep],
    store: &mut Store,
) -> Result<Vec<SendResult>, WriteError> {
    with_wait(
        "opening the writer lock directory",
        "so two runs cannot write one target at once; the locks live in the run's state directory, not beside a document",
        || ensure_dir(&lock_directory()),
    )?;

    let mut results = Vec::with_capacity(steps.len());
    for step in steps {
        results.push(send_plan(document_path, step, &mut *store)?);
    }

    let hashes: Vec<String> = steps
        .iter()
        .filter(|step| send_step(step))
        .map(|step| plan_step_hash(step).to_string())
        .collect();
    forget_sent(store, &hashes);

    say_note(
        "the run",
        &format!(
            "{} file(s) written, {} skipped as unchanged, {} loaded in place",
            results.iter().filter(|result| send_wrote(result)).count(),
            results.iter().filter(|result| send_skipped(result)).count(),
            results.iter().filter(|result| send_loaded(result)).count()
        ),
    );

    Ok(results)
}

// send_plan carries out one step. A load is answered and not written. A step
// the store already matched is answered as skipped and not written either: the
// plan made that decision by comparing the content hash, and this file does
// not second-guess it by writing anyway. A send that was not skipped takes the
// writer lock for its target, says why it is writing, and leaves the store
// standing for what it wrote.
fn send_plan(
    document_path: &Path,
    step: &PlanStep,
    store: &mut Store,
) -> Result<SendResult, WriteError> {
    if !send_step(step) {
        return Ok(SendResult::new(
            plan_step_chunk_name(step),
            plan_step_target_path(step),
            SendOutcome::NotSent,
        ));
    }

    if !decision_sends(&step.decision) {
        return Ok(SendResult::new(
            plan_step_chunk_name(step),
            plan_step_target_path(step),
            SendOutcome::Skipped,
        ));
    }

    let target = target_path_of(document_path, plan_step_target_path(step));
    require_replaceable(&target, document_path, store)?;

    with_lock(&lock_path(&target), || {
        say_step(
            &format!(
                "sending the chunk {} → {}",
                plan_step_chunk_name(step),
                target.display()
            ),
            plan_step_reason(step),
        );
        write_file_at(&target, plan_step_text(step))?;
        record_send(store, &target, plan_step_hash(step), plan_step_text(step));
        Ok(SendResult::new(
            plan_step_chunk_name(step),
            target.clone(),
            SendOutcome::Written,
        ))
    })
}

// send_step says a step writes something. The plan already decided this; a
// load is not refused here, it is answered.
fn send_step(step: &PlanStep) -> bool {
    plan_step_action(step) == StepAction::Send
}

// send_skipped says a step was left alone because the store already held the
// same hash for its target.
fn send_skipped(result: &SendResult) -> bool {
    result.outcome == SendOutcome::Skipped
}

// send_loaded says a step was not sent at all: the chunk loads in place, so no
// target was written.
fn send_loaded(result: &SendResult) -> bool {
    result.outcome == SendOutcome::NotSent
}

// require_replaceable is the door in front of every write. It refuses the two
// cases where writing would cost something: the document itself, and a file
// this document's store holds nothing sent to.
fn require_replaceable(
    target: &Path,
    document_path: &Path,
    store: &Store,
) -> Result<(), WriteError> {
    if same_file(target, document_path) {
        return Err(raise_err(
            ErrorKind::Write,
            "write.rs",
            format!(
                "{} is the document itself; writing it would cost the source, so no into: line may name the document",
                target.display()
            ),
        ));
    }

    if !target.exists() {
        return Ok(());
    }

    if store_owns_target(store, target) {
        return Ok(());
    }

    Err(raise_err(
        ErrorKind::Write,
        "write.rs",
        format!(
            "{} exists and nothing this document sent is recorded for it; delete it yourself, or point the into: line at a file of its own",
            target.display()
        ),
    ))
}

// same_file compares the two paths as they are written, once simplified. It is
// not a device-inode test and does not pretend to be: it catches the target
// that names the document, which is the case that costs the source.
fn same_file(target: &Path, document_path: &Path) -> bool {
    simplify_path(target) == simplify_path(document_path)
}

// target_path_of resolves a declared target against the document's own
// directory. The targets door already refused anything that may not be
// written, so this only joins the two paths and simplifies them: one target
// spelled two ways is one file and must take one lock.
fn target_path_of(document_path: &Path, written: &Path) -> PathBuf {
    let here = path_only(document_path).unwrap_or_else(|| Path::new("."));
    simplify_path(&here.join(written))
}

/// The file a written target means, resolved against the document's folder.
///
/// It is the same answer the writer itself uses, so a caller that prepares the
/// store and the writer that reads it never disagree about the path.
pub fn resolved_target(document_path: &Path, written: &Path) -> PathBuf {
    target_path_of(document_path, written)
}

// lock_path is where the one-writer lock for a target lives: in the run's state
// directory, named by the hash of the path. A lock file is a file this run
// writes and the document never declared, so it stays out of the document's own
// directory.
fn lock_path(target: &Path) -> PathBuf {
    lock_directory().join(text_hash(&target.to_string_lossy()))
}

// The one directory this package keeps its locks in, inside the run's state
// directory and outside the document's own files.
fn lock_directory() -> PathBuf {
    runfile_state_dir().join("generation-locks")
}

// The run's state directory. Locks live here rather than beside a document.
fn runfile_state_dir() -> PathBuf {
    if let Some(directory) = std::env::var_os("RUNFILE_STATE_DIR") {
        return PathBuf::from(directory);
    }
    if let Some(directory) = std::env::var_os("XDG_STATE_HOME") {
        return PathBuf::from(directory).join("runfile");
    }
    if let Some(home) = std::env::var_os("HOME") {
        return PathBuf::from(home)
            .join(".local")
            .join("state")
            .join("runfile");
    }
    std::env::temp_dir().join("runfile")
}

// write_file_at puts text in a file without ever leaving a half-written one:
// the text goes to a .new file beside the target and is renamed over it in one
// step. The .new file is the only other path this run writes, it sits beside a
// declared target, and the rename leaves nothing behind.
//
// The directory a target implies is created if it is missing, because a target
// that names a file under a directory means that directory is part of what was
// declared.
fn write_file_at(target: &Path, text: &str) -> Result<(), WriteError> {
    let beside = beside_target(target);
    ensure_dir(path_only(target).unwrap_or_else(|| Path::new(".")))?;

    with_wait(
        &format!("writing {}", target.display()),
        "the text goes to a .new file beside it and is renamed over it in one step, so a crash costs the new file, never the old one",
        || -> Result<(), WriteError> {
            {
                let mut out = File::create(&beside)?;
                out.write_all(text.as_bytes())?;
                out.flush()?;
            }
            fs::rename(&beside, target)?;
            Ok(())
        },
    )
}

// The temporary path a write lands on first: a .new file beside the target, so
// the rename that follows is one step on one filesystem.
fn beside_target(target: &Path) -> PathBuf {
    let directory = path_only(target).unwrap_or_else(|| Path::new("."));
    let name = target
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| "target".to_string());
    directory.join(format!("{name}.new"))
}

// The directory part of a path, or nothing when the path has no directory.
fn path_only(path: &Path) -> Option<&Path> {
    match path.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => Some(parent),
        _ => None,
    }
}

// ensure_dir creates a directory and every missing parent.
fn ensure_dir(path: &Path) -> io::Result<()> {
    fs::create_dir_all(path)
}

// simplify_path is the lexical simplification same_file and store keys use. It
// removes ".", cancels "name/..", and keeps ".." only where there is nothing
// left to cancel.
fn simplify_path(path: &Path) -> PathBuf {
    let mut simplified = PathBuf::new();

    for component in path.components() {
        match component {
            Component::Prefix(prefix) => simplified.push(prefix.as_os_str()),
            Component::RootDir => simplified.push(component.as_os_str()),
            Component::CurDir => {}
            Component::ParentDir => {
                let can_pop = matches!(simplified.components().last(), Some(Component::Normal(_)));
                if can_pop {
                    simplified.pop();
                } else if !simplified.has_root() {
                    simplified.push("..");
                }
            }
            Component::Normal(part) => simplified.push(part),
        }
    }

    if simplified.as_os_str().is_empty() {
        PathBuf::from(".")
    } else {
        simplified
    }
}

// text_hash names a target's lock file. It is a small deterministic hash, not a
// content hash: the store keeps the content hash the plan already computed.
fn text_hash(text: &str) -> String {
    // FNV-1a, 64-bit.
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in text.as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    format!("{hash:016x}")
}

// with_lock takes the one-writer lock for a target, runs the body, and releases
// it even if the body fails.
fn with_lock<T, F>(lock_path: &Path, body: F) -> Result<T, WriteError>
where
    F: FnOnce() -> Result<T, WriteError>,
{
    if let Some(parent) = lock_path.parent() {
        ensure_dir(parent)?;
    }

    let file = OpenOptions::new()
        .create(true)
        .read(true)
        .write(true)
        .open(lock_path)?;
    file.lock()?;
    let guard = FileLockGuard { file: &file };

    let result = body();
    drop(guard);
    result
}

struct FileLockGuard<'a> {
    file: &'a File,
}

impl Drop for FileLockGuard<'_> {
    fn drop(&mut self) {
        let _ = self.file.unlock();
    }
}

// with_wait says what is about to block and why, runs it, and says when it is
// through.
fn with_wait<T, F>(what: &str, why: &str, body: F) -> T
where
    F: FnOnce() -> T,
{
    say_wait(what, why);
    let result = body();
    say_wait_done(what);
    result
}

fn say_note(what: &str, message: &str) {
    eprintln!("note: {what}: {message}");
}

fn say_step(what: &str, why: &str) {
    eprintln!("step: {what} ({why})");
}

fn say_wait(what: &str, why: &str) {
    eprintln!("wait: {what}: {why}");
}

fn say_wait_done(what: &str) {
    eprintln!("done: {what}");
}
