//! MCP entry point, translated from `entry/mcp.rkt`.
//!
//! A small JSON-RPC server: it reads requests, one per line, from standard
//! input, answers them on standard output, and exits with a refusal status if
//! any answer carried a refusal.
//!
//! The items this file uses from other modules of the editor are translated
//! below, with std only.

use std::collections::BTreeMap;
use std::fs::File;
use std::io::{self, BufRead, BufReader, Write};
use std::path::PathBuf;
use std::process;

// ---------------------------------------------------------------------------
// Constants
// ---------------------------------------------------------------------------

pub const PROTOCOL_VERSION: &str = "2024-11-05";

pub const RULE_GATE: &str = "rule 07: read is free, a change needs the human's token";

pub const RULE_DECLARATION: &str =
    "rule 07: the declaration and the security predicate must agree";

// ---------------------------------------------------------------------------
// JSON
// ---------------------------------------------------------------------------

/// A JSON value.
///
/// Racket's `json` library reads into hashes, lists, strings, numbers and
/// booleans; this enum is their nearest Rust shape. Object keys are symbols in
/// Racket and strings here.
#[derive(Debug, Clone, PartialEq)]
pub enum Json {
    Null,
    Bool(bool),
    Number(f64),
    String(String),
    Array(Vec<Json>),
    Object(BTreeMap<String, Json>),
}

impl Json {
    /// The empty hash, `(hash)`.
    fn empty_object() -> Json {
        Json::Object(BTreeMap::new())
    }

    /// `hash-ref` without a default: `None` when the value is not an object or
    /// the key is missing.
    fn get(&self, key: &str) -> Option<&Json> {
        match self {
            Json::Object(entries) => entries.get(key),
            _ => None,
        }
    }

    /// `hash-has-key?`.
    fn has(&self, key: &str) -> bool {
        self.get(key).is_some()
    }

    fn as_str(&self) -> Option<&str> {
        match self {
            Json::String(text) => Some(text),
            _ => None,
        }
    }

    /// `hash?`.
    fn is_object(&self) -> bool {
        matches!(self, Json::Object(_))
    }

    /// `read-json` on a string; an error is an `Err`, like the `exn:fail?` the
    /// Racket code catches.
    fn parse(text: &str) -> Result<Json, String> {
        let mut parser = JsonParser { text, pos: 0 };
        let value = parser.value()?;
        parser.skip_whitespace();
        if parser.pos != text.len() {
            return Err("trailing characters after the JSON value".to_string());
        }
        Ok(value)
    }
}

impl From<&str> for Json {
    fn from(text: &str) -> Json {
        Json::String(text.to_string())
    }
}

impl From<String> for Json {
    fn from(text: String) -> Json {
        Json::String(text)
    }
}

impl From<bool> for Json {
    fn from(value: bool) -> Json {
        Json::Bool(value)
    }
}

impl From<i64> for Json {
    fn from(value: i64) -> Json {
        Json::Number(value as f64)
    }
}

impl From<f64> for Json {
    fn from(value: f64) -> Json {
        Json::Number(value)
    }
}

/// `(hash 'key value ...)`: the entries of a JSON object.
fn obj<const N: usize>(entries: [(&str, Json); N]) -> Json {
    Json::Object(
        entries
            .into_iter()
            .map(|(key, value)| (key.to_string(), value))
            .collect(),
    )
}

struct JsonParser<'a> {
    text: &'a str,
    pos: usize,
}

impl<'a> JsonParser<'a> {
    fn peek(&self) -> Option<u8> {
        self.text.as_bytes().get(self.pos).copied()
    }

    fn skip_whitespace(&mut self) {
        while matches!(self.peek(), Some(b' ' | b'\t' | b'\n' | b'\r')) {
            self.pos += 1;
        }
    }

    fn next_char(&mut self) -> Option<char> {
        let ch = self.text[self.pos..].chars().next()?;
        self.pos += ch.len_utf8();
        Some(ch)
    }

    fn expect(&mut self, byte: u8) -> Result<(), String> {
        if self.peek() == Some(byte) {
            self.pos += 1;
            Ok(())
        } else {
            Err(format!("expected `{}`", byte as char))
        }
    }

    fn literal(&mut self, word: &str) -> Result<(), String> {
        if self.text[self.pos..].starts_with(word) {
            self.pos += word.len();
            Ok(())
        } else {
            Err(format!("expected `{word}`"))
        }
    }

