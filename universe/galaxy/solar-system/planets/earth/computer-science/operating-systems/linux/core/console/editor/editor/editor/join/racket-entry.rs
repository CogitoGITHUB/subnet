//! Rust translation of `racket-entry.rkt`.
//!
//! Racket runtime objects are represented by their nearest `std` type and
//! marked with `// stays in Racket: ...`; functions from other Racket modules
//! are kept as protocol boundaries rather than reimplemented here.

use std::collections::HashMap;
use std::io::{self, BufRead, Write};
use std::sync::LazyLock;

// stays in Racket: wire-in is a runtime input port; nearest Rust type is std::io::Stdin
fn wire_in() -> io::Stdin {
    io::stdin()
}

// stays in Racket: wire-out is a runtime output port; nearest Rust type is std::io::Stdout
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

// stays in Racket: exn:fail:editor carries a Racket error record; nearest Rust type is this struct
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

// stays in Racket: request is a Racket struct from protocol-shared.rkt; nearest Rust type is this record
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Request {
    pub op: String,
    pub args: Args,
}

// stays in Racket: response is a Racket struct from protocol-shared.rkt; nearest Rust type is this record
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Response {
    pub ok: bool,
    pub data: Hash,
}

// stays in Racket: read-request parses the wire protocol; nearest Rust type is dyn BufRead
fn read_request(_wire_in: &mut dyn BufRead) -> io::Result<Option<Request>> {
    unimplemented!("protocol parsing stays in Racket")
}

// stays in Racket: write-response formats the wire protocol; nearest Rust type is dyn Write
fn write_response(_wire_out: &mut dyn Write, _ok: bool, _data: &Hash) -> io::Result<()> {
    unimplemented!("protocol writing stays in Racket")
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

// stays in Racket: narration's note writes through a Racket port; nearest Rust type is a Write
fn note(out: &mut impl Write, who: &str, what: &str) -> io::Result<()> {
    writeln!(out, "{who}: {what}")
}

pub fn main() -> io::Result<()> {
    // parameterize current-output-port to current-error-port
    // stays in Racket: current-output-port is a parameter; nearest Rust type is std::io::Stderr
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
