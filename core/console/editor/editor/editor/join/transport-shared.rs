//! Rust translation of transport-shared.rkt (std only).
//!
//! The wire is JSON Lines: one JSON value per line, written to and read from
//! ordinary files that are handed to the child process as ports.

use std::collections::BTreeMap;
use std::ffi::{OsStr, OsString};
use std::fs::{self, File};
use std::io::{self, BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// A JSON value: the nearest Rust equivalent of the Racket values the wire
/// protocol reads and writes.
#[derive(Debug, Clone, PartialEq)]
pub enum Json {
    Null,
    Bool(bool),
    Number(f64),
    String(String),
    Array(Vec<Json>),
    Object(BTreeMap<String, Json>),
}

/// A request message: an object of fields, encoded as one JSON line.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Message(pub BTreeMap<String, Json>);

impl Message {
    pub fn new() -> Self {
        Message(BTreeMap::new())
    }

    pub fn insert(&mut self, key: impl Into<String>, value: Json) -> Option<Json> {
        self.0.insert(key.into(), value)
    }

    pub fn get(&self, key: &str) -> Option<&Json> {
        self.0.get(key)
    }
}

impl From<BTreeMap<String, Json>> for Message {
    fn from(fields: BTreeMap<String, Json>) -> Self {
        Message(fields)
    }
}

/// An answer from the meaning side: a success flag and the fields that came
/// with it.
#[derive(Debug, Clone, PartialEq)]
pub struct Response {
    pub ok: bool,
    pub fields: BTreeMap<String, Json>,
}

impl Response {
    pub fn new(ok: bool, fields: BTreeMap<String, Json>) -> Self {
        Response { ok, fields }
    }

    pub fn get(&self, key: &str) -> Option<&Json> {
        self.fields.get(key)
    }

    fn from_json(value: Json) -> Self {
        match value {
            Json::Object(mut fields) => {
                let ok = match fields.remove("ok") {
                    Some(Json::Bool(ok)) => ok,
                    Some(other) => {
                        fields.insert("ok".to_string(), other);
                        true
                    }
                    None => true,
                };
                Response { ok, fields }
            }
            other => {
                let mut fields = BTreeMap::new();
                fields.insert("value".to_string(), other);
                Response { ok: true, fields }
            }
        }
    }
}

/// Call `program` over the wire: write the request to a file, run the child
/// with that file as its input and files for its answer and voice as its
/// output, then read the answer back.
pub fn call_over_wire(
    program: &OsStr,
    args: &[OsString],
    request: &Message,
    cwd: Option<&Path>,
) -> Response {
    // The drop guard is the Rust equivalent of `dynamic-wind`'s after thunk:
    // the work directory goes away however this function leaves.
    let work = WorkDirectory(make_temporary_directory("run-wire-"));
    let request_path = work.0.join("request.jsonl");
    let answer_path = work.0.join("answer.jsonl");
    let voice_path = work.0.join("voice.log");

    let mut request_file = File::create(&request_path).expect("create request.jsonl");
    write_message(&mut request_file, request).expect("write the request");
    drop(request_file);

    let mut command = Command::new(program);
    command
        .args(args)
        .arg(&request_path)
        .arg(&answer_path)
        .stdin(Stdio::from(
            File::open(&request_path).expect("open request.jsonl"),
        ))
        .stdout(Stdio::from(
            File::create(&answer_path).expect("create answer.jsonl"),
        ))
        .stderr(Stdio::from(
            File::create(&voice_path).expect("create voice.log"),
        ));
    if let Some(cwd) = cwd {
        command.current_dir(cwd);
    }
    let status = command.status().expect("run the child");
    let exit_code = match status.code() {
        Some(code) => code.to_string(),
        None => format!("{status}"),
    };

    read_response_file(&answer_path).unwrap_or_else(|| {
        let mut fields = BTreeMap::new();
        fields.insert(
            "kind".to_string(),
            Json::String("err-no-response".to_string()),
        );
        fields.insert(
            "what".to_string(),
            Json::String(format!(
                "the meaning side closed the wire with no answer (exit {exit_code})"
            )),
        );
        fields.insert(
            "what_to_do".to_string(),
            Json::String(format!(
                "run the child by hand and read its voice: {}",
                voice_text(&voice_path)
            )),
        );
        Response { ok: false, fields }
    })
}

pub fn read_response_file(path: &Path) -> Option<Response> {
    if path.is_file() {
        let mut file = BufReader::new(File::open(path).expect("open the answer"));
        Some(read_response(&mut file).expect("read the answer"))
    } else {
        None
    }
}

pub fn voice_text(path: &Path) -> String {
    if path.is_file() {
        fs::read_to_string(path).expect("read the voice log")
    } else {
        String::new()
    }
}

fn write_message(port: &mut impl Write, message: &Message) -> io::Result<()> {
    let value = Json::Object(message.0.clone());
    write_json(port, &value)?;
    port.write_all(b"\n")
}

fn read_response(port: &mut impl BufRead) -> io::Result<Response> {
    loop {
        let mut line = String::new();
        if port.read_line(&mut line)? == 0 {
            return Err(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "no response on the wire",
            ));
        }
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        return Ok(Response::from_json(parse_json(line)?));
    }
}

