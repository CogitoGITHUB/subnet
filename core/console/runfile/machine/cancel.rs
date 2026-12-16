//! One job: the cancellation door every blocking call passes.
//! A blocking call takes this door and checks it; nothing else may decide on
//! its own that it should stop.

use std::error::Error;
use std::fmt;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

/// The error raised by [`raise_err`]: what kind of failure it is, where it was
/// raised, and a message saying why.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RaiseError {
    pub kind: &'static str,
    pub source: &'static str,
    pub message: String,
}

impl RaiseError {
    pub fn new(kind: &'static str, source: &'static str, message: impl Into<String>) -> Self {
        RaiseError {
            kind,
            source,
            message: message.into(),
        }
    }
}

impl fmt::Display for RaiseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.kind, self.message)
    }
}

impl Error for RaiseError {}

/// Build the error a failing call reports.
pub fn raise_err(kind: &'static str, source: &'static str, message: impl Into<String>) -> RaiseError {
    RaiseError::new(kind, source, message)
}

/// A door is one mutable fact: cancelled, or not. It carries no reason and no
/// history; the reason belongs to whoever pressed the door, and the run that
/// was waiting says why it stopped.
///
/// The flag lives behind an [`Arc`] so every clone of a door is the same door,
/// as a Racket struct value is the same struct wherever it is passed.
#[derive(Debug, Clone, Default)]
pub struct Door {
    flag: Arc<AtomicBool>,
}

impl Door {
    /// A door nobody has pressed yet.
    pub fn new() -> Self {
        Door::default()
    }

    /// Whether the door has been pressed.
    pub fn flag(&self) -> bool {
        self.flag.load(Ordering::Acquire)
    }

    fn press(&self) {
        self.flag.store(true, Ordering::Release);
    }
}

/// make-cancel-door makes the door a caller closes to stop the work in
/// progress, so the stop is a thing that can be passed around.
/// make-cancel-door opens a door nobody has pressed yet, so a run starts able
/// to continue.
pub fn make_cancel_door() -> Door {
    Door::new()
}

/// cancel! presses the door. It records the fact and nothing else; whoever
/// pressed it keeps the reason.
pub fn cancel(d: &Door) {
    d.press();
}

/// cancelled? answers the one question a blocking call asks of the door: has
/// someone asked this run to stop?
pub fn cancelled(d: &Door) -> bool {
    d.flag()
}

/// check-cancel fails when the door is closed. A blocking call calls it before
/// it starts and again the moment it comes back, so a cancelled run stops at
/// the next safe point instead of finishing the work it no longer wants.
pub fn check_cancel(d: &Door, who: &str) -> Result<(), RaiseError> {
    if cancelled(d) {
        Err(raise_err("cancel", "cancel.rkt", format!("cancelled before {who}")))
    } else {
        Ok(())
    }
}

/// guard-cancel runs a blocking call under one door: it checks the door before
/// the call, makes the call, checks again, and returns whatever the call
/// returned. It never swallows an error: one returned by the call travels out
/// unchanged.
pub fn guard_cancel<T, E>(
    d: &Door,
    who: &str,
    thunk: impl FnOnce() -> Result<T, E>,
) -> Result<T, E>
where
    E: From<RaiseError>,
{
    check_cancel(d, who)?;
    let result = thunk()?;
    check_cancel(d, who)?;
    Ok(result)
}