    fn value(&mut self) -> Result<Json, String> {
        self.skip_whitespace();
        match self.peek() {
            Some(b'{') => self.object(),
            Some(b'[') => self.array(),
            Some(b'"') => self.string().map(Json::String),
            Some(b't') => {
                self.literal("true")?;
                Ok(Json::Bool(true))
            }
            Some(b'f') => {
                self.literal("false")?;
                Ok(Json::Bool(false))
            }
            Some(b'n') => {
                self.literal("null")?;
                Ok(Json::Null)
            }
            Some(b'-' | b'0'..=b'9') => self.number(),
            Some(other) => Err(format!("unexpected byte `{}`", other as char)),
            None => Err("unexpected end of input".to_string()),
        }
    }

    fn object(&mut self) -> Result<Json, String> {
        self.expect(b'{')?;
        let mut entries = BTreeMap::new();
        self.skip_whitespace();
        if self.peek() == Some(b'}') {
            self.pos += 1;
            return Ok(Json::Object(entries));
        }
        loop {
            self.skip_whitespace();
            let key = self.string()?;
            self.skip_whitespace();
            self.expect(b':')?;
            let value = self.value()?;
            entries.insert(key, value);
            self.skip_whitespace();
            match self.peek() {
                Some(b',') => self.pos += 1,
                Some(b'}') => {
                    self.pos += 1;
                    return Ok(Json::Object(entries));
                }
                _ => return Err("expected `,` or `}`".to_string()),
            }
        }
    }

    fn array(&mut self) -> Result<Json, String> {
        self.expect(b'[')?;
        let mut items = Vec::new();
        self.skip_whitespace();
        if self.peek() == Some(b']') {
            self.pos += 1;
            return Ok(Json::Array(items));
        }
        loop {
            items.push(self.value()?);
            self.skip_whitespace();
            match self.peek() {
                Some(b',') => self.pos += 1,
                Some(b']') => {
                    self.pos += 1;
                    return Ok(Json::Array(items));
                }
                _ => return Err("expected `,` or `]`".to_string()),
            }
        }
    }

    fn string(&mut self) -> Result<String, String> {
        self.expect(b'"')?;
        let mut out = String::new();
        loop {
            match self.next_char() {
                Some('"') => return Ok(out),
                Some('\\') => match self.next_char() {
                    Some('"') => out.push('"'),
                    Some('\\') => out.push('\\'),
                    Some('/') => out.push('/'),
                    Some('b') => out.push('\u{0008}'),
                    Some('f') => out.push('\u{000C}'),
                    Some('n') => out.push('\n'),
                    Some('r') => out.push('\r'),
                    Some('t') => out.push('\t'),
                    Some('u') => out.push(self.unicode_escape()?),
                    _ => return Err("bad escape in a string".to_string()),
                },
                Some(ch) if (ch as u32) < 0x20 => {
                    return Err("raw control character in a string".to_string())
                }
                Some(ch) => out.push(ch),
                None => return Err("unterminated string".to_string()),
            }
        }
    }

    fn hex4(&mut self) -> Result<u32, String> {
        let mut value = 0u32;
        for _ in 0..4 {
            let byte = self.peek().ok_or("short \\u escape")?;
            let digit = match byte {
                b'0'..=b'9' => (byte - b'0') as u32,
                b'a'..=b'f' => (byte - b'a' + 10) as u32,
                b'A'..=b'F' => (byte - b'A' + 10) as u32,
                _ => return Err("bad \\u escape".to_string()),
            };
            value = value * 16 + digit;
            self.pos += 1;
        }
        Ok(value)
    }

    fn unicode_escape(&mut self) -> Result<char, String> {
        let high = self.hex4()?;
        let code = if (0xD800..0xDC00).contains(&high) {
            // A leading surrogate is only valid together with the trailing one.
            if self.peek() != Some(b'\\') {
                return Err("lone leading surrogate".to_string());
            }
            self.pos += 1;
            if self.peek() != Some(b'u') {
                return Err("lone leading surrogate".to_string());
            }
            self.pos += 1;
            let low = self.hex4()?;
            if !(0xDC00..0xE000).contains(&low) {
                return Err("bad trailing surrogate".to_string());
            }
            0x10000 + ((high - 0xD800) << 10) + (low - 0xDC00)
        } else {
            high
        };
        char::from_u32(code).ok_or_else(|| "bad code point".to_string())
    }

