//! mcp-tools.rs -- the state MCP server (E-27). JSON-RPC 2.0 over stdio,
//! one object per line in each direction. Deliberately small: tools are
//! the state commands, read-only ones run free, state-changing ones need
//! the confirmation token handed out by initialize.
//!
//! Three methods, no more:
//!   initialize  -> protocolVersion, capabilities, confirmationToken
//!   tools/list  -> every state command with its arity and whether it
//!                  needs the token
//!   tools/call  -> run one command, return its --format json document
//!                  as text content
//!
//! The token is the whole safety story: a state-changing call without it
//! is refused before anything is touched, with the same kind of config
//! refusal the CLI would give. Read-only tools never look at it.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::error::Error;
use std::fmt;
use std::fs::{self, File};
use std::io::{self, BufRead, Read, Write};
use std::path::{Path, PathBuf};

use crate::entry::cli::{command_json, parse_args};
use crate::machine::events_dir::events_dir;
use crate::narration::narration::wait_for;
use crate::security::security::{
    confirmation_refusal, rule_state_changing, security_rule_id, state_changing,
};

// ---------------------------------------------------------------------------
// A tiny JSON value, parser and writer. The project uses std only, so the
// jsexpr representation the Racket version got from `json` lives here.

/// The jsexpr equivalent: null, booleans, numbers, strings, arrays and
/// objects.
#[derive(Clone, Debug, PartialEq)]
pub enum Json {
    Null,
    Bool(bool),
    Number(f64),
    String(String),
    Array(Vec<Json>),
    Object(BTreeMap<String, Json>),
}

impl Json {
    pub fn str(text: impl Into<String>) -> Json {
        Json::String(text.into())
    }

    pub fn num(value: i64) -> Json {
        Json::Number(value as f64)
    }

    pub fn array(items: Vec<Json>) -> Json {
        Json::Array(items)
    }

    pub fn object(entries: Vec<(&str, Json)>) -> Json {
        Json::Object(
            entries
                .into_iter()
                .map(|(key, value)| (key.to_string(), value))
                .collect(),
        )
    }

    pub fn is_object(&self) -> bool {
        matches!(self, Json::Object(_))
    }

    pub fn as_str(&self) -> Option<&str> {
        match self {
            Json::String(text) => Some(text),
            _ => None,
        }
    }

    pub fn as_array(&self) -> Option<&[Json]> {
        match self {
            Json::Array(items) => Some(items),
            _ => None,
        }
    }

    pub fn as_i64(&self) -> Option<i64> {
        match self {
            Json::Number(value) => Some(*value as i64),
            _ => None,
        }
    }

    pub fn get(&self, key: &str) -> Option<&Json> {
        match self {
            Json::Object(entries) => entries.get(key),
            _ => None,
        }
    }
}

/// A JSON parse failure, with the byte offset where parsing stopped.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct JsonParseError {
    pub message: String,
    pub position: usize,
}

impl fmt::Display for JsonParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} at byte {}", self.message, self.position)
    }
}

impl Error for JsonParseError {}

struct JsonParser<'a> {
    input: &'a str,
    pos: usize,
}

impl<'a> JsonParser<'a> {
    fn error(&self, message: &str) -> JsonParseError {
        JsonParseError {
            message: message.to_string(),
            position: self.pos,
        }
    }

    fn peek_byte(&self) -> Option<u8> {
        self.input.as_bytes().get(self.pos).copied()
    }

    fn skip_ws(&mut self) {
        while matches!(self.peek_byte(), Some(b' ' | b'\t' | b'\n' | b'\r')) {
            self.pos += 1;
        }
    }

    fn parse_value(&mut self) -> Result<Json, JsonParseError> {
        match self.peek_byte() {
            Some(b'{') => self.parse_object(),
            Some(b'[') => self.parse_array(),
            Some(b'"') => self.parse_string().map(Json::String),
            Some(b't') => self.parse_literal("true", Json::Bool(true)),
            Some(b'f') => self.parse_literal("false", Json::Bool(false)),
            Some(b'n') => self.parse_literal("null", Json::Null),
            Some(b'-') | Some(b'0'..=b'9') => self.parse_number(),
            _ => Err(self.error("expected a JSON value")),
        }
    }

    fn parse_literal(&mut self, text: &str, value: Json) -> Result<Json, JsonParseError> {
        if self.input[self.pos..].starts_with(text) {
            self.pos += text.len();
            Ok(value)
        } else {
            Err(self.error("invalid literal"))
        }
    }

    fn parse_object(&mut self) -> Result<Json, JsonParseError> {
        self.pos += 1; // '{'
        let mut entries = BTreeMap::new();
        self.skip_ws();
        if self.peek_byte() == Some(b'}') {
            self.pos += 1;
            return Ok(Json::Object(entries));
        }
        loop {
            self.skip_ws();
            let key = self.parse_string()?;
            self.skip_ws();
            if self.peek_byte() != Some(b':') {
                return Err(self.error("expected ':'"));
            }
            self.pos += 1;
            self.skip_ws();
            let value = self.parse_value()?;
            entries.insert(key, value);
            self.skip_ws();
            match self.peek_byte() {
                Some(b',') => self.pos += 1,
                Some(b'}') => {
                    self.pos += 1;
                    break;
                }
                _ => return Err(self.error("expected ',' or '}'")),
            }
        }
        Ok(Json::Object(entries))
    }

