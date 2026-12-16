//! closure-lock.rs -- the one lock that spans a whole install closure
//! (G-02, D-038: "a lock over the whole closure rather than one
//! package").
//!
//! There is ONE lock mechanism in this tree and this module does not
//! add a second: it is `call_with_vault_lock` (a process-local
//! semaphore, an OS file lock, and an owner record beside them),
//! attempted ONCE and never waited on. What this module adds is the
//! SCOPE and the refusal's own wording, because using the vault lock
//! directly for an install was wrong in two ways:
//!
//!   1. The scope was the wrong unit. `call_with_vault_lock` puts its
//!      lock at the SIBLING named `vault.lock` of the root it is handed,
//!      so handing it the state dir put one lock file in the state
//!      dir's PARENT: every state dir under one parent shared it, so two
//!      unrelated install roots refused each other, and the file that
//!      ruled an install was not inside the install root at all. A
//!      closure is per install root, so [`closure_lock_file`] hands the
//!      mechanism a marker one level BELOW the install root and the
//!      lock file lands inside the root and only there.
//!   2. The refusal said "vault busy" with a "vault" field. For an
//!      install that is a name that lies, and a refusal whose wording
//!      does not match the thing refused teaches the reader to guess.
//!      So the busy signal is translated here, once, at this boundary,
//!      into an install refusal that still names the holder exactly as
//!      the vault lock renders it.
//!
//! WHAT IS INSIDE one closure, and why it is all of it (G-02): the
//! empty vault init, the specs scan and its per-package vault
//! preflight, the lockfile comparison, the per-package prefix dirs, the
//! resolve and derive, every package's journalled steps in resolve
//! order, and the manifest upsert. Those are one closure because two
//! applies that share them are two writes into one store, one prefix
//! and one journal, and the second must be refused BEFORE it has
//! changed anything rather than halfway through a package. The lock is
//! taken outside all of them, so the refusal lands on a machine this
//! run has not touched.
//!
//! WHAT IS DELIBERATELY NOT inside, and why:
//!   - journal queries and status reads. They never write, and a reader
//!     that had to take the writer's lock would be useless exactly when
//!     it is most wanted: while an install runs.
//!   - a dry run. The dry apply and the dry branch of the real apply
//!     render plans and change nothing (D-040), so there is nothing to
//!     interleave with and nothing to protect.
//!   - the vault's own git writes. Those are git's business under its
//!     own lock, keyed on the vault root. Applying state only preflights
//!     that the pin already resolves there, and the plan's own fetch
//!     action is filtered out because the vault holds the pin.
//!   - another install root. Two install roots side by side are two
//!     closures and neither refuses the other, which is the whole point
//!     of [`closure_lock_file`].
//!
//! REFUSAL, NOT A HANG (D-041). The mechanism is try-only, so the
//! attempt either wins or fails at once and nothing here ever waits on
//! another apply. The attempt is narrated by the caller's wait before
//! it is made, so a refusal is never silent.

use std::collections::HashSet;
use std::fmt;
use std::fs::{self, OpenOptions};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

/// The words the refusal uses for the scope it refused. One string, one
/// place, so the refusal and this module's header cannot drift apart.
const CLOSURE_SCOPE_TEXT: &str = concat!(
    "the whole apply: vault init, specs scan, prefix dirs, resolve, ",
    "every package's journalled steps, and the manifest write",
);

/// install-root -> path, the marker root handed to the mechanism.
///
/// `call_with_vault_lock` places its lock at the sibling named
/// `vault.lock` of the root it is given, so a root one level below the
/// install root puts the lock file AND the owner record inside the
/// install root. The marker itself is never created and never read: it
/// exists only to place the two files, and naming it after the thing it
/// protects keeps the reader's question ("what is this file for?")
/// answerable from the path alone.
pub fn closure_lock_file(install_root: impl AsRef<Path>) -> PathBuf {
    install_root.as_ref().join("install-closure")
}

/// The install root must exist before the owner record can be written
/// inside it. D-041: it says so first, because a directory creation is
/// a filesystem wait like any other.
fn ensure_install_root(install_root: &Path) -> io::Result<()> {
    wait_for(
        "closure-lock",
        "install-root",
        "the lock file and the holder record live inside the install root, so it must exist first",
        &format!("create {}", install_root.display()),
        || fs::create_dir_all(install_root),
    )
}

/// Narrate a wait before making it: who waits, on what, why, and how
/// the wait is made. A wait that is never narrated is a wait the user
/// cannot tell from a hang.
fn wait_for<T>(who: &str, what: &str, why: &str, how: &str, thunk: impl FnOnce() -> T) -> T {
    eprintln!("{who}: waiting on {what}: {why} ({how})");
    thunk()
}

