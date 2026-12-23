//! Decide how a child ended -- its exit code, a cancellation, or a death --
//! and put every wait through the narrated wait door. This module must not
//! spawn a process, collect output, or touch the status fifo.

use std::collections::VecDeque;
use std::io;
use std::path::Path;
use std::process::Child;
use std::sync::{Arc, Condvar, Mutex, MutexGuard};

use crate::errors::error_type::raise_state_error;
use crate::narration::narration::wait_for;
use crate::process::status_fifo::{status_line_exit_code, status_line_killed};

// ---------------------------------------------------------------------------
// Cancellation

/// Raise a cancellation: `operation` stopped with `completed` finished and
/// `remaining` still pending. Never returns.
pub fn raise_cancelled(operation: &str, completed: &[String], remaining: &[String]) -> crate::errors::error_type::StateError {
    raise_state_error!(
        "cancelled",
        "spawn-and-wait",
        "cancelled",
        &[
            ("operation", operation.to_owned()),
            ("completed", format!("({})", completed.join(" "))),
            ("remaining-state", format!("({})", remaining.join(" "))),
        ],
    )
}

// ---------------------------------------------------------------------------
// The single decision point.

/// What a wait decided: a finished status line, a cancellation, a death, or
/// a kill.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Ruling {
    /// A status line that carried an exit code.
    Line(String),
    /// The wait was cancelled, or ended without usable work.
    Cancelled,
    /// The stream ended without a usable status line.
    Died,
    /// The wrapper reported that the child was killed.
    Killed,
}

/// One value read from the status channel: a status line, or `None` for the
/// end of the stream.
pub type StatusLine = Option<String>;

#[derive(Default)]
struct WaitInner {
    lines: VecDeque<StatusLine>,
    cancelled: bool,
}

#[derive(Default)]
struct WaitShared {
    state: Mutex<WaitInner>,
    changed: Condvar,
}

impl WaitShared {
    fn lock(&self) -> MutexGuard<'_, WaitInner> {
        self.state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn wake(&self) {
        self.changed.notify_all();
    }

    fn cancel(&self) {
        let mut state = self.lock();
        state.cancelled = true;
        self.wake();
    }
}

/// The status channel a child wait reads, together with its cancellation
/// arm. Clones share the same lines and flag.
#[derive(Clone, Default)]
pub struct StatusChannel {
    inner: Arc<WaitShared>,
}

impl StatusChannel {
    pub fn new() -> Self {
        Self::default()
    }

    /// Send one status line to every waiter.
    pub fn send_line(&self, line: impl Into<String>) {
        let mut state = self.inner.lock();
        state.lines.push_back(Some(line.into()));
        self.inner.wake();
    }

    /// Send the end of the stream.
    pub fn send_eof(&self) {
        let mut state = self.inner.lock();
        state.lines.push_back(None);
        self.inner.wake();
    }

    /// Signal cancellation: a wait on this channel stops.
    pub fn cancel(&self) {
        self.inner.cancel();
    }

    /// The cancellation arm for a wait on this channel. Keep it paired with
    /// this channel: the token only arms the cancel side of its own wait.
    pub fn cancel_token(&self) -> CancelToken {
        CancelToken {
            inner: Arc::clone(&self.inner),
        }
    }

    /// Take a queued value without waiting, if there is one.
    pub fn try_get(&self) -> Option<StatusLine> {
        self.inner.lock().lines.pop_front()
    }

    /// Wait until a line arrives or, when armed, cancellation is signalled.
    fn select(&self, cancel_armed: bool) -> WaitEvent {
        let mut state = self.inner.lock();
        loop {
            if let Some(line) = state.lines.pop_front() {
                return WaitEvent::Line(line);
            }
            if cancel_armed && state.cancelled {
                return WaitEvent::Cancelled;
            }
            state = self
                .inner
                .changed
                .wait(state)
                .unwrap_or_else(|poisoned| poisoned.into_inner());
        }
    }
}

/// The cancellation arm of a wait: a handle to the cancel flag of a status
/// channel. Passing `None` where a wait takes one disarms it, so the wait
/// only watches for lines.
#[derive(Clone)]
pub struct CancelToken {
    inner: Arc<WaitShared>,
}

