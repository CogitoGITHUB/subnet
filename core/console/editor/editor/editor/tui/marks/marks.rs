//! Marks and the jump list, ported from Helix and Neovim.
//!
//! A mark remembers a place under a letter: `m{a-z}` sets one, `'{a-z}` jumps
//! to it. The jump list remembers where the cursor has been, so `C-o` walks
//! back and `C-i` forward again, and a picker can show the whole list.
//! Neovim keeps both in `src/nvim/mark.c` (`setmark_pos`, `setpcmark`,
//! `get_jumplist`, `ex_jumps`); Helix keeps the jump list in
//! `helix-view/src/view.rs` (`JumpList`) and walks it in `helix-view/src/editor.rs`
//! (`jump_forward`, `jump_backward`). This module keeps the same shapes with
//! std values: a fixed array of marks and a bounded deque of jumps.

use std::collections::VecDeque;
use std::fmt;
use std::path::Path;

/// How many jumps the list keeps, the same cap Helix uses.
pub const JUMP_LIST_CAPACITY: usize = 30;

/// The letters a mark can live under.
pub const MARK_NAMES: &str = "abcdefghijklmnopqrstuvwxyz";

/// How many marks there are.
pub const MARK_COUNT: usize = 26;

// ---------------------------------------------------------------------------
// A place
// ---------------------------------------------------------------------------

/// A place in a file: a one-based line and a zero-based column, the shape of
/// Neovim's `pos_T`. A jump can cross files, so the file travels with it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Location {
    pub file: String,
    pub line: usize,
    pub column: usize,
}

impl Location {
    pub fn new(file: impl Into<String>, line: usize, column: usize) -> Self {
        Self {
            file: file.into(),
            line,
            column,
        }
    }

    /// The place as `file:line:column`.
    pub fn label(&self) -> String {
        format!("{}:{}:{}", self.file, self.line, self.column)
    }
}

impl fmt::Display for Location {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(out, "{}:{}:{}", self.file, self.line, self.column)
    }
}

// ---------------------------------------------------------------------------
// Marks
// ---------------------------------------------------------------------------

/// Why a mark could not be set.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MarkError {
    /// The name was not one letter a-z.
    NotALetter(char),
}

impl fmt::Display for MarkError {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            MarkError::NotALetter(name) => {
                write!(out, "a mark name is one letter a-z, not '{}'", name)
            }
        }
    }
}

/// The named marks of one editor: a-z, each a place or nothing.
///
/// Neovim keeps these in `b_namedm`, one per buffer; here a mark may point
/// at another file, so one table serves the whole session.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Marks {
    slots: [Option<Location>; MARK_COUNT],
}

impl Default for Marks {
    fn default() -> Self {
        Self {
            slots: std::array::from_fn(|_| None),
        }
    }
}

impl Marks {
    pub fn new() -> Self {
        Self::default()
    }

    /// The slot of a mark name, or a refusal naming the bad letter.
    fn index(name: char) -> Result<usize, MarkError> {
        if name.is_ascii_lowercase() {
            Ok((name as u8 - b'a') as usize)
        } else {
            Err(MarkError::NotALetter(name))
        }
    }

    /// Sets mark `name` at `at`, as `m{a-z}` does.
    pub fn set(&mut self, name: char, at: Location) -> Result<(), MarkError> {
        let index = Self::index(name)?;
        self.slots[index] = Some(at);
        Ok(())
    }

    /// The place of mark `name`, if it is set.
    pub fn get(&self, name: char) -> Option<&Location> {
        let index = Self::index(name).ok()?;
        self.slots[index].as_ref()
    }

    /// Forgets mark `name`, as `:delmarks` does.
    pub fn remove(&mut self, name: char) -> Option<Location> {
        let index = Self::index(name).ok()?;
        self.slots[index].take()
    }

    /// Forgets every mark.
    pub fn clear(&mut self) {
        for slot in &mut self.slots {
            *slot = None;
        }
    }

