//! print-console.rs -- the only module that prints user-facing output.

use std::backtrace::{Backtrace, BacktraceStatus};
use std::cell::RefCell;
use std::error::Error;
use std::fmt;
use std::io::{self, Write};
use std::rc::Rc;

// ---------------------------------------------------------------------------
// Errors

/// A failure caused by the state of the system, not by a bug.
///
/// Clean message only, no stack trace (E-7).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StateError {
    message: String,
}

impl StateError {
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
        }
    }

    pub fn message(&self) -> &str {
        &self.message
    }
}

impl fmt::Display for StateError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl Error for StateError {}

// ---------------------------------------------------------------------------
// Warning collection (E-11)

/// The box holding the collected warning strings, newest warning first.
pub type WarningBox = Rc<RefCell<Vec<String>>>;

thread_local! {
    /// Parameter holding a box of collected warning strings, newest first.
    /// Scope it with [`with_collected_warnings`]; [`warn`] adds to it and
    /// [`display_warning_summary`] reads it.
    static CURRENT_COLLECTED_WARNINGS: RefCell<WarningBox> =
        RefCell::new(Rc::new(RefCell::new(Vec::new())));
}

/// Returns the box of collected warnings currently in scope.
pub fn current_collected_warnings() -> WarningBox {
    CURRENT_COLLECTED_WARNINGS.with(|parameter| parameter.borrow().clone())
}

/// Runs `f` with `warnings` as the collected-warnings parameter, restoring the
/// previous value afterwards. Mutations made to the box inside `f` stay in the
/// box, exactly as with a parameterized box in the original design.
pub fn with_collected_warnings<R>(warnings: WarningBox, f: impl FnOnce() -> R) -> R {
    struct Restore {
        previous: WarningBox,
    }

    impl Drop for Restore {
        fn drop(&mut self) {
            let previous = std::mem::take(&mut self.previous);
            CURRENT_COLLECTED_WARNINGS.with(|parameter| {
                *parameter.borrow_mut() = previous;
            });
        }
    }

    let previous = CURRENT_COLLECTED_WARNINGS.with(|parameter| parameter.replace(warnings));
    let _restore = Restore { previous };
    f()
}

/// Logs a message at warning level.
pub fn log_state_warning(message: &str) {
    let _ = writeln!(io::stderr(), "WARNING: {message}");
}

/// Collects `msg` and logs it at warning level (E-11).
pub fn warn(msg: impl AsRef<str>) {
    let msg = msg.as_ref();
    let warnings = current_collected_warnings();
    warnings.borrow_mut().insert(0, msg.to_owned());
    log_state_warning(msg);
}

/// Prints collected warnings oldest-first, then the count (E-11), to stderr.
pub fn display_warning_summary() -> io::Result<()> {
    display_warning_summary_to(&mut io::stderr())
}

/// Prints collected warnings oldest-first, then the count (E-11), to `port`.
pub fn display_warning_summary_to(port: &mut dyn Write) -> io::Result<()> {
    let warnings: Vec<String> = current_collected_warnings()
        .borrow()
        .iter()
        .rev()
        .cloned()
        .collect();
    for warning in &warnings {
        writeln!(port, "warning: {warning}")?;
    }
    let n = warnings.len();
    writeln!(port, "{n} warning{}", if n == 1 { "" } else { "s" })
}

// ---------------------------------------------------------------------------
// Error display (E-7)

/// Anything that carries the clean one-line message a refusal prints.
pub trait StateMessage {
    fn state_message(&self) -> &str;
}

impl StateMessage for StateError {
    fn state_message(&self) -> &str {
        self.message()
    }
}

impl StateMessage for crate::errors::error_type::ExnFailState {
    fn state_message(&self) -> &str {
        &self.message
    }
}

impl StateMessage for crate::spec::spec_read::StateError {
    fn state_message(&self) -> &str {
        &self.message
    }
}

/// Displays a state error's clean message only, no stack trace (E-7), to stderr.
pub fn display_state_error(e: &impl StateMessage) -> io::Result<()> {
    display_state_error_to(e, &mut io::stderr())
}

/// Displays a state error's clean message only, no stack trace (E-7).
pub fn display_state_error_to(e: &impl StateMessage, port: &mut dyn Write) -> io::Result<()> {
    writeln!(port, "{}", e.state_message())
}

/// Displays the bug banner, message and context of an internal error (E-7), to stderr.
pub fn display_internal_error(e: &dyn Error) -> io::Result<()> {
    display_internal_error_to(e, &mut io::stderr())
}

/// Displays the bug banner, message and context of an internal error (E-7).
pub fn display_internal_error_to(e: &dyn Error, port: &mut dyn Write) -> io::Result<()> {
    writeln!(port, "internal error: this is a bug in the package manager;")?;
    writeln!(port, "please report it with the context below.")?;
    writeln!(port, "{e}")?;
    writeln!(port, "  context: {}", error_context(e))
}

/// The nearest equivalent of a continuation-mark context: the chain of error
/// causes, plus a backtrace when one was captured.
fn error_context(e: &dyn Error) -> String {
    let mut context: Vec<String> = Vec::new();
    let mut source = e.source();
    while let Some(cause) = source {
        context.push(cause.to_string());
        source = cause.source();
    }
    let backtrace = Backtrace::capture();
    if backtrace.status() == BacktraceStatus::Captured {
        context.push(backtrace.to_string());
    }
    format!("{context:?}")
}

// ---------------------------------------------------------------------------
// Result display (V-3). Errors have had one printer since E-7; results get the
// same treatment so no command prints by itself. The narration of WHY
// something happened goes to core/verbose.rs; what the user asked for goes out
// of here.

/// Prints one line per item, oldest first, nothing else (V-3), to stdout.
///
/// An empty list prints nothing at all rather than a blank line.
pub fn display_result<S: AsRef<str>>(lines: &[S]) -> io::Result<()> {
    display_result_to(&mut io::stdout(), lines)
}

/// Prints one line per item, oldest first, nothing else (V-3), to `port`.
pub fn display_result_to<S: AsRef<str>>(port: &mut dyn Write, lines: &[S]) -> io::Result<()> {
    for line in lines {
        writeln!(port, "{}", line.as_ref())?;
    }
    port.flush()
}
