//! journal -- the resumable step journal (ENGINE.org, E-10).
//!
//! Append-only JSON Lines, one file per package identity in the state
//! dir: `<state>/journal/<name>/<slot>.jsonl`. Each line is one step
//! transition: `{"step": name, "input": input-hash, "event":
//! "start"|"end"}`. A step counts as done only when its LAST record is
//! an end whose input hash equals the current one, so a run killed
//! between steps resumes by skipping exactly the steps whose hashes
//! still match. A truncated final line (no trailing newline) is a torn
//! write: dropped, never success. Any other unparseable or misshapen
//! line is corruption and refuses with kind `config`. State comes in
//! explicitly; no HOME, no XDG, no environment reads anywhere here.

use std::fmt;
use std::fs;
use std::io;
use std::io::Write;
use std::path::{Path, PathBuf};

/// One step transition read from the journal: step id, input hash, event.
pub type Transition = (String, String, String);

/// One completed step: step id and the hash it last ended under.
pub type Completion = (String, String);

/// Everything the journal can fail with.
#[derive(Debug)]
pub enum JournalError {
    /// A state error: bad identity, corrupt journal line, ...
    State(StateError),
    /// An I/O failure while reading or writing the journal.
    Io(io::Error),
}

/// The kind of a state error. The journal only ever raises `config`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErrorKind {
    Config,
}

/// A state error, with the raising function, a message and key/value fields.
#[derive(Debug, Clone)]
pub struct StateError {
    pub kind: ErrorKind,
    pub who: String,
    pub message: String,
    pub fields: Vec<(String, String)>,
}

impl StateError {
    fn new(kind: ErrorKind, who: &str, message: &str, fields: Vec<(String, String)>) -> Self {
        StateError {
            kind,
            who: who.to_string(),
            message: message.to_string(),
            fields,
        }
    }

    /// Whether this is a `config` error (bad or corrupt journal input).
    pub fn is_config_error(&self) -> bool {
        self.kind == ErrorKind::Config
    }
}

impl fmt::Display for StateError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.who, self.message)?;
        for (key, value) in &self.fields {
            write!(f, " {}={}", key, value)?;
        }
        Ok(())
    }
}

impl std::error::Error for StateError {}

impl fmt::Display for JournalError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            JournalError::State(error) => write!(f, "{}", error),
            JournalError::Io(error) => write!(f, "{}", error),
        }
    }
}

impl std::error::Error for JournalError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            JournalError::State(error) => Some(error),
            JournalError::Io(error) => Some(error),
        }
    }
}

impl From<StateError> for JournalError {
    fn from(error: StateError) -> Self {
        JournalError::State(error)
    }
}

impl From<io::Error> for JournalError {
    fn from(error: io::Error) -> Self {
        JournalError::Io(error)
    }
}

fn config_error(who: &str, message: &str, fields: Vec<(String, String)>) -> JournalError {
    JournalError::State(StateError::new(ErrorKind::Config, who, message, fields))
}

/// Identities are single path segments, never paths.
fn check_identity(who: &str, value: &str) -> Result<(), StateError> {
    if value.is_empty() || value.contains('/') {
        return Err(StateError::new(
            ErrorKind::Config,
            "journal-file",
            "bad package identity",
            vec![
                ("field".to_string(), who.to_string()),
                ("value".to_string(), value.to_string()),
            ],
        ));
    }
    Ok(())
}

/// The package journal file for one identity and slot.
pub fn journal_file(state: &str, name: &str, slot: &str) -> Result<PathBuf, StateError> {
    check_identity("name", name)?;
    check_identity("slot", slot)?;
    Ok(Path::new(state)
        .join("journal")
        .join(name)
        .join(format!("{}.jsonl", slot)))
}

/// Append one line to a package journal.
fn journal_append(
    state: &str,
    name: &str,
    slot: &str,
    step_id: &str,
    input: &str,
    event: &str,
) -> Result<(), JournalError> {
    let path = journal_file(state, name, slot)?;
    match path.parent() {
        Some(parent) => fs::create_dir_all(parent)?,
        None => fs::create_dir_all(state)?,
    }
    let line = format!(
        "{{\"step\":{},\"input\":{},\"event\":{}}}",
        json_string(step_id),
        json_string(input),
        json_string(event)
    );
    // D-036: the journal IS the resume record, so every line it takes is
    // also an event. One choke point covers start and end.
    step(
        "journal",
        &format!("{} -> {}", step_id, event),
        "the plan's step reached this point under this input hash",
        Some(&path.display().to_string()),
        &[input],
    );
    let mut out = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)?;
    writeln!(out, "{}", line)?;
    Ok(())
}