    /// Every set mark as (name, place), in a-z order.
    pub fn iter(&self) -> impl Iterator<Item = (char, &Location)> + '_ {
        MARK_NAMES
            .chars()
            .enumerate()
            .filter_map(|(index, name)| self.slots[index].as_ref().map(|at| (name, at)))
    }

    /// How many marks are set.
    pub fn len(&self) -> usize {
        self.slots.iter().filter(|slot| slot.is_some()).count()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// The marks as `:marks` prints them.
    pub fn text(&self) -> String {
        let mut out = String::from("mark line  col file/text");
        for (name, at) in self.iter() {
            out.push('\n');
            out.push_str(&format!(
                " {}  {:5} {:4} {}",
                name, at.line, at.column, at.file
            ));
        }
        out
    }

    /// The marks as tab-separated lines, for the wire and for a journal.
    pub fn to_lines(&self) -> String {
        self.iter()
            .map(|(name, at)| format!("{}\t{}\t{}\t{}", name, at.file, at.line, at.column))
            .collect::<Vec<String>>()
            .join("\n")
    }

    /// Reads marks back from [`Marks::to_lines`]; bad lines are left out.
    pub fn from_lines(text: &str) -> Self {
        let mut marks = Marks::new();
        for line in text.lines() {
            let fields: Vec<&str> = line.split('\t').collect();
            if fields.len() < 4 {
                continue;
            }
            let name = match fields[0].chars().next() {
                Some(name) => name,
                None => continue,
            };
            let line_number = fields[2].trim().parse().unwrap_or(0);
            let column = fields[3].trim().parse().unwrap_or(0);
            let _ = marks.set(name, Location::new(fields[1], line_number, column));
        }
        marks
    }
}

// ---------------------------------------------------------------------------
// The jump list
// ---------------------------------------------------------------------------

/// The places the cursor has been, with the index it is standing at.
///
/// The shape is Helix's `JumpList`: a deque capped at [`JUMP_LIST_CAPACITY`],
/// a `current` index that may equal the length (meaning "at the newest end"),
/// duplicates of the newest place never pushed, and everything after the
/// current index dropped when a new jump is pushed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct JumpList {
    jumps: VecDeque<Location>,
    current: usize,
}

impl Default for JumpList {
    fn default() -> Self {
        Self::empty()
    }
}

impl JumpList {
    /// An empty list, as Neovim starts one.
    pub fn empty() -> Self {
        Self {
            jumps: VecDeque::with_capacity(JUMP_LIST_CAPACITY),
            current: 0,
        }
    }

    /// A list holding one place, as Helix starts one.
    pub fn new(initial: Location) -> Self {
        let mut jumps = VecDeque::with_capacity(JUMP_LIST_CAPACITY);
        jumps.push_back(initial);
        Self { jumps, current: 0 }
    }

    pub fn len(&self) -> usize {
        self.jumps.len()
    }

    pub fn is_empty(&self) -> bool {
        self.jumps.is_empty()
    }

    /// The index the list is standing at; it may equal [`JumpList::len`].
    pub fn current(&self) -> usize {
        self.current
    }

    /// The place at `index`, if the list has one.
    pub fn entry(&self, index: usize) -> Option<&Location> {
        self.jumps.get(index)
    }

