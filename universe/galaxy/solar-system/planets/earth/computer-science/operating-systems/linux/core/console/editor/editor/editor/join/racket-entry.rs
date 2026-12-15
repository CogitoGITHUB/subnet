//! Rust translation of `racket-entry.rkt`.
//!
//! The wire is a line-based text protocol over `std::io` ports:
//!
//! * a request is one line: the operation, then the arguments, each field
//!   separated by a single space and escaped (see [`escape`]);
//! * a response is one line: `ok` or `err`, then `key=value` fields. A value is
//!   `#t`/`#f` for a boolean, `s:<text>` for text and `l:<arg>,<arg>` for a list
//!   of arguments.
//!
//! An empty line (or end of input) ends the conversation.

use std::collections::HashMap;
use std::io::{self, BufRead, Write};
use std::sync::LazyLock;

fn wire_in() -> io::Stdin {
    io::stdin()
}

fn wire_out() -> io::Stdout {
    io::stdout()
}

pub type Args = Vec<String>;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Value {
    Bool(bool),
    Text(String),
    Args(Args),
}

pub type Hash = HashMap<&'static str, Value>;
pub type Handler = fn(Args) -> Hash;

fn answer_ping(_args: Args) -> Hash {
    HashMap::from([
        ("pong", Value::Bool(true)),
        ("who", Value::Text("the meaning side".to_owned())),
    ])
}

fn answer_echo(args: Args) -> Hash {
    HashMap::from([("echo", Value::Args(args))])
}

static OPERATIONS: LazyLock<HashMap<&'static str, Handler>> = LazyLock::new(|| {
    HashMap::from([
        ("ping", answer_ping as Handler),
        ("echo", answer_echo as Handler),
    ])
});

pub fn operations() -> &'static HashMap<&'static str, Handler> {
    &OPERATIONS
}

/// The editor's error record, raised for an unknown operation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EditorError {
    pub kind: String,
    pub what: String,
    pub message: String,
    pub what_to_do: String,
}

impl EditorError {
    fn unknown_op(op: &str) -> Self {
        Self {
            kind: "err-unknown-op".to_owned(),
            what: "the meaning side".to_owned(),
            message: format!("there is no operation named {op}"),
            what_to_do: "ask for one of: ping, echo".to_owned(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AnswerError {
    Editor(EditorError),
    Unexpected(String),
}

impl AnswerError {
    fn into_hash(self) -> Hash {
        match self {
            Self::Editor(error) => HashMap::from([
                ("kind", Value::Text(error.kind)),
                ("what", Value::Text(error.what)),
                ("what_to_do", Value::Text(error.what_to_do)),
            ]),
            Self::Unexpected(message) => HashMap::from([
                ("kind", Value::Text("err-unexpected".to_owned())),
                ("what", Value::Text(message)),
                (
                    "what_to_do",
                    Value::Text("read the stderr of the meaning side".to_owned()),
                ),
            ]),
        }
    }
}

pub fn answer_op(op: &str, args: Args) -> Result<Hash, AnswerError> {
    match operations().get(op) {
        Some(handler) => Ok((*handler)(args)),
        None => Err(AnswerError::Editor(EditorError::unknown_op(op))),
    }
}

/// A request as it travels on the wire.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Request {
    pub op: String,
    pub args: Args,
}

/// The answer to a request, as it travels on the wire.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Response {
    pub ok: bool,
    pub data: Hash,
}

/// Escapes one protocol field so it can hold spaces, commas and newlines.
fn escape(field: &str) -> String {
    let mut out = String::with_capacity(field.len());
    for ch in field.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            ' ' => out.push_str("\\s"),
            '\n' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            ',' => out.push_str("\\,"),
            other => out.push(other),
        }
    }
    out
}

/// Reverses [`escape`]; an unknown escape keeps its character.
fn unescape(field: &str) -> String {
    let mut out = String::with_capacity(field.len());
    let mut chars = field.chars();
    while let Some(ch) = chars.next() {
        if ch != '\\' {
            out.push(ch);
            continue;
        }
        match chars.next() {
            Some('s') => out.push(' '),
            Some('n') => out.push('\n'),
            Some('t') => out.push('\t'),
            Some(other) => out.push(other),
            None => out.push('\\'),
        }
    }
    out
}

/// Reads one request line, or `None` when the wire is empty or closed.
fn read_request(wire_in: &mut dyn BufRead) -> io::Result<Option<Request>> {
    let mut line = String::new();
    if wire_in.read_line(&mut line)? == 0 {
        return Ok(None);
    }
    let line = line.trim_end_matches(['\n', '\r']);
    if line.is_empty() {
        return Ok(None);
    }

    let mut fields = line.split(' ');
    let op = unescape(fields.next().unwrap_or_default());
    let args: Args = fields.map(unescape).collect();
    Ok(Some(Request { op, args }))
}

/// Writes one value in its wire form.
fn write_value(value: &Value, line: &mut String) {
    match value {
        Value::Bool(flag) => line.push_str(if *flag { "#t" } else { "#f" }),
        Value::Text(text) => {
            line.push_str("s:");
            line.push_str(&escape(text));
        }
        Value::Args(args) => {
            line.push_str("l:");
            for (index, arg) in args.iter().enumerate() {
                if index > 0 {
                    line.push(',');
                }
                line.push_str(&escape(arg));
            }
        }
    }
}

/// Writes one response line and flushes it.
fn write_response(wire_out: &mut dyn Write, ok: bool, data: &Hash) -> io::Result<()> {
    let mut line = String::new();
    line.push_str(if ok { "ok" } else { "err" });

    let mut entries: Vec<(&'static str, &Value)> =
        data.iter().map(|(key, value)| (*key, value)).collect();
    entries.sort_by_key(|(key, _)| *key);

    for (key, value) in entries {
        line.push(' ');
        line.push_str(&escape(key));
        line.push('=');
        write_value(value, &mut line);
    }

    writeln!(wire_out, "{line}")?;
    wire_out.flush()
}

pub fn serve(
    wire_in: &mut dyn BufRead,
    wire_out: &mut dyn Write,
) -> io::Result<Option<Response>> {
    let Some(asked) = read_request(wire_in)? else {
        return Ok(None);
    };

    let answered = match answer_op(&asked.op, asked.args) {
        Ok(data) => Response { ok: true, data },
        Err(error) => Response {
            ok: false,
            data: error.into_hash(),
        },
    };

    write_response(wire_out, answered.ok, &answered.data)?;
    Ok(Some(answered))
}

fn note(out: &mut impl Write, who: &str, what: &str) -> io::Result<()> {
    writeln!(out, "{who}: {what}")
}

pub fn main() -> io::Result<()> {
    let mut stderr = io::stderr();
    note(
        &mut stderr,
        "the meaning side",
        "waiting for a request on the wire; it ends on the answer",
    )?;

    let stdin = wire_in();
    let stdout = wire_out();
    let mut wire_in = stdin.lock();
    let mut wire_out = stdout;

    let _ = serve(&mut wire_in, &mut wire_out)?;
    Ok(())
}
