//! Page commands: list the blocks of the current page, describe the block at
//! the point, check the page for faults, move to the next block or to the end
//! of the current one, and tell the kind of file being edited.

use std::fs;
use std::path::{Path, PathBuf};

/// A command result: whether it succeeded, and the text to show.
pub type CommandResult = (bool, String);

/// A position in the buffer, as a byte offset.
pub type Point = usize;

/// One edit recorded in the journal.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum JournalEntry {
    /// Insert `text` at byte offset `at`.
    Insert { at: usize, text: String },
    /// Remove `len` bytes starting at byte offset `at`.
    Delete { at: usize, len: usize },
    /// Replace the whole document with `text`.
    Replace { text: String },
}

/// The session's replay journal: the edits made since the file was read.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Journal {
    entries: Vec<JournalEntry>,
}

impl Journal {
    pub fn new() -> Self {
        Self {
            entries: Vec::new(),
        }
    }

    /// Record an edit so that it can be replayed later.
    pub fn record(&mut self, entry: JournalEntry) {
        self.entries.push(entry);
    }

    pub fn entries(&self) -> &[JournalEntry] {
        &self.entries
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Replay every recorded edit on top of `base` and return the result.
    pub fn replay(&self, base: &str) -> String {
        let mut text = base.to_string();
        for entry in &self.entries {
            match entry {
                JournalEntry::Insert { at, text: inserted } => {
                    let at = floor_boundary(&text, *at);
                    text.insert_str(at, inserted);
                }
                JournalEntry::Delete { at, len } => {
                    let start = floor_boundary(&text, *at);
                    let end = floor_boundary(&text, at.saturating_add(*len));
                    let end = end.max(start);
                    text.replace_range(start..end, "");
                }
                JournalEntry::Replace { text: replacement } => {
                    text = replacement.clone();
                }
            }
        }
        text
    }
}

/// The nearest char boundary at or before `index`.
fn floor_boundary(text: &str, index: usize) -> usize {
    let mut index = index.min(text.len());
    while index > 0 && !text.is_char_boundary(index) {
        index -= 1;
    }
    index
}

/// The editor session: the file, its journal and where the point is.
#[derive(Clone, Debug)]
pub struct Session {
    file: PathBuf,
    journal: Journal,
    point: Point,
}

impl Session {
    pub fn new(file: impl Into<PathBuf>, journal: Journal) -> Self {
        Self {
            file: file.into(),
            journal,
            point: 0,
        }
    }

    pub fn file(&self) -> &Path {
        &self.file
    }

    pub fn journal(&self) -> &Journal {
        &self.journal
    }

    pub fn point(&self) -> Point {
        self.point
    }

    pub fn move_to(&mut self, point: Point) {
        self.point = point;
    }
}

/// A block within a page.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Block {
    name: String,
    start_line: usize,
    end_line: usize,
    start: Point,
    end: Point,
}

impl Block {
    pub fn name(&self) -> String {
        self.name.clone()
    }

    pub fn start_line(&self) -> usize {
        self.start_line
    }

    pub fn end_line(&self) -> usize {
        self.end_line
    }

    pub fn start(&self) -> Point {
        self.start
    }

    pub fn end(&self) -> Point {
        self.end
    }

    fn contains(&self, point: Point) -> bool {
        self.start <= point && point <= self.end
    }
}

/// A parsed document page: its text, its blocks and the faults found in it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Page {
    text: String,
    blocks: Vec<Block>,
    faults: Vec<String>,
}