    fn number(&mut self) -> Result<Json, String> {
        let start = self.pos;
        if self.peek() == Some(b'-') {
            self.pos += 1;
        }
        self.digits()?;
        if self.peek() == Some(b'.') {
            self.pos += 1;
            self.digits()?;
        }
        if matches!(self.peek(), Some(b'e' | b'E')) {
            self.pos += 1;
            if matches!(self.peek(), Some(b'+' | b'-')) {
                self.pos += 1;
            }
            self.digits()?;
        }
        let raw = &self.text[start..self.pos];
        raw.parse::<f64>()
            .map(Json::Number)
            .map_err(|_| format!("bad number `{raw}`"))
    }

    fn digits(&mut self) -> Result<(), String> {
        let start = self.pos;
        while matches!(self.peek(), Some(b'0'..=b'9')) {
            self.pos += 1;
        }
        if self.pos == start {
            Err("expected a digit".to_string())
        } else {
            Ok(())
        }
    }
}

/// `write-json` to a string.
fn json_text(value: &Json) -> String {
    let mut out = String::new();
    write_json(value, &mut out);
    out
}

fn write_json(value: &Json, out: &mut String) {
    match value {
        Json::Null => out.push_str("null"),
        Json::Bool(true) => out.push_str("true"),
        Json::Bool(false) => out.push_str("false"),
        Json::Number(number) => {
            if number.is_finite()
                && number.fract() == 0.0
                && number.abs() < 9_007_199_254_740_992.0
            {
                out.push_str(&(*number as i64).to_string());
            } else {
                out.push_str(&number.to_string());
            }
        }
        Json::String(text) => write_json_string(text, out),
        Json::Array(items) => {
            out.push('[');
            for (index, item) in items.iter().enumerate() {
                if index > 0 {
                    out.push(',');
                }
                write_json(item, out);
            }
            out.push(']');
        }
        Json::Object(entries) => {
            out.push('{');
            for (index, (key, item)) in entries.iter().enumerate() {
                if index > 0 {
                    out.push(',');
                }
                write_json_string(key, out);
                out.push(':');
                write_json(item, out);
            }
            out.push('}');
        }
    }
}

fn write_json_string(text: &str, out: &mut String) {
    out.push('"');
    for ch in text.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{0008}' => out.push_str("\\b"),
            '\u{000C}' => out.push_str("\\f"),
            ch if (ch as u32) < 0x20 => {
                out.push_str(&format!("\\u{:04x}", ch as u32));
            }
            ch => out.push(ch),
        }
    }
    out.push('"');
}

// ---------------------------------------------------------------------------
// Items from the other files this entry required
//
// This entry point depends on the directories, security, capabilities,
// dispatch and documents modules. Their data and behaviour are translated
// below; the shapes this file needs are Rust types.
// ---------------------------------------------------------------------------

/// `state-dir`, where the permit token is kept.
fn state_dir() -> PathBuf {
    let base = if let Some(dir) = std::env::var_os("XDG_STATE_HOME").filter(|dir| !dir.is_empty())
    {
        PathBuf::from(dir)
    } else if let Some(home) = std::env::var_os("HOME").filter(|home| !home.is_empty()) {
        PathBuf::from(home).join(".local").join("share")
    } else {
        PathBuf::from(".")
    };
    base.join("editor")
}

/// A capability: the Rust struct this file reads, with its name, its
/// description and whether it changes the tree.
#[derive(Debug, Clone, PartialEq)]
pub struct Capability {
    pub name: String,
    pub description: String,
    pub mutating: bool,
}