/// A fresh temporary directory.
fn make_temporary_directory(prefix: &str) -> PathBuf {
    use std::sync::atomic::{AtomicU32, Ordering};

    static COUNTER: AtomicU32 = AtomicU32::new(0);

    let base = std::env::temp_dir();
    loop {
        let index = COUNTER.fetch_add(1, Ordering::Relaxed);
        let candidate = base.join(format!("{prefix}{}-{index}", std::process::id()));
        match fs::create_dir(&candidate) {
            Ok(()) => return candidate,
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(error) => panic!("create temporary directory: {error}"),
        }
    }
}

/// Removes its directory when dropped.
struct WorkDirectory(PathBuf);

impl Drop for WorkDirectory {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn write_json(out: &mut impl Write, value: &Json) -> io::Result<()> {
    match value {
        Json::Null => out.write_all(b"null"),
        Json::Bool(true) => out.write_all(b"true"),
        Json::Bool(false) => out.write_all(b"false"),
        Json::Number(number) => {
            if number.is_finite() {
                write!(out, "{number}")
            } else {
                out.write_all(b"null")
            }
        }
        Json::String(text) => write_json_string(out, text),
        Json::Array(items) => {
            out.write_all(b"[")?;
            for (index, item) in items.iter().enumerate() {
                if index > 0 {
                    out.write_all(b",")?;
                }
                write_json(out, item)?;
            }
            out.write_all(b"]")
        }
        Json::Object(fields) => {
            out.write_all(b"{")?;
            for (index, (key, item)) in fields.iter().enumerate() {
                if index > 0 {
                    out.write_all(b",")?;
                }
                write_json_string(out, key)?;
                out.write_all(b":")?;
                write_json(out, item)?;
            }
            out.write_all(b"}")
        }
    }
}

fn write_json_string(out: &mut impl Write, value: &str) -> io::Result<()> {
    out.write_all(b"\"")?;
    for c in value.chars() {
        match c {
            '"' => out.write_all(b"\\\"")?,
            '\\' => out.write_all(b"\\\\")?,
            '\n' => out.write_all(b"\\n")?,
            '\r' => out.write_all(b"\\r")?,
            '\t' => out.write_all(b"\\t")?,
            '\u{0008}' => out.write_all(b"\\b")?,
            '\u{000c}' => out.write_all(b"\\f")?,
            c if (c as u32) < 0x20 => write!(out, "\\u{:04x}", c as u32)?,
            c => {
                let mut buffer = [0u8; 4];
                out.write_all(c.encode_utf8(&mut buffer).as_bytes())?;
            }
        }
    }
    out.write_all(b"\"")
}

fn parse_json(text: &str) -> io::Result<Json> {
    let mut parser = Parser {
        input: text,
        pos: 0,
    };
    let value = parser.parse_value()?;
    parser.skip_whitespace();
    if parser.pos != text.len() {
        return Err(invalid("trailing characters after the JSON value"));
    }
    Ok(value)
}

struct Parser<'a> {
    input: &'a str,
    pos: usize,
}