/// One start line for a step under an input hash.
pub fn journal_record_start(
    state: &str,
    name: &str,
    slot: &str,
    step_id: &str,
    input: &str,
) -> Result<(), JournalError> {
    journal_append(state, name, slot, step_id, input, "start")
}

/// One end line for a step under an input hash.
pub fn journal_record_end(
    state: &str,
    name: &str,
    slot: &str,
    step_id: &str,
    input: &str,
) -> Result<(), JournalError> {
    journal_append(state, name, slot, step_id, input, "end")
}

/// Narration hook: the journal reports every line it appends. No narration
/// sink is wired into this module, so it is a no-op.
fn step(_who: &str, _what: &str, _why: &str, _how: Option<&str>, _inputs: &[&str]) {}

/// Parse one complete journal line; anything else is a config error.
fn parse_line(path: &Path, line: &str) -> Result<Transition, JournalError> {
    let json = JsonParser::parse(line).map_err(|()| {
        config_error(
            "journal-step-done?",
            "unparseable journal line",
            vec![
                ("file".to_string(), path.display().to_string()),
                ("line".to_string(), line.to_string()),
            ],
        )
    })?;
    let (step, input, event) = match &json {
        Json::Object(members) => (
            object_string(members, "step"),
            object_string(members, "input"),
            object_string(members, "event"),
        ),
        _ => (None, None, None),
    };
    match (step, input, event) {
        (Some(step), Some(input), Some(event)) if event == "start" || event == "end" => {
            Ok((step.to_string(), input.to_string(), event.to_string()))
        }
        _ => Err(config_error(
            "journal-step-done?",
            "misshapen journal line",
            vec![
                ("file".to_string(), path.display().to_string()),
                ("line".to_string(), line.to_string()),
            ],
        )),
    }
}

/// Complete transitions, oldest first. Split exactly (no trim, no
/// repeat-collapse): after a trailing newline the last chunk is the empty
/// artifact, without one it is the torn write. Either way the last chunk
/// is dropped, never parsed.
fn journal_read(path: &Path) -> Result<Vec<Transition>, JournalError> {
    if !path.exists() {
        return Ok(Vec::new());
    }
    let content = fs::read_to_string(path)?;
    if content.is_empty() {
        return Ok(Vec::new());
    }
    let lines: Vec<&str> = content.split('\n').collect();
    drop_last(lines)
        .into_iter()
        .map(|line| parse_line(path, line))
        .collect()
}

/// All but the final element.
fn drop_last<T>(mut items: Vec<T>) -> Vec<T> {
    items.pop();
    items
}

/// Shared reader for the queries below.
fn journal_transitions(
    state: &str,
    name: &str,
    slot: &str,
) -> Result<Vec<Transition>, JournalError> {
    journal_read(&journal_file(state, name, slot)?)
}

/// Ends set a step, starts invalidate it: step to its last end hash.
fn fold_completions(records: &[Transition]) -> Vec<Completion> {
    let mut done: Vec<Completion> = Vec::new();
    for (step, input, event) in records {
        done.retain(|(kept_step, _)| kept_step != step);
        if event.as_str() == "end" {
            done.push((step.clone(), input.clone()));
        }
    }
    done
}

/// Step to its last end hash, for one package identity and slot.
pub fn journal_completions(
    state: &str,
    name: &str,
    slot: &str,
) -> Result<Vec<Completion>, JournalError> {
    Ok(fold_completions(&journal_transitions(state, name, slot)?))
}

/// Whether a step is done under exactly this input hash.
pub fn journal_step_done(
    state: &str,
    name: &str,
    slot: &str,
    step: &str,
    input: &str,
) -> Result<bool, JournalError> {
    let completions = journal_completions(state, name, slot)?;
    Ok(match completions.iter().find(|(done_step, _)| done_step == step) {
        Some((_, hash)) => hash == input,
        None => false,
    })
}

// ---------------------------------------------------------------------------
// Minimal JSON support, std only.