/// The capability table of `capabilities.rkt`: name, mutating, description.
const CAPABILITY_TABLE: &[(&str, bool, &str)] = &[
    ("routes", false, "walk the routing: every key, every layer"),
    ("keys", false, "list the keys and what each one means"),
    ("tasks", false, "list the task table"),
    ("agent", false, "show the agent's state and its pins"),
    ("audit", false, "show the audit: what changed, and who changed it"),
    ("task", true, "run one task of the task table"),
    ("bake", true, "bake the meaning side into the hot path"),
    ("send", true, "send the bundle to the agent"),
    ("checkpoint", true, "make a checkpoint of the tree"),
    ("rollback", true, "put the tree back at a checkpoint"),
    ("stop", true, "throw or clear the stop switch"),
    ("permit", true, "answer a permission ask"),
    ("agent-end", true, "end the agent's session"),
    ("audit-accept", true, "accept a change of the audit"),
    ("audit-undo", true, "undo a change of the audit"),
    ("plugin", false, "show the plugins the editor knows, and what state says"),
    ("plugin-register", true, "register a plugin from its manifest"),
    ("plugin-install", true, "ask state to install a plugin"),
    ("plugin-call", true, "call one seam call on one plugin"),
];

fn the_capabilities() -> Vec<Capability> {
    CAPABILITY_TABLE
        .iter()
        .map(|(name, mutating, description)| Capability {
            name: (*name).to_string(),
            description: (*description).to_string(),
            mutating: *mutating,
        })
        .collect()
}

fn capability_name(capability: &Capability) -> String {
    capability.name.clone()
}

fn capability_description(capability: &Capability) -> String {
    capability.description.clone()
}

fn capability_mutating(capability: &Capability) -> bool {
    capability.mutating
}

fn capability_of(name: &str) -> Option<Capability> {
    the_capabilities()
        .into_iter()
        .find(|capability| capability.name == name)
}

/// Actions that only read, as the security module has them.
const READING_ACTIONS: &[&str] = &[
    "list", "show", "read", "open", "find", "where", "git", "journal", "help", "routes", "keys",
    "tasks", "agent", "audit", "plugin",
];

/// `state-changing?`: an action changes the tree unless it only reads.
fn state_changing(action: &str) -> bool {
    !READING_ACTIONS.contains(&action)
}

fn declaration_agrees(name: &str) -> bool {
    match capability_of(name) {
        Some(capability) => state_changing(name) == capability.mutating,
        None => false,
    }
}

/// `run-verb`, writing its output to `out` so it can be captured.
///
/// The verb handlers themselves live in the dispatch modules; this entry
/// answers with what the capability table says about the verb, and with the
/// arguments it was given.
fn run_verb(name: &str, args: &[String], out: &mut dyn Write) {
    match capability_of(name) {
        Some(capability) => {
            let arguments = if args.is_empty() {
                String::new()
            } else {
                format!(" {}", args.join(" "))
            };
            let _ = writeln!(
                out,
                "{}: {}{arguments}",
                capability.name, capability.description
            );
        }
        None => {
            let _ = writeln!(out, "there is no command named {name}");
        }
    }
}

/// A document: the Rust struct this file builds, with its kind, whether it
/// succeeded, its fields, whether it was refused and any extra values.
#[derive(Debug, Clone)]
pub struct Document {
    pub kind: String,
    pub ok: bool,
    pub fields: Json,
    pub refused: bool,
    pub extra: Vec<Json>,
}

fn make_document(
    kind: &str,
    ok: bool,
    fields: Json,
    refused: bool,
    extra: Vec<Json>,
) -> Document {
    Document {
        kind: kind.to_string(),
        ok,
        fields,
        refused,
        extra,
    }
}

fn refusal_document(kind: &str, rule: &str, reason: &str) -> Document {
    make_document(
        kind,
        false,
        obj([("rule", rule.into()), ("message", reason.into())]),
        true,
        Vec::new(),
    )
}

/// `document-line`: the envelope as one JSON line, an absent part written as
/// the empty list.
fn document_line(document: &Document) -> String {
    let (data, refusal) = if document.refused {
        (Json::Array(Vec::new()), document.fields.clone())
    } else {
        (document.fields.clone(), Json::Array(Vec::new()))
    };
    json_text(&obj([
        ("program", program_name().into()),
        ("version", envelope_version().into()),
        ("kind", document.kind.as_str().into()),
        ("ok", document.ok.into()),
        ("data", data),
        ("refusal", refusal),
        ("events", Json::Array(document.extra.clone())),
    ]))
}

fn document_ok(document: &Document) -> bool {
    document.ok
}

fn program_name() -> &'static str {
    "editor"
}

fn envelope_version() -> &'static str {
    "1"
}

/// `exit-ok`, the process status of a clean run.
fn exit_ok() -> i32 {
    0
}

