//! Rust port of `commands/sets/commands-edit-shared.rkt`.
//!
//! The host bridge is a line protocol over buffered readers and writers, the
//! selection box is a shared `Mutex`, and the session, answer, region and replay
//! values are plain Rust structs.

use std::collections::HashMap;
use std::io::{self, BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

/// A join-protocol payload: an association of string keys to string values.
pub type Data = HashMap<String, String>;

/// What an edit command returns: a success flag and the line to show.
pub type CommandResult = (bool, String);

/// The host's answer to a request.
#[derive(Clone, Debug, Default)]
pub struct Answer {
    pub ok: bool,
    pub data: Data,
}

impl Answer {
    pub fn new(ok: bool, data: Data) -> Self {
        Answer { ok, data }
    }
}

/// A selection region, spanning from `start` to `end` (either may be larger).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Region {
    pub start: usize,
    pub end: usize,
}

impl Region {
    /// An empty region at `point`.
    pub fn at(point: usize) -> Self {
        Region {
            start: point,
            end: point,
        }
    }

    /// The region extended so that it includes `point`.
    pub fn grow(self, point: usize) -> Self {
        Region {
            start: self.start.min(point),
            end: self.end.max(point),
        }
    }

    /// The region as an ordered `(start, end)` pair.
    pub fn bounds(&self) -> (usize, usize) {
        if self.start <= self.end {
            (self.start, self.end)
        } else {
            (self.end, self.start)
        }
    }

    /// How many positions the region covers.
    pub fn len(&self) -> usize {
        let (start, end) = self.bounds();
        end - start
    }

    pub fn is_empty(&self) -> bool {
        self.start == self.end
    }
}

/// A journal replay snapshot.
#[derive(Clone, Debug, Default)]
pub struct ReplayState {
    pub file: PathBuf,
    pub entries: Vec<String>,
}

impl ReplayState {
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

/// The connection to the editor host.
///
/// Requests and answers are tab-separated lines of escaped `key=value` fields;
/// the first field of an answer is `ok` (or `error`).
pub struct Host {
    reader: Box<dyn BufRead>,
    writer: Box<dyn Write>,
}

impl Host {
    pub fn new<R, W>(reader: R, writer: W) -> Self
    where
        R: BufRead + 'static,
        W: Write + 'static,
    {
        Host {
            reader: Box::new(reader),
            writer: Box::new(writer),
        }
    }

    /// Sends one request and reads the matching answer.
    pub fn ask(&mut self, command: &str, data: &Data) -> Answer {
        let request = encode_request(command, data);
        if self.writer.write_all(request.as_bytes()).is_err() {
            return Answer::default();
        }
        if self.writer.flush().is_err() {
            return Answer::default();
        }
        let mut line = String::new();
        match self.reader.read_line(&mut line) {
            Ok(0) | Err(_) => Answer::default(),
            Ok(_) => decode_answer(&line),
        }
    }
}

impl Default for Host {
    fn default() -> Self {
        Host {
            reader: Box::new(BufReader::new(io::empty())),
            writer: Box::new(io::sink()),
        }
    }
}

/// The editor session.
pub struct Session {
    point: usize,
    layer: String,
    file: PathBuf,
    journal: String,
    selection: Arc<Mutex<Region>>,
    text: String,
    host: Host,
}

impl Default for Session {
    fn default() -> Self {
        Session {
            point: 0,
            layer: String::new(),
            file: PathBuf::new(),
            journal: String::new(),
            selection: Arc::new(Mutex::new(Region::default())),
            text: String::new(),
            host: Host::default(),
        }
    }
}

impl Session {
    pub fn new(host: Host) -> Self {
        Session {
            host,
            ..Session::default()
        }
    }

    pub fn with_text(mut self, text: impl Into<String>) -> Self {
        self.text = text.into();
        self
    }

    /// `the-point`: where the cursor is.
    pub fn the_point(&self) -> usize {
        self.point
    }