    fn parse_array(&mut self) -> Result<Json, JsonParseError> {
        self.pos += 1; // '['
        let mut items = Vec::new();
        self.skip_ws();
        if self.peek_byte() == Some(b']') {
            self.pos += 1;
            return Ok(Json::Array(items));
        }
        loop {
            self.skip_ws();
            items.push(self.parse_value()?);
            self.skip_ws();
            match self.peek_byte() {
                Some(b',') => self.pos += 1,
                Some(b']') => {
                    self.pos += 1;
                    break;
                }
                _ => return Err(self.error("expected ',' or ']'")),
            }
        }
        Ok(Json::Array(items))
    }

    fn parse_string(&mut self) -> Result<String, JsonParseError> {
        if self.peek_byte() != Some(b'"') {
            return Err(self.error("expected a string"));
        }
        self.pos += 1;
        let mut out = String::new();
        loop {
            let ch = match self.input[self.pos..].chars().next() {
                Some(ch) => ch,
                None => return Err(self.error("unterminated string")),
            };
            match ch {
                '"' => {
                    self.pos += 1;
                    return Ok(out);
                }
                '\\' => {
                    self.pos += 1;
                    let escaped = match self.input[self.pos..].chars().next() {
                        Some(ch) => ch,
                        None => return Err(self.error("unterminated escape")),
                    };
                    self.pos += escaped.len_utf8();
                    match escaped {
                        '"' => out.push('"'),
                        '\\' => out.push('\\'),
                        '/' => out.push('/'),
                        'b' => out.push('\u{0008}'),
                        'f' => out.push('\u{000c}'),
                        'n' => out.push('\n'),
                        'r' => out.push('\r'),
                        't' => out.push('\t'),
                        'u' => {
                            let first = self.read_hex4()?;
                            let code = if (0xd800..=0xdbff).contains(&first) {
                                if !self.input[self.pos..].starts_with("\\u") {
                                    return Err(self.error("unpaired high surrogate"));
                                }
                                self.pos += 2;
                                let second = self.read_hex4()?;
                                if !(0xdc00..=0xdfff).contains(&second) {
                                    return Err(self.error("invalid low surrogate"));
                                }
                                0x10000
                                    + (((first - 0xd800) as u32) << 10)
                                    + ((second - 0xdc00) as u32)
                            } else {
                                first as u32
                            };
                            let decoded = char::from_u32(code)
                                .ok_or_else(|| self.error("invalid unicode escape"))?;
                            out.push(decoded);
                        }
                        _ => return Err(self.error("invalid escape")),
                    }
                }
                ch if (ch as u32) < 0x20 => {
                    return Err(self.error("control character in string"));
                }
                ch => {
                    out.push(ch);
                    self.pos += ch.len_utf8();
                }
            }
        }
    }

    fn read_hex4(&mut self) -> Result<u16, JsonParseError> {
        if self.pos + 4 > self.input.len() {
            return Err(self.error("short unicode escape"));
        }
        let slice = &self.input[self.pos..self.pos + 4];
        if !slice.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            return Err(self.error("invalid unicode escape"));
        }
        let value = u16::from_str_radix(slice, 16)
            .map_err(|_| self.error("invalid unicode escape"))?;
        self.pos += 4;
        Ok(value)
    }

    fn parse_number(&mut self) -> Result<Json, JsonParseError> {
        let start = self.pos;
        if self.peek_byte() == Some(b'-') {
            self.pos += 1;
        }
        match self.peek_byte() {
            Some(b'0') => self.pos += 1,
            Some(b'1'..=b'9') => {
                self.pos += 1;
                while matches!(self.peek_byte(), Some(b'0'..=b'9')) {
                    self.pos += 1;
                }
            }
            _ => return Err(self.error("invalid number")),
        }
        if self.peek_byte() == Some(b'.') {
            self.pos += 1;
            if !matches!(self.peek_byte(), Some(b'0'..=b'9')) {
                return Err(self.error("invalid number"));
            }
            while matches!(self.peek_byte(), Some(b'0'..=b'9')) {
                self.pos += 1;
            }
        }
        if matches!(self.peek_byte(), Some(b'e') | Some(b'E')) {
            self.pos += 1;
            if matches!(self.peek_byte(), Some(b'+') | Some(b'-')) {
                self.pos += 1;
            }
            if !matches!(self.peek_byte(), Some(b'0'..=b'9')) {
                return Err(self.error("invalid number"));
            }
            while matches!(self.peek_byte(), Some(b'0'..=b'9')) {
                self.pos += 1;
            }
        }
        let text = &self.input[start..self.pos];
        text.parse::<f64>()
            .map(Json::Number)
            .map_err(|_| self.error("invalid number"))
    }
}

pub fn parse_json(input: &str) -> Result<Json, JsonParseError> {
    let mut parser = JsonParser { input, pos: 0 };
    parser.skip_ws();
    let value = parser.parse_value()?;
    parser.skip_ws();
    if parser.pos != parser.input.len() {
        return Err(parser.error("trailing characters after JSON value"));
    }
    Ok(value)
}

fn format_number(value: f64) -> String {
    if value.is_finite()
        && value.fract() == 0.0
        && value.abs() < 9_007_199_254_740_992.0
    {
        format!("{}", value as i64)
    } else {
        value.to_string()
    }
}

