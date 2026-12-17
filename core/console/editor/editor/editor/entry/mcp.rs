//! One job: the `mcp` command - the editor's read-only surface as Model
//! Context Protocol tools over stdio.
//!
//! The protocol is JSON-RPC 2.0, one JSON object per line: a request comes in
//! on stdin and its answer goes out on stdout, one line each. Every tool here
//! only reads: no tool writes a file, and none changes the tree.
//!
//! The tools:
//!
//! - `editor_show` shows a file through the editor's own line buffer.
//! - `editor_open_info` reports a file's counts, contract spans and errors.
//! - `editor_search` runs the editor's Vim-style search in one file.
//! - `editor_validate` parses a .run page and reports every error.
//! - `editor_marks` prints the marks and the jump list.

#[path = "../buffer/buffer.rs"]
mod buffer;

#[path = "../tui/text/search-ops.rs"]
mod search_ops;

#[path = "../tui/marks/marks.rs"]
mod marks;

use std::collections::BTreeMap;
use std::io::{self, BufRead, Write};

// ---------------------------------------------------------------------------
// Constants
// ---------------------------------------------------------------------------

/// The protocol version this server speaks.
pub const PROTOCOL_VERSION: &str = "2024-11-05";

/// The server name a host sees in `initialize`.
pub const SERVER_NAME: &str = "console-editor";

/// The version of this server, as the envelope numbers it.
pub const SERVER_VERSION: &str = "1";

/// How many matches one search may report before it stops.
const SEARCH_LIMIT: usize = 1000;

// ---------------------------------------------------------------------------
// JSON
// ---------------------------------------------------------------------------

/// A JSON value.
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
    /// `hash-ref` without a default: `None` when the value is not an object or
    /// the key is missing.
    fn get(&self, key: &str) -> Option<&Json> {
        match self {
            Json::Object(entries) => entries.get(key),
            _ => None,
        }
    }

    fn as_str(&self) -> Option<&str> {
        match self {
            Json::String(text) => Some(text),
            _ => None,
        }
    }

    /// `read-json` on a string; an error is an `Err`.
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

/// A JSON object from its members, in order.
fn object(entries: Vec<(&str, Json)>) -> Json {
    Json::Object(
        entries
            .into_iter()
            .map(|(key, value)| (key.to_string(), value))
            .collect(),
    )
}

/// The empty object, `{}`.
fn empty_object() -> Json {
    Json::Object(BTreeMap::new())
}