    /// Every place, oldest first.
    pub fn iter(&self) -> impl DoubleEndedIterator<Item = &Location> + '_ {
        self.jumps.iter()
    }

    /// Pushes `jump` and returns how many oldest entries were dropped.
    ///
    /// This is Helix's `push_impl`: cut off the future, skip a duplicate of
    /// the newest entry, drop from the front when full, and stand at the end.
    fn push_impl(&mut self, jump: Location) -> usize {
        let mut removed_from_front = 0;
        self.jumps.truncate(self.current);
        if self.jumps.back() != Some(&jump) {
            while self.jumps.len() >= JUMP_LIST_CAPACITY {
                self.jumps.pop_front();
                removed_from_front += 1;
            }
            self.jumps.push_back(jump);
            self.current = self.jumps.len();
        }
        removed_from_front
    }

    /// Adds a place, the way `setpcmark` adds the previous context.
    pub fn push(&mut self, jump: Location) -> usize {
        self.push_impl(jump)
    }

    /// Steps `count` places toward newer entries, as `C-i` does.
    pub fn forward(&mut self, count: usize) -> Option<&Location> {
        if self.current + count < self.jumps.len() {
            self.current += count;
            self.jumps.get(self.current)
        } else {
            None
        }
    }

    /// Steps `count` places toward older entries, as `C-o` does.
    ///
    /// `here` is the place the cursor is at now; when the list stands at the
    /// newest end it is pushed first so forward can come back to it. The
    /// place the cursor is already at is skipped, as Helix does.
    pub fn backward(&mut self, here: &Location, count: usize) -> Option<&Location> {
        let mut current = self.current.checked_sub(count)?;
        if self.current == self.jumps.len() {
            let removed_from_front = self.push_impl(Location::clone(here));
            current = current.saturating_sub(removed_from_front);
        }
        self.current = current;

        let at = self.jumps.get(self.current)?;
        if at == here {
            self.current = self.current.checked_sub(1)?;
        }
        self.jumps.get(self.current)
    }

    /// Drops every jump into `file`, keeping the current index on its place,
    /// as Helix's `remove` does for a closed document.
    pub fn remove_file(&mut self, file: &str) {
        let removed_before = self
            .jumps
            .iter()
            .take(self.current)
            .filter(|at| at.file == file)
            .count();
        self.jumps.retain(|at| at.file != file);
        self.current = self
            .current
            .saturating_sub(removed_before)
            .min(self.jumps.len());
    }

    /// The list as `:jumps` prints it, marking the current entry.
    pub fn text(&self, here: &Location) -> String {
        let mut out = String::from(" jump line  col file/text");
        for (index, at) in self.jumps.iter().enumerate() {
            let marker = if index == self.current { '>' } else { ' ' };
            let distance = (index as isize - self.current as isize).unsigned_abs();
            out.push('\n');
            out.push_str(&format!(
                "{} {:2} {:5} {:4} {}",
                marker, distance, at.line, at.column, at.file
            ));
        }
        if self.current >= self.jumps.len() {
            out.push_str(&format!("\n> {}", here.label()));
        }
        out
    }

    /// The list as tab-separated lines: the current index, then the places.
    pub fn to_lines(&self) -> String {
        let mut lines = vec![format!("current\t{}", self.current)];
        for at in &self.jumps {
            lines.push(format!("{}\t{}\t{}", at.file, at.line, at.column));
        }
        lines.join("\n")
    }

    /// Reads a list back from [`JumpList::to_lines`].
    pub fn from_lines(text: &str) -> Self {
        let mut list = JumpList::empty();
        for line in text.lines() {
            let fields: Vec<&str> = line.split('\t').collect();
            if fields.first() == Some(&"current") {
                list.current = fields
                    .get(1)
                    .and_then(|index| index.trim().parse().ok())
                    .unwrap_or(0);
            } else if fields.len() >= 3 {
                list.jumps.push_back(Location::new(
                    fields[0],
                    fields[1].trim().parse().unwrap_or(0),
                    fields[2].trim().parse().unwrap_or(0),
                ));
            }
        }
        list.current = list.current.min(list.jumps.len());
        list
    }

    /// One picker line per jump: file, line, column, then what is shown.
    ///
    /// The first three fields are the ones the finder's preview script reads,
    /// so the jump picker can reuse it unchanged.
    pub fn picker_lines(&self) -> String {
        self.jumps
            .iter()
            .enumerate()
            .map(|(index, at)| {
                let marker = if index == self.current { '>' } else { ' ' };
                let distance = (index as isize - self.current as isize).unsigned_abs();
                format!(
                    "{}\t{}\t{}\t{}{}\t{}:{}\t{}",
                    at.file, at.line, at.column, marker, index, at.file, at.line, distance
                )
            })
            .collect::<Vec<String>>()
            .join("\n")
    }
}

/// Reads a picked jump line, written by [`JumpList::picker_lines`].
pub fn parse_picker_line(text: &str) -> Option<Location> {
    let line = text.lines().next()?;
    let mut fields = line.split('\t');
    let file = fields.next()?;
    if file.is_empty() {
        return None;
    }
    let line_number = fields.next()?.trim().parse().ok()?;
    let column = fields
        .next()
        .and_then(|column| column.trim().parse().ok())
        .unwrap_or(0);
    Some(Location::new(file, line_number, column))
}