pub fn write_json<W: Write>(out: &mut W, value: &Json) -> io::Result<()> {
    match value {
        Json::Null => out.write_all(b"null"),
        Json::Bool(true) => out.write_all(b"true"),
        Json::Bool(false) => out.write_all(b"false"),
        Json::Number(number) => out.write_all(format_number(*number).as_bytes()),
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
        Json::Object(entries) => {
            out.write_all(b"{")?;
            for (index, (key, item)) in entries.iter().enumerate() {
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

fn write_json_string<W: Write>(out: &mut W, text: &str) -> io::Result<()> {
    out.write_all(b"\"")?;
    for ch in text.chars() {
        match ch {
            '"' => out.write_all(b"\\\"")?,
            '\\' => out.write_all(b"\\\\")?,
            '\n' => out.write_all(b"\\n")?,
            '\r' => out.write_all(b"\\r")?,
            '\t' => out.write_all(b"\\t")?,
            '\u{0008}' => out.write_all(b"\\b")?,
            '\u{000c}' => out.write_all(b"\\f")?,
            ch if (ch as u32) < 0x20 => write!(out, "\\u{:04x}", ch as u32)?,
            ch => {
                let mut buffer = [0u8; 4];
                out.write_all(ch.encode_utf8(&mut buffer).as_bytes())?;
            }
        }
    }
    out.write_all(b"\"")
}

pub fn json_text(value: &Json) -> String {
    let mut out = Vec::new();
    write_json(&mut out, value).expect("writing JSON to a Vec cannot fail");
    String::from_utf8(out).expect("JSON output is valid UTF-8")
}

// ---------------------------------------------------------------------------
// SHA-1, the one hashing idiom the tree already uses for the lockfile.

fn sha1_bytes(data: &[u8]) -> [u8; 20] {
    let mut h: [u32; 5] = [0x67452301, 0xefcdab89, 0x98badcfe, 0x10325476, 0xc3d2e1f0];
    let bit_len = (data.len() as u64).wrapping_mul(8);

    let mut message = Vec::with_capacity(data.len() + 72);
    message.extend_from_slice(data);
    message.push(0x80);
    while message.len() % 64 != 56 {
        message.push(0);
    }
    message.extend_from_slice(&bit_len.to_be_bytes());

    for chunk in message.chunks_exact(64) {
        let mut w = [0u32; 80];
        for (index, word) in w.iter_mut().take(16).enumerate() {
            let start = index * 4;
            *word = u32::from_be_bytes([
                chunk[start],
                chunk[start + 1],
                chunk[start + 2],
                chunk[start + 3],
            ]);
        }
        for index in 16..80 {
            w[index] =
                (w[index - 3] ^ w[index - 8] ^ w[index - 14] ^ w[index - 16]).rotate_left(1);
        }

        let mut a = h[0];
        let mut b = h[1];
        let mut c = h[2];
        let mut d = h[3];
        let mut e = h[4];

        for (index, word) in w.iter().enumerate() {
            let (f, k) = match index {
                0..=19 => ((b & c) | ((!b) & d), 0x5a827999),
                20..=39 => (b ^ c ^ d, 0x6ed9eba1),
                40..=59 => ((b & c) | (b & d) | (c & d), 0x8f1bbcdc),
                _ => (b ^ c ^ d, 0xca62c1d6),
            };
            let temp = a
                .rotate_left(5)
                .wrapping_add(f)
                .wrapping_add(e)
                .wrapping_add(k)
                .wrapping_add(*word);
            e = d;
            d = c;
            c = b.rotate_left(30);
            b = a;
            a = temp;
        }

        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e);
    }

    let mut digest = [0u8; 20];
    for (index, word) in h.iter().enumerate() {
        digest[index * 4..index * 4 + 4].copy_from_slice(&word.to_be_bytes());
    }
    digest
}

fn bytes_to_hex(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut text = String::with_capacity(bytes.len() * 2);
    for &byte in bytes {
        text.push(HEX[(byte >> 4) as usize] as char);
        text.push(HEX[(byte & 0x0f) as usize] as char);
    }
    text
}

// ---------------------------------------------------------------------------
// Errors raised by the token code. The shape follows the state error type:
// a kind, the function that refused, a message and named fields.

#[derive(Clone, Debug)]
pub struct StateError {
    pub kind: &'static str,
    pub function: &'static str,
    pub message: String,
    pub fields: Vec<(&'static str, Json)>,
}

impl StateError {
    pub fn new(
        kind: &'static str,
        function: &'static str,
        message: impl Into<String>,
        fields: Vec<(&'static str, Json)>,
    ) -> StateError {
        StateError {
            kind,
            function,
            message: message.into(),
            fields,
        }
    }
}

impl fmt::Display for StateError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}: {}", self.kind, self.function, self.message)?;
        if !self.fields.is_empty() {
            let fields = self
                .fields
                .iter()
                .map(|(key, value)| format!("{} = {}", key, json_text(value)))
                .collect::<Vec<_>>()
                .join(", ");
            write!(f, " ({})", fields)?;
        }
        Ok(())
    }
}

impl Error for StateError {}

// ---------------------------------------------------------------------------
// The tool table. Kept as data, not as a command, so the list a client sees
// is the list the tests check. `arity` matches the command table in the CLI;
// `confirms` marks the commands that change state and therefore need the
// token.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StateTool {
    pub name: &'static str,
    pub arity: usize,
    pub confirms: bool,
    pub summary: &'static str,
}

pub const STATE_TOOLS: &[StateTool] = &[
    // The event feed (V-4). Read-only, and they read the SAME JSON Lines
    // the OpenCode plugin reads, not a second format.
    StateTool {
        name: "events.runs",
        arity: 0,
        confirms: false,
        summary: "list run ids state has a feed for",
    },
    StateTool {
        name: "events.tail",
        arity: 2,
        confirms: false,
        summary: "events after a seq: RUN-ID FROM-SEQ",
    },
    StateTool {
        name: "run.get",
        arity: 1,
        confirms: false,
        summary: "START/END summary of one run",
    },
    StateTool {
        name: "plan",
        arity: 1,
        confirms: false,
        summary: "show the install plan",
    },
    StateTool {
        name: "check",
        arity: 1,
        confirms: false,
        summary: "validate spec files",
    },
    StateTool {
        name: "lock",
        arity: 1,
        confirms: false,
        summary: "show the lockfile plan",
    },
    StateTool {
        name: "why",
        arity: 1,
        confirms: false,
        summary: "explain a package",
    },
    StateTool {
        name: "owner",
        arity: 2,
        confirms: false,
        summary: "who owns a path",
    },
    StateTool {
        name: "verify",
        arity: 1,
        confirms: false,
        summary: "verify a tree",
    },
    StateTool {
        name: "status",
        arity: 2,
        confirms: false,
        summary: "what is installed",
    },
    StateTool {
        name: "held",
        arity: 1,
        confirms: false,
        summary: "what is held",
    },
    StateTool {
        name: "outdated",
        arity: 3,
        confirms: false,
        summary: "what is behind",
    },
    StateTool {
        name: "fetch",
        arity: 1,
        confirms: true,
        summary: "fetch packages",
    },
    StateTool {
        name: "apply",
        arity: 1,
        confirms: true,
        summary: "apply a plan",
    },
    StateTool {
        name: "update",
        arity: 1,
        confirms: true,
        summary: "check all packages",
    },
    StateTool {
        name: "activate",
        arity: 1,
        confirms: true,
        summary: "flip the profile",
    },
    StateTool {
        name: "rollback",
        arity: 2,
        confirms: true,
        summary: "repoint a profile",
    },
    StateTool {
        name: "remove",
        arity: 2,
        confirms: true,
        summary: "remove a package",
    },
    StateTool {
        name: "hold",
        arity: 3,
        confirms: true,
        summary: "pin a slot",
    },
];

fn tool_by_name(name: &str) -> Option<&'static StateTool> {
    STATE_TOOLS.iter().find(|tool| tool.name == name)
}