impl Parser<'_> {
    fn peek(&self) -> Option<char> {
        self.input[self.pos..].chars().next()
    }

    fn bump(&mut self) -> Option<char> {
        let c = self.peek()?;
        self.pos += c.len_utf8();
        Some(c)
    }

    fn skip_whitespace(&mut self) {
        while matches!(self.peek(), Some(' ' | '\t' | '\r' | '\n')) {
            self.bump();
        }
    }

    fn expect_char(&mut self, expected: char) -> io::Result<()> {
        match self.bump() {
            Some(c) if c == expected => Ok(()),
            other => Err(invalid(format!("expected {expected:?}, found {other:?}"))),
        }
    }

    fn expect_literal(&mut self, literal: &str) -> io::Result<()> {
        if self.input[self.pos..].starts_with(literal) {
            self.pos += literal.len();
            Ok(())
        } else {
            Err(invalid(format!("expected {literal:?}")))
        }
    }

    fn parse_value(&mut self) -> io::Result<Json> {
        self.skip_whitespace();
        match self.peek() {
            Some('n') => {
                self.expect_literal("null")?;
                Ok(Json::Null)
            }
            Some('t') => {
                self.expect_literal("true")?;
                Ok(Json::Bool(true))
            }
            Some('f') => {
                self.expect_literal("false")?;
                Ok(Json::Bool(false))
            }
            Some('"') => self.parse_string().map(Json::String),
            Some('[') => self.parse_array(),
            Some('{') => self.parse_object(),
            Some(c) if c == '-' || c.is_ascii_digit() => self.parse_number(),
            Some(c) => Err(invalid(format!("unexpected character {c:?}"))),
            None => Err(invalid("unexpected end of input")),
        }
    }

    fn parse_array(&mut self) -> io::Result<Json> {
        self.expect_char('[')?;
        let mut items = Vec::new();
        self.skip_whitespace();
        if self.peek() == Some(']') {
            self.bump();
            return Ok(Json::Array(items));
        }
        loop {
            items.push(self.parse_value()?);
            self.skip_whitespace();
            match self.bump() {
                Some(',') => self.skip_whitespace(),
                Some(']') => return Ok(Json::Array(items)),
                other => {
                    return Err(invalid(format!("expected ',' or ']', found {other:?}")));
                }
            }
        }
    }

    fn parse_object(&mut self) -> io::Result<Json> {
        self.expect_char('{')?;
        let mut fields = BTreeMap::new();
        self.skip_whitespace();
        if self.peek() == Some('}') {
            self.bump();
            return Ok(Json::Object(fields));
        }
        loop {
            self.skip_whitespace();
            let key = self.parse_string()?;
            self.skip_whitespace();
            self.expect_char(':')?;
            let value = self.parse_value()?;
            fields.insert(key, value);
            self.skip_whitespace();
            match self.bump() {
                Some(',') => self.skip_whitespace(),
                Some('}') => return Ok(Json::Object(fields)),
                other => {
                    return Err(invalid(format!("expected ',' or '}}', found {other:?}")));
                }
            }
        }
    }

    fn parse_number(&mut self) -> io::Result<Json> {
        let start = self.pos;
        while let Some(c) = self.peek() {
            if c.is_ascii_digit() || matches!(c, '-' | '+' | '.' | 'e' | 'E') {
                self.bump();
            } else {
                break;
            }
        }
        let text = &self.input[start..self.pos];
        text.parse::<f64>()
            .map(Json::Number)
            .map_err(|_| invalid(format!("bad number {text:?}")))
    }

    fn parse_string(&mut self) -> io::Result<String> {
        self.expect_char('"')?;
        let mut out = String::new();
        loop {
            match self.bump() {
                None => return Err(invalid("unterminated string")),
                Some('"') => return Ok(out),
                Some('\\') => match self.bump() {
                    Some('"') => out.push('"'),
                    Some('\\') => out.push('\\'),
                    Some('/') => out.push('/'),
                    Some('b') => out.push('\u{0008}'),
                    Some('f') => out.push('\u{000c}'),
                    Some('n') => out.push('\n'),
                    Some('r') => out.push('\r'),
                    Some('t') => out.push('\t'),
                    Some('u') => {
                        let code = self.parse_hex4()?;
                        let scalar = if (0xD800..=0xDBFF).contains(&code) {
                            if self.bump() != Some('\\') || self.bump() != Some('u') {
                                return Err(invalid("unpaired high surrogate"));
                            }
                            let low = self.parse_hex4()?;
                            if !(0xDC00..=0xDFFF).contains(&low) {
                                return Err(invalid("bad low surrogate"));
                            }
                            0x10000 + (((code as u32) - 0xD800) << 10) + ((low as u32) - 0xDC00)
                        } else {
                            code as u32
                        };
                        out.push(
                            char::from_u32(scalar).ok_or_else(|| invalid("bad unicode escape"))?,
                        );
                    }
                    other => {
                        return Err(invalid(format!("bad escape \\{other:?}")));
                    }
                },
                Some(c) if (c as u32) < 0x20 => {
                    return Err(invalid("control character in string"));
                }
                Some(c) => out.push(c),
            }
        }
    }

    fn parse_hex4(&mut self) -> io::Result<u16> {
        let mut value: u16 = 0;
        for _ in 0..4 {
            let c = self
                .bump()
                .ok_or_else(|| invalid("truncated unicode escape"))?;
            let digit = c
                .to_digit(16)
                .ok_or_else(|| invalid("bad unicode escape"))? as u16;
            value = value * 16 + digit;
        }
        Ok(value)
    }
}

fn invalid(what: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, what.into())
}
