//! One job: the notes shown over the frame, their expiry and their lines.
//!
//! A note is a level ("error", "warn" or anything else), its text and the
//! millisecond it expires. The last three notes stay, one per text, and the
//! same text moves to the end instead of being shown twice. An overlay draws
//! the live notes in a small box against the right edge, below the row it is
//! given, and gives up when the frame has no room left.
//!
//! Levels set how long a note lives: an error 5 seconds, a warning 3, any
//! other 2. The text is wrapped and boxed the way Racket's string-length
//! counts it: characters, not bytes.

use std::sync::{Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::box_shared;

/// How many notes are kept at once.
const MAX_NOTES: usize = 3;

/// The widest overlay, however wide the frame is.
const MAX_WIDTH: usize = 40;

/// The narrowest overlay worth drawing; below this the box is unreadable.
const MIN_WIDTH: usize = 12;

/// One note: its level, its text and the millisecond it expires.
#[derive(Clone, Debug, PartialEq)]
pub struct Note {
    pub level: String,
    pub text: String,
    pub expiry: f64,
}

/// How long a note of this level lives, in seconds.
pub fn level_seconds(level: &str) -> u64 {
    match level {
        "error" => 5,
        "warn" => 3,
        _ => 2,
    }
}

/// The last `n` items, the whole list when it is shorter.
fn keep_last<T: Clone>(items: &[T], n: usize) -> Vec<T> {
    if items.len() > n {
        items[items.len() - n..].to_vec()
    } else {
        items.to_vec()
    }
}

/// The number of characters in the text: Racket's string-length.
fn char_len(text: &str) -> usize {
    text.chars().count()
}

/// The first `n` characters of the text: Racket's (substring text 0 n).
fn take_chars(text: &str, n: usize) -> String {
    text.chars().take(n).collect()
}

/// The words of the text: Racket's (string-split text " ") drops the spaces
/// at either end but keeps the empty words between two words.
fn words_of(text: &str) -> Vec<&str> {
    let trimmed = text.trim_matches(' ');
    if trimmed.is_empty() {
        Vec::new()
    } else {
        trimmed.split(' ').collect()
    }
}

/// The text broken into lines of at most `n` characters, a word longer than
/// that cut: the Racket loop this came from fills a line word by word and
/// flushes it when the next word would overflow.
pub fn wrap(text: &str, n: usize) -> Vec<String> {
    let words = words_of(text);
    let mut line = String::new();
    let mut out = Vec::new();
    let mut at = 0;
    while at < words.len() {
        let word = words[at];
        let tried = if line.is_empty() {
            word.to_string()
        } else {
            format!("{} {}", line, word)
        };
        if char_len(&tried) > n && !line.is_empty() {
            out.push(std::mem::take(&mut line));
            // The same word is tried again on the now empty line.
            continue;
        }
        line = if char_len(&tried) > n {
            take_chars(&tried, n)
        } else {
            tried
        };
        at += 1;
    }
    if !line.is_empty() {
        out.push(line);
    }
    out
}

/// The rows of one note's box: the named edge, the wrapped body and the rule.
pub fn note_rows(note: &Note, width: usize) -> Vec<String> {
    let mut rows = Vec::new();
    rows.push(box_shared::edge_line("╭", "╮", &note.level, "", width));
    for line in wrap(&note.text, width.saturating_sub(4)) {
        rows.push(box_shared::body_line(&line, width));
    }
    rows.push(box_shared::rule_line("╰", "╯", width));
    rows
}

/// Every row in the colour and turned off again at its end.
pub fn paint(rows: &[String], color: &str) -> Vec<String> {
    rows.iter()
        .map(|row| format!("{}{}\u{1b}[0m", color, row))
        .collect()
}

/// The cursor escape in front of each line, one row below the last.
fn draw_at(lines: &[String], row: usize, col: usize) -> String {
    let mut out = String::new();
    for (i, line) in lines.iter().enumerate() {
        out.push_str(&format!("\u{1b}[{};{}H{}", row + i, col, line));
    }
    out
}

/// The overlay text: the notes' boxes against the right edge, from `row`
/// down, stopping before the frame's last row. `color_of` gives a level its
/// colour, so the shaping can be tested without the style file.
pub fn overlay_with(
    notes: &[Note],
    width: usize,
    height: usize,
    row: usize,
    color_of: impl Fn(&str) -> String,
) -> String {
    let w = width.saturating_sub(2).min(MAX_WIDTH);
    if notes.is_empty() || w < MIN_WIDTH {
        return String::new();
    }
    let col = (width as isize - w as isize + 1).max(1) as usize;
    let mut out = String::new();
    let mut r = row;
    for note in notes {
        let rows = paint(&note_rows(note, w), &color_of(&note.level));
        if r + rows.len() > height.saturating_sub(1) {
            break;
        }
        out.push_str(&draw_at(&rows, r, col));
        r += rows.len();
    }
    out
}

/// The notes of one process, in the order they were shown.
#[derive(Default)]
pub struct Notes {
    items: Vec<Note>,
}

impl Notes {
    pub fn new() -> Self {
        Notes { items: Vec::new() }
    }

    /// Show a note, moving the same text to the end, and answer its seconds.
    pub fn add(&mut self, level: &str, text: &str, now_ms: f64) -> u64 {
        let secs = level_seconds(level);
        let expiry = now_ms + (secs as f64) * 1000.0;
        self.items.retain(|note| note.text != text);
        self.items.push(Note {
            level: level.to_string(),
            text: text.to_string(),
            expiry,
        });
        self.items = keep_last(&self.items, MAX_NOTES);
        secs
    }

    /// Drop the notes whose time is up.
    pub fn expire(&mut self, now_ms: f64) {
        self.items.retain(|note| note.expiry > now_ms);
    }

    /// The notes still alive at that millisecond.
    pub fn live(&self, now_ms: f64) -> Vec<Note> {
        self.items
            .iter()
            .filter(|note| note.expiry > now_ms)
            .cloned()
            .collect()
    }

    pub fn items(&self) -> &[Note] {
        &self.items
    }
}

fn shared() -> &'static Mutex<Notes> {
    static NOTES: OnceLock<Mutex<Notes>> = OnceLock::new();
    NOTES.get_or_init(|| Mutex::new(Notes::new()))
}

