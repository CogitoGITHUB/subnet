//! Console output shared by the editor's narration front-ends.
//!
//! Events are printed either as space-separated s-expressions or as JSON
//! objects. The output format is a process-wide setting, mirroring the
//! parameter the Racket implementation exposes.

use std::fmt;
use std::io::{self, Write};
use std::sync::atomic::{AtomicU8, Ordering};

/// How events are rendered when printed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum OutputFormat {
    /// Space-separated s-expression (the default).
    #[default]
    Sexp,
    /// A JSON object.
    Json,
}

impl OutputFormat {
    fn as_u8(self) -> u8 {
        match self {
            OutputFormat::Sexp => 0,
            OutputFormat::Json => 1,
        }
    }

    fn from_u8(value: u8) -> Self {
        match value {
            1 => OutputFormat::Json,
            _ => OutputFormat::Sexp,
        }
    }
}

static OUTPUT_FORMAT: AtomicU8 = AtomicU8::new(0);

/// Returns the current output format.
pub fn output_format() -> OutputFormat {
    OutputFormat::from_u8(OUTPUT_FORMAT.load(Ordering::Relaxed))
}

/// Sets the output format used by [`print_event`].
pub fn set_output_format(format: OutputFormat) {
    OUTPUT_FORMAT.store(format.as_u8(), Ordering::Relaxed);
}

/// A narration event ready to be printed.
#[derive(Clone, Debug, PartialEq)]
pub struct Event {
    /// The kind of event, such as `key` or `command`.
    pub kind: String,
    /// Who produced the event.
    pub who: Value,
    /// Why it happened.
    pub why: Value,
    /// When it started.
    pub started: Value,
    /// When it ended, if it has.
    pub ended: Option<Value>,
    /// How long it took in milliseconds, if known.
    pub duration_ms: Option<Value>,
    /// Arbitrary payload attached to the event.
    pub data: Value,
    /// Whether the payload was redacted.
    pub redacted: bool,
}

/// A dynamically typed value carried by an [`Event`].
///
/// This is the nearest Rust equivalent of the Racket values the narration
/// code passes around: booleans, numbers, strings, symbols, lists and pairs.
#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    /// `#t` or `#f`.
    Bool(bool),
    /// An exact integer.
    Int(i64),
    /// An inexact number.
    Float(f64),
    /// A string.
    Str(String),
    /// A symbol.
    Symbol(String),
    /// A proper list.
    List(Vec<Value>),
    /// A cons cell, used for association lists.
    Pair(Box<Value>, Box<Value>),
}

impl Value {
    /// Builds a symbol value.
    pub fn symbol(name: impl Into<String>) -> Self {
        Value::Symbol(name.into())
    }

    /// Builds a string value.
    pub fn string(text: impl Into<String>) -> Self {
        Value::Str(text.into())
    }

    /// Builds an integer value.
    pub fn int(number: i64) -> Self {
        Value::Int(number)
    }

    /// Builds a boolean value.
    pub fn bool(value: bool) -> Self {
        Value::Bool(value)
    }

    /// Builds a list value.
    pub fn list(items: Vec<Value>) -> Self {
        Value::List(items)
    }

    /// Builds a pair value.
    pub fn pair(key: Value, value: Value) -> Self {
        Value::Pair(Box::new(key), Box::new(value))
    }
}

impl fmt::Display for Value {
    /// Renders the value the way Racket's `~a` does.
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Value::Bool(true) => formatter.write_str("#t"),
            Value::Bool(false) => formatter.write_str("#f"),
            Value::Int(number) => write!(formatter, "{number}"),
            Value::Float(number) => formatter.write_str(&float_to_string(*number)),
            Value::Str(text) | Value::Symbol(text) => formatter.write_str(text),
            Value::List(items) => {
                formatter.write_str("(")?;
                for (index, item) in items.iter().enumerate() {
                    if index > 0 {
                        formatter.write_str(" ")?;
                    }
                    write!(formatter, "{item}")?;
                }
                formatter.write_str(")")
            }
            Value::Pair(key, value) => write!(formatter, "({key} . {value})"),
        }
    }
}