/// The tools/list payload as JSON text, not as a jsexpr, so the key order is
/// ours and a client diff does not churn.
pub fn tool_table_json<T>(_ignored: T) -> String {
    let body = STATE_TOOLS
        .iter()
        .map(|tool| {
            format!(
                "{{\"name\":{},\"arity\":{},\"confirmsConfirmation\":{},\"summary\":{}}}",
                json_text(&Json::str(tool.name)),
                tool.arity,
                if tool.confirms { "true" } else { "false" },
                json_text(&Json::str(tool.summary)),
            )
        })
        .collect::<Vec<_>>()
        .join(",\n");
    format!("{{\"tools\":[\n{}]}}\n", body)
}

// ---------------------------------------------------------------------------
// Session state. Only the token lives here; nothing is cached, so two calls
// in one session see the same tree.

#[derive(Clone, Debug, PartialEq)]
pub struct McpSession {
    pub token: String,
    pub spent: bool,
    pub plan_digest: Option<String>,
}

pub fn make_session() -> Result<McpSession, StateError> {
    Ok(McpSession {
        token: make_token()?,
        spent: false,
        plan_digest: None,
    })
}

/// 32 bytes from the OS CSPRNG (/dev/urandom), lowercase hex.
///
/// NOT a timestamp, NOT a counter, NOT anything reproducible: a token a
/// reader could guess is not a secret. /dev/urandom is what the kernel
/// already feeds TLS session keys from, so this adds no dependency.
fn make_token() -> Result<String, StateError> {
    let mut source = File::open("/dev/urandom").map_err(|error| {
        StateError::new("filesystem", "make-token", error.to_string(), Vec::new())
    })?;

    let mut bytes = [0u8; 32];
    let mut got = 0usize;
    while got < bytes.len() {
        match source.read(&mut bytes[got..]) {
            Ok(0) => break,
            Ok(count) => got += count,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(error) => {
                return Err(StateError::new(
                    "filesystem",
                    "make-token",
                    error.to_string(),
                    Vec::new(),
                ));
            }
        }
    }

    if got == bytes.len() {
        // Lowercase: the security checks accept lowercase hex only, and a
        // token spelled two ways is a token people mistype.
        Ok(bytes_to_hex(&bytes))
    } else {
        // Never hand out a guessable token just to keep the protocol alive.
        Err(StateError::new(
            "internal",
            "make-token",
            "the system random source is short; no token issued",
            vec![
                ("wanted", Json::num(32)),
                ("got", Json::num(got as i64)),
            ],
        ))
    }
}

pub fn session_token(session: &McpSession) -> &str {
    &session.token
}

/// True once this token has approved one call.
pub fn session_token_spent(session: &McpSession) -> bool {
    session.spent
}