fn with<R>(ask: impl FnOnce(&mut Notes) -> R) -> R {
    ask(&mut shared().lock().unwrap_or_else(|poison| poison.into_inner()))
}

/// The clock the notes expire on, in milliseconds: Racket's current-inexact-milliseconds.
pub fn now_ms() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|span| span.as_secs_f64() * 1000.0)
        .unwrap_or(0.0)
}

/// Show a note in the shared list and answer how long it lives.
pub fn add(level: &str, text: &str) -> u64 {
    with(|notes| notes.add(level, text, now_ms()))
}

/// Drop the expired notes of the shared list.
pub fn expire() {
    with(|notes| notes.expire(now_ms()))
}

/// The overlay of the live notes, coloured by the style roles.
pub fn overlay(width: usize, height: usize, row: usize) -> String {
    let live = with(|notes| notes.live(now_ms()));
    overlay_with(&live, width, height, row, |level| {
        if level == "error" {
            crate::style::sgr("error")
        } else {
            crate::style::sgr("text")
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn note(level: &str, text: &str, expiry: f64) -> Note {
        Note {
            level: level.to_string(),
            text: text.to_string(),
            expiry,
        }
    }

    #[test]
    fn each_level_sets_its_seconds() {
        assert_eq!(level_seconds("error"), 5);
        assert_eq!(level_seconds("warn"), 3);
        assert_eq!(level_seconds("text"), 2);
        assert_eq!(level_seconds(""), 2);
    }

    #[test]
    fn the_last_items_are_kept() {
        assert_eq!(keep_last(&[1, 2, 3, 4], 3), vec![2, 3, 4]);
        assert_eq!(keep_last(&[1, 2], 3), vec![1, 2]);
        assert_eq!(keep_last(&[1, 2, 3], 0), Vec::<i32>::new());
        assert_eq!(keep_last(&[1, 2, 3], 3), vec![1, 2, 3]);
    }

    #[test]
    fn text_wraps_the_way_racket_does() {
        assert_eq!(wrap("", 5), Vec::<String>::new());
        assert_eq!(wrap(" ", 5), Vec::<String>::new());
        assert_eq!(wrap("a  b", 5), vec!["a  b"]);
        assert_eq!(wrap(" a ", 5), vec!["a"]);
        assert_eq!(wrap("hello world", 5), vec!["hello", "world"]);
        assert_eq!(wrap("abcdefgh", 5), vec!["abcde"]);
        assert_eq!(wrap("aa bb cc dd", 5), vec!["aa bb", "cc dd"]);
        // A word cut on an empty line leaves the cut line to grow with the next words.
        assert_eq!(wrap("abcdefgh ij", 5), vec!["abcde", "ij"]);
    }

    #[test]
    fn a_note_expires_from_the_clock_it_was_added() {
        let mut notes = Notes::new();
        assert_eq!(notes.add("warn", "saved", 1000.0), 3);
        assert_eq!(notes.items()[0].expiry, 4000.0);
        assert_eq!(notes.live(3999.0).len(), 1);
        assert_eq!(notes.live(4000.0).len(), 0);
        notes.expire(4000.0);
        assert!(notes.items().is_empty());
    }

    #[test]
    fn the_same_text_moves_to_the_end_and_three_stay() {
        let mut notes = Notes::new();
        notes.add("text", "a", 0.0);
        notes.add("text", "b", 0.0);
        notes.add("text", "c", 0.0);
        notes.add("text", "a", 0.0);
        let texts: Vec<&str> = notes.items().iter().map(|n| n.text.as_str()).collect();
        assert_eq!(texts, vec!["b", "c", "a"]);
        notes.add("text", "d", 0.0);
        let texts: Vec<&str> = notes.items().iter().map(|n| n.text.as_str()).collect();
        assert_eq!(texts, vec!["c", "a", "d"]);
    }

    #[test]
    fn a_note_is_a_box_of_its_level_and_wrapped_text() {
        let rows = note_rows(&note("warn", "hi", 0.0), 12);
        assert_eq!(rows.len(), 3);
        assert_eq!(rows[0], "╭─┤ warn ├─╮");
        assert_eq!(rows[1], "│ hi       │");
        assert_eq!(rows[2], "╰──────────╯");
        // A long text adds body rows, all the same width.
        let rows = note_rows(&note("error", "one two three", 0.0), 12);
        assert!(rows.len() > 3);
        assert!(rows.iter().all(|row| char_len(row) == 12));
    }

    #[test]
    fn every_row_takes_the_colour_and_a_reset() {
        let rows = vec!["a".to_string(), "b".to_string()];
        assert_eq!(
            paint(&rows, "\u{1b}[31m"),
            vec!["\u{1b}[31ma\u{1b}[0m", "\u{1b}[31mb\u{1b}[0m"]
        );
    }

    #[test]
    fn an_overlay_places_the_notes_at_the_right() {
        let one = note("warn", "hi", 100.0);
        let text = overlay_with(&[one], 20, 10, 1, |_| String::new());
        let rows = note_rows(&note("warn", "hi", 100.0), 18);
        let expected = format!(
            "\u{1b}[1;3H{}\u{1b}[0m\u{1b}[2;3H{}\u{1b}[0m\u{1b}[3;3H{}\u{1b}[0m",
            rows[0], rows[1], rows[2]
        );
        assert_eq!(text, expected);
    }

    #[test]
    fn an_overlay_needs_room_and_a_note() {
        assert_eq!(overlay_with(&[], 20, 10, 1, |_| String::new()), "");
        let one = note("text", "hi", 100.0);
        // width 13 leaves 11, too narrow for a box.
        assert_eq!(
            overlay_with(&[one.clone()], 13, 10, 1, |_| String::new()),
            ""
        );
        // height 3 leaves two rows, not enough for the three of one box.
        assert_eq!(
            overlay_with(&[one.clone()], 20, 3, 1, |_| String::new()),
            ""
        );
        // The first box fits in height 5, the second does not: three rows, one reset each.
        let text = overlay_with(&[one.clone(), one], 20, 5, 1, |_| String::new());
        assert_eq!(text.matches("\u{1b}[0m").count(), 3);
    }

    #[test]
    fn the_colour_of_a_level_is_the_one_it_is_given() {
        let one = note("error", "hi", 100.0);
        let text = overlay_with(&[one], 20, 10, 1, |level| {
            if level == "error" {
                "<e>".to_string()
            } else {
                "<t>".to_string()
            }
        });
        assert!(text.contains("<e>"));
        assert!(!text.contains("<t>"));
    }
}
