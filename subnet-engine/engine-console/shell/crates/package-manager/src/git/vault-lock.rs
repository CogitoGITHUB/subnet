//! vault-lock.rs -- try-only locks: a process-local mutex plus a file lock.
//!
//! File locks belong to the PROCESS (a same-process re-acquire can silently
//! succeed), so a process-local mutex provides the real same-process
//! exclusion while the file lock excludes other processes. Both are attempted
//! ONCE, never waited on: contention fails at once naming the holder (D-015).
//! Timestamps are data, never decisions.

use std::collections::HashMap;
use std::fmt;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, TryLockError};
use std::time::{SystemTime, UNIX_EPOCH};

// ---------------------------------------------------------------------------
// State (process-local exclusion table)

/// Who claims the lock.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Holder {
    /// who claims the lock (job id or "interactive")
    pub id: String,
    /// what it is doing (package op)
    pub note: String,
    /// seconds, data for reports, never decisions
    pub started: i64,
}

struct Entry {
    /// process-local exclusion, try-only
    sema: Arc<Mutex<()>>,
    /// current holder record, informational
    held: Mutex<Option<Holder>>,
}

impl Entry {
    fn new() -> Entry {
        Entry {
            sema: Arc::new(Mutex::new(())),
            held: Mutex::new(None),
        }
    }
}

static TABLE: OnceLock<Mutex<HashMap<PathBuf, Arc<Entry>>>> = OnceLock::new();

/// The process-wide exclusion table, keyed by lock path.
fn table() -> &'static Mutex<HashMap<PathBuf, Arc<Entry>>> {
    TABLE.get_or_init(|| Mutex::new(HashMap::new()))
}

/// Lock a mutex, recovering from poisoning: a poison only means an earlier
/// panic elsewhere, and the records guarded here are plain data.
fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// path -> entry, creating the process-local record on first use
fn table_entry(lock_path: &Path) -> Arc<Entry> {
    let mut table = lock(table());
    Arc::clone(
        table
            .entry(lock_path.to_path_buf())
            .or_insert_with(|| Arc::new(Entry::new())),
    )
}

/// path -> path, sibling lock file (never inside the bare repo itself)
fn vault_lock_path(vault_root: &Path) -> PathBuf {
    match vault_root.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent.join("vault.lock"),
        Some(_) => PathBuf::from("vault.lock"),
        None => PathBuf::from("/vault.lock"),
    }
}

/// path -> path, informational owner record beside the lock
fn vault_owner_path(vault_root: &Path) -> PathBuf {
    let mut name = vault_lock_path(vault_root).into_os_string();
    name.push(".owner");
    PathBuf::from(name)
}

// ---------------------------------------------------------------------------
// Owner record (informational; liveness is the lock itself)

/// Atomic write of the holder record: a staging file beside the record is
/// filled and then renamed over it, so a reader sees either the old record
/// or the new one, never a half-written one.
fn write_owner_file(vault_root: &Path, id: &str, note: &str) -> io::Result<()> {
    let owner_path = vault_owner_path(vault_root);
    let mut staging_name = owner_path.clone().into_os_string();
    staging_name.push(".tmp");
    let owner_staging = PathBuf::from(staging_name);
    let record = format!(
        "#s(holder {} {} {})",
        rkt_quote(id),
        rkt_quote(note),
        current_seconds()
    );
    {
        let mut out = File::create(&owner_staging)?;
        out.write_all(record.as_bytes())?;
        out.flush()?;
    }
    fs::rename(&owner_staging, &owner_path)
}

/// Read the owner record. Never fails: a missing or torn record reads as
/// absent.
fn read_owner_file(vault_root: &Path) -> Option<Holder> {
    let text = fs::read_to_string(vault_owner_path(vault_root)).ok()?;
    parse_owner_record(&text)
}

/// Best effort removal (absence is fine).
fn remove_owner_file(vault_root: &Path) {
    let _ = fs::remove_file(vault_owner_path(vault_root));
}

// The owner record keeps the original printed form of the prefab holder
// struct, `#s(holder "id" "note" 123)`, so a torn record simply fails to
// parse and reads as absent.