fn json_string(value: &str) -> String {
    let mut out = String::with_capacity(value.len() + 2);
    out.push('"');
    for c in value.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{08}' => out.push_str("\\b"),
            '\u{0c}' => out.push_str("\\f"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

#[derive(Debug, Clone, PartialEq)]
enum Json {
    Null,
    Bool(bool),
    Number(String),
    String(String),
    Array(Vec<Json>),
    Object(Vec<(String, Json)>),
}

fn object_string<'a>(members: &'a [(String, Json)], key: &str) -> Option<&'a str> {
    members
        .iter()
        .rev()
        .find(|(member_key, _)| member_key == key)
        .and_then(|(_, value)| match value {
            Json::String(text) => Some(text.as_str()),
            _ => None,
        })
}

struct JsonParser<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> JsonParser<'a> {
    fn new(text: &'a str) -> Self {
        JsonParser {
            bytes: text.as_bytes(),
            pos: 0,
        }
    }

    fn parse(text: &str) -> Result<Json, ()> {
        let mut parser = JsonParser::new(text);
        let value = parser.value()?;
        parser.ws();
        if parser.pos == parser.bytes.len() {
            Ok(value)
        } else {
            Err(())
        }
    }

    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.pos).copied()
    }

    fn bump(&mut self) -> Option<u8> {
        let byte = self.peek()?;
        self.pos += 1;
        Some(byte)
    }

    fn ws(&mut self) {
        while matches!(self.peek(), Some(b' ' | b'\t' | b'\n' | b'\r')) {
            self.pos += 1;
        }
    }

    fn expect(&mut self, byte: u8) -> Result<(), ()> {
        if self.peek() == Some(byte) {
            self.pos += 1;
            Ok(())
        } else {
            Err(())
        }
    }

    fn literal(&mut self, literal: &[u8]) -> Result<(), ()> {
        if self.bytes[self.pos..].starts_with(literal) {
            self.pos += literal.len();
            Ok(())
        } else {
            Err(())
        }
    }

    fn value(&mut self) -> Result<Json, ()> {
        self.ws();
        match self.peek() {
            Some(b'{') => self.object(),
            Some(b'[') => self.array(),
            Some(b'"') => Ok(Json::String(self.string()?)),
            Some(b't') => {
                self.literal(b"true")?;
                Ok(Json::Bool(true))
            }
            Some(b'f') => {
                self.literal(b"false")?;
                Ok(Json::Bool(false))
            }
            Some(b'n') => {
                self.literal(b"null")?;
                Ok(Json::Null)
            }
            Some(b'-') | Some(b'0'..=b'9') => self.number(),
            _ => Err(()),
        }
    }

    fn object(&mut self) -> Result<Json, ()> {
        self.expect(b'{')?;
        let mut members = Vec::new();
        self.ws();
        if self.peek() == Some(b'}') {
            self.pos += 1;
            return Ok(Json::Object(members));
        }
        loop {
            self.ws();
            let key = self.string()?;
            self.ws();
            self.expect(b':')?;
            let value = self.value()?;
            members.push((key, value));
            self.ws();
            match self.bump() {
                Some(b',') => continue,
                Some(b'}') => break,
                _ => return Err(()),
            }
        }
        Ok(Json::Object(members))
    }

    fn array(&mut self) -> Result<Json, ()> {
        self.expect(b'[')?;
        let mut items = Vec::new();
        self.ws();
        if self.peek() == Some(b']') {
            self.pos += 1;
            return Ok(Json::Array(items));
        }
        loop {
            items.push(self.value()?);
            self.ws();
            match self.bump() {
                Some(b',') => continue,
                Some(b']') => break,
                _ => return Err(()),
            }
        }
        Ok(Json::Array(items))
    }

    fn number(&mut self) -> Result<Json, ()> {
        let start = self.pos;
        if self.peek() == Some(b'-') {
            self.pos += 1;
        }
        match self.peek() {
            Some(b'0') => self.pos += 1,
            Some(b'1'..=b'9') => {
                while matches!(self.peek(), Some(b'0'..=b'9')) {
                    self.pos += 1;
                }
            }
            _ => return Err(()),
        }
        if self.peek() == Some(b'.') {
            self.pos += 1;
            if !matches!(self.peek(), Some(b'0'..=b'9')) {
                return Err(());
            }
            while matches!(self.peek(), Some(b'0'..=b'9')) {
                self.pos += 1;
            }
        }
        if matches!(self.peek(), Some(b'e' | b'E')) {
            self.pos += 1;
            if matches!(self.peek(), Some(b'+' | b'-')) {
                self.pos += 1;
            }
            if !matches!(self.peek(), Some(b'0'..=b'9')) {
                return Err(());
            }
            while matches!(self.peek(), Some(b'0'..=b'9')) {
                self.pos += 1;
            }
        }
        let text = std::str::from_utf8(&self.bytes[start..self.pos]).map_err(|_| ())?;
        Ok(Json::Number(text.to_string()))
    }

    fn string(&mut self) -> Result<String, ()> {
        self.expect(b'"')?;
        let mut out = String::new();
        loop {
            let byte = self.bump().ok_or(())?;
            match byte {
                b'"' => return Ok(out),
                b'\\' => {
                    let escape = self.bump().ok_or(())?;
                    match escape {
                        b'"' => out.push('"'),
                        b'\\' => out.push('\\'),
                        b'/' => out.push('/'),
                        b'b' => out.push('\u{08}'),
                        b'f' => out.push('\u{0c}'),
                        b'n' => out.push('\n'),
                        b'r' => out.push('\r'),
                        b't' => out.push('\t'),
                        b'u' => {
                            let first = self.hex4()?;
                            let code = if (0xD800..=0xDBFF).contains(&first) {
                                if self.peek() == Some(b'\\') {
                                    self.pos += 1;
                                    self.expect(b'u')?;
                                    let second = self.hex4()?;
                                    if (0xDC00..=0xDFFF).contains(&second) {
                                        0x10000
                                            + (((first as u32 - 0xD800) << 10)
                                                | (second as u32 - 0xDC00))
                                    } else {
                                        0xFFFD
                                    }
                                } else {
                                    0xFFFD
                                }
                            } else if (0xDC00..=0xDFFF).contains(&first) {
                                0xFFFD
                            } else {
                                first as u32
                            };
                            out.push(char::from_u32(code).unwrap_or('\u{FFFD}'));
                        }
                        _ => return Err(()),
                    }
                }
                0x00..=0x1f => return Err(()),
                _ => {
                    let start = self.pos - 1;
                    let end = start + utf8_len(byte);
                    if end > self.bytes.len() {
                        return Err(());
                    }
                    let text = std::str::from_utf8(&self.bytes[start..end]).map_err(|_| ())?;
                    out.push_str(text);
                    self.pos = end;
                }
            }
        }
    }

    fn hex4(&mut self) -> Result<u16, ()> {
        let mut value = 0u16;
        for _ in 0..4 {
            let byte = self.bump().ok_or(())?;
            let digit = match byte {
                b'0'..=b'9' => (byte - b'0') as u16,
                b'a'..=b'f' => (byte - b'a' + 10) as u16,
                b'A'..=b'F' => (byte - b'A' + 10) as u16,
                _ => return Err(()),
            };
            value = value * 16 + digit;
        }
        Ok(value)
    }
}

