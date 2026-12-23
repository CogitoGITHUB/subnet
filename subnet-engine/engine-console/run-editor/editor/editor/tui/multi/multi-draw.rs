//! Drawing helpers for multi-cursor mode.
//!
//! Positions are byte offsets into the raw document text. A line is a
//! half-open byte range `(start, end)` that excludes its terminating newline.

use std::collections::HashMap;

/// A block of the page, as a half-open byte range.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Block {
    pub start: usize,
    pub end: usize,
}

impl Block {
    pub const fn new(start: usize, end: usize) -> Self {
        Self { start, end }
    }

    /// Whether `pos` lies inside the block, including its end.
    pub const fn contains(&self, pos: usize) -> bool {
        self.start <= pos && pos <= self.end
    }
}

/// Source of the blocks that make up the current page.
pub trait PageBlocks {
    fn page_blocks(&self) -> &[Block];
}

impl PageBlocks for [Block] {
    fn page_blocks(&self) -> &[Block] {
        self
    }
}

impl PageBlocks for Vec<Block> {
    fn page_blocks(&self) -> &[Block] {
        self.as_slice()
    }
}

/// One cursor: a position and an optional anchor (selection origin).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Cursor {
    pub pos: usize,
    pub anchor: Option<usize>,
}

/// Cursor state shared by the drawing functions.
#[derive(Clone, Debug, Default)]
pub struct CursorState {
    pub main_anchor: Option<usize>,
    pub extra_cursors: Vec<Cursor>,
}

impl CursorState {
    pub fn new(main_anchor: Option<usize>, extra_cursors: Vec<Cursor>) -> Self {
        Self {
            main_anchor,
            extra_cursors,
        }
    }

    fn cursors(&self, point: usize) -> Vec<Cursor> {
        let mut cursors = Vec::with_capacity(self.extra_cursors.len() + 1);
        cursors.push(Cursor {
            pos: point,
            anchor: self.main_anchor,
        });
        cursors.extend_from_slice(&self.extra_cursors);
        cursors
    }
}

/// The range values of every block touched by a cursor or selection.
pub fn multi_lit<T: Clone, G: PageBlocks + ?Sized>(
    got: &G,
    ranges: &HashMap<usize, T>,
    point: usize,
    state: &CursorState,
) -> Vec<T> {
    let blocks: Vec<&Block> = got
        .page_blocks()
        .iter()
        .filter(|block| ranges.contains_key(&block.start))
        .collect();

    let mut out = Vec::new();
    for cursor in state.cursors(point) {
        match cursor.anchor {
            Some(anchor) if anchor != cursor.pos => {
                let lo = anchor.min(cursor.pos);
                let hi = anchor.max(cursor.pos);
                for block in &blocks {
                    if block.start >= lo && block.end <= hi {
                        if let Some(value) = ranges.get(&block.start) {
                            out.push(value.clone());
                        }
                    }
                }
            }
            _ => {
                if let Some(block) = blockview_inside(&blocks, cursor.pos) {
                    if let Some(value) = ranges.get(&block.start) {
                        out.push(value.clone());
                    }
                }
            }
        }
    }
    out
}

fn blockview_inside<'a>(blocks: &[&'a Block], pos: usize) -> Option<&'a Block> {
    blocks.iter().copied().find(|block| block.contains(pos))
}

fn multi_visible_lines(bs: &[u8], top_line: usize, visible: usize) -> Vec<(usize, usize)> {
    let mut pos = 0;
    let mut line_number = 1;
    while line_number < top_line {
        pos = multi_line_end(bs, pos) + 1;
        line_number += 1;
    }

    let mut lines = Vec::with_capacity(visible);
    let mut ls = pos;
    let mut taken = 0;
    while taken < visible && ls <= bs.len() {
        let le = multi_line_end(bs, ls);
        lines.push((ls, le));
        ls = le + 1;
        taken += 1;
    }
    lines
}

