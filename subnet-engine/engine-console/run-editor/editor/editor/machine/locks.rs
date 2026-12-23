use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Condvar, Mutex};

pub const ERR_LOCK_BUSY: &str = "err-lock-busy";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EditorError {
    pub kind: &'static str,
    pub source: String,
    pub data: String,
    pub message: String,
    pub suggestion: String,
}

impl fmt::Display for EditorError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{} [{}]: {} ({}): {}",
            self.source, self.kind, self.message, self.data, self.suggestion
        )
    }
}

impl std::error::Error for EditorError {}

pub fn error_of(
    kind: &'static str,
    source: impl Into<String>,
    data: impl Into<String>,
    message: impl Into<String>,
    suggestion: impl Into<String>,
) -> EditorError {
    EditorError {
        kind,
        source: source.into(),
        data: data.into(),
        message: message.into(),
        suggestion: suggestion.into(),
    }
}

#[derive(Debug, Default)]
pub struct CancelToken {
    cancelled: AtomicBool,
}

impl CancelToken {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::SeqCst);
    }

    pub fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::SeqCst)
    }
}

#[derive(Debug, Default)]
pub struct Semaphore {
    count: Mutex<usize>,
    released: Condvar,
}

impl Semaphore {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn post(&self) {
        let mut count = self
            .count
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        *count += 1;
        self.released.notify_one();
    }

    pub fn wait(&self) {
        let mut count = self
            .count
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        while *count == 0 {
            count = self
                .released
                .wait(count)
                .unwrap_or_else(|poisoned| poisoned.into_inner());
        }
        *count -= 1;
    }
}

#[derive(Debug)]
pub struct Lock {
    pub path: PathBuf,
    pub signal: Semaphore,
    pub token: CancelToken,
}

pub fn lock_path_for(target: impl AsRef<Path>) -> PathBuf {
    let target = target.as_ref();
    std::path::absolute(target)
        .unwrap_or_else(|_| target.to_path_buf())
        .join(".lock")
}

pub fn acquire_lock(target: impl AsRef<Path>) -> Option<Lock> {
    let path = lock_path_for(target);

    if path.is_dir() {
        return None;
    }

    fs::create_dir(&path).ok()?;

    Some(Lock {
        path,
        signal: Semaphore::new(),
        token: CancelToken::new(),
    })
}

pub fn release_lock(lock: &Lock) {
    if lock.path.is_dir() {
        let _ = fs::remove_dir(&lock.path);
    }

    lock.signal.post();
}

struct LockGuard(Lock);

impl Drop for LockGuard {
    fn drop(&mut self) {
        release_lock(&self.0);
    }
}

pub fn with_lock<T, F>(target: impl AsRef<Path>, body: F) -> Result<T, EditorError>
where
    F: FnOnce() -> T,
{
    let target = target.as_ref();

    let Some(lock) = acquire_lock(target) else {
        return Err(error_of(
            ERR_LOCK_BUSY,
            "the editor",
            lock_path_for(target).to_string_lossy().into_owned(),
            "another writer holds the lock",
            "wait for the release event and try again",
        ));
    };

    let _guard = LockGuard(lock);
    Ok(body())
}

pub fn with_lock_wait<T, F>(target: impl AsRef<Path>, body: F) -> Result<T, EditorError>
where
    F: FnOnce() -> T,
{
    let target = target.as_ref();

    loop {
        if let Some(lock) = acquire_lock(target) {
            let _guard = LockGuard(lock);
            return Ok(body());
        }

        wait_for_foreign_release(&lock_path_for(target))?;
    }
}

pub fn wait_for_foreign_release(lock_path: &Path) -> Result<(), EditorError> {
    if lock_path.is_dir() {
        Err(error_of(
            ERR_LOCK_BUSY,
            "the editor",
            lock_path.to_string_lossy().into_owned(),
            "another writer holds the lock and no release event is wired yet",
            "retry when the file-change event says the lock is gone",
        ))
    } else {
        Ok(())
    }
}
