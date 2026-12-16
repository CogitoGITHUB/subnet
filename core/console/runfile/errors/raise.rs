//! Raising and scoping runfile errors.

use std::fmt;
use std::panic::{self, UnwindSafe};

/// A runfile error: who reported it, where, and what went wrong.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunfileError {
    pub who: String,
    pub r#where: String,
    pub what: String,
}

impl RunfileError {
    pub fn new(
        who: impl Into<String>,
        r#where: impl Into<String>,
        what: impl Into<String>,
    ) -> Self {
        Self {
            who: who.into(),
            r#where: r#where.into(),
            what: what.into(),
        }
    }
}

impl fmt::Display for RunfileError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} at {}: {}", self.who, self.r#where, self.what)
    }
}

impl std::error::Error for RunfileError {}

/// Raises a [`RunfileError`].
///
/// This is the only raising point in the package. A stage that finds a problem
/// calls it with `who`, `where`, and `what` in words. The error carries the
/// three fields rather than a formatted dump, so callers can read them
/// separately.
///
/// The panic payload is deliberately just the error record: there is no stack
/// trace attached, because `where` already names the file and line.
pub fn raise_err(who: &str, r#where: &str, what: &str) -> ! {
    panic::panic_any(RunfileError::new(who, r#where, what));
}

/// Runs `thunk`, converting a raised [`RunfileError`] into `Err`.
///
/// Only runfile errors are caught. Any other panic is resumed unchanged, so
/// this hides nothing.
pub fn with_err<T, F>(_who: &str, thunk: F) -> Result<T, RunfileError>
where
    F: FnOnce() -> T + UnwindSafe,
{
    match panic::catch_unwind(thunk) {
        Ok(value) => Ok(value),
        Err(payload) => match payload.downcast::<RunfileError>() {
            Ok(error) => Err(*error),
            Err(other) => panic::resume_unwind(other),
        },
    }
}