/// The fzf script of the jump picker, built over the finder's preview script.
///
/// `entries` is a file of [`JumpList::picker_lines`] and `preview` the finder's
/// preview path, called as `sh PREVIEW FILE LINE`. The fzf options mirror
/// `finder_script`: the same prompt shape, the same preview window.
pub fn picker_script(entries: &Path, preview: &Path) -> String {
    format!(
        "cat \"{}\" | fzf --prompt \"jumps> \" --delimiter '\\t' --with-nth 4.. --preview \"sh {} {{1}} {{2}}\" --preview-window \"up,60%,wrap\"",
        entries.display(),
        preview.display()
    )
}

// ---------------------------------------------------------------------------
// The session's jump list
// ---------------------------------------------------------------------------

/// The jump list and the place the cursor is at now.
///
/// The list alone cannot answer `C-o` at its newest end: the place being left
/// is not in it yet. Keeping `here` beside it is Neovim's `w_pcmark` plus
/// `w_jumplistidx`, and it is the place a jump records before moving.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Jumps {
    list: JumpList,
    here: Location,
}

impl Jumps {
    /// A jump list that starts where the session opened.
    pub fn new(here: Location) -> Self {
        Self {
            list: JumpList::empty(),
            here,
        }
    }

    /// The place the cursor is at.
    pub fn here(&self) -> &Location {
        &self.here
    }

    /// Moves `here` without recording a jump, for an ordinary cursor move.
    pub fn move_here(&mut self, at: Location) {
        self.here = at;
    }

    /// Records the place being left, then moves to `to`.
    ///
    /// This is `setpcmark`: every cross-file or cross-position jump (a find,
    /// an undo step, a goto-line, opening a file) calls it before it moves.
    pub fn record(&mut self, to: Location) {
        self.list.push(self.here.clone());
        self.here = to;
    }

    /// Goes `count` places back, as `C-o` does.
    pub fn back(&mut self, count: usize) -> Option<Location> {
        let at = self.list.backward(&self.here, count).cloned()?;
        self.here = at.clone();
        Some(at)
    }

    /// Goes `count` places forward, as `C-i` does.
    pub fn forward(&mut self, count: usize) -> Option<Location> {
        let at = self.list.forward(count).cloned()?;
        self.here = at.clone();
        Some(at)
    }

    /// The list itself.
    pub fn list(&self) -> &JumpList {
        &self.list
    }

    /// The whole state as lines, for the wire.
    pub fn to_lines(&self) -> String {
        format!(
            "here\t{}\t{}\t{}\n{}",
            self.here.file,
            self.here.line,
            self.here.column,
            self.list.to_lines()
        )
    }

    /// Reads the state back from [`Jumps::to_lines`].
    pub fn from_lines(text: &str) -> Self {
        let mut here = Location::default();
        let mut rest = String::new();
        for line in text.lines() {
            let fields: Vec<&str> = line.split('\t').collect();
            if fields.first() == Some(&"here") && fields.len() >= 4 {
                here = Location::new(
                    fields[1],
                    fields[2].trim().parse().unwrap_or(0),
                    fields[3].trim().parse().unwrap_or(0),
                );
            } else {
                rest.push_str(line);
                rest.push('\n');
            }
        }
        Self {
            list: JumpList::from_lines(&rest),
            here,
        }
    }

    /// The picker lines of the list.
    pub fn picker_lines(&self) -> String {
        self.list.picker_lines()
    }
}

// ---------------------------------------------------------------------------
// The keys
// ---------------------------------------------------------------------------

/// What a mark key asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MarkAction {
    /// `m{a-z}`: set a mark.
    Set(char),
    /// `'{a-z}`: jump to a mark.
    Jump(char),
}

/// Reads `m{a-z}`, `'{a-z}`, `m a` or `' a` as a mark action.
///
/// A key table spells a sequence with a space ("m a"), while Neovim's docs
/// write it without one ("m{a-z}"); both mean the same.
pub fn parse_mark_key(key: &str) -> Option<MarkAction> {
    let compact: String = key.chars().filter(|ch| !ch.is_whitespace()).collect();
    let mut chars = compact.chars();
    let prefix = chars.next()?;
    let name = chars.next()?;
    if chars.next().is_some() || !name.is_ascii_lowercase() {
        return None;
    }
    match prefix {
        'm' => Some(MarkAction::Set(name)),
        '\'' => Some(MarkAction::Jump(name)),
        _ => None,
    }
}