fn parse_owner_record(text: &str) -> Option<Holder> {
    let mut rest = text;
    take_prefix(&mut rest, "#s(holder")?;
    skip_ws(&mut rest);
    let id = read_rkt_string(&mut rest)?;
    skip_ws(&mut rest);
    let note = read_rkt_string(&mut rest)?;
    skip_ws(&mut rest);
    let started = read_integer(&mut rest)?;
    skip_ws(&mut rest);
    take_prefix(&mut rest, ")")?;
    Some(Holder { id, note, started })
}

fn take_prefix<'a>(text: &mut &'a str, prefix: &str) -> Option<()> {
    let current = *text;
    let rest = current.strip_prefix(prefix)?;
    *text = rest;
    Some(())
}

fn skip_ws(text: &mut &str) {
    let current = *text;
    *text = current.trim_start();
}

fn read_rkt_string(text: &mut &str) -> Option<String> {
    let current = *text;
    let rest = current.strip_prefix('"')?;
    let mut value = String::new();
    let mut chars = rest.char_indices();
    while let Some((index, ch)) = chars.next() {
        match ch {
            '"' => {
                *text = &rest[index + 1..];
                return Some(value);
            }
            '\\' => {
                let (_, escaped) = chars.next()?;
                value.push(match escaped {
                    'n' => '\n',
                    't' => '\t',
                    'r' => '\r',
                    other => other,
                });
            }
            _ => value.push(ch),
        }
    }
    None
}

fn read_integer(text: &mut &str) -> Option<i64> {
    let current = *text;
    let end = current
        .find(|ch: char| !(ch.is_ascii_digit() || ch == '-'))
        .unwrap_or(current.len());
    if end == 0 {
        return None;
    }
    let value = current[..end].parse().ok()?;
    *text = &current[end..];
    Some(value)
}

fn rkt_quote(text: &str) -> String {
    let mut quoted = String::with_capacity(text.len() + 2);
    quoted.push('"');
    for ch in text.chars() {
        match ch {
            '"' => quoted.push_str("\\\""),
            '\\' => quoted.push_str("\\\\"),
            '\n' => quoted.push_str("\\n"),
            '\t' => quoted.push_str("\\t"),
            '\r' => quoted.push_str("\\r"),
            other => quoted.push(other),
        }
    }
    quoted.push('"');
    quoted
}

fn current_seconds() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_secs() as i64)
        .unwrap_or(0)
}

// ---------------------------------------------------------------------------
// Errors

/// A state error of kind `config`, raised when the vault is busy.
///
/// The counterpart of the original `raise-state-error 'config ...`: the kind,
/// the function that raised it, a message and named fields.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConfigError {
    pub kind: &'static str,
    pub function: &'static str,
    pub message: String,
    pub fields: Vec<(&'static str, String)>,
}

impl fmt::Display for ConfigError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.message)?;
        if !self.fields.is_empty() {
            write!(f, " (")?;
            for (index, (name, value)) in self.fields.iter().enumerate() {
                if index > 0 {
                    write!(f, ", ")?;
                }
                write!(f, "{name}: {value}")?;
            }
            write!(f, ")")?;
        }
        Ok(())
    }
}

impl std::error::Error for ConfigError {}

/// What taking the vault lock can fail with.
#[derive(Debug)]
pub enum VaultLockError {
    /// The vault is held; the error names the holder (kind `config`).
    Busy(ConfigError),
    /// A filesystem failure while taking or recording the lock.
    Io(io::Error),
}

impl fmt::Display for VaultLockError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            VaultLockError::Busy(error) => error.fmt(f),
            VaultLockError::Io(error) => error.fmt(f),
        }
    }
}

impl std::error::Error for VaultLockError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            VaultLockError::Busy(error) => Some(error),
            VaultLockError::Io(error) => Some(error),
        }
    }
}

impl From<io::Error> for VaultLockError {
    fn from(error: io::Error) -> VaultLockError {
        VaultLockError::Io(error)
    }
}