/// Prints one line and flushes standard output.
pub fn print_line(text: &str) {
    println!("{text}");
    let _ = io::stdout().flush();
}

/// Prints an event in the current output format.
pub fn print_event(event: &Event) {
    print_line(&event_to_string(event, output_format()));
}

/// Prints an error as a single line.
///
/// Any type that formats itself with [`fmt::Display`] can be printed, which is
/// the nearest Rust equivalent of the Racket `err-line` renderer.
pub fn print_error(error: &impl fmt::Display) {
    print_line(&error.to_string());
}

/// Renders an event in the requested format.
pub fn event_to_string(event: &Event, format: OutputFormat) -> String {
    match format {
        OutputFormat::Json => event_to_json(event),
        OutputFormat::Sexp => event_to_sexp(event),
    }
}

fn event_to_sexp(event: &Event) -> String {
    let items = [
        Value::Symbol(event.kind.clone()),
        event.who.clone(),
        event.why.clone(),
        event.started.clone(),
        event.ended.clone().unwrap_or(Value::Bool(false)),
        event.duration_ms.clone().unwrap_or(Value::Bool(false)),
        event.data.clone(),
        Value::Bool(event.redacted),
    ];
    let rendered: Vec<String> = items.iter().map(ToString::to_string).collect();
    format!("({})", rendered.join(" "))
}

fn event_to_json(event: &Event) -> String {
    let pairs = [
        (Value::symbol("kind"), Value::string(event.kind.clone())),
        (Value::symbol("who"), event.who.clone()),
        (Value::symbol("why"), event.why.clone()),
        (Value::symbol("started"), event.started.clone()),
        (
            Value::symbol("ended"),
            event.ended.clone().unwrap_or_else(|| Value::string("")),
        ),
        (
            Value::symbol("duration_ms"),
            event.duration_ms.clone().unwrap_or(Value::Int(0)),
        ),
        (Value::symbol("data"), event.data.clone()),
        (Value::symbol("redacted"), Value::Bool(event.redacted)),
    ];
    object_to_json(&pairs)
}

fn value_to_json(value: &Value) -> String {
    match value {
        Value::Bool(false) => "null".to_string(),
        Value::Bool(true) => "true".to_string(),
        Value::Str(text) => json_string(text),
        Value::Int(number) => number.to_string(),
        Value::Float(number) => float_to_string(*number),
        Value::List(items) if is_object(items) => {
            let pairs: Vec<(Value, Value)> = items
                .iter()
                .filter_map(|item| match item {
                    Value::Pair(key, value) => Some(((**key).clone(), (**value).clone())),
                    _ => None,
                })
                .collect();
            object_to_json(&pairs)
        }
        Value::List(items) => array_to_json(items),
        other => json_string(&other.to_string()),
    }
}

fn is_object(items: &[Value]) -> bool {
    !items.is_empty() && items.iter().all(|item| matches!(item, Value::Pair(..)))
}

fn object_to_json(pairs: &[(Value, Value)]) -> String {
    let parts: Vec<String> = pairs
        .iter()
        .map(|(key, value)| format!("{}:{}", json_string(&json_key(key)), value_to_json(value)))
        .collect();
    format!("{{{}}}", parts.join(","))
}

fn array_to_json(values: &[Value]) -> String {
    let parts: Vec<String> = values.iter().map(value_to_json).collect();
    format!("[{}]", parts.join(","))
}

/// Quotes and escapes a string for JSON.
fn json_string(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for character in text.chars() {
        match character {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            '\r' => out.push_str("\\r"),
            other => out.push(other),
        }
    }
    format!("\"{out}\"")
}

fn json_key(value: &Value) -> String {
    match value {
        Value::Symbol(name) | Value::Str(name) => name.clone(),
        other => other.to_string(),
    }
}

fn float_to_string(number: f64) -> String {
    if !number.is_finite() {
        return number.to_string();
    }
    let text = number.to_string();
    if text.contains('.') || text.contains('e') || text.contains('E') {
        text
    } else {
        format!("{text}.0")
    }
}