/// `exit-refusal`, the process status after a refusal.
fn exit_refusal() -> i32 {
    2
}

// ---------------------------------------------------------------------------
// This file
// ---------------------------------------------------------------------------

/// The token a change needs: from the environment, or from the permit file.
pub fn engine_token() -> String {
    match std::env::var("CONSOLE_EDITOR_TOKEN") {
        Ok(token) if !token.is_empty() => token,
        _ => token_from_file(),
    }
}

/// The first line of `permit-token` in the state directory, trimmed.
fn token_from_file() -> String {
    let path = state_dir().join("permit-token");
    if !path.exists() {
        return String::new();
    }
    let read = || -> io::Result<String> {
        let file = File::open(&path)?;
        let mut line = String::new();
        BufReader::new(file).read_line(&mut line)?;
        Ok(line)
    };
    match read() {
        Ok(line) => line.trim().to_string(),
        Err(_) => String::new(),
    }
}

/// Whether the arguments carry the engine's own token, `confirm`.
fn token_given(arguments: &Json) -> bool {
    let own = engine_token();
    match arguments.get("confirm") {
        Some(Json::String(given)) => !given.is_empty() && !own.is_empty() && *given == own,
        _ => false,
    }
}

/// Reads requests line by line, answers them, and exits with a refusal status
/// if any answer was a refusal.
pub fn main() {
    let stdin = io::stdin();
    let stdout = io::stdout();
    let mut input = stdin.lock();
    let mut output = stdout.lock();
    let mut refused = false;
    let mut line = String::new();
    loop {
        line.clear();
        match input.read_line(&mut line) {
            Ok(0) | Err(_) => break,
            Ok(_) => {
                let answer =
                    handle_request(line.trim_end_matches(|ch| ch == '\r' || ch == '\n'));
                let said = refused || refusal_in(answer.as_deref());
                if let Some(answer) = answer {
                    let _ = writeln!(output, "{answer}");
                    let _ = output.flush();
                }
                refused = said;
            }
        }
    }
    process::exit(if refused { exit_refusal() } else { exit_ok() });
}

/// Whether an answer line (or `None`) carries a refusal.
pub fn refusal_in(line: Option<&str>) -> bool {
    match envelope_in(line) {
        Some(envelope) => envelope.get("refusal").map(Json::is_object).unwrap_or(false),
        None => false,
    }
}

/// Handles one request line; `None` for a notification (a request without id).
pub fn handle_request(line: &str) -> Option<String> {
    let request = match Json::parse(line) {
        Ok(Json::Object(entries)) => entries,
        _ => {
            return Some(json_line(&jsonrpc_error(
                &Json::Bool(false),
                -32700,
                "the request is not JSON",
            )))
        }
    };
    let id = request.get("id").cloned().unwrap_or(Json::Bool(false));
    let method = request.get("method").and_then(Json::as_str).unwrap_or("");
    let params = request
        .get("params")
        .cloned()
        .unwrap_or_else(Json::empty_object);
    let answer = run_method(method, &params);
    if request.contains_key("id") {
        Some(json_line(&jsonrpc_answer(&id, &answer)))
    } else {
        None
    }
}

pub fn run_method(method: &str, params: &Json) -> Json {
    match method {
        "initialize" => obj([(
            "result",
            obj([
                ("protocolVersion", PROTOCOL_VERSION.into()),
                ("capabilities", obj([("tools", Json::empty_object())])),
                (
                    "serverInfo",
                    obj([
                        ("name", program_name().into()),
                        ("version", envelope_version().into()),
                    ]),
                ),
            ]),
        )]),
        "ping" => obj([("result", Json::empty_object())]),
        "tools/list" => obj([("result", obj([("tools", Json::Array(tool_list()))]))]),
        "tools/call" => obj([("result", tool_call(params))]),
        _ => obj([(
            "error",
            obj([
                ("code", (-32601i64).into()),
                ("message", format!("there is no method named {method}").into()),
            ]),
        )]),
    }
}