/// The first letter of a mark name, as typed at a prompt.
pub fn mark_name(text: &str) -> Option<char> {
    let name = text.trim().chars().next()?;
    name.is_ascii_lowercase().then_some(name)
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    fn at(file: &str, line: usize) -> Location {
        Location::new(file, line, 0)
    }

    #[test]
    fn a_mark_goes_under_a_letter_and_comes_back() {
        let mut marks = Marks::new();
        assert!(marks.is_empty());
        assert_eq!(marks.get('a'), None);
        marks.set('a', at("one.run", 3)).unwrap();
        assert_eq!(marks.get('a'), Some(&at("one.run", 3)));
        assert_eq!(marks.len(), 1);
        assert_eq!(marks.remove('a'), Some(at("one.run", 3)));
        assert_eq!(marks.get('a'), None);
        assert!(marks.is_empty());
    }

    #[test]
    fn a_mark_name_must_be_one_letter() {
        let mut marks = Marks::new();
        assert_eq!(
            marks.set('A', at("one.run", 1)),
            Err(MarkError::NotALetter('A'))
        );
        assert_eq!(
            marks.set('1', at("one.run", 1)),
            Err(MarkError::NotALetter('1'))
        );
        assert_eq!(marks.get('!'), None);
        assert_eq!(marks.remove('!'), None);
    }

    #[test]
    fn clearing_forgets_every_mark() {
        let mut marks = Marks::new();
        marks.set('a', at("a", 1)).unwrap();
        marks.set('z', at("z", 2)).unwrap();
        marks.clear();
        assert!(marks.is_empty());
    }

    #[test]
    fn the_marks_text_is_the_marks_command() {
        let mut marks = Marks::new();
        marks.set('b', Location::new("two.run", 12, 4)).unwrap();
        let text = marks.text();
        assert_eq!(text.lines().next(), Some("mark line  col file/text"));
        assert_eq!(text.lines().nth(1), Some(" b     12    4 two.run"));
    }

    #[test]
    fn marks_travel_as_lines_and_come_back() {
        let mut marks = Marks::new();
        marks.set('a', Location::new("a.run", 1, 2)).unwrap();
        marks.set('z', Location::new("z.run", 9, 0)).unwrap();
        let lines = marks.to_lines();
        assert_eq!(lines, "a\ta.run\t1\t2\nz\tz.run\t9\t0");
        assert_eq!(Marks::from_lines(&lines), marks);
        assert_eq!(Marks::from_lines("bad line"), Marks::new());
    }

    #[test]
    fn a_mark_key_is_read_with_or_without_a_space() {
        assert_eq!(parse_mark_key("m a"), Some(MarkAction::Set('a')));
        assert_eq!(parse_mark_key("ma"), Some(MarkAction::Set('a')));
        assert_eq!(parse_mark_key("' z"), Some(MarkAction::Jump('z')));
        assert_eq!(parse_mark_key("'z"), Some(MarkAction::Jump('z')));
        assert_eq!(parse_mark_key("m"), None);
        assert_eq!(parse_mark_key("m A"), None);
        assert_eq!(parse_mark_key("x a"), None);
    }

    #[test]
    fn mark_name_reads_the_first_letter() {
        assert_eq!(mark_name("a"), Some('a'));
        assert_eq!(mark_name(" z "), Some('z'));
        assert_eq!(mark_name("A"), None);
        assert_eq!(mark_name(""), None);
    }

    #[test]
    fn pushing_drops_a_duplicate_and_stands_at_the_end() {
        let mut list = JumpList::empty();
        list.push(at("a", 1));
        list.push(at("a", 1));
        assert_eq!(list.len(), 1);
        assert_eq!(list.current(), 1);
        list.push(at("b", 2));
        assert_eq!(list.len(), 2);
        assert_eq!(list.current(), 2);
    }

    #[test]
    fn pushing_after_going_back_drops_the_future() {
        let mut list = JumpList::empty();
        list.push(at("a", 1));
        list.push(at("b", 2));
        list.push(at("c", 3));
        assert_eq!(list.backward(&at("c", 3), 1), Some(&at("b", 2)));
        list.push(at("d", 4));
        let files: Vec<&str> = list.iter().map(|at| at.file.as_str()).collect();
        assert_eq!(files, vec!["a", "d"]);
    }

    #[test]
    fn the_list_keeps_only_the_capacity() {
        let mut list = JumpList::empty();
        for line in 0..JUMP_LIST_CAPACITY + 5 {
            list.push(at("a", line));
        }
        assert_eq!(list.len(), JUMP_LIST_CAPACITY);
        assert_eq!(list.entry(0), Some(&at("a", 5)));
    }

    #[test]
    fn back_and_forward_walk_the_list() {
        let mut jumps = Jumps::new(at("a", 1));
        jumps.record(at("b", 2));
        jumps.record(at("c", 3));
        assert_eq!(jumps.back(1), Some(at("b", 2)));
        assert_eq!(jumps.back(1), Some(at("a", 1)));
        assert_eq!(jumps.back(1), None);
        assert_eq!(jumps.forward(1), Some(at("b", 2)));
        assert_eq!(jumps.forward(1), Some(at("c", 3)));
        assert_eq!(jumps.forward(1), None);
    }

    #[test]
    fn the_first_back_returns_to_where_the_jump_started() {
        let mut jumps = Jumps::new(at("a", 1));
        jumps.record(at("b", 2));
        assert_eq!(jumps.back(1), Some(at("a", 1)));
        assert_eq!(jumps.forward(1), Some(at("b", 2)));
    }

    #[test]
    fn removing_a_file_keeps_the_current_place() {
        let mut list = JumpList::empty();
        list.push(at("a", 1));
        list.push(at("b", 2));
        list.push(at("a", 3));
        list.remove_file("a");
        let files: Vec<&str> = list.iter().map(|at| at.file.as_str()).collect();
        assert_eq!(files, vec!["b"]);
        assert_eq!(list.current(), 1);
    }

    #[test]
    fn the_jumps_text_marks_the_current_entry() {
        let mut list = JumpList::empty();
        list.push(at("a", 1));
        list.push(at("b", 2));
        let text = list.text(&at("b", 2));
        assert_eq!(text.lines().next(), Some(" jump line  col file/text"));
        assert!(text.contains("b"));
        assert!(text.contains("> b:2:0"));
    }

    #[test]
    fn the_jump_list_travels_as_lines_and_comes_back() {
        let mut list = JumpList::empty();
        list.push(at("a", 1));
        list.push(at("b", 2));
        let _ = list.backward(&at("b", 2), 1);
        let lines = list.to_lines();
        assert_eq!(JumpList::from_lines(&lines), list);
        assert_eq!(JumpList::from_lines(""), JumpList::empty());
    }

    #[test]
    fn the_session_state_travels_as_lines_and_comes_back() {
        let mut jumps = Jumps::new(at("a", 1));
        jumps.record(at("b", 2));
        let lines = jumps.to_lines();
        assert_eq!(Jumps::from_lines(&lines), jumps);
        assert_eq!(Jumps::from_lines("").here(), &Location::default());
    }

    #[test]
    fn the_picker_lines_read_back_as_a_place() {
        let mut list = JumpList::empty();
        list.push(Location::new("a.run", 7, 3));
        list.push(Location::new("b.run", 2, 0));
        let lines = list.picker_lines();
        let second = lines.lines().nth(1).unwrap();
        assert_eq!(
            parse_picker_line(second),
            Some(Location::new("b.run", 2, 0))
        );
        assert_eq!(parse_picker_line(""), None);
    }

    #[test]
    fn the_picker_script_is_built_on_the_finder_preview() {
        let script = picker_script(
            std::path::Path::new("/tmp/jumps"),
            std::path::Path::new("/tmp/preview.sh"),
        );
        assert!(script.contains("fzf"));
        assert!(script.contains("--delimiter '\\t'"));
        assert!(script.contains("sh /tmp/preview.sh {1} {2}"));
        assert!(script.contains("cat \"/tmp/jumps\""));
    }
}