/// Is this the lock mechanism's busy refusal?
///
/// Matched on the kind AND on the refusal's own text, because the `who`
/// symbol never reaches the error struct -- it is only rendered into
/// the message -- and the text is what the mechanism promised to say.
/// That text is the coupling, so it is written down here: change the
/// wording THERE and this must change with it, or a busy closure
/// silently stops being translated and the install refusal a reader was
/// told to expect never arrives.
///
/// Any other kind of config error raised under the thunk passes
/// straight through untouched: install must not swallow a refusal it
/// did not cause.
fn lock_busy(e: &StateError) -> bool {
    config_error(e) && e.message.contains("vault busy")
}

fn config_error(e: &StateError) -> bool {
    e.kind == ErrorKind::Config
}

/// The install refusal for a closure that is already held.
///
/// The holder field is COPIED verbatim out of the mechanism's refusal,
/// so the holder id, its note and its start time read exactly as they do
/// for a vault write; only the noun changes. The hint is the next step:
/// this one changed nothing, so the answer is to wait for the named
/// apply and run again, never to force the lock.
fn raise_closure_busy(install_root: &Path, id: &str, e: &StateError) -> StateError {
    let holder = e
        .field("holder")
        .unwrap_or("unknown (no owner record; live foreign holder?)")
        .to_string();
    StateError {
        kind: ErrorKind::Config,
        who: "call-with-closure-lock".to_string(),
        message: "install closure busy".to_string(),
        fields: vec![
            ("closure".to_string(), install_root.display().to_string()),
            ("waiting for".to_string(), id.to_string()),
            ("holder".to_string(), holder),
            ("scope".to_string(), CLOSURE_SCOPE_TEXT.to_string()),
        ],
        hint: Some(
            concat!(
                "let the named apply finish, then run this one; ",
                "nothing in this one has changed"
            )
            .to_string(),
        ),
    }
}

/// The closure held for the whole of `thunk`. Nothing here waits: the
/// mechanism is try-only, so a busy closure is a refusal at once.
///
/// `on_stale_holder` is the mechanism's own crash callback, passed
/// straight through: a holder that died leaves a stale owner record,
/// and the next acquisition succeeds while reporting who died.
pub fn call_with_closure_lock<T>(
    install_root: impl AsRef<Path>,
    id: &str,
    note: &str,
    thunk: impl FnOnce() -> T,
    on_stale_holder: Option<&dyn Fn(&Holder)>,
) -> Result<T, StateError> {
    let install_root = install_root.as_ref();
    ensure_install_root(install_root).map_err(|e| {
        StateError::other(
            "closure-lock",
            format!("cannot create {}: {e}", install_root.display()),
        )
    })?;

    match call_with_vault_lock(
        &closure_lock_file(install_root),
        id,
        note,
        thunk,
        on_stale_holder,
    ) {
        Err(e) if lock_busy(&e) => Err(raise_closure_busy(install_root, id, &e)),
        other => other,
    }
}

// ---------------------------------------------------------------------
// The lock mechanism
//
// One process-local semaphore, one OS file lock, and one owner record
// beside them. The attempt is try-only: it wins or refuses at once,
// and nothing here ever waits on another apply.
// ---------------------------------------------------------------------

/// Who holds a lock: the id and note it was taken with, and when it
/// started. Rendered the same way for a vault write and an install.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Holder {
    pub id: String,
    pub note: String,
    pub started: String,
}

impl fmt::Display for Holder {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} ({}) since {}", self.id, self.note, self.started)
    }
}

/// The kind of a state error. Only config refusals are candidates for
/// the busy translation; everything else passes through untouched.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErrorKind {
    Config,
    Other,
}

/// A refusal raised by this tree: a kind, the function that raised it,
/// a message, the fields rendered beside it, and an optional hint.
#[derive(Debug, Clone)]
pub struct StateError {
    pub kind: ErrorKind,
    pub who: String,
    pub message: String,
    pub fields: Vec<(String, String)>,
    pub hint: Option<String>,
}

impl StateError {
    fn other(who: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            kind: ErrorKind::Other,
            who: who.into(),
            message: message.into(),
            fields: Vec::new(),
            hint: None,
        }
    }

    fn field(&self, name: &str) -> Option<&str> {
        self.fields
            .iter()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value.as_str())
    }
}

impl fmt::Display for StateError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.who, self.message)?;
        for (key, value) in &self.fields {
            write!(f, "\n  {key}: {value}")?;
        }
        if let Some(hint) = &self.hint {
            write!(f, "\n  hint: {hint}")?;
        }
        Ok(())
    }
}

impl std::error::Error for StateError {}

