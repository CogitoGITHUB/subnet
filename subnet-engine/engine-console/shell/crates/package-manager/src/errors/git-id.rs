// git-id.rs -- commit id validation (40/64 lowercase hex). Pure, no I/O.

use std::collections::BTreeMap;
use std::fmt;

/// Error kinds used by the package manager's error layer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ErrorKind {
    Spec,
}

impl fmt::Display for ErrorKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ErrorKind::Spec => write!(f, "spec"),
        }
    }
}

/// A structured state error: a kind, a message, the procedure that raised it
/// and optional named fields.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StateError {
    pub kind: ErrorKind,
    pub message: String,
    pub procedure: Option<&'static str>,
    pub fields: BTreeMap<String, String>,
}

impl StateError {
    pub fn new(kind: ErrorKind, message: impl Into<String>) -> Self {
        StateError {
            kind,
            message: message.into(),
            procedure: None,
            fields: BTreeMap::new(),
        }
    }

    pub fn with_procedure(mut self, procedure: &'static str) -> Self {
        self.procedure = Some(procedure);
        self
    }

    pub fn with_field(mut self, name: impl Into<String>, value: impl Into<String>) -> Self {
        self.fields.insert(name.into(), value.into());
        self
    }
}

impl fmt::Display for StateError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.kind, self.message)?;
        if let Some(procedure) = self.procedure {
            write!(f, " ({})", procedure)?;
        }
        for (name, value) in &self.fields {
            write!(f, " [{}: {}]", name, value)?;
        }
        Ok(())
    }
}

impl std::error::Error for StateError {}

/// Result alias for operations that can raise a [`StateError`].
pub type Result<T> = std::result::Result<T, StateError>;

/// any -> boolean, 40 hex (git) or 64 hex (sha256 repos), lowercase only
pub fn git_id(v: &str) -> bool {
    let n = v.len();
    (n == 40 || n == 64)
        && v.bytes()
            .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
}

/// string -> string, identity on success
pub fn string_to_git_id(s: &str) -> Result<String> {
    if git_id(s) {
        Ok(s.to_string())
    } else {
        Err(
            StateError::new(ErrorKind::Spec, "not a commit id")
                .with_procedure("string->git-id")
                .with_field("value", s),
        )
    }
}