impl CancelToken {
    /// Signal cancellation for the channel this token belongs to.
    pub fn cancel(&self) {
        self.inner.cancel();
    }
}

enum WaitEvent {
    Line(StatusLine),
    Cancelled,
}

fn decide(value: StatusLine) -> Ruling {
    match value {
        None => Ruling::Died,
        Some(line) => {
            if status_line_exit_code(&line).is_some() {
                Ruling::Line(line)
            } else if status_line_killed(&line) {
                Ruling::Killed
            } else {
                Ruling::Died
            }
        }
    }
}

/// The single decision point: wait for a status line or a cancellation.
///
/// A ready status line wins, even against a cancellation -- finished work
/// counts, and taking a queued line is a state check, not a wait. A
/// cancellation kills the tree through `kill_thunk`. An end of stream or a
/// KILLED line without a cancellation is a death. No clocks.
pub fn wait_command(
    line_ch: &StatusChannel,
    cancel: Option<&CancelToken>,
    kill_thunk: impl FnOnce(),
) -> Ruling {
    let ruling = match line_ch.select(cancel.is_some()) {
        WaitEvent::Line(value) => decide(value),
        WaitEvent::Cancelled => Ruling::Cancelled,
    };
    match ruling {
        Ruling::Line(line) => Ruling::Line(line),
        Ruling::Cancelled => {
            // A line that raced in with the cancellation still counts.
            match line_ch.try_get() {
                Some(pending) => match decide(pending) {
                    Ruling::Line(line) => Ruling::Line(line),
                    _ => {
                        kill_thunk();
                        Ruling::Cancelled
                    }
                },
                None => {
                    kill_thunk();
                    Ruling::Cancelled
                }
            }
        }
        Ruling::Died | Ruling::Killed => {
            kill_thunk();
            Ruling::Cancelled
        }
    }
}

// ---------------------------------------------------------------------------
// The wait door. A blocking operation records itself BEFORE it blocks, so a
// hang always leaves a last word on disk; that is why the child wait is
// narrated here rather than blocked in silence.

/// The handles a wait keeps alive, shut down together when the wait is
/// broken.
#[derive(Default)]
pub struct Custodian {
    children: Mutex<Vec<Child>>,
}

impl Custodian {
    pub fn new() -> Self {
        Self::default()
    }

    /// Put a child under this custodian.
    pub fn adopt(&self, child: Child) {
        self.children
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .push(child);
    }

    /// Kill and reap everything this custodian holds.
    pub fn shutdown_all(&self) {
        let children = std::mem::take(
            &mut *self
                .children
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner()),
        );
        for mut child in children {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

/// The wait door: narrate first, block second, reap the tree on a break.
///
/// `exe` is the wrapper being waited on, `line_ch` its status channel,
/// `cancel` an optional cancellation arm, `kill_tree` kills the process
/// tree rooted at `pgid`, and `cust` holds the handles to shut down if the
/// wait is interrupted.
pub fn await_status_line(
    exe: impl AsRef<Path>,
    line_ch: &StatusChannel,
    cancel: Option<&CancelToken>,
    kill_tree: impl Fn(i32),
    pgid: i32,
    cust: &Custodian,
) -> io::Result<Ruling> {
    let detail = concat!(
        "the wrapper writes EXIT:<code> to the status fifo as ",
        "its last act, so nothing about this result is ",
        "knowable until that process is gone"
    );
    let how = format!("exe={}", exe.as_ref().display());
    let result = wait_for(
        "run",
        "child process exits",
        detail,
        Some(how.as_str()),
        &[],
        || -> io::Result<Ruling> { Ok(wait_command(line_ch, cancel, || kill_tree(pgid))) },
    );
    match result {
        Ok(ruling) => Ok(ruling),
        Err(error) => match error.downcast::<io::Error>() {
            Ok(io_error) => {
                if io_error.kind() == io::ErrorKind::Interrupted {
                    kill_tree(pgid);
                    cust.shutdown_all();
                }
                Err(*io_error)
            }
            Err(other) => Err(io::Error::other(other)),
        },
    }
}