fn process_held() -> &'static Mutex<HashSet<PathBuf>> {
    static HELD: OnceLock<Mutex<HashSet<PathBuf>>> = OnceLock::new();
    HELD.get_or_init(|| Mutex::new(HashSet::new()))
}

fn owner_record_path(lock_path: &Path) -> PathBuf {
    let mut name = lock_path.as_os_str().to_owned();
    name.push(".owner");
    PathBuf::from(name)
}

fn call_with_vault_lock<T>(
    marker_root: &Path,
    id: &str,
    note: &str,
    thunk: impl FnOnce() -> T,
    on_stale_holder: Option<&dyn Fn(&Holder)>,
) -> Result<T, StateError> {
    let lock_path = marker_root
        .parent()
        .unwrap_or_else(|| Path::new("."))
        .join("vault.lock");
    let owner_path = owner_record_path(&lock_path);

    // The process-local semaphore is tried, never waited on: a path
    // this process already holds is busy at once.
    {
        let mut held = process_held().lock().unwrap_or_else(|e| e.into_inner());
        if held.contains(&lock_path) {
            return Err(vault_busy(&owner_path));
        }
        held.insert(lock_path.clone());
    }

    let result = acquire_and_run(&lock_path, &owner_path, id, note, thunk, on_stale_holder);

    process_held()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .remove(&lock_path);

    result
}

fn acquire_and_run<T>(
    lock_path: &Path,
    owner_path: &Path,
    id: &str,
    note: &str,
    thunk: impl FnOnce() -> T,
    on_stale_holder: Option<&dyn Fn(&Holder)>,
) -> Result<T, StateError> {
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .open(lock_path)
        .map_err(|e| {
            StateError::other(
                "vault-lock",
                format!("cannot open {}: {e}", lock_path.display()),
            )
        })?;

    match file.try_lock() {
        Ok(()) => {}
        Err(std::fs::TryLockError::WouldBlock) => return Err(vault_busy(owner_path)),
        Err(std::fs::TryLockError::Error(e)) => {
            return Err(StateError::other(
                "vault-lock",
                format!("cannot lock {}: {e}", lock_path.display()),
            ))
        }
    }

    // The file lock is ours. An owner record that is still there was
    // left by a holder that died: the OS released its lock, not its
    // record. Report who died, then take the record over.
    if let Some(stale) = read_owner(owner_path) {
        if let Some(callback) = on_stale_holder {
            callback(&stale);
        }
    }

    write_owner(owner_path, id, note)?;
    let value = thunk();
    let _ = fs::remove_file(owner_path);
    let _ = file.unlock();
    Ok(value)
}

fn vault_busy(owner_path: &Path) -> StateError {
    let holder = read_owner(owner_path)
        .map(|holder| holder.to_string())
        .unwrap_or_else(|| "unknown (no owner record; live foreign holder?)".to_string());
    StateError {
        kind: ErrorKind::Config,
        who: "vault-lock".to_string(),
        message: "vault busy".to_string(),
        fields: vec![("holder".to_string(), holder)],
        hint: None,
    }
}

fn read_owner(owner_path: &Path) -> Option<Holder> {
    let text = fs::read_to_string(owner_path).ok()?;
    let mut id = None;
    let mut note = None;
    let mut started = None;
    for line in text.lines() {
        if let Some(value) = line.strip_prefix("id: ") {
            id = Some(value.to_string());
        } else if let Some(value) = line.strip_prefix("note: ") {
            note = Some(value.to_string());
        } else if let Some(value) = line.strip_prefix("started: ") {
            started = Some(value.to_string());
        }
    }
    Some(Holder {
        id: id?,
        note: note.unwrap_or_default(),
        started: started.unwrap_or_default(),
    })
}

fn write_owner(owner_path: &Path, id: &str, note: &str) -> Result<(), StateError> {
    let text = format!("id: {id}\nnote: {note}\nstarted: {}\n", now_stamp());
    fs::write(owner_path, text).map_err(|e| {
        StateError::other(
            "vault-lock",
            format!("cannot write {}: {e}", owner_path.display()),
        )
    })
}

fn now_stamp() -> String {
    match SystemTime::now().duration_since(UNIX_EPOCH) {
        Ok(elapsed) => elapsed.as_secs().to_string(),
        Err(_) => "unknown".to_string(),
    }
}

impl From<StateError> for crate::errors::error_type::ExnFailState {
    fn from(error: StateError) -> Self {
        use crate::errors::error_type::{ExnFailState, StateKind};
        let kind = match error.kind {
            ErrorKind::Config => StateKind::Config,
            ErrorKind::Other => StateKind::Internal,
        };
        let message = error.to_string();
        ExnFailState::new(message, kind, error.fields.clone(), error.hint.clone(), Some(Box::new(error)))
    }
}