fn utf8_len(byte: u8) -> usize {
    if byte < 0x80 {
        1
    } else if byte >> 5 == 0b110 {
        2
    } else if byte >> 4 == 0b1110 {
        3
    } else if byte >> 3 == 0b11110 {
        4
    } else {
        1
    }
}

// ---------------------------------------------------------------------------
#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::io::Write;

    #[test]
    fn journal_suite() {
        // All fixtures are synthetic (T-10) under one temp state dir.
        // Nothing reads the real home, the real XDG dirs, or the network.
        let state_root = std::env::temp_dir().join("state-journal-test");
        if state_root.exists() {
            fs::remove_dir_all(&state_root).unwrap();
        }
        fs::create_dir_all(&state_root).unwrap();
        let state = state_root.display().to_string();

        // Missing journal means nothing done, never an error.
        assert!(!journal_step_done(&state, "pkg-alpha", "default", "fetch", "aa").unwrap());
        assert!(journal_completions(&state, "pkg-alpha", "default")
            .unwrap()
            .is_empty());

        // The journal file lives per package identity under the state dir.
        assert!(journal_file(&state, "pkg-alpha", "default")
            .unwrap()
            .display()
            .to_string()
            .ends_with("journal/pkg-alpha/default.jsonl"));

        // Start plus end under a hash counts as done under that hash.
        journal_record_start(&state, "pkg-alpha", "default", "fetch", "aa").unwrap();
        journal_record_end(&state, "pkg-alpha", "default", "fetch", "aa").unwrap();
        assert!(journal_step_done(&state, "pkg-alpha", "default", "fetch", "aa").unwrap());

        // A started step with no end is unfinished, never success.
        journal_record_start(&state, "pkg-alpha", "default", "build", "bb").unwrap();
        assert!(!journal_step_done(&state, "pkg-alpha", "default", "build", "bb").unwrap());

        // An end under another hash does not count for this one.
        journal_record_start(&state, "pkg-alpha", "default", "link", "cc").unwrap();
        journal_record_end(&state, "pkg-alpha", "default", "link", "cc").unwrap();
        assert!(!journal_step_done(&state, "pkg-alpha", "default", "link", "zz").unwrap());

        // A new start after an end reopens the step: killed on retry.
        journal_record_start(&state, "pkg-alpha", "default", "again", "dd").unwrap();
        journal_record_end(&state, "pkg-alpha", "default", "again", "dd").unwrap();
        journal_record_start(&state, "pkg-alpha", "default", "again", "dd").unwrap();
        assert!(!journal_step_done(&state, "pkg-alpha", "default", "again", "dd").unwrap());

        // Completions hold exactly the steps whose last record is an end.
        let comps = journal_completions(&state, "pkg-alpha", "default").unwrap();
        let lookup = |key: &str| {
            comps
                .iter()
                .find(|(step, _)| step == key)
                .map(|(_, hash)| hash.as_str())
        };
        assert_eq!(lookup("fetch"), Some("aa"));
        assert_eq!(lookup("link"), Some("cc"));
        assert_eq!(lookup("build"), None);
        assert_eq!(lookup("again"), None);

        // Slots are isolated: other-slot work changes nothing here.
        journal_record_start(&state, "pkg-alpha", "lts", "fetch", "aa").unwrap();
        journal_record_end(&state, "pkg-alpha", "lts", "fetch", "aa").unwrap();
        assert!(journal_step_done(&state, "pkg-alpha", "lts", "fetch", "aa").unwrap());
        assert!(comps.iter().all(|(step, _)| step != "lts"));

        // A torn tail (bytes without their newline) drops silently: the
        // torn step is unfinished, earlier completions still report.
        let journal = journal_file(&state, "pkg-alpha", "default").unwrap();
        {
            let mut out = fs::OpenOptions::new().append(true).open(&journal).unwrap();
            write!(out, "{{\"step\":\"torn\",").unwrap();
        }
        assert!(!journal_step_done(&state, "pkg-alpha", "default", "torn", "tt").unwrap());
        assert!(journal_step_done(&state, "pkg-alpha", "default", "fetch", "aa").unwrap());

        // A corrupt middle line (complete but not JSON) refuses: config.
        let corrupt = state_root.join("corrupt.jsonl");
        fs::write(
            &corrupt,
            "{\"step\":\"a\",\"input\":\"h\",\"event\":\"end\"}\nthis is not json\n{\"step\":\"b\",\"input\":\"h\",\"event\":\"end\"}\n",
        )
        .unwrap();
        match journal_read(&corrupt) {
            Err(JournalError::State(error)) => assert!(error.is_config_error()),
            other => panic!("expected config error, got {:?}", other),
        }

        // Valid JSON with the wrong shape refuses too: config.
        fs::write(&corrupt, "[1,2]\n").unwrap();
        match journal_read(&corrupt) {
            Err(JournalError::State(error)) => assert!(error.is_config_error()),
            other => panic!("expected config error, got {:?}", other),
        }
        fs::remove_dir_all(&state_root).unwrap();
    }
}

impl From<JournalError> for crate::errors::error_type::ExnFailState {
    fn from(error: JournalError) -> Self {
        use crate::errors::error_type::{ExnFailState, StateKind};
        let message = error.to_string();
        ExnFailState::new(message, StateKind::Config, Vec::new(), None, Some(Box::new(error)))
    }
}

impl From<StateError> for crate::errors::error_type::ExnFailState {
    fn from(error: StateError) -> Self {
        use crate::errors::error_type::{ExnFailState, StateKind};
        let message = error.to_string();
        ExnFailState::new(message, StateKind::Config, error.fields.clone(), None, Some(Box::new(error)))
    }
}
