//! One job: the one door that turns a rule and an offending value into the
//! refusal every reader sees.
//!
//! The refusal is an error record from `../errors/raise.rs` and nothing else:
//! who is this area, where is this file, and what is one sentence naming the
//! rule id, the value, what the rule refuses, and what the reader may do. A
//! refusal answers the CLI with exit code 2 (`entry/dispatch.rs`), so a reader
//! who sees 2 knows a rule stopped the run and not that a document held a
//! finding. Nothing here prints: `errors/render.rs` is the only printer.
//!
//! No caller yet. `literate/targets.rs` and `generation/write.rs` still raise
//! their own refusals, and rewiring them is a change in those areas and the
//! owner's. This door exists so that the change is one line per door when it
//! comes, and so that no second shape of refusal can grow beside it.

use std::error::Error;
use std::fmt;

/// The one refusal shape: an error record carrying the area it came from, the
/// file that raised it, and the sentence a reader sees.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ErrRecord {
    pub area: &'static str,
    pub file: &'static str,
    pub message: String,
}

impl ErrRecord {
    pub fn new(area: &'static str, file: &'static str, message: String) -> Self {
        Self {
            area,
            file,
            message,
        }
    }
}

impl fmt::Display for ErrRecord {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}: {}", self.area, self.file, self.message)
    }
}

impl Error for ErrRecord {}

/// What this door needs to know about a rule: the id a reader can match
/// against the README, what the rule refuses, and what the reader may do
/// instead.
pub trait SecurityRule {
    fn security_rule_id(&self) -> &str;
    fn security_rule_refuses(&self) -> &str;
    fn security_rule_remedy(&self) -> &str;
}

/// raise_err builds the error record every refusal is made of. Callers turn it
/// into an error with `Err(...)` or `?`; nothing here prints it.
pub fn raise_err(area: &'static str, file: &'static str, message: String) -> ErrRecord {
    ErrRecord::new(area, file, message)
}

/// refuse raises the one refusal shape, and answers nothing. It takes a rule
/// and not an id - a caller looks the id up in `security`, so a rule that does
/// not exist is caught there and not printed as a broken message here. The rule
/// id is named in the text so a reader can match the line on the screen with
/// the rule in the README.
pub fn refuse<R, V>(rule: &R, value: V) -> ErrRecord
where
    R: SecurityRule + ?Sized,
    V: fmt::Display,
{
    raise_err(
        "security",
        "refuse.rs",
        format!(
            "rule {} refuses \"{}\": {}; {}",
            rule.security_rule_id(),
            value,
            rule.security_rule_refuses(),
            rule.security_rule_remedy()
        ),
    )
}
