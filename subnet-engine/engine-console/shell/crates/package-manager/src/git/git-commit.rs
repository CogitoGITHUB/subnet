//! git-commit.rs -- commit id validation (40/64 lowercase hex). Pure, no I/O.

use std::error::Error;
use std::fmt;

/// The kind of a [`StateError`], mirroring the error kinds used across the
/// package manager.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ErrorKind {
    /// Bad input to a function (`'spec`).
    Spec,
}

impl ErrorKind {
    /// The name of the kind, as the original code spelled it.
    pub const fn as_str(self) -> &'static str {
        match self {
            ErrorKind::Spec => "spec",
        }
    }
}

impl fmt::Display for ErrorKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// An error carrying a kind, the function that raised it, a message and named
/// fields.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StateError {
    /// What sort of error this is.
    pub kind: ErrorKind,
    /// The function that raised it.
    pub function: &'static str,
    /// A human readable description.
    pub message: String,
    /// Extra named values, in insertion order.
    pub fields: Vec<(String, String)>,
}

impl StateError {
    /// An error with no fields.
    pub fn new(kind: ErrorKind, function: &'static str, message: impl Into<String>) -> Self {
        Self {
            kind,
            function,
            message: message.into(),
            fields: Vec::new(),
        }
    }

    /// Attach a named field.
    pub fn field(mut self, name: impl Into<String>, value: impl Into<String>) -> Self {
        self.fields.push((name.into(), value.into()));
        self
    }

    /// Look a field up by name.
    pub fn get(&self, name: &str) -> Option<&str> {
        self.fields
            .iter()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value.as_str())
    }
}

impl fmt::Display for StateError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} error in {}: {}", self.kind, self.function, self.message)?;
        for (name, value) in &self.fields {
            write!(f, " [{name}: {value}]")?;
        }
        Ok(())
    }
}

impl Error for StateError {}

/// Build the error raised on invalid input.
pub fn raise_state_error(
    kind: ErrorKind,
    function: &'static str,
    message: impl Into<String>,
    fields: impl IntoIterator<Item = (String, String)>,
) -> StateError {
    StateError {
        kind,
        function,
        message: message.into(),
        fields: fields.into_iter().collect(),
    }
}

// ---------------------------------------------------------------------------
// Validation

/// Is `v` a commit id: 40 hex (git) or 64 hex (sha256 repos), lowercase only?
pub fn git_id(v: &str) -> bool {
    is_git_id(v)
}

pub fn is_git_id(v: &str) -> bool {
    let n = v.len();
    (n == 40 || n == 64)
        && v.bytes()
            .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
}

/// Turn `s` into a commit id: identity on success, a [`StateError`] of kind
/// [`ErrorKind::Spec`] carrying the value on failure.
pub fn string_to_git_id(s: &str) -> Result<String, StateError> {
    if is_git_id(s) {
        Ok(s.to_string())
    } else {
        Err(raise_state_error(
            ErrorKind::Spec,
            "string_to_git_id",
            "not a commit id",
            [("value".to_string(), s.to_string())],
        ))
    }
}