    /// `the-layer`: the mode the session is in.
    pub fn the_layer(&self) -> &str {
        &self.layer
    }

    pub fn set_layer(&mut self, layer: impl Into<String>) {
        self.layer = layer.into();
    }

    /// `move-to`: moves the cursor.
    pub fn move_to(&mut self, at: usize) {
        self.point = at;
    }

    /// `session-file`: the file being edited.
    pub fn session_file(&self) -> &PathBuf {
        &self.file
    }

    pub fn set_session_file(&mut self, file: impl Into<PathBuf>) {
        self.file = file.into();
    }

    /// `session-journal`: the journal to replay.
    pub fn session_journal(&self) -> &str {
        &self.journal
    }

    pub fn set_session_journal(&mut self, journal: impl Into<String>) {
        self.journal = journal.into();
    }

    /// `the-selection`: the region currently in the selection box.
    pub fn the_selection(&self) -> Region {
        let guard = self
            .selection
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        *guard
    }

    /// `set-box!` on the selection box.
    pub fn set_selection(&self, region: Region) {
        let mut guard = self
            .selection
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        *guard = region;
    }

    /// The local mirror of the buffer text.
    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn set_text(&mut self, text: impl Into<String>) {
        self.text = text.into();
    }

    /// Inserts `value` at character position `at`.
    pub fn insert_text(&mut self, at: usize, value: &str) {
        let byte = char_to_byte(&self.text, at);
        self.text.insert_str(byte, value);
    }

    /// Removes the characters between positions `start` and `end`.
    pub fn delete_range(&mut self, start: usize, end: usize) {
        let (start, end) = if start <= end {
            (start, end)
        } else {
            (end, start)
        };
        let start_byte = char_to_byte(&self.text, start);
        let end_byte = char_to_byte(&self.text, end);
        if start_byte <= end_byte {
            self.text.replace_range(start_byte..end_byte, "");
        }
    }

