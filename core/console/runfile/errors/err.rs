// One job: the error record — what happened, who, where.
// The floor of the package: this file uses nothing from any other area.
//
// The record carries no custom writer of its own: printing is render's job,
// and that is where the shape lives.

use std::error::Error;
use std::fmt;

/// A runfile error carries the area that hit the problem and the place in
/// the file, so a diagnosis can name both.
///
/// The package's one error type: who hit the problem, where, and what went
/// wrong, so every area raises the same shape.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunfileError {
    /// The one-sentence message, built from `what`.
    message: String,
    /// The area or stage that hit the problem, in words.
    who: String,
    /// The file and line, or the command, in words.
    where_: String,
}

impl RunfileError {
    /// The area or stage that hit the problem.
    pub fn who(&self) -> &str {
        &self.who
    }

    /// The place in words: the file and line, or the command.
    pub fn where_(&self) -> &str {
        &self.where_
    }

    /// The message alone: one sentence, never a dump.
    pub fn message(&self) -> &str {
        &self.message
    }
}

impl fmt::Display for RunfileError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl Error for RunfileError {}

/// Builds the record; it never panics, so a caller may hold an error as a
/// value and decide later whether to raise or to report it.
///
/// `who`   — the area or the stage that hit the problem, in words
/// `where` — the file and line, or the command, in words
/// `what`  — what went wrong, one sentence, no dump
pub fn make_err(who: impl Into<String>, r#where: impl Into<String>, what: impl fmt::Display) -> RunfileError {
    RunfileError {
        message: what.to_string(),
        who: who.into(),
        where_: r#where.into(),
    }
}

/// Gives the area or stage that hit the problem.
pub fn err_who(e: &RunfileError) -> &str {
    &e.who
}

/// Gives the file and line an error came from, or the command.
pub fn err_where(e: &RunfileError) -> &str {
    &e.where_
}

/// Gives the one sentence an error says.
pub fn err_what(e: &RunfileError) -> &str {
    &e.message
}