fn multi_seg(
    bs: &[u8],
    ls: usize,
    a: usize,
    b: usize,
    eol: bool,
    row: usize,
    left: usize,
    width: usize,
) -> String {
    let a = a.min(bs.len());
    let b = b.min(bs.len()).max(a);

    let col = bs[ls.min(a)..a]
        .iter()
        .filter(|&&byte| !multi_cont(byte))
        .count();

    let mut txt = bytes_to_string_utf8(&bs[a..b], '?');
    if eol {
        txt.push(' ');
    }

    if width <= col || txt.is_empty() {
        return String::new();
    }

    let room = width - col;
    let shown = truncate_chars(&txt, room);
    format!(
        "\u{1b}[{};{}H\u{1b}[7m{}\u{1b}[0m",
        row,
        left + col + 1,
        shown
    )
}

/// Renders the visible lines of `raw` with selections and cursor marks.
#[allow(clippy::too_many_arguments)]
pub fn multi_text_overlay(
    raw: &str,
    top: usize,
    visible: usize,
    offset: usize,
    left: usize,
    width: usize,
    layer: &str,
    point: usize,
    state: &CursorState,
) -> String {
    let bs = raw.as_bytes();
    let n = bs.len();
    let line_count = 1 + bs.iter().filter(|&&byte| byte == b'\n').count();
    let top_line = top.max(1).min(line_count);
    let lines = multi_visible_lines(bs, top_line, visible);

    let mut cursors = Vec::new();
    if layer != "write" {
        cursors.push(Cursor {
            pos: point,
            anchor: state.main_anchor,
        });
    }
    cursors.extend_from_slice(&state.extra_cursors);

    let intervals: Vec<(usize, usize)> = cursors
        .iter()
        .filter_map(|cursor| match cursor.anchor {
            Some(anchor) if anchor != cursor.pos => {
                Some((anchor.min(cursor.pos), anchor.max(cursor.pos)))
            }
            _ => None,
        })
        .collect();
    let marks: Vec<usize> = cursors.iter().map(|cursor| cursor.pos).collect();

    let mut out = String::new();
    for (index, &(ls, le)) in lines.iter().enumerate() {
        let row = offset + index + 1;

        for &(lo, hi) in &intervals {
            let a = lo.max(ls);
            let b = hi.min(le);
            let eol = lo <= le && hi > le && le < n;
            if a < b || eol {
                out.push_str(&multi_seg(bs, ls, a, a.max(b), eol, row, left, width));
            }
        }

        for &p in &marks {
            if p >= ls && p < le {
                out.push_str(&multi_seg(bs, ls, p, multi_right(bs, p), false, row, left, width));
            } else if p == le {
                out.push_str(&multi_seg(bs, ls, le, le, true, row, left, width));
            }
        }
    }
    out
}

fn multi_line_end(bs: &[u8], start: usize) -> usize {
    let mut end = start;
    while end < bs.len() && bs[end] != b'\n' {
        end += 1;
    }
    end
}

fn multi_cont(byte: u8) -> bool {
    byte & 0xC0 == 0x80
}

fn multi_right(bs: &[u8], p: usize) -> usize {
    if p >= bs.len() {
        return p;
    }
    let mut end = p + 1;
    while end < bs.len() && multi_cont(bs[end]) {
        end += 1;
    }
    end
}

fn bytes_to_string_utf8(bs: &[u8], replacement: char) -> String {
    let mut out = String::with_capacity(bs.len());
    let mut rest = bs;
    loop {
        match std::str::from_utf8(rest) {
            Ok(valid) => {
                out.push_str(valid);
                break;
            }
            Err(error) => {
                let valid = error.valid_up_to();
                out.push_str(
                    std::str::from_utf8(&rest[..valid]).expect("valid UTF-8 prefix reported"),
                );
                out.push(replacement);
                match error.error_len() {
                    Some(invalid) => rest = &rest[valid + invalid..],
                    None => break,
                }
            }
        }
    }
    out
}

fn truncate_chars(text: &str, max: usize) -> &str {
    match text.char_indices().nth(max) {
        Some((index, _)) => &text[..index],
        None => text,
    }
}
