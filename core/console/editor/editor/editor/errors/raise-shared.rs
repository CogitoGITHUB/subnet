//! Raising editor errors.
//!
//! A failure is described by an [`ErrorRecord`] (its kind, who reported it,
//! where, what happened and what the user can do about it) and raised as an
//! [`EditorError`], which carries that record as its cause.

use std::error::Error;
use std::fmt;

/// A description of an editor error: its kind, who reported it, where it
/// happened, what happened, and what the user can do about it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ErrorRecord {
    pub kind: String,
    pub who: String,
    pub where_: String,
    pub what: String,
    pub what_to_do: String,
}

impl ErrorRecord {
    pub fn new(
        kind: impl Into<String>,
        who: impl Into<String>,
        where_: impl Into<String>,
        what: impl Into<String>,
        what_to_do: impl Into<String>,
    ) -> Self {
        Self {
            kind: kind.into(),
            who: who.into(),
            where_: where_.into(),
            what: what.into(),
            what_to_do: what_to_do.into(),
        }
    }

    /// What happened.
    pub fn what(&self) -> &str {
        &self.what
    }
}

impl fmt::Display for ErrorRecord {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.what)?;
        if !self.what_to_do.is_empty() {
            write!(f, " ({})", self.what_to_do)?;
        }
        Ok(())
    }
}

impl Error for ErrorRecord {}

/// The error raised when something fails in the editor; it carries the
/// [`ErrorRecord`] that explains the failure.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EditorError {
    message: String,
    cause: ErrorRecord,
}

impl EditorError {
    pub fn new(message: impl Into<String>, cause: ErrorRecord) -> Self {
        Self {
            message: message.into(),
            cause,
        }
    }

    /// The message shown for this error.
    pub fn message(&self) -> &str {
        &self.message
    }

    /// The record that explains this error.
    pub fn cause(&self) -> &ErrorRecord {
        &self.cause
    }
}

impl From<ErrorRecord> for EditorError {
    fn from(record: ErrorRecord) -> Self {
        Self::new(record.what.clone(), record)
    }
}

impl fmt::Display for EditorError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl Error for EditorError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        Some(&self.cause)
    }
}

/// Raises `record` as an [`EditorError`].
pub fn raise_error<T>(record: ErrorRecord) -> Result<T, EditorError> {
    Err(record.into())
}

/// Builds an [`ErrorRecord`] and raises it.
pub fn error_of<T>(
    kind: impl Into<String>,
    who: impl Into<String>,
    where_: impl Into<String>,
    what: impl Into<String>,
    what_to_do: impl Into<String>,
) -> Result<T, EditorError> {
    raise_error(ErrorRecord::new(kind, who, where_, what, what_to_do))
}
