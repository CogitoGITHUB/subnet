//! One error type with a stable code, so a program reading the JSON answer can
//! branch on the code instead of on the wording.
//!
//! Why: the message is for a person and may change; the code is a contract.
//! Called by: every module.

/// What went wrong, named.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Error {
    /// The stable code, like `orchestrator.unknown-task`.
    pub code: &'static str,
    /// The sentence a person reads.
    pub message: String,
}

impl Error {
    /// Makes an error from its code and its message.
    pub fn new(code: &'static str, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.code, self.message)
    }
}

impl std::error::Error for Error {}

/// The result every function in this package returns.
pub type Result<T> = std::result::Result<T, Error>;