/// The plan this token was issued for.
pub fn session_plan_digest(session: &McpSession) -> Option<&str> {
    session.plan_digest.as_deref()
}

/// The plan digest a token is bound to: SHA-1 over the tool name and its
/// arguments, so the tree keeps ONE hashing idiom.
///
/// This is an IDENTIFIER, not a MAC and not a signature: the safety rests on
/// the token being a secret and on it being single-use. It exists so a token
/// approved for one call cannot be presented for a different one.
pub fn plan_digest(name: &str, argv: &[String]) -> String {
    let mut text = String::from(name);
    for arg in argv {
        text.push(' ');
        text.push_str(arg);
    }
    bytes_to_hex(&sha1_bytes(text.as_bytes()))
}

/// THE TOKEN REQUEST: bind this token to the plan the human approved. The
/// human approves outside this process, so this records the binding and
/// returns. An already-spent token is NOT re-bindable: one approval is one
/// call, and a second request must be a new token rather than a reused one.
pub fn session_authorise(session: &mut McpSession, digest: &str) -> Result<(), StateError> {
    if session.spent {
        return Err(StateError::new(
            "config",
            "session-authorise!",
            "confirmation token already used",
            vec![("digest", Json::str(digest))],
        ));
    }
    session.plan_digest = Some(digest.to_string());
    Ok(())
}

/// The refusal name when this state-changing call may NOT proceed, None when
/// it may. Every fact goes to the ONE shared predicate in security/, so this
/// server and the CLI answer the same question the same way.
pub fn confirmation_refusal_for(
    name: &str,
    argv: &[String],
    session: &McpSession,
    args: &Json,
) -> Option<String> {
    let given = args
        .get("confirmation")
        .cloned()
        .unwrap_or(Json::Bool(false));
    let given_present = given != Json::Bool(false);
    let matches = given == Json::String(session_token(session).to_string());
    let spent = session_token_spent(session);
    let digest = plan_digest(name, argv);
    let plan_matches = session_plan_digest(session) == Some(digest.as_str());

    confirmation_refusal(given_present, matches, spent, plan_matches)
        .map(|refusal| refusal.to_string())
}

/// The next step for a refusal is the refusal's own: telling an already-spent
/// caller to "pass the token" taught the wrong habit, so each of the four
/// reasons names its own way forward (D-070).
fn refusal_text(name: &str, refusal: &str) -> String {
    let next = match refusal {
        "needs a confirmation token" => "pass it as the confirmationToken argument",
        "wrong confirmation token" => "use the token initialize handed out",
        "confirmation token already used" => "it approves one call, so ask for a fresh token",
        "confirmation token is for a different plan" => {
            "re-read the plan the token was issued for"
        }
        _ => "ask for a human-approved token",
    };
    format!("{} changes state: {}; {}", name, refusal, next)
}

// ---------------------------------------------------------------------------
// JSON-RPC envelopes

fn rpc_error(id: Json, code: i64, message: &str) -> Json {
    Json::object(vec![
        ("jsonrpc", Json::str("2.0")),
        ("id", id),
        (
            "error",
            Json::object(vec![
                ("code", Json::num(code)),
                ("message", Json::str(message)),
            ]),
        ),
    ])
}

fn rpc_ok(id: Json, result: Json) -> Json {
    Json::object(vec![
        ("jsonrpc", Json::str("2.0")),
        ("id", id),
        ("result", result),
    ])
}

/// A JSON parse failure is a parse error, not a crash.
fn parse_line(line: &str) -> Option<Json> {
    parse_json(line).ok()
}

fn id_of(message: &Json, default: &str) -> Json {
    message
        .get("id")
        .cloned()
        .unwrap_or_else(|| Json::str(default))
}

// ---------------------------------------------------------------------------
// methods

fn handle_method(method: &str, params: &Json, session: &mut McpSession) -> Json {
    match method {
        "initialize" => rpc_ok(
            id_of(params, "missing"),
            Json::object(vec![
                ("protocolVersion", Json::str("2024-11-05")),
                (
                    "capabilities",
                    Json::object(vec![("tools", Json::object(Vec::new()))]),
                ),
                (
                    "serverInfo",
                    Json::object(vec![
                        ("name", Json::str("state")),
                        ("version", Json::str("0.1")),
                    ]),
                ),
                ("confirmationToken", Json::str(session_token(session))),
            ]),
        ),
        "tools/list" => {
            let tools = STATE_TOOLS
                .iter()
                .map(|tool| {
                    Json::object(vec![
                        ("name", Json::str(tool.name)),
                        ("description", Json::str(tool.summary)),
                        (
                            "inputSchema",
                            Json::object(vec![
                                ("type", Json::str("object")),
                                (
                                    "properties",
                                    Json::object(vec![(
                                        "args",
                                        Json::object(vec![
                                            ("type", Json::str("array")),
                                            (
                                                "items",
                                                Json::object(vec![("type", Json::str("string"))]),
                                            ),
                                            ("minItems", Json::num(tool.arity as i64)),
                                            ("maxItems", Json::num(tool.arity as i64)),
                                        ]),
                                    )]),
                                ),
                                (
                                    "required",
                                    Json::object(vec![
                                        ("type", Json::str("array")),
                                        (
                                            "items",
                                            Json::object(vec![("type", Json::str("string"))]),
                                        ),
                                    ]),
                                ),
                            ]),
                        ),
                    ])
                })
                .collect();
            rpc_ok(
                id_of(params, "missing"),
                Json::object(vec![("tools", Json::array(tools))]),
            )
        }
        "tools/call" => handle_call(params, session),
        other => rpc_error(
            id_of(params, "missing"),
            -32601,
            &format!("unknown method: {}", other),
        ),
    }
}