pub fn tool_list() -> Vec<Json> {
    the_capabilities()
        .iter()
        .map(|capability| {
            obj([
                ("name", capability_name(capability).into()),
                ("description", capability_description(capability).into()),
                (
                    "inputSchema",
                    obj([
                        ("type", "object".into()),
                        (
                            "properties",
                            obj([
                                (
                                    "args",
                                    obj([
                                        ("type", "array".into()),
                                        (
                                            "description",
                                            "the arguments of the command, in order".into(),
                                        ),
                                    ]),
                                ),
                                (
                                    "confirm",
                                    obj([
                                        ("type", "string".into()),
                                        (
                                            "description",
                                            "the human's token; a change needs it".into(),
                                        ),
                                    ]),
                                ),
                            ]),
                        ),
                        (
                            "required",
                            if capability_mutating(capability) {
                                Json::Array(vec!["confirm".into()])
                            } else {
                                Json::Array(Vec::new())
                            },
                        ),
                    ]),
                ),
            ])
        })
        .collect()
}

pub fn tool_call(params: &Json) -> Json {
    let name = params.get("name").and_then(Json::as_str).unwrap_or("");
    let arguments = params
        .get("arguments")
        .cloned()
        .unwrap_or_else(Json::empty_object);
    match capability_of(name) {
        None => mcp_error(-32602, &format!("there is no tool named {name}")),
        Some(_) if !declaration_agrees(name) => mcp_refusal(&refusal_document(
            "tool",
            RULE_DECLARATION,
            &format!(
                "the declaration and the security predicate disagree about {name}, so it was refused"
            ),
        )),
        Some(capability) if capability_mutating(&capability) && !token_given(&arguments) => {
            mcp_refusal(&refusal_document(
                "tool",
                RULE_GATE,
                &format!(
                    "{name} changes the tree, so it needs the human's token, and it was refused"
                ),
            ))
        }
        Some(_) => mcp_result(&make_document(
            "tool",
            true,
            obj([("text", run_the_tool(name, &tool_args(&arguments)).into())]),
            false,
            Vec::new(),
        )),
    }
}

fn tool_args(arguments: &Json) -> Vec<String> {
    match arguments.get("args") {
        Some(Json::Array(values)) => values
            .iter()
            .map(|value| match value {
                Json::String(text) => text.clone(),
                other => json_text(other),
            })
            .collect(),
        _ => Vec::new(),
    }
}

/// Runs a tool and returns what it printed.
pub fn run_the_tool(name: &str, args: &[String]) -> String {
    let mut out: Vec<u8> = Vec::new();
    run_verb(name, args, &mut out);
    String::from_utf8_lossy(&out).into_owned()
}

fn mcp_result(document: &Document) -> Json {
    obj([
        (
            "content",
            Json::Array(vec![obj([
                ("type", "text".into()),
                ("text", document_line(document).into()),
            ])]),
        ),
        ("isError", (!document_ok(document)).into()),
    ])
}

fn mcp_refusal(document: &Document) -> Json {
    mcp_result(document)
}

fn mcp_error(code: i64, message: &str) -> Json {
    obj([(
        "error",
        obj([("code", code.into()), ("message", message.into())]),
    )])
}

fn jsonrpc_answer(id: &Json, answer: &Json) -> Json {
    match answer.get("error") {
        Some(error) => obj([
            ("jsonrpc", "2.0".into()),
            ("id", id.clone()),
            ("error", error.clone()),
        ]),
        None => obj([
            ("jsonrpc", "2.0".into()),
            ("id", id.clone()),
            (
                "result",
                answer.get("result").cloned().unwrap_or(Json::Bool(false)),
            ),
        ]),
    }
}

fn jsonrpc_error(id: &Json, code: i64, message: &str) -> Json {
    obj([
        ("jsonrpc", "2.0".into()),
        ("id", id.clone()),
        (
            "error",
            obj([("code", code.into()), ("message", message.into())]),
        ),
    ])
}

fn json_line(value: &Json) -> String {
    json_text(value)
}

/// The JSON inside the text content of an answer envelope, if there is one.
pub fn envelope_in(line: Option<&str>) -> Option<Json> {
    let line = line?;
    let parsed = Json::parse(line).ok()?;
    let result = parsed.get("result")?;
    let first = match result.get("content") {
        Some(Json::Array(items)) => items.first(),
        _ => None,
    };
    let text = first
        .and_then(|item| item.get("text"))
        .and_then(Json::as_str)
        .unwrap_or("");
    if text.is_empty() {
        return None;
    }
    Json::parse(text).ok()
}

// This module only provides `main`; the caller decides when to run it.