    pub fn host_mut(&mut self) -> &mut Host {
        &mut self.host
    }
}

/// Sends one request to the editor host.
fn ask(session: &mut Session, command: &str, data: &Data) -> Answer {
    session.host_mut().ask(command, data)
}

/// Turns an answer into the line a command shows.
fn answer_line(answer: &Answer) -> String {
    if let Some(line) = answer.data.get("line") {
        return line.clone();
    }
    if let Some(message) = answer.data.get("message") {
        return message.clone();
    }
    if let Some(text) = answer.data.get("text") {
        return text.clone();
    }
    if !answer.ok {
        if let Some(error) = answer.data.get("error") {
            return error.clone();
        }
        return "the request failed".to_string();
    }
    let mut keys: Vec<&str> = answer.data.keys().map(String::as_str).collect();
    keys.sort_unstable();
    keys.iter()
        .map(|key| format!("{}={}", key, answer.data[*key]))
        .collect::<Vec<String>>()
        .join(" ")
}

/// Whether the host accepted the request.
fn response_ok(answer: &Answer) -> bool {
    answer.ok
}

/// The data the host sent with its answer.
fn response_data(answer: &Answer) -> &Data {
    &answer.data
}

/// `hash-ref` with a default, as used on answer data.
fn hash_ref(data: &Data, key: &str, default: &str) -> String {
    data.get(key).cloned().unwrap_or_else(|| default.to_string())
}

/// Reads the journal replay state.
fn replay_state(file: &PathBuf, journal: &str) -> ReplayState {
    let contents = if !journal.is_empty() && Path::new(journal).is_file() {
        std::fs::read_to_string(journal).unwrap_or_default()
    } else {
        journal.to_string()
    };
    let entries = contents
        .lines()
        .filter(|line| !line.trim().is_empty())
        .map(|line| line.to_string())
        .collect();
    ReplayState {
        file: file.clone(),
        entries,
    }
}

/// Formats a journal replay report.
fn replay_report(state: ReplayState) -> String {
    let name = state.file.display();
    if state.entries.is_empty() {
        format!("no journal entries to replay for {name}")
    } else {
        format!("replayed {} journal entries for {name}", state.entries.len())
    }
}

/// Grows the selection to include the point.
fn grow_region(region: &Region, point: usize) -> Region {
    region.grow(point)
}

/// Starts a selection at the point.
fn select_from(session: &mut Session, point: usize) {
    session.set_selection(Region::at(point));
}

/// The text currently selected.
fn selection_text(session: &Session) -> String {
    let (start, end) = session.the_selection().bounds();
    slice_chars(session.text(), start, end)
}

/// The characters of `text` from `start` up to `end`.
fn slice_chars(text: &str, start: usize, end: usize) -> String {
    let (start, end) = if start <= end {
        (start, end)
    } else {
        (end, start)
    };
    text.chars().skip(start).take(end - start).collect()
}

/// The byte offset of character position `index` in `text`.
fn char_to_byte(text: &str, index: usize) -> usize {
    text.char_indices()
        .nth(index)
        .map(|(byte, _)| byte)
        .unwrap_or(text.len())
}

/// Escapes a field so it can travel on one tab-separated line.
fn escape_field(value: &str) -> String {
    let mut escaped = String::with_capacity(value.len());
    for ch in value.chars() {
        match ch {
            '%' => escaped.push_str("%25"),
            '\t' => escaped.push_str("%09"),
            '\n' => escaped.push_str("%0A"),
            '\r' => escaped.push_str("%0D"),
            '=' => escaped.push_str("%3D"),
            _ => escaped.push(ch),
        }
    }
    escaped
}

/// Reverses [`escape_field`].
fn unescape_field(value: &str) -> String {
    let mut unescaped = String::with_capacity(value.len());
    let mut chars = value.chars();
    while let Some(ch) = chars.next() {
        if ch != '%' {
            unescaped.push(ch);
            continue;
        }
        match (chars.next(), chars.next()) {
            (Some(high), Some(low)) => match (high.to_digit(16), low.to_digit(16)) {
                (Some(high), Some(low)) => {
                    unescaped.push(char::from((high * 16 + low) as u8));
                }
                _ => {
                    unescaped.push('%');
                    unescaped.push(high);
                    unescaped.push(low);
                }
            },
            (high, low) => {
                unescaped.push('%');
                if let Some(high) = high {
                    unescaped.push(high);
                }
                if let Some(low) = low {
                    unescaped.push(low);
                }
            }
        }
    }
    unescaped
}

/// Formats one request as a protocol line.
fn encode_request(command: &str, data: &Data) -> String {
    let mut line = String::new();
    line.push_str(&escape_field(command));
    let mut keys: Vec<&str> = data.keys().map(String::as_str).collect();
    keys.sort_unstable();
    for key in keys {
        line.push('\t');
        line.push_str(&escape_field(key));
        line.push('=');
        line.push_str(&escape_field(&data[key]));
    }
    line.push('\n');
    line
}

/// Parses one answer line.
fn decode_answer(line: &str) -> Answer {
    let line = line.trim_end_matches(|ch| ch == '\r' || ch == '\n');
    let mut fields = line.split('\t');
    let status = fields.next().unwrap_or("");
    let mut answer = Answer {
        ok: matches!(status, "ok" | "1" | "true"),
        data: Data::new(),
    };
    for field in fields {
        if field.is_empty() {
            continue;
        }
        match field.split_once('=') {
            Some((key, value)) => {
                answer
                    .data
                    .insert(unescape_field(key), unescape_field(value));
            }
            None => {
                answer.data.insert(unescape_field(field), String::new());
            }
        }
    }
    answer
}

pub fn command_insert_words(session: &mut Session, words: &[String]) -> CommandResult {
    let text = words.join(" ");
    let mut data = Data::new();
    data.insert("text".to_string(), text.clone());
    let answer = ask(session, "insert", &data);
    if response_ok(&answer) {
        let at = session.the_point();
        session.insert_text(at, &text);
    }
    (true, answer_line(&answer))
}

pub fn command_save(session: &mut Session, _words: &[String]) -> CommandResult {
    (true, answer_line(&ask(session, "save", &Data::new())))
}

pub fn command_journal(session: &mut Session, _words: &[String]) -> CommandResult {
    (true, answer_line(&ask(session, "journal", &Data::new())))
}

pub fn command_replay(session: &Session, _words: &[String]) -> CommandResult {
    (
        true,
        replay_report(replay_state(session.session_file(), session.session_journal())),
    )
}

fn command_move(session: &mut Session, direction: &str) -> CommandResult {
    let mut data = Data::new();
    data.insert("at".to_string(), session.the_point().to_string());
    data.insert("direction".to_string(), direction.to_string());
    let answer = ask(session, "move", &data);
    if response_ok(&answer) {
        // A non-numeric position falls back to the start of the buffer.
        let at = hash_ref(response_data(&answer), "at", "0")
            .parse::<usize>()
            .unwrap_or(0);
        session.move_to(at);
        if session.the_layer() == "select" {
            let grown = grow_region(&session.the_selection(), session.the_point());
            session.set_selection(grown);
        }
        (true, format!("point={}", session.the_point()))
    } else {
        (true, "the cursor could not be moved".to_string())
    }
}

pub fn command_move_up(session: &mut Session, _words: &[String]) -> CommandResult {
    command_move(session, "up")
}

pub fn command_move_down(session: &mut Session, _words: &[String]) -> CommandResult {
    command_move(session, "down")
}

pub fn command_move_left(session: &mut Session, _words: &[String]) -> CommandResult {
    command_move(session, "left")
}

pub fn command_move_right(session: &mut Session, _words: &[String]) -> CommandResult {
    command_move(session, "right")
}

pub fn command_type(session: &mut Session, words: &[String]) -> CommandResult {
    let text = words.join(" ");
    let at = session.the_point();
    let length = text.chars().count();
    let mut data = Data::new();
    data.insert("at".to_string(), at.to_string());
    data.insert("text".to_string(), text.clone());
    let answer = ask(session, "insert-at", &data);
    if response_ok(&answer) {
        session.move_to(at + length);
        session.insert_text(at, &text);
        (true, answer_line(&answer))
    } else {
        (true, "the text could not be inserted".to_string())
    }
}

pub fn command_delete(session: &mut Session, _words: &[String]) -> CommandResult {
    let at = session.the_point();
    if at == 0 {
        return (
            true,
            "the point is at the start: there is nothing before it to delete".to_string(),
        );
    }
    let mut left_data = Data::new();
    left_data.insert("at".to_string(), at.to_string());
    left_data.insert("direction".to_string(), "left".to_string());
    let left = ask(session, "move", &left_data);
    let before = if response_ok(&left) {
        let fallback = at.saturating_sub(1);
        // A non-numeric position falls back to the position before the point.
        hash_ref(response_data(&left), "at", &fallback.to_string())
            .parse::<usize>()
            .unwrap_or(fallback)
    } else {
        at - 1
    };
    let mut delete_data = Data::new();
    delete_data.insert("at".to_string(), before.to_string());
    delete_data.insert("count".to_string(), at.saturating_sub(before).to_string());
    let answer = ask(session, "delete-at", &delete_data);
    if response_ok(&answer) {
        session.move_to(before);
        session.delete_range(before, at);
        (true, answer_line(&answer))
    } else {
        (true, "the text could not be deleted".to_string())
    }
}

pub fn command_select(session: &mut Session, _words: &[String]) -> CommandResult {
    let at = session.the_point();
    select_from(session, at);
    (true, selection_text(session))
}
