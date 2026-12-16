//! One job: literal names - what a name is, what it is not.
//!
//! A block name is written as a bare lowercase word: no symbol, no quotes, no
//! angle brackets. This file is the one place that decides what counts.

// Provided here: diagnostics/collect asks literal_name what a tag is, so no
// second place decides what a name looks like.

/// name_char says whether a character may appear in a name. Names stay plain
/// lowercase words so they read the same in text, in a message and on a phone
/// keyboard.
pub fn name_char(c: char) -> bool {
    c.is_alphabetic() || c == '-'
}

/// literal_name says whether a string is a well-formed name: non-empty, all
/// name characters, no leading or trailing dash.
pub fn literal_name(s: &str) -> bool {
    !s.is_empty()
        && !s.starts_with('-')
        && !s.ends_with('-')
        && s.chars().all(name_char)
}

/// The parts of a line: trimmed, split on spaces, empty pieces dropped.
fn parts_of(line: &str) -> Vec<&str> {
    line.trim()
        .split(' ')
        .filter(|part| !part.is_empty())
        .collect()
}

/// name_of returns the name a "<name> start" or "<name> end" line carries, or
/// `None` when the line is not a block line at all. It reads the name and
/// nothing else; it does not decide whether the name is registered.
pub fn name_of(line: &str) -> Option<&str> {
    let parts = parts_of(line);
    if parts.len() == 2 && (parts[1] == "start" || parts[1] == "end") {
        Some(parts[0])
    } else {
        None
    }
}

/// start_line says whether a line opens a block. A name on its own, with
/// neither word, is not a block line.
pub fn start_line(line: &str) -> bool {
    name_of(line).is_some_and(|_| parts_of(line).get(1) == Some(&"start"))
}

/// end_line says whether a line closes a block, so a reader can tell the two
/// kinds of block line apart. It answers only for a "<name> end" line, and
/// false for a start line or anything else.
pub fn end_line(line: &str) -> bool {
    name_of(line).is_some_and(|_| parts_of(line).get(1) == Some(&"end"))
}
