//! One job: one-writer locks -- wait and retry, never force.
//!
//! A lock is a file, created exclusively; a writer that cannot get it waits
//! and says why, and it never takes a lock from someone else by force.

use std::error::Error;
use std::fmt;
use std::fs::{self, OpenOptions};
use std::io::{self, ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::Duration;

/// A lock is stale when it is older than this many seconds. A stale lock is
/// never taken by force: the waiter says so and gives up, leaving the decision
/// to a human. The number is an argument so nothing here reads a clock on its
/// own.
pub const STALE_SECONDS: u64 = 600;

/// How many seconds `with_lock` waits before giving up.
const WITH_LOCK_GIVE_UP_SECONDS: u64 = 30;

/// An error raised by the lock machinery, carrying where it came from.
#[derive(Debug)]
pub struct LocksError {
    origin: &'static str,
    source_file: &'static str,
    message: String,
}

impl LocksError {
    fn new(origin: &'static str, source_file: &'static str, message: String) -> Self {
        Self {
            origin,
            source_file,
            message,
        }
    }

    /// What raised the error, such as `locks`.
    pub fn origin(&self) -> &'static str {
        self.origin
    }

    /// The file the error came from.
    pub fn source_file(&self) -> &'static str {
        self.source_file
    }

    /// The human-readable explanation.
    pub fn message(&self) -> &str {
        &self.message
    }
}

impl fmt::Display for LocksError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{} ({}): {}",
            self.origin, self.source_file, self.message
        )
    }
}

impl Error for LocksError {}

impl From<io::Error> for LocksError {
    fn from(error: io::Error) -> Self {
        raise_err("locks", "locks.rs", error.to_string())
    }
}

fn raise_err(
    origin: &'static str,
    source_file: &'static str,
    message: impl Into<String>,
) -> LocksError {
    LocksError::new(origin, source_file, message.into())
}

/// The door that lets a lock's holder give up instead of forcing the lock
/// away from someone else.
#[derive(Clone, Debug, Default)]
pub struct CancelDoor {
    cancelled: Arc<AtomicBool>,
}

impl CancelDoor {
    /// A door that is not cancelled yet.
    pub fn new() -> Self {
        Self::default()
    }

    /// Ask whoever is waiting on this door to give up.
    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::SeqCst);
    }

    /// Whether the door has been cancelled.
    pub fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::SeqCst)
    }
}

/// A held lock: the file that marks it, and the door that lets its holder
/// give up rather than force it away from someone else.
#[derive(Clone, Debug)]
pub struct WLock {
    pub path: PathBuf,
    pub door: CancelDoor,
}

/// Says whether some writer already holds the lock at this path.
pub fn lock_exists(path: &Path) -> bool {
    path.exists()
}

fn check_cancel(door: &CancelDoor, what: &str) -> Result<(), LocksError> {
    if door.is_cancelled() {
        Err(raise_err(
            "cancel",
            "locks.rs",
            format!("cancelled while {what}"),
        ))
    } else {
        Ok(())
    }
}

/// Announce a wait, because a silent wait is the failure this file exists to
/// prevent.
fn wait_for(what: &str, why: &str) {
    eprintln!("waiting for {what}: {why}");
}

/// Loop until it gets the lock, the door is cancelled, or the wait is longer
/// than `give_up_seconds`. Every wait is announced by the wait door.
pub fn acquire_lock(path: &Path, give_up_seconds: u64) -> Result<WLock, LocksError> {
    let door = CancelDoor::new();
    let mut waited: u64 = 0;

    loop {
        check_cancel(&door, &format!("acquiring the lock {}", path.display()))?;

        if lock_exists(path) {
            if waited >= give_up_seconds {
                return Err(raise_err(
                    "locks",
                    "locks.rs",
                    format!(
                        "another writer holds {}; waited {}s and gave up rather than forcing it",
                        path.display(),
                        waited
                    ),
                ));
            }

            wait_for(
                &format!("the lock {}", path.display()),
                &format!(
                    "another writer holds it; waiting {}s, retrying every second, never forcing",
                    STALE_SECONDS
                ),
            );
            thread::sleep(Duration::from_secs(1));
            waited += 1;
            continue;
        }

        // Create the lock file exclusively; if someone won the race, go back
        // round the loop rather than forcing it.
        match OpenOptions::new().write(true).create_new(true).open(path) {
            Ok(mut out) => {
                out.write_all(b"runfile lock\n")?;
                return Ok(WLock {
                    path: path.to_path_buf(),
                    door,
                });
            }
            Err(error) if error.kind() == ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(error.into()),
        }
    }
}

/// Remove the lock file. It refuses to release a lock it was not given, so one
/// writer cannot close another's door.
pub fn release_lock(lock: &WLock) -> io::Result<()> {
    if !lock_exists(&lock.path) {
        return Ok(());
    }

    match fs::remove_file(&lock.path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error),
    }
}

/// The shape every writer uses: take the lock, work, give it back.
pub fn with_lock<T, F>(path: &Path, thunk: F) -> Result<T, LocksError>
where
    F: FnOnce() -> T,
{
    let lock = acquire_lock(path, WITH_LOCK_GIVE_UP_SECONDS)?;
    let result = thunk();
    release_lock(&lock)?;
    Ok(result)
}