impl Page {
    /// Parse a page from its text.
    pub fn parse(text: &str) -> Self {
        Self {
            text: text.to_string(),
            blocks: split_blocks(text),
            faults: find_faults(text),
        }
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn blocks(&self) -> &[Block] {
        &self.blocks
    }

    pub fn faults(&self) -> &[String] {
        &self.faults
    }

    /// A one-line summary of every block.
    pub fn blocks_text(&self) -> String {
        if self.blocks.is_empty() {
            return "no blocks".to_string();
        }
        self.blocks
            .iter()
            .map(|block| {
                format!(
                    "{}  lines {}-{}",
                    block.name, block.start_line, block.end_line
                )
            })
            .collect::<Vec<_>>()
            .join("\n")
    }

    /// The faults found while parsing, one per line.
    pub fn faults_text(&self) -> String {
        if self.faults.is_empty() {
            "no faults".to_string()
        } else {
            self.faults.join("\n")
        }
    }

    /// The block containing the point, if any.
    pub fn block_at(&self, point: Point) -> Option<Block> {
        self.blocks.iter().find(|block| block.contains(point)).cloned()
    }

    /// The first block that starts after the point, if any.
    pub fn block_start_after(&self, point: Point) -> Option<Block> {
        self.blocks
            .iter()
            .find(|block| block.start > point)
            .cloned()
    }

    /// The block whose end is at or after the point, if any.
    pub fn block_closing(&self, point: Point) -> Option<Block> {
        self.blocks.iter().find(|block| block.contains(point)).cloned()
    }
}

/// Looks up the current page, or returns the text explaining why it is not a page.
fn page_of(file: &Path, journal: &Journal) -> Result<Page, String> {
    let base = fs::read_to_string(file)
        .map_err(|error| format!("cannot read {}: {}", file.display(), error))?;
    let text = journal.replay(&base);
    Ok(Page::parse(&text))
}

/// The (start, end) byte span of every line, without its line ending.
fn line_spans(text: &str) -> Vec<(usize, usize)> {
    let bytes = text.as_bytes();
    let mut spans = Vec::new();
    let mut start = 0;
    for (index, byte) in bytes.iter().enumerate() {
        if *byte == b'\n' {
            let mut end = index;
            if end > start && bytes[end - 1] == b'\r' {
                end -= 1;
            }
            spans.push((start, end));
            start = index + 1;
        }
    }
    if start < text.len() {
        spans.push((start, text.len()));
    }
    spans
}

/// Split text into blocks: each maximal run of non-blank lines is a block.
fn split_blocks(text: &str) -> Vec<Block> {
    let spans = line_spans(text);
    let mut blocks = Vec::new();
    // start offset, first line, last line, end offset
    let mut current: Option<(usize, usize, usize, usize)> = None;

    for (index, &(line_start, line_end)) in spans.iter().enumerate() {
        let line = &text[line_start..line_end];
        let blank = line.trim().is_empty();
        match current {
            Some((start, start_line, end_line, end)) if blank => {
                blocks.push(make_block(text, start, start_line, end_line, end));
                current = None;
            }
            Some((start, start_line, _, _)) => {
                current = Some((start, start_line, index + 1, line_end));
            }
            None if !blank => {
                current = Some((line_start, index + 1, index + 1, line_end));
            }
            None => {}
        }
    }

    if let Some((start, start_line, end_line, end)) = current {
        blocks.push(make_block(text, start, start_line, end_line, end));
    }

    blocks
}

fn make_block(
    text: &str,
    start: usize,
    start_line: usize,
    end_line: usize,
    end: usize,
) -> Block {
    Block {
        name: block_name(text, start),
        start_line,
        end_line,
        start,
        end,
    }
}

/// A block's name: its first line, shortened when long.
fn block_name(text: &str, start: usize) -> String {
    let first = text[start..].lines().next().unwrap_or("").trim();
    if first.is_empty() {
        return "block".to_string();
    }
    let mut name: String = first.chars().take(60).collect();
    if first.chars().count() > 60 {
        name.push('…');
    }
    name
}

/// Find faults in the page: unbalanced brackets, ignoring strings and comments.
fn find_faults(text: &str) -> Vec<String> {
    let mut faults = Vec::new();
    let mut open: Vec<(char, usize)> = Vec::new();
    let mut in_string = false;
    let mut escaped = false;

    for (index, line) in text.lines().enumerate() {
        let line_number = index + 1;
        let mut in_comment = false;
        for ch in line.chars() {
            if in_comment {
                break;
            }
            if in_string {
                if escaped {
                    escaped = false;
                } else if ch == '\\' {
                    escaped = true;
                } else if ch == '"' {
                    in_string = false;
                }
                continue;
            }
            match ch {
                '"' => in_string = true,
                ';' => in_comment = true,
                '(' | '[' | '{' => open.push((ch, line_number)),
                ')' | ']' | '}' => {
                    let expected = match ch {
                        ')' => '(',
                        ']' => '[',
                        _ => '{',
                    };
                    match open.pop() {
                        Some((opener, _)) if opener == expected => {}
                        Some((opener, opened_on)) => faults.push(format!(
                            "line {}: '{}' closes '{}' opened on line {}",
                            line_number, ch, opener, opened_on
                        )),
                        None => faults.push(format!(
                            "line {}: '{}' has no matching opener",
                            line_number, ch
                        )),
                    }
                }
                _ => {}
            }
        }
    }

    if in_string {
        faults.push("the page ends inside a string".to_string());
    }
    for (opener, opened_on) in open.into_iter().rev() {
        faults.push(format!(
            "line {}: '{}' is never closed",
            opened_on, opener
        ));
    }

    faults
}

pub fn command_blocks(session: &Session, _words: &[String]) -> CommandResult {
    let got = page_of(session.file(), session.journal());
    (
        true,
        match got {
            Ok(page) => page.blocks_text(),
            Err(refusal) => refusal,
        },
    )
}

pub fn command_block(session: &Session, _words: &[String]) -> CommandResult {
    let got = page_of(session.file(), session.journal());
    match got {
        Ok(page) => {
            let text = match page.block_at(session.point()) {
                Some(block) => format!(
                    "the block: {}  lines {}-{}",
                    block.name(),
                    block.start_line(),
                    block.end_line()
                ),
                None => "the point is outside every block".to_string(),
            };
            (true, text)
        }
        Err(refusal) => (true, refusal),
    }
}

pub fn command_check(session: &Session, _words: &[String]) -> CommandResult {
    let got = page_of(session.file(), session.journal());
    (
        true,
        match got {
            Ok(page) => page.faults_text(),
            Err(refusal) => refusal,
        },
    )
}

pub fn command_next_block(session: &mut Session, _words: &[String]) -> CommandResult {
    let got = page_of(session.file(), session.journal());
    match got {
        Ok(page) => match page.block_start_after(session.point()) {
            Some(block) => {
                session.move_to(block.start());
                (
                    true,
                    format!("the block: {} at line {}", block.name(), block.start_line()),
                )
            }
            None => (true, "the point is past the last block".to_string()),
        },
        Err(refusal) => (true, refusal),
    }
}

pub fn command_block_end(session: &mut Session, _words: &[String]) -> CommandResult {
    let got = page_of(session.file(), session.journal());
    match got {
        Ok(page) => match page.block_closing(session.point()) {
            Some(block) => {
                session.move_to(block.end());
                (
                    true,
                    format!("the end of {} is line {}", block.name(), block.end_line()),
                )
            }
            None => (true, "the point is outside every block".to_string()),
        },
        Err(refusal) => (true, refusal),
    }
}

pub fn command_kind(session: &Session, _words: &[String]) -> CommandResult {
    let name = session.file().to_string_lossy();
    (
        true,
        if name.ends_with(".run") {
            "the kind: runfile page (.run)"
        } else {
            "the kind: text"
        }
        .to_string(),
    )
}