fn handle_call(params: &Json, session: &mut McpSession) -> Json {
    let id = id_of(params, "missing");
    let args = params
        .get("params")
        .cloned()
        .unwrap_or(Json::Bool(false));

    if !args.is_object() {
        return rpc_error(id, -32602, "tools/call needs a params object");
    }
    let name = match args.get("name") {
        Some(Json::String(name)) => name.clone(),
        Some(_) => return rpc_error(id, -32602, "tool name must be a string"),
        None => return rpc_error(id, -32602, "tools/call needs a name"),
    };
    let arguments = match args.get("arguments") {
        Some(value) => value.clone(),
        None => return rpc_error(id, -32602, "tools/call needs an arguments object"),
    };
    let tool = match tool_by_name(&name) {
        Some(tool) => tool,
        None => return rpc_error(id, -32602, &format!("no such tool: {}", name)),
    };

    if matches!(name.as_str(), "events.runs" | "events.tail" | "run.get") {
        // Feed tools are answered here, never by run_tool: they read the
        // event file and spawn nothing.
        return run_feed_tool(&name, &arguments, &id);
    }

    let argv = match json_string_array(&arguments) {
        Some(argv) => argv,
        None => return rpc_error(id, -32602, "tool arguments must be strings"),
    };
    if argv.len() != tool.arity {
        return rpc_error(
            id,
            -32602,
            &format!("{} takes exactly {} arguments", name, tool.arity),
        );
    }

    // S-01: the policy names the state-changing set; the table still carries
    // confirms for discovery, and the two are asserted to agree.
    let refusal = if state_changing(&name) {
        confirmation_refusal_for(&name, &argv, session, &args)
    } else {
        None
    };

    if let Some(refusal) = refusal {
        // WAIT door: a HUMAN is being asked here, so the feed says so before
        // the refusal goes out. Each of the four refusals keeps its own name
        // and its own next step, so a caller can tell "nothing sent" from
        // "wrong secret" from "already spent" from "wrong plan".
        let message = format!(
            "[{}] {} changes state and was refused: {}",
            security_rule_id(rule_state_changing()),
            name,
            refusal
        );
        let _ = wait_for(
            &name,
            "confirmation token",
            &message,
            Some("the token initialize handed out"),
            &[],
            || Ok::<(), crate::narration::narration::OpError>(()),
        );
        rpc_error(id.clone(), -32001, &refusal_text(&name, &refusal))
    } else {
        // Approved: spend the token NOW, before the call runs. One approval,
        // one call; a retry must ask again.
        if state_changing(&name) {
            session.spent = true;
        }
        run_tool(&name, &argv, &id)
    }
}

// --- The event feed (V-4) --------------------------------------------------
// Everything here reads <state>/events/<run-id>.jsonl. Redaction already
// happened on the way IN, so nothing read back here needs redoing.

thread_local! {
    /// The events dir, overridable so a test never reads the real state root.
    /// Production never sets it.
    static CURRENT_FEED_DIR: RefCell<Option<PathBuf>> = const { RefCell::new(None) };
}

pub fn current_feed_dir() -> Option<PathBuf> {
    CURRENT_FEED_DIR.with(|cell| cell.borrow().clone())
}

pub fn set_current_feed_dir(dir: Option<PathBuf>) {
    CURRENT_FEED_DIR.with(|cell| *cell.borrow_mut() = dir);
}

/// Run `f` with the feed dir bound, restoring the previous value afterwards,
/// including when `f` panics.
pub fn with_feed_dir<T>(dir: Option<PathBuf>, f: impl FnOnce() -> T) -> T {
    struct Restore(Option<PathBuf>);
    impl Drop for Restore {
        fn drop(&mut self) {
            set_current_feed_dir(self.0.take());
        }
    }

    let previous = current_feed_dir();
    set_current_feed_dir(dir);
    let _restore = Restore(previous);
    f()
}

fn feed_dir() -> PathBuf {
    current_feed_dir().unwrap_or_else(|| events_dir("user"))
}

fn feed_exists(run_id: &str) -> bool {
    feed_dir().join(format!("{}.jsonl", run_id)).exists()
}

/// Every line parsed; a half-written last line is ignored rather than fatal.
/// The file is appended per event, so a bad line comes back as JSON false and
/// callers that need events filter objects.
fn feed_events(run_id: &str) -> Vec<Json> {
    let path = feed_dir().join(format!("{}.jsonl", run_id));
    if !path.exists() {
        return Vec::new();
    }
    let text = match fs::read_to_string(&path) {
        Ok(text) => text,
        Err(_) => return Vec::new(),
    };
    text.split('\n')
        .filter(|line| !line.trim().is_empty())
        .map(|line| parse_line(line).unwrap_or(Json::Bool(false)))
        .collect()
}

/// The run state says is active.
fn feed_current() -> Option<String> {
    let path = feed_dir().join("current");
    if !path.exists() {
        return None;
    }
    let text = fs::read_to_string(path).ok()?;
    let text = text.trim().to_string();
    if text.is_empty() {
        None
    } else {
        Some(text)
    }
}

