//! error-type.rs -- the only module that defines error types and formats messages.

use std::error::Error;
use std::fmt::{self, Display};

/// The set of error kinds (E-3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum StateKind {
    Spec,
    Resolve,
    Fetch,
    Verify,
    Build,
    Install,
    Activate,
    Config,
    Cancelled,
    Internal,
}

/// Every kind, in the order the contract lists them.
pub const STATE_KINDS: [StateKind; 10] = [
    StateKind::Spec,
    StateKind::Resolve,
    StateKind::Fetch,
    StateKind::Verify,
    StateKind::Build,
    StateKind::Install,
    StateKind::Activate,
    StateKind::Config,
    StateKind::Cancelled,
    StateKind::Internal,
];

impl StateKind {
    /// The lowercase name used in messages.
    pub const fn as_str(self) -> &'static str {
        match self {
            StateKind::Spec => "spec",
            StateKind::Resolve => "resolve",
            StateKind::Fetch => "fetch",
            StateKind::Verify => "verify",
            StateKind::Build => "build",
            StateKind::Install => "install",
            StateKind::Activate => "activate",
            StateKind::Config => "config",
            StateKind::Cancelled => "cancelled",
            StateKind::Internal => "internal",
        }
    }
}

impl Display for StateKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// The name the ported modules use for a stage kind.
pub type ErrorKind = StateKind;

/// The grouping a lowerer attaches to a refusal. Every category is a stage
/// kind, so the two names share one enum.
pub type Category = StateKind;

/// The name the ported modules use for a raised state failure.
pub type StateError = ExnFailState;

impl From<&str> for StateKind {
    fn from(name: &str) -> Self {
        match name {
            "spec" => StateKind::Spec,
            "resolve" => StateKind::Resolve,
            "fetch" => StateKind::Fetch,
            "verify" => StateKind::Verify,
            "build" => StateKind::Build,
            "install" => StateKind::Install,
            "activate" => StateKind::Activate,
            "config" => StateKind::Config,
            "cancelled" => StateKind::Cancelled,
            _ => StateKind::Internal,
        }
    }
}

impl From<String> for StateKind {
    fn from(name: String) -> Self {
        StateKind::from(name.as_str())
    }
}

/// A failure of one package-manager stage.
///
/// `kind` says which stage failed, `fields` are rendered as `  field: value`
/// lines, `hint` is the next line, and `cause` is the wrapped lower-level
/// error (E-6). `message` is the fully rendered message.
pub struct ExnFailState {
    pub message: String,
    pub kind: StateKind,
    pub fields: Vec<(String, String)>,
    pub hint: Option<String>,
    pub cause: Option<Box<dyn Error + Send + Sync + 'static>>,
}

impl ExnFailState {
    pub fn new(
        message: String,
        kind: StateKind,
        fields: Vec<(String, String)>,
        hint: Option<String>,
        cause: Option<Box<dyn Error + Send + Sync + 'static>>,
    ) -> Self {
        Self {
            message,
            kind,
            fields,
            hint,
            cause,
        }
    }

    /// Start a failure for one stage, the direct analogue of Racket's
    /// `raise-state-error` with only its positional arguments.
    pub fn state(kind: impl Into<StateKind>, who: &str, message: &str) -> Self {
        raise_state_error_at(kind, who, message, &[], None, None, None)
    }

    pub fn config(who: &str, message: &str) -> Self {
        Self::state(StateKind::Config, who, message)
    }

    pub fn internal(who: &str, message: &str) -> Self {
        Self::state(StateKind::Internal, who, message)
    }

    pub fn cancelled(who: &str, message: &str) -> Self {
        Self::state(StateKind::Cancelled, who, message)
    }

    pub fn other(who: &str, message: &str) -> Self {
        Self::state(StateKind::Internal, who, message)
    }

    pub fn io(who: &str, message: &str) -> Self {
        Self::state(StateKind::Config, who, message)
    }

    pub fn read(who: &str, message: &str) -> Self {
        Self::state(StateKind::Config, who, message)
    }

    /// Add one rendered `  key: value` continuation line.
    pub fn with_field(mut self, key: impl Into<String>, value: impl Into<String>) -> Self {
        let key = key.into();
        let value = value.into();
        self.message.push_str(&format!("\n  {key}: {value}"));
        self.fields.push((key, value));
        self
    }

    pub fn with_fields(mut self, fields: Vec<(String, String)>) -> Self {
        for (key, value) in fields {
            self = self.with_field(key, value);
        }
        self
    }

    pub fn with_hint(mut self, hint: impl Into<String>) -> Self {
        let hint = hint.into();
        self.message.push_str(&format!("\n  hint: {hint}"));
        self.hint = Some(hint);
        self
    }

