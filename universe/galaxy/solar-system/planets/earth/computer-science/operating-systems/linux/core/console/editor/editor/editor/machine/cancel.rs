//! Cancellation tokens: a closed flag plus a signal that wakes waiters.
//!
//! Rust port of `cancel.rkt`. The Racket struct is mutable and transparent;
//! here the flag is shared behind a mutex and read through
//! [`CancelToken::closed`].

use std::error::Error;
use std::fmt;
use std::sync::{Arc, Condvar, Mutex, MutexGuard};

/// Shared state behind a [`CancelToken`].
#[derive(Debug, Default)]
struct Inner {
    closed: Mutex<bool>,
    // stays in Racket: a semaphore is a Racket runtime object; the nearest Rust analogue for post-once/wake-waiters is a Condvar
    signal: Condvar,
}

/// Racket's `cancel-token`: a closed flag and a signal for whoever waits.
#[derive(Clone, Debug, Default)]
pub struct CancelToken {
    inner: Arc<Inner>,
}

impl CancelToken {
    pub fn new() -> Self {
        Self::default()
    }

    /// Racket's `cancel-token-closed?` accessor.
    pub fn closed(&self) -> bool {
        *self.lock()
    }

    /// Racket's `cancel-token-signal` accessor.
    pub fn signal(&self) -> &Condvar {
        &self.inner.signal
    }

    fn lock(&self) -> MutexGuard<'_, bool> {
        self.inner
            .closed
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

/// Creates a fresh, open token (Racket's `new-cancel-token`).
pub fn new_cancel_token() -> CancelToken {
    CancelToken::new()
}

/// Racket's `cancelled?`.
pub fn is_cancelled(token: &CancelToken) -> bool {
    token.closed()
}

/// Marks the token closed and wakes everyone waiting on it.
pub fn cancel(token: &CancelToken) {
    let mut closed = token.lock();
    if !*closed {
        *closed = true;
        token.signal().notify_all();
    }
}

/// The `err-cancelled` error that `check-cancel` reports.
///
/// `error-of` lives in `errors/raise-shared.rkt`; this keeps its kind, message
/// and reason without depending on that module.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CancelError {
    pub who: String,
    pub what: String,
}

impl CancelError {
    pub const KIND: &'static str = "err-cancelled";
    pub const MESSAGE: &'static str = "the call was cancelled before it acted";
    pub const REASON: &'static str = "the caller stopped waiting for this work";
}

impl fmt::Display for CancelError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{}: {} {}: {} ({})",
            Self::KIND,
            self.who,
            self.what,
            Self::MESSAGE,
            Self::REASON
        )
    }
}

impl Error for CancelError {}

/// Returns an error when the token is already closed.
///
/// The Racket version raises; idiomatic Rust returns a `Result` instead.
pub fn check_cancel(
    token: &CancelToken,
    who: &str,
    what: &str,
) -> Result<(), CancelError> {
    if is_cancelled(token) {
        Err(CancelError {
            who: who.to_owned(),
            what: what.to_owned(),
        })
    } else {
        Ok(())
    }
}

/// Blocks until the token is cancelled (Racket's `sync` on its signal).
pub fn await_cancel(token: &CancelToken) {
    let mut closed = token.lock();
    while !*closed {
        closed = token
            .signal()
            .wait(closed)
            .unwrap_or_else(|poisoned| poisoned.into_inner());
    }
}