/// Build the busy error, naming the holder when one is known.
fn raise_busy(vault_root: &Path, held: Option<&Holder>) -> ConfigError {
    ConfigError {
        kind: "config",
        function: "call-with-vault-lock",
        message: "vault busy".to_string(),
        fields: vec![
            ("vault", vault_root.display().to_string()),
            (
                "holder",
                match held {
                    Some(holder) => format!(
                        "{} ({}, started {})",
                        holder.id, holder.note, holder.started
                    ),
                    None => "unknown (no owner record; live foreign holder?)".to_string(),
                },
            ),
        ],
    }
}

// ---------------------------------------------------------------------------
// Try-only acquisition

/// Releases everything the acquisition took when it goes out of scope, on
/// success and on failure alike (the original's `dynamic-wind` after thunk):
/// clears the holder record, removes the owner file and frees the
/// process-local mutex.
struct ReleaseOnDrop<'a> {
    entry: Arc<Entry>,
    vault_root: PathBuf,
    _sema: MutexGuard<'a, ()>,
}

impl Drop for ReleaseOnDrop<'_> {
    fn drop(&mut self) {
        *lock(&self.entry.held) = None;
        remove_owner_file(&self.vault_root);
    }
}

/// `call_with_vault_lock(vault_root, id, note, thunk[, on_stale_holder])`.
///
/// Try once, fail naming the holder. `on_stale_holder` is fired with the
/// displaced record when a foreign owner record predates this acquisition
/// (the previous holder died; file locks self-heal on death, so acquisition
/// succeeds and reports).
pub fn call_with_vault_lock<R>(
    vault_root: &Path,
    id: &str,
    note: &str,
    thunk: impl FnOnce() -> R,
    on_stale_holder: Option<&mut dyn FnMut(&Holder)>,
) -> Result<R, VaultLockError> {
    let entry = table_entry(&vault_lock_path(vault_root));
    let sema = Arc::clone(&entry.sema);
    let sema_guard = match sema.try_lock() {
        Ok(guard) => guard,
        Err(TryLockError::Poisoned(poisoned)) => poisoned.into_inner(),
        Err(TryLockError::WouldBlock) => {
            let held = lock(&entry.held).clone();
            return Err(VaultLockError::Busy(raise_busy(
                vault_root,
                held.as_ref(),
            )));
        }
    };
    // The holder record is published before the file lock is tried, so a
    // same-process contender always names this holder.
    *lock(&entry.held) = Some(Holder {
        id: id.to_string(),
        note: note.to_string(),
        started: current_seconds(),
    });
    let _release = ReleaseOnDrop {
        entry: Arc::clone(&entry),
        vault_root: vault_root.to_path_buf(),
        _sema: sema_guard,
    };

    let lock_file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .open(vault_lock_path(vault_root))?;
    // Attempted once, never waited on; the lock lives as long as the file.
    if lock_file.try_lock().is_err() {
        return Err(VaultLockError::Busy(raise_busy(
            vault_root,
            read_owner_file(vault_root).as_ref(),
        )));
    }

    if let Some(previous) = read_owner_file(vault_root) {
        if previous.id.as_str() != id {
            if let Some(callback) = on_stale_holder {
                callback(&previous);
            }
        }
    }
    write_owner_file(vault_root, id, note)?;
    Ok(thunk())
}