/// A run id is the file name minus ".jsonl".
fn run_id_of(path: &Path) -> String {
    let name = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("");
    name.strip_suffix(".jsonl").unwrap_or(name).to_string()
}

fn feed_runs() -> Vec<String> {
    let dir = feed_dir();
    if !dir.is_dir() {
        return Vec::new();
    }
    let mut runs: Vec<String> = match fs::read_dir(&dir) {
        Ok(entries) => entries
            .filter_map(Result::ok)
            .map(|entry| entry.path())
            .filter(|path| path.to_string_lossy().ends_with(".jsonl"))
            .map(|path| run_id_of(&path))
            .collect(),
        Err(_) => Vec::new(),
    };
    runs.sort();
    runs
}

fn scalar_to_string(value: &Json) -> String {
    match value {
        Json::Null => "null".to_string(),
        Json::Bool(true) => "#t".to_string(),
        Json::Bool(false) => "#f".to_string(),
        Json::Number(number) => format_number(*number),
        Json::String(text) => text.clone(),
        Json::Array(_) | Json::Object(_) => json_text(value),
    }
}

fn is_truthy(value: &Json) -> bool {
    !matches!(value, Json::Bool(false))
}

/// One line per event for a human or a model. seq is a NUMBER in the feed, so
/// it is formatted, not appended.
fn event_to_line(event: &Json) -> String {
    let seq = event
        .get("seq")
        .map(scalar_to_string)
        .unwrap_or_else(|| "0".to_string());
    let kind = event
        .get("kind")
        .map(scalar_to_string)
        .unwrap_or_else(|| "?".to_string());
    let who = event
        .get("who")
        .map(scalar_to_string)
        .unwrap_or_else(|| "?".to_string());
    let what = event.get("what").map(scalar_to_string).unwrap_or_default();

    let mut line = format!("#{} {} {}: {}", seq, kind, who, what);

    let why = event
        .get("why")
        .cloned()
        .unwrap_or_else(|| Json::str("~f"));
    if is_truthy(&why) && scalar_to_string(&why) != "record" {
        line.push_str(&format!(" ({})", scalar_to_string(&why)));
    }
    if let Some(how) = event.get("how") {
        if is_truthy(how) {
            line.push_str(&format!(" [{}]", scalar_to_string(how)));
        }
    }
    line
}

fn json_string_array(value: &Json) -> Option<Vec<String>> {
    let items = value.as_array()?;
    let mut out = Vec::with_capacity(items.len());
    for item in items {
        out.push(item.as_str()?.to_string());
    }
    Some(out)
}

fn text_or(event: &Json, key: &str, default: &str) -> String {
    event
        .get(key)
        .map(scalar_to_string)
        .unwrap_or_else(|| default.to_string())
}

fn run_feed_tool(name: &str, argv: &Json, id: &Json) -> Json {
    match name {
        "events.runs" => {
            let runs = feed_runs();
            rpc_ok(
                id.clone(),
                Json::object(vec![
                    (
                        "runs",
                        Json::array(
                            runs.iter()
                                .map(|run| Json::str(run.as_str()))
                                .collect(),
                        ),
                    ),
                    (
                        "current",
                        feed_current()
                            .map(Json::String)
                            .unwrap_or(Json::Bool(false)),
                    ),
                    ("count", Json::num(runs.len() as i64)),
                ]),
            )
        }
        "events.tail" => {
            let argv = match json_string_array(argv) {
                Some(argv) => argv,
                None => {
                    return rpc_error(id.clone(), -32602, "tool arguments must be strings")
                }
            };
            if argv.len() < 2 {
                return rpc_error(id.clone(), -32602, "events.tail takes exactly 2 arguments");
            }
            let run_id = &argv[0];
            let from = match argv[1].parse::<i64>() {
                Ok(from) => from,
                Err(_) => return rpc_error(id.clone(), -32602, "FROM-SEQ must be a number"),
            };
            if !feed_exists(run_id) {
                return rpc_error(id.clone(), -32602, &format!("no such run: {}", run_id));
            }

            let all: Vec<Json> = feed_events(run_id)
                .into_iter()
                .filter(Json::is_object)
                .collect();
            // Strictly after: next-seq resumes cleanly with nothing
            // re-delivered, matching the OpenCode plugin's tailEvents.
            let after: Vec<Json> = all
                .into_iter()
                .filter(|event| {
                    event.get("seq").and_then(Json::as_i64).unwrap_or(0) > from
                })
                .collect();
            let shown: Vec<Json> = if after.len() > 200 {
                after[after.len() - 200..].to_vec()
            } else {
                after.clone()
            };
            let next_seq = shown
                .last()
                .and_then(|event| event.get("seq").and_then(Json::as_i64))
                .unwrap_or(from);

            rpc_ok(
                id.clone(),
                Json::object(vec![
                    ("run-id", Json::str(run_id.as_str())),
                    ("from-seq", Json::num(from)),
                    ("count", Json::num(after.len() as i64)),
                    (
                        "lines",
                        Json::array(
                            shown
                                .iter()
                                .map(event_to_line)
                                .map(Json::String)
                                .collect(),
                        ),
                    ),
                    ("next-seq", Json::num(next_seq)),
                ]),
            )
        }
        "run.get" => {
            let argv = match json_string_array(argv) {
                Some(argv) => argv,
                None => {
                    return rpc_error(id.clone(), -32602, "tool arguments must be strings")
                }
            };
            let run_id = match argv.first() {
                Some(run_id) => run_id,
                None => return rpc_error(id.clone(), -32602, "run.get takes exactly 1 argument"),
            };
            if !feed_exists(run_id) {
                return rpc_error(id.clone(), -32602, &format!("no such run: {}", run_id));
            }

            let events: Vec<Json> = feed_events(run_id)
                .into_iter()
                .filter(Json::is_object)
                .collect();
            let starts: Vec<&Json> = events
                .iter()
                .filter(|event| event.get("kind").and_then(Json::as_str) == Some("START"))
                .collect();
            let ends: Vec<&Json> = events
                .iter()
                .filter(|event| {
                    event.get("kind").and_then(Json::as_str) == Some("END")
                        && event.get("depth").and_then(Json::as_i64).unwrap_or(0) == 0
                })
                .collect();
            let fails: Vec<&Json> = events
                .iter()
                .filter(|event| event.get("kind").and_then(Json::as_str) == Some("FAIL"))
                .collect();

            rpc_ok(
                id.clone(),
                Json::object(vec![
                    ("run-id", Json::str(run_id.as_str())),
                    ("events", Json::num(events.len() as i64)),
                    (
                        "started",
                        starts
                            .first()
                            .and_then(|event| event.get("what"))
                            .cloned()
                            .unwrap_or(Json::Bool(false)),
                    ),
                    ("ended", Json::Bool(!ends.is_empty())),
                    (
                        "end-result",
                        ends.last()
                            .and_then(|event| event.get("result"))
                            .cloned()
                            .unwrap_or(Json::Bool(false)),
                    ),
                    (
                        "failures",
                        Json::array(
                            fails
                                .iter()
                                .map(|event| {
                                    Json::str(format!(
                                        "{}: {} -- {}",
                                        text_or(event, "who", "?:"),
                                        text_or(event, "what", "?"),
                                        text_or(event, "result", "?")
                                    ))
                                })
                                .collect(),
                        ),
                    ),
                ]),
            )
        }
        other => rpc_error(id.clone(), -32602, &format!("not a feed tool: {}", other)),
    }
}