    pub fn with_cause(mut self, cause: Box<dyn Error + Send + Sync + 'static>) -> Self {
        self.message.push_str(&format!("\n  cause: {cause}"));
        self.cause = Some(cause);
        self
    }
}

impl Display for ExnFailState {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl fmt::Debug for ExnFailState {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ExnFailState")
            .field("message", &self.message)
            .field("kind", &self.kind)
            .field("fields", &self.fields)
            .field("hint", &self.hint)
            .field("cause", &self.cause.as_ref().map(ToString::to_string))
            .finish()
    }
}

impl Error for ExnFailState {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        self.cause
            .as_deref()
            .map(|error| error as &(dyn Error + 'static))
    }
}

// ---------------------------------------------------------------------------
// Raising and rendering (E-1, E-2, E-4)

/// Render the message. A `;` follows the message only when continuation lines
/// follow it.
pub fn render_message(
    who: &str,
    message: &str,
    fields: &[(String, String)],
    hint: Option<&str>,
    cause: Option<&(dyn Error + 'static)>,
) -> String {
    let mut tail = String::new();
    for (key, value) in fields {
        tail.push_str(&format!("\n  {key}: {value}"));
    }
    if let Some(cause) = cause {
        tail.push_str(&format!("\n  cause: {cause}"));
    }
    if let Some(hint) = hint {
        tail.push_str(&format!("\n  hint: {hint}"));
    }
    if tail.is_empty() {
        format!("{who}: {message}")
    } else {
        format!("{who}: {message};{tail}")
    }
}

/// The id of a security rule: its `Display` form, which is the rule's id for
/// the rule type and the value itself for anything already printable.
pub fn rule_id_of<R: Display + ?Sized>(rule: &R) -> String {
    rule.to_string()
}

/// Build the error for a failed stage (E-4).
///
/// `rule` is the security rule a refusal enforces (S2-03, D-037). It goes
/// into the fields, not the hint, so the name reaches the terminal through
/// the ordinary `  key: value` rendering; a refusal that cites no rule is
/// unchanged. Rust has no `raise`, so callers return this value as
/// `Err(...)`.
pub fn raise_state_error_at(
    kind: impl Into<StateKind>,
    who: &str,
    message: impl AsRef<str>,
    fields: &[(String, String)],
    hint: Option<&str>,
    cause: Option<Box<dyn Error + Send + Sync + 'static>>,
    rule: Option<&dyn Display>,
) -> ExnFailState {
    let kind = kind.into();
    let message = message.as_ref();
    let mut all_fields = fields.to_vec();
    if let Some(rule) = rule {
        all_fields.push(("rule".to_string(), rule_id_of(rule)));
    }
    let cause_ref = cause
        .as_deref()
        .map(|error| error as &(dyn Error + 'static));
    let rendered = render_message(who, message, &all_fields, hint, cause_ref);
    ExnFailState::new(rendered, kind, all_fields, hint.map(str::to_string), cause)
}

/// Turn any sequence of key/value pairs into the owned fields a failure
/// carries. Racket accepted `(listof (cons/c string? any/c))`; this keeps the
/// same freedom while normalising to `(String, String)`.
pub fn field_pairs<I, K, V>(fields: I) -> Vec<(String, String)>
where
    I: IntoIterator<Item = (K, V)>,
    K: Into<String>,
    V: ToString,
{
    fields
        .into_iter()
        .map(|(key, value)| (key.into(), value.to_string()))
        .collect()
}

/// Racket's `raise-state-error` takes optional keyword arguments; Rust has
/// none, so the same calls are served by this macro, which fills in the
/// defaults the keywords had.
macro_rules! raise_state_error {
    ($kind:expr, $who:expr, $message:expr $(,)?) => {
        $crate::errors::error_type::raise_state_error_at(
            $kind, $who, $message, &[], None, None, None,
        )
    };
    ($kind:expr, $who:expr, $message:expr, &[] $(,)?) => {
        $crate::errors::error_type::raise_state_error_at(
            $kind, $who, $message, &[], None, None, None,
        )
    };
    ($kind:expr, $who:expr, $message:expr, &[], None $(,)?) => {
        $crate::errors::error_type::raise_state_error_at(
            $kind, $who, $message, &[], None, None, None,
        )
    };
    ($kind:expr, $who:expr, $message:expr, &[], $hint:expr $(,)?) => {
        $crate::errors::error_type::raise_state_error_at(
            $kind,
            $who,
            $message,
            &[],
            $hint.map(|hint| hint.to_string()).as_deref(),
            None,
            None,
        )
    };
    ($kind:expr, $who:expr, $message:expr, $fields:expr $(,)?) => {
        $crate::errors::error_type::raise_state_error_at(
            $kind,
            $who,
            $message,
            &$crate::errors::error_type::field_pairs(($fields).iter().cloned()),
            None,
            None,
            None,
        )
    };
    ($kind:expr, $who:expr, $message:expr, $fields:expr, None $(,)?) => {
        $crate::errors::error_type::raise_state_error_at(
            $kind,
            $who,
            $message,
            &$crate::errors::error_type::field_pairs(($fields).iter().cloned()),
            None,
            None,
            None,
        )
    };
    ($kind:expr, $who:expr, $message:expr, $fields:expr, $hint:expr $(,)?) => {
        $crate::errors::error_type::raise_state_error_at(
            $kind,
            $who,
            $message,
            &$crate::errors::error_type::field_pairs(($fields).iter().cloned()),
            $hint.map(|hint| hint.to_string()).as_deref(),
            None,
            None,
        )
    };
}

pub(crate) use raise_state_error;

impl From<Box<dyn Error + Send + Sync + 'static>> for ExnFailState {
    fn from(error: Box<dyn Error + Send + Sync + 'static>) -> Self {
        let message = error.to_string();
        ExnFailState::new(message, StateKind::Internal, Vec::new(), None, Some(error))
    }
}

/// The process exit code for a state error (D-045).
///
/// The two kinds that had invented numbers use their sysexits names:
/// `Config` is 78 (EX_CONFIG) and `Internal` is 70 (EX_SOFTWARE).
pub fn state_error_exit_code(e: &ExnFailState) -> i32 {
    match e.kind {
        StateKind::Spec => 3,
        StateKind::Resolve => 4,
        StateKind::Fetch => 5,
        StateKind::Verify => 6,
        StateKind::Build => 7,
        StateKind::Install => 8,
        StateKind::Activate => 9,
        StateKind::Config => 78,
        StateKind::Cancelled => 130,
        StateKind::Internal => 70,
    }
}

// One predicate per kind (E-3).
macro_rules! kind_predicate {
    ($name:ident, $kind:ident) => {
        pub fn $name(e: &ExnFailState) -> bool {
            e.kind == StateKind::$kind
        }
    };
}

kind_predicate!(spec_error, Spec);
kind_predicate!(resolve_error, Resolve);
kind_predicate!(fetch_error, Fetch);
kind_predicate!(verify_error, Verify);
kind_predicate!(build_error, Build);
kind_predicate!(install_error, Install);
kind_predicate!(activate_error, Activate);
kind_predicate!(config_error, Config);
kind_predicate!(cancelled_error, Cancelled);
kind_predicate!(internal_error, Internal);

// ---------------------------------------------------------------------------
// Wrapping declaration failures (D-4, E-6)

/// Where a syntax object came from. `line` is 1-based; `column` is 0-based,
/// as in the reader.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SourceLocation {
    pub source: Option<String>,
    pub line: Option<u32>,
    pub column: Option<u32>,
}

/// A declaration that failed to parse: the offending expressions and the
/// parser's message.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SyntaxError {
    pub message: String,
    pub exprs: Vec<SourceLocation>,
}

impl Display for SyntaxError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.message.is_empty() {
            f.write_str("invalid syntax")
        } else {
            f.write_str(&self.message)
        }
    }
}

impl Error for SyntaxError {}

fn location_string(x: &SourceLocation) -> String {
    let source = x.source.as_deref().unwrap_or("?");
    let line = match x.line {
        Some(line) => line.to_string(),
        None => "?".to_string(),
    };
    // Columns are 0-based; humans get +1 (lines are already 1-based).
    let column = match x.column {
        Some(column) => (u64::from(column) + 1).to_string(),
        None => "?".to_string(),
    };
    format!("{source}:{line}:{column}")
}

/// Wrap a declaration failure for the spec-read boundary: locations go into
/// the fields and the original error into the cause, so callers only handle
/// one type. `who` defaults to `read-spec`.
pub fn syntax_error_to_state_error(
    e: SyntaxError,
    kind: StateKind,
    who: Option<&str>,
) -> ExnFailState {
    let who = who.unwrap_or("read-spec");
    let locations: Vec<String> = e.exprs.iter().map(location_string).collect();
    let fields = vec![("at".to_string(), locations.join(", "))];
    let cause: &(dyn Error + 'static) = &e;
    let message = render_message(who, "invalid declaration", &fields, None, Some(cause));
    ExnFailState::new(message, kind, fields, None, Some(Box::new(e)))
}