// ---------------------------------------------------------------------------
#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader, Write};
    use std::process::{Child, Command, Stdio};
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::sync::{mpsc, Condvar};
    use std::thread;

    const HOLDER_ENV: &str = "VAULT_LOCK_HOLDER_CHILD";
    const HOLDER_VAULT_ENV: &str = "VAULT_LOCK_HOLDER_VAULT";
    const HOLDER_ID: &str = "rust-holder";

    static NEXT_DIR: AtomicU64 = AtomicU64::new(0);

    struct TempDir(PathBuf);

    impl TempDir {
        fn new() -> TempDir {
            let mut path = std::env::temp_dir();
            path.push(format!(
                "vault-lock-{}-{}-{}",
                std::process::id(),
                SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .unwrap()
                    .as_nanos(),
                NEXT_DIR.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir_all(&path).unwrap();
            TempDir(path)
        }

        fn vault(&self) -> PathBuf {
            let vault = self.0.join("vault.git");
            fs::create_dir_all(&vault).unwrap();
            vault
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    // Free acquisition runs the thunk and releases (second take works).
    #[test]
    fn free_acquisition_runs_the_thunk_and_releases() {
        let root = TempDir::new();
        let vault = root.vault();
        assert_eq!(
            call_with_vault_lock(&vault, "job-1", "add demo", || "ran", None).unwrap(),
            "ran"
        );
        assert_eq!(
            call_with_vault_lock(&vault, "job-2", "add demo", || "ran-again", None).unwrap(),
            "ran-again"
        );
    }

    // Re-entrant attempt in the same process fails at once naming the holder.
    // A designed refusal, not a hang: both exclusions are tried ONCE.
    #[test]
    fn reentry_fails_at_once_naming_the_holder() {
        let root = TempDir::new();
        let vault = root.vault();
        let outcome = call_with_vault_lock(
            &vault,
            "outer",
            "outer op",
            || call_with_vault_lock(&vault, "inner", "inner op", || "never", None),
            None,
        )
        .expect("the outer lock itself is free");
        let error = outcome.expect_err("re-entry must fail");
        let message = error.to_string();
        assert!(matches!(&error, VaultLockError::Busy(_)), "{error:?}");
        assert!(message.contains("vault busy"), "{message}");
        assert!(message.contains("outer"), "{message}");
        // The outer lock released cleanly despite the inner failure.
        assert_eq!(
            call_with_vault_lock(&vault, "after", "ok", || "free-again", None).unwrap(),
            "free-again"
        );
    }

    #[derive(Debug)]
    enum RaceReport {
        Won(String),
        Lost(String, String),
    }

    // Two threads contend: exactly one wins, the loser names the holder.
    // Attempts never block. The winner holds the lock across a gate, so the
    // loser's attempt is guaranteed to overlap it; the race is ordered (the
    // loser starts only once the winner holds the lock) so the report is
    // deterministic even though OS threads run in parallel.
    #[test]
    fn threads_contend_and_exactly_one_wins() {
        let root = TempDir::new();
        let vault = Arc::new(root.vault());
        let (report_tx, report_rx) = mpsc::channel::<RaceReport>();
        let (started_tx, started_rx) = mpsc::channel::<()>();
        let gate = Arc::new((Mutex::new(false), Condvar::new()));

        let winner = {
            let vault = Arc::clone(&vault);
            let report_tx = report_tx.clone();
            let gate = Arc::clone(&gate);
            thread::spawn(move || {
                let outcome = call_with_vault_lock(
                    &vault,
                    "racer-a",
                    "race",
                    || {
                        started_tx.send(()).unwrap();
                        let (ready, wake) = &*gate;
                        let mut go = lock(ready);
                        while !*go {
                            go = wake.wait(go).unwrap();
                        }
                        "racer-a"
                    },
                    None,
                );
                report_tx
                    .send(match outcome {
                        Ok(tag) => RaceReport::Won(tag.to_string()),
                        Err(error) => RaceReport::Lost("racer-a".to_string(), error.to_string()),
                    })
                    .unwrap();
            })
        };

        let loser = {
            let vault = Arc::clone(&vault);
            let report_tx = report_tx.clone();
            thread::spawn(move || {
                started_rx.recv().unwrap();
                let outcome =
                    call_with_vault_lock(&vault, "racer-b", "race", || "racer-b", None);
                report_tx
                    .send(match outcome {
                        Ok(tag) => RaceReport::Won(tag.to_string()),
                        Err(error) => RaceReport::Lost("racer-b".to_string(), error.to_string()),
                    })
                    .unwrap();
            })
        };
        drop(report_tx);

        // The loser's attempt fails at once, so its report arrives first.
        let first = report_rx.recv().unwrap();
        let loser_message = match &first {
            RaceReport::Lost(_, message) => message.clone(),
            other => panic!("the loser reports first, got {other:?}"),
        };
        assert!(loser_message.contains("vault busy"), "{loser_message}");
        assert!(loser_message.contains("racer-a"), "{loser_message}");

        // Release the winner only afterwards.
        *lock(&gate.0) = true;
        gate.1.notify_all();

        let second = report_rx.recv().unwrap();
        match &second {
            RaceReport::Won(tag) => assert_eq!(tag.as_str(), "racer-a"),
            other => panic!("the winner reports second, got {other:?}"),
        }
        winner.join().unwrap();
        loser.join().unwrap();
    }

    fn expect_line(output: &mut impl BufRead, wanted: &str) {
        loop {
            let mut line = String::new();
            let read = output.read_line(&mut line).unwrap();
            assert!(read > 0, "the holder child exited before printing {wanted:?}");
            if line.contains(wanted) {
                return;
            }
        }
    }

    // The same test binary, re-run as a child that holds the lock on the
    // vault named in VAULT_LOCK_HOLDER_VAULT, handshaking over stdin/stdout.
    #[test]
    fn holder_child() {
        if std::env::var_os(HOLDER_ENV).is_none() {
            return;
        }
        let vault = PathBuf::from(
            std::env::var_os(HOLDER_VAULT_ENV).expect("the vault the holder child locks"),
        );
        call_with_vault_lock(
            &vault,
            HOLDER_ID,
            "add demo",
            || {
                println!("up");
                std::io::stdout().flush().unwrap();
                let mut line = String::new();
                std::io::stdin().read_line(&mut line).unwrap();
                println!("bye");
                std::io::stdout().flush().unwrap();
            },
            None,
        )
        .expect("the holder child takes the lock");
    }

    fn spawn_holder(vault: &Path) -> Child {
        let exe = std::env::current_exe().expect("the test binary path");
        Command::new(exe)
            .arg("holder_child")
            .arg("--nocapture")
            .arg("--test-threads=1")
            .env(HOLDER_ENV, "1")
            .env(HOLDER_VAULT_ENV, vault)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .expect("the holder child starts")
    }

    // Cross-process contention fails at once, naming the live holder.
    #[test]
    fn cross_process_contention_fails_at_once() {
        let root = TempDir::new();
        let vault = root.vault();
        let mut holder = spawn_holder(&vault);
        let mut output = BufReader::new(holder.stdout.take().unwrap());
        expect_line(&mut output, "up");

        let error = call_with_vault_lock(&vault, "contender", "add demo", || "never", None)
            .expect_err("the holder child holds the lock");
        let message = error.to_string();
        assert!(matches!(&error, VaultLockError::Busy(_)), "{error:?}");
        assert!(message.contains("vault busy"), "{message}");
        assert!(message.contains(HOLDER_ID), "{message}");

        // Release through the child's stdin; "bye" precedes its shutdown.
        writeln!(holder.stdin.as_mut().unwrap(), "go").unwrap();
        holder.stdin.as_mut().unwrap().flush().unwrap();
        expect_line(&mut output, "bye");
        assert!(holder.wait().unwrap().success());

        assert_eq!(
            call_with_vault_lock(&vault, "after-child", "ok", || "free", None).unwrap(),
            "free"
        );
    }

    // Death self-heals the lock but leaves the owner record stale: a new
    // acquisition SUCCEEDS while the stale callback names the dead holder.
    #[test]
    fn death_self_heals_the_lock_and_reports_a_stale_holder() {
        let root = TempDir::new();
        let vault = root.vault();
        let mut holder = spawn_holder(&vault);
        let mut output = BufReader::new(holder.stdout.take().unwrap());
        expect_line(&mut output, "up");
        holder.kill().unwrap();
        holder.wait().unwrap();

        let mut stale_seen: Option<String> = None;
        let mut on_stale = |previous: &Holder| stale_seen = Some(previous.id.clone());
        let recovered = call_with_vault_lock(
            &vault,
            "after-death",
            "add demo",
            || "recovered",
            Some(&mut on_stale),
        )
        .expect("death releases the lock");
        assert_eq!(recovered, "recovered");
        assert_eq!(stale_seen.as_deref(), Some(HOLDER_ID));
    }
}