/// A JSON array.
fn array(items: Vec<Json>) -> Json {
    Json::Array(items)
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
            if number.is_finite() && number.fract() == 0.0 && number.abs() < 9_007_199_254_740_992.0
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
// The protocol loop
// ---------------------------------------------------------------------------

/// What one incoming line asks for.
enum Reply {
    /// A notification: nothing is written.
    None,
    /// One response to write.
    One(Json),
    /// The client said `exit`: stop after any answer already written.
    Stop,
}

/// `mcp` serves the editor tools over stdio until the client exits or stdin
/// closes. It only reads: no tool here writes a file.
pub fn main() -> i32 {
    serve(io::stdin().lock(), io::stdout().lock())
}

fn serve<R: BufRead, W: Write>(input: R, mut output: W) -> i32 {
    for line in input.lines() {
        let line = match line {
            Ok(line) => line,
            Err(_) => return 1,
        };
        if line.trim().is_empty() {
            continue;
        }
        match handle_line(&line) {
            Reply::None => {}
            Reply::One(answer) => {
                if writeln!(output, "{}", json_text(&answer)).is_err() {
                    return 1;
                }
                if output.flush().is_err() {
                    return 1;
                }
            }
            Reply::Stop => return 0,
        }
    }
    0
}

/// Reads one JSON-RPC message and decides what it asks for.
fn handle_line(line: &str) -> Reply {
    let request = match Json::parse(line) {
        Ok(Json::Object(entries)) => entries,
        Ok(_) => {
            return Reply::One(error_reply(
                Json::Null,
                -32600,
                "invalid request: not a JSON object",
            ))
        }
        Err(error) => {
            return Reply::One(error_reply(
                Json::Null,
                -32700,
                &format!("parse error: {error}"),
            ))
        }
    };
    let id = request.get("id").cloned();
    let method = match request.get("method").and_then(Json::as_str) {
        Some(method) => method,
        None => {
            return Reply::One(error_reply(
                id.unwrap_or(Json::Null),
                -32600,
                "invalid request: no method",
            ))
        }
    };
    let params = request.get("params").cloned().unwrap_or(Json::Null);

    let Some(id) = id else {
        return match method {
            "exit" => Reply::Stop,
            _ => Reply::None,
        };
    };

    match method {
        "initialize" => Reply::One(result_reply(id, initialize_result())),
        "notifications/initialized" => Reply::One(result_reply(id, empty_object())),
        "ping" => Reply::One(result_reply(id, empty_object())),
        "tools/list" => Reply::One(result_reply(id, tools_list())),
        "tools/call" => Reply::One(call_tool(id, &params)),
        "shutdown" => Reply::One(result_reply(id, empty_object())),
        other => Reply::One(error_reply(
            id,
            -32601,
            &format!("method not found: {other}"),
        )),
    }
}

/// The `initialize` answer: the version, the one capability, and who answers.
fn initialize_result() -> Json {
    object(vec![
        ("protocolVersion", PROTOCOL_VERSION.into()),
        ("capabilities", object(vec![("tools", empty_object())])),
        (
            "serverInfo",
            object(vec![
                ("name", SERVER_NAME.into()),
                ("version", SERVER_VERSION.into()),
            ]),
        ),
    ])
}

/// The `tools/list` answer.
fn tools_list() -> Json {
    object(vec![("tools", array(tool_definitions()))])
}

/// One tool: its name, what it does, and the arguments it reads.
fn tool(name: &str, description: &str, properties: Vec<(&str, Json)>, required: Vec<&str>) -> Json {
    object(vec![
        ("name", name.into()),
        ("description", description.into()),
        (
            "inputSchema",
            object(vec![
                ("type", "object".into()),
                ("properties", object(properties)),
                (
                    "required",
                    array(required.into_iter().map(Json::from).collect()),
                ),
            ]),
        ),
    ])
}

/// One argument: its JSON type and what it means.
fn property(kind: &str, description: &str) -> Json {
    object(vec![
        ("type", kind.into()),
        ("description", description.into()),
    ])
}

/// Every tool this server offers. All of them only read.
fn tool_definitions() -> Vec<Json> {
    vec![
        tool(
            "editor_show",
            "Show a file as the editor shows it: its text through the editor's line buffer.",
            vec![("path", property("string", "the file to show"))],
            vec!["path"],
        ),
        tool(
            "editor_open_info",
            "Report a file's line and byte counts, its contract spans and any .run parse errors.",
            vec![("path", property("string", "the file to open"))],
            vec!["path"],
        ),
        tool(
            "editor_search",
            "Search one file with the editor's Vim-style pattern language and list every match.",
            vec![
                ("path", property("string", "the file to search")),
                (
                    "pattern",
                    property("string", "the pattern, in Vim magic mode"),
                ),
                (
                    "case",
                    property("string", "smart (the default), ignore or match"),
                ),
                ("whole_word", property("boolean", "match whole words only")),
            ],
            vec!["path", "pattern"],
        ),
        tool(
            "editor_validate",
            "Parse a .run page and report every error, or ok.",
            vec![("path", property("string", "the .run file to parse"))],
            vec!["path"],
        ),
        tool(
            "editor_marks",
            "Print the editor's marks and jump list from their saved lines.",
            vec![
                (
                    "marks",
                    property("string", "the marks as tab-separated lines"),
                ),
                (
                    "jumps",
                    property("string", "the jump list as tab-separated lines"),
                ),
            ],
            vec![],
        ),
    ]
}

/// `tools/call`: dispatch by name and answer with text content.
fn call_tool(id: Json, params: &Json) -> Json {
    let Some(name) = params.get("name").and_then(Json::as_str) else {
        return error_reply(id, -32602, "invalid params: tools/call needs a name");
    };
    let arguments = params
        .get("arguments")
        .cloned()
        .unwrap_or_else(empty_object);
    let outcome = match name {
        "editor_show" => editor_show(&arguments),
        "editor_open_info" => editor_open_info(&arguments),
        "editor_search" => editor_search(&arguments),
        "editor_validate" => editor_validate(&arguments),
        "editor_marks" => editor_marks(&arguments),
        other => Err(format!("there is no tool named {other}")),
    };
    let (answer, is_error) = match outcome {
        Ok(text) => (text, false),
        Err(message) => (message, true),
    };
    result_reply(
        id,
        object(vec![
            (
                "content",
                array(vec![object(vec![
                    ("type", "text".into()),
                    ("text", answer.into()),
                ])]),
            ),
            ("isError", Json::Bool(is_error)),
        ]),
    )
}

// ---------------------------------------------------------------------------
// The tools
// ---------------------------------------------------------------------------

/// `editor_show`: the file through the editor's own buffer.
fn editor_show(arguments: &Json) -> Result<String, String> {
    let arguments = arguments_object(arguments)?;
    let path = string_argument(arguments, "path")?;
    let text = read_text(&path)?;
    let state = buffer::new_buffer(&text);
    Ok(buffer::text_of(&state).to_string())
}

/// `editor_open_info`: the counts, the contract spans, and the parse errors.
fn editor_open_info(arguments: &Json) -> Result<String, String> {
    let arguments = arguments_object(arguments)?;
    let path = string_argument(arguments, "path")?;
    let text = read_text(&path)?;
    let state = buffer::new_buffer(&text);
    let mut out = format!(
        "file: {path}\nlines: {}\nbytes: {}\n",
        buffer::line_count(&state),
        buffer::byte_len(&state)
    );
    let contracts = contract_spans(&text);
    out.push_str(&format!("contracts: {}\n", contracts.len()));
    for (start, end, closed) in &contracts {
        out.push_str(&format!(
            "  line {}..{} {}\n",
            line_of(&text, *start),
            line_of(&text, *end),
            if *closed { "closed" } else { "open" }
        ));
    }
    if path.ends_with(".run") {
        let errors = parse_errors(&text);
        if errors.is_empty() {
            out.push_str("parse: ok\n");
        } else {
            out.push_str(&format!("parse: {} error(s)\n", errors.len()));
            for error in errors {
                out.push_str(&format!("  {error}\n"));
            }
        }
    }
    Ok(out)
}

/// `editor_search`: every match of the pattern in one file.
fn editor_search(arguments: &Json) -> Result<String, String> {
    let arguments = arguments_object(arguments)?;
    let path = string_argument(arguments, "path")?;
    let pattern = string_argument(arguments, "pattern")?;
    if pattern.is_empty() {
        return Err("pattern is required".to_string());
    }
    let text = read_text(&path)?;
    let case = optional_string_argument(arguments, "case")?.unwrap_or_default();
    let ignore_case = match case.as_str() {
        "ignore" => true,
        "match" => false,
        _ => search_ops::smart_case(&pattern),
    };
    let whole_word = bool_argument(arguments, "whole_word");
    let search = search_ops::SearchState::new(
        &pattern,
        search_ops::Direction::Forward,
        whole_word,
        ignore_case,
    );
    let mut from = 0usize;
    let mut found = Vec::new();
    loop {
        match search.find(&text, from, true) {
            Ok(Some(hit)) => {
                if hit.wrapped && !found.is_empty() {
                    break;
                }
                let line = search_ops::line_of_offset(&text, hit.found.start);
                let column = search_ops::column_of_offset(&text, hit.found.start);
                let hit_text = text.get(hit.found.start..hit.found.end).unwrap_or("");
                found.push(format!("{line}:{column}: {hit_text}"));
                from = if hit.found.end > hit.found.start {
                    hit.found.end
                } else {
                    hit.found.end + 1
                };
                if from > text.len() || found.len() >= SEARCH_LIMIT {
                    break;
                }
            }
            Ok(None) => break,
            Err(why) => return Err(why),
        }
    }
    if found.is_empty() {
        return Ok(format!("no match for {pattern} in {path}"));
    }
    Ok(format!(
        "{} match(es) for {pattern} in {path}:\n{}",
        found.len(),
        found.join("\n")
    ))
}

/// `editor_validate`: every parse error of a .run page, or ok.
fn editor_validate(arguments: &Json) -> Result<String, String> {
    let arguments = arguments_object(arguments)?;
    let path = string_argument(arguments, "path")?;
    let text = read_text(&path)?;
    let errors = parse_errors(&text);
    if errors.is_empty() {
        return Ok(format!("ok: {path} parses"));
    }
    let mut out = format!("{} error(s) in {path}:\n", errors.len());
    for error in errors {
        out.push_str(&format!("{error}\n"));
    }
    Ok(out)
}

/// `editor_marks`: the marks and the jump list, as the editor prints them.
fn editor_marks(arguments: &Json) -> Result<String, String> {
    let arguments = arguments_object(arguments)?;
    let marks_text = optional_string_argument(arguments, "marks")?.unwrap_or_default();
    let jumps_text = optional_string_argument(arguments, "jumps")?.unwrap_or_default();
    let table = marks::Marks::from_lines(&marks_text);
    let mut out = table.text();
    if !jumps_text.trim().is_empty() {
        let jumps = marks::Jumps::from_lines(&jumps_text);
        out.push('\n');
        out.push_str(&jumps.list().text(jumps.here()));
    }
    Ok(out)
}

// ---------------------------------------------------------------------------
// Reading and shared helpers
// ---------------------------------------------------------------------------

/// Reads one file as text. Nothing here writes it.
fn read_text(path: &str) -> Result<String, String> {
    std::fs::read_to_string(path).map_err(|error| format!("cannot read {path}: {error}"))
}

/// The contract blocks of a text: start offset, end offset, and whether the
/// block was closed. A contract block is read only in the editor.
fn contract_spans(text: &str) -> Vec<(usize, usize, bool)> {
    let mut spans = Vec::new();
    let mut open: Option<usize> = None;
    let mut offset = 0usize;
    for line in text.split('\n') {
        let trimmed = line.trim();
        if trimmed == "contract start" && open.is_none() {
            open = Some(offset);
        }
        if trimmed == "contract end" {
            if let Some(start) = open.take() {
                spans.push((start, offset + line.len(), true));
            }
        }
        offset += line.len() + 1;
    }
    if let Some(start) = open {
        spans.push((start, text.len(), false));
    }
    spans
}

/// The 1-based line of a byte offset.
fn line_of(text: &str, offset: usize) -> usize {
    let offset = offset.min(text.len());
    1 + text[..offset].matches('\n').count()
}

/// Every parse error of a document, as one line each.
fn parse_errors(text: &str) -> Vec<String> {
    let tree = runfile::parser::parse(&runfile::buffer::Buffer::from_text(text));
    tree.errors()
        .iter()
        .map(|error| {
            format!(
                "line {}: {}: {} (what to do: {})",
                error.line,
                error.kind.name(),
                error.what,
                error.what_to_do
            )
        })
        .collect()
}

/// The arguments of a call, which must be an object.
fn arguments_object(arguments: &Json) -> Result<&BTreeMap<String, Json>, String> {
    match arguments {
        Json::Object(entries) => Ok(entries),
        _ => Err("arguments must be a JSON object".to_string()),
    }
}

/// One argument that must be a string.
fn string_argument(arguments: &BTreeMap<String, Json>, key: &str) -> Result<String, String> {
    match arguments.get(key) {
        Some(Json::String(value)) => Ok(value.clone()),
        Some(_) => Err(format!("{key} must be a string")),
        None => Err(format!("{key} is required")),
    }
}

/// One argument that may be absent.
fn optional_string_argument(
    arguments: &BTreeMap<String, Json>,
    key: &str,
) -> Result<Option<String>, String> {
    match arguments.get(key) {
        None | Some(Json::Null) => Ok(None),
        Some(Json::String(value)) => Ok(Some(value.clone())),
        Some(_) => Err(format!("{key} must be a string")),
    }
}

/// One boolean argument; a string `1`, `true`, `yes` or `on` also counts.
fn bool_argument(arguments: &BTreeMap<String, Json>, key: &str) -> bool {
    match arguments.get(key) {
        Some(Json::Bool(value)) => *value,
        Some(Json::String(value)) => matches!(value.as_str(), "1" | "true" | "yes" | "on"),
        _ => false,
    }
}

/// One successful JSON-RPC answer.
fn result_reply(id: Json, result: Json) -> Json {
    object(vec![
        ("jsonrpc", "2.0".into()),
        ("id", id),
        ("result", result),
    ])
}

/// One refused JSON-RPC answer, with the code the protocol names.
fn error_reply(id: Json, code: i64, message: &str) -> Json {
    object(vec![
        ("jsonrpc", "2.0".into()),
        ("id", id),
        (
            "error",
            object(vec![("code", code.into()), ("message", message.into())]),
        ),
    ])
}