/// Runs through the same parse and command-json the CLI uses, so a refusal
/// here is the refusal a user would see on the command line.
fn run_tool(name: &str, argv: &[String], id: &Json) -> Json {
    let mut words = Vec::with_capacity(argv.len() + 3);
    words.push(name.to_string());
    words.extend(argv.iter().cloned());
    words.push("--format".to_string());
    words.push("json".to_string());

    let parsed = match parse_args(&words) {
        Ok(parsed) => parsed,
        Err(error) => return rpc_error(id.clone(), -32000, &error.to_string()),
    };
    match command_json(&parsed) {
        Ok(document) => rpc_ok(
            id.clone(),
            Json::object(vec![
                (
                    "content",
                    Json::array(vec![Json::object(vec![
                        ("type", Json::str("text")),
                        ("text", Json::str(document)),
                    ])]),
                ),
                ("isError", Json::Bool(false)),
            ]),
        ),
        Err(error) => rpc_error(id.clone(), -32000, &error.to_string()),
    }
}

/// One request in, one reply out; never raises, because a server that dies
/// on bad input is not a server.
pub fn handle_message(msg: &Json, session: &mut McpSession) -> Json {
    if !msg.is_object() {
        return rpc_error(
            Json::Bool(false),
            -32600,
            "request must be a JSON object",
        );
    }
    let id = msg.get("id").cloned().unwrap_or(Json::Bool(false));
    if msg.get("jsonrpc").and_then(Json::as_str) != Some("2.0") {
        return rpc_error(id, -32600, "jsonrpc must be \"2.0\"");
    }
    let method = match msg.get("method").and_then(Json::as_str) {
        Some(method) => method,
        None => return rpc_error(id, -32600, "method must be a string"),
    };
    handle_method(method, msg, session)
}

// ---------------------------------------------------------------------------
// The stdio loop. One JSON object per line, flushed per line, so a client can
// pipeline. No prompt, no banner: stdout is the protocol.

pub fn serve_loop<R: BufRead, W: Write>(
    input: &mut R,
    output: &mut W,
) -> Result<(), Box<dyn Error>> {
    let mut session = make_session()?;
    let mut line = String::new();
    loop {
        line.clear();
        if input.read_line(&mut line)? == 0 {
            break;
        }
        let line = line.trim_end_matches(|ch| ch == '\n' || ch == '\r');
        let reply = if line.trim().is_empty() {
            None
        } else {
            match parse_line(line) {
                Some(msg) => Some(handle_message(&msg, &mut session)),
                None => Some(rpc_error(
                    Json::Bool(false),
                    -32700,
                    "could not parse that line as JSON",
                )),
            }
        };
        if let Some(reply) = reply {
            write_json(output, &reply)?;
            output.write_all(b"\n")?;
            output.flush()?;
        }
    }
    Ok(())
}

fn main() -> Result<(), Box<dyn Error>> {
    let stdin = io::stdin();
    let stdout = io::stdout();
    let mut input = stdin.lock();
    let mut output = stdout.lock();
    serve_loop(&mut input, &mut output)
}
