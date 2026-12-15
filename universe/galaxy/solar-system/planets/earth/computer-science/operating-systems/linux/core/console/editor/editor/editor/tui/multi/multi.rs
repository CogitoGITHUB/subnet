//! Rust translation of `tui/multi/multi.rkt`.
//!
//! The cursor and multi-cursor logic is translated directly. Racket bridge
//! structs, boxes and procedures are represented by the traits and
//! thread-local cells below, so this file does not depend on the rest of the
//! editor.

use std::cell::RefCell;
use std::collections::HashMap;

pub type Outcome = (bool, &'static str);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cursor {
    pub head: usize,
    pub anchor: Option<usize>,
    pub main: bool,
}

// stays in Racket: blockview is a Racket struct; Block keeps only the extent multi.rkt reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Block {
    pub start: usize,
    pub end: usize,
}

/// Text motion supplied by `text-motion.rkt`.
pub trait Motion {
    fn multi_down(&self, bytes: &[u8], pos: usize) -> usize;
    fn multi_up(&self, bytes: &[u8], pos: usize) -> usize;
    fn multi_left(&self, bytes: &[u8], pos: usize) -> usize;
    fn multi_right(&self, bytes: &[u8], pos: usize) -> usize;
    fn multi_word_fwd(&self, bytes: &[u8], pos: usize) -> usize;
    fn multi_word_back(&self, bytes: &[u8], pos: usize) -> usize;
    fn multi_word_at(&self, bytes: &[u8], pos: usize) -> (usize, usize);
}

/// Notes and status messages supplied by `multi-notes.rkt`.
pub trait Notes {
    fn multi_note_no_line(&mut self);
    fn multi_note_cursors(&mut self, total: usize);
    fn multi_note_no_block(&mut self);
    fn multi_note_no_word(&mut self);
    fn multi_note_no_more_matches(&mut self);
    fn multi_note_only_main(&mut self);
    fn multi_note_cleared(&mut self);
    fn multi_note_cursor_help(&mut self);
    fn multi_note_select_help(&mut self);
}

// stays in Racket: Session is a Racket struct from the bridge; this trait is its nearest Rust shape.
pub trait Session: Motion + Notes {
    fn text(&self) -> &str;
    fn file(&self) -> Option<&str>;
    fn point(&self) -> usize;
    fn move_to(&mut self, pos: usize);
    fn set_layer(&mut self, layer: &str);
    fn ask(&mut self, request: &str, args: HashMap<&'static str, String>);

    /// The drawn, kind-matching block views of the current page.
    ///
    /// In Racket this is
    /// `(filter blockview-kind-match? (blockview-drawn (page-blocks (page-of ...))))`.
    fn blocks(&self) -> Option<Vec<Block>>;
}

#[derive(Clone, Copy, Debug)]
pub enum MotionKind {
    Left,
    Right,
    Up,
    Down,
    WordFwd,
    WordBack,
}

fn move_by(session: &dyn Session, motion: MotionKind, bytes: &[u8], pos: usize) -> usize {
    match motion {
        MotionKind::Left => session.multi_left(bytes, pos),
        MotionKind::Right => session.multi_right(bytes, pos),
        MotionKind::Up => session.multi_up(bytes, pos),
        MotionKind::Down => session.multi_down(bytes, pos),
        MotionKind::WordFwd => session.multi_word_fwd(bytes, pos),
        MotionKind::WordBack => session.multi_word_back(bytes, pos),
    }
}

pub type Command = fn(&mut dyn Session) -> Outcome;
pub type Orig = fn(&mut dyn Session, &[String]);
pub type EditHook = fn(&str, Orig, &mut dyn Session, &[String]) -> Outcome;

// stays in Racket: the draw hooks are Racket procedures stored in boxes.
pub type DrawHook = Box<dyn FnMut(&mut dyn Session)>;

thread_local! {
    // stays in Racket: these boxes are mutable global editor state; thread-local RefCells are the nearest Rust type.
    static MULTI_FILE: RefCell<Option<String>> = const { RefCell::new(None) };
    static MAIN_ANCHOR: RefCell<Option<usize>> = const { RefCell::new(None) };
    static EXTRA_CURSORS: RefCell<Vec<(usize, Option<usize>)>> = const { RefCell::new(Vec::new()) };
    static MULTI_RAW_VIEW: RefCell<bool> = const { RefCell::new(false) };
    static MULTI_EDIT_HOOK: RefCell<Option<EditHook>> = const { RefCell::new(None) };
    static MULTI_LIT_HOOK: RefCell<Option<DrawHook>> = RefCell::new(None);
    static MULTI_TEXT_HOOK: RefCell<Option<DrawHook>> = RefCell::new(None);
    // stays in Racket: multi-table is a Racket hash table of procedures.
    static MULTI_TABLE: RefCell<HashMap<&'static str, Command>> = RefCell::new(HashMap::new());
}

fn main_anchor() -> Option<usize> {
    MAIN_ANCHOR.with(|a| *a.borrow())
}

fn set_main_anchor(anchor: Option<usize>) {
    MAIN_ANCHOR.with(|a| *a.borrow_mut() = anchor);
}

fn extra_cursors() -> Vec<(usize, Option<usize>)> {
    EXTRA_CURSORS.with(|e| e.borrow().clone())
}

fn set_extra_cursors(cursors: Vec<(usize, Option<usize>)>) {
    EXTRA_CURSORS.with(|e| *e.borrow_mut() = cursors);
}

fn set_raw_view(value: bool) {
    MULTI_RAW_VIEW.with(|r| *r.borrow_mut() = value);
}

fn multi_clear_boxes() {
    set_main_anchor(None);
    set_extra_cursors(Vec::new());
    set_raw_view(false);
}

pub fn multi_bytes(session: &dyn Session) -> Vec<u8> {
    session.text().as_bytes().to_vec()
}

pub fn multi_begin(session: &mut dyn Session) {
    let file = session.file().map(str::to_owned);
    let same = MULTI_FILE.with(|f| f.borrow().as_deref() == file.as_deref());
    if !same {
        multi_clear_boxes();
    }
    MULTI_FILE.with(|f| *f.borrow_mut() = file);
}

pub fn multi_cursors(session: &dyn Session) -> Vec<Cursor> {
    let mut cursors = Vec::with_capacity(1 + extra_cursors().len());
    cursors.push(Cursor {
        head: session.point(),
        anchor: main_anchor(),
        main: true,
    });
    EXTRA_CURSORS.with(|e| {
        cursors.extend(e.borrow().iter().map(|&(head, anchor)| Cursor {
            head,
            anchor,
            main: false,
        }));
    });
    cursors
}

pub fn multi_total() -> usize {
    1 + extra_cursors().len()
}

pub fn multi_store(session: &mut dyn Session, mut cursors: Vec<Cursor>) {
    cursors.sort_by_key(|c| c.head);

    let mut unique: Vec<Cursor> = Vec::with_capacity(cursors.len());
    for cursor in cursors {
        if let Some(last) = unique.last_mut() {
            if last.head == cursor.head {
                if cursor.main {
                    *last = cursor;
                }
                continue;
            }
        }
        unique.push(cursor);
    }

    if unique.is_empty() {
        return;
    }

    let main_index = unique.iter().position(|c| c.main).unwrap_or(0);
    let main = unique[main_index];
    session.move_to(main.head);
    set_main_anchor(main.anchor);

    let extras = unique
        .iter()
        .enumerate()
        .filter(|(i, _)| *i != main_index)
        .map(|(_, c)| (c.head, c.anchor))
        .collect();
    set_extra_cursors(extras);

    let file = session.file().map(str::to_owned);
    MULTI_FILE.with(|f| *f.borrow_mut() = file);
}

pub fn multi_blocks(session: &dyn Session) -> Option<Vec<Block>> {
    session.blocks().map(|mut blocks| {
        blocks.sort_by_key(|b| b.start);
        blocks
    })
}

pub fn multi_add_line(session: &mut dyn Session, step: isize) -> Outcome {
    multi_begin(session);
    let bytes = multi_bytes(session);
    let cursors = multi_cursors(session);
    let edge = if step > 0 {
        cursors
            .iter()
            .map(|c| c.head)
            .max()
            .expect("multi cursors always contains the main cursor")
    } else {
        cursors
            .iter()
            .map(|c| c.head)
            .min()
            .expect("multi cursors always contains the main cursor")
    };

    let new = if step > 0 {
        session.multi_down(&bytes, edge)
    } else {
        session.multi_up(&bytes, edge)
    };

    if new == edge {
        session.multi_note_no_line();
        (true, "none")
    } else {
        let mut next = Vec::with_capacity(cursors.len() + 1);
        next.push(Cursor {
            head: new,
            anchor: None,
            main: false,
        });
        next.extend(cursors);
        multi_store(session, next);
        session.multi_note_cursors(multi_total());
        (true, "added")
    }
}

pub fn multi_add_block(session: &mut dyn Session, forward: bool) -> Outcome {
    multi_begin(session);
    match multi_blocks(session) {
        None => multi_add_line(session, if forward { 1 } else { -1 }),
        Some(blocks) => {
            let cursors = multi_cursors(session);
            let target = if forward {
                let edge = cursors.iter().map(|c| c.head).max().unwrap_or(0);
                blocks.iter().find(|b| b.start > edge).copied()
            } else {
                let edge = cursors.iter().map(|c| c.head).min().unwrap_or(0);
                blocks.iter().rev().find(|b| b.start < edge).copied()
            };

            match target {
                Some(block) => {
                    let mut next = Vec::with_capacity(cursors.len() + 1);
                    next.push(Cursor {
                        head: block.start,
                        anchor: None,
                        main: false,
                    });
                    next.extend(cursors);
                    multi_store(session, next);
                    session.multi_note_cursors(multi_total());
                    (true, "added")
                }
                None => {
                    session.multi_note_no_block();
                    (true, "none")
                }
            }
        }
    }
}

pub fn multi_needle(session: &mut dyn Session, bytes: &[u8]) -> Option<Vec<u8>> {
    let len = bytes.len();
    let head = session.point().min(len);
    let anchor = main_anchor().map(|a| a.min(len));

    if let Some(anchor) = anchor {
        if anchor != head {
            return Some(bytes[anchor.min(head)..anchor.max(head)].to_vec());
        }
    }

    let (start, end) = session.multi_word_at(bytes, head);
    if start < end {
        set_main_anchor(Some(start));
        session.move_to(end);
        Some(bytes[start..end].to_vec())
    } else {
        None
    }
}

pub fn multi_add_match(session: &mut dyn Session) -> Outcome {
    multi_begin(session);
    let bytes = multi_bytes(session);
    let needle = match multi_needle(session, &bytes) {
        Some(needle) => needle,
        None => {
            session.multi_note_no_word();
            return (true, "none");
        }
    };

    let cursors = multi_cursors(session);
    let from = cursors
        .iter()
        .map(|c| c.head.max(c.anchor.unwrap_or(0)))
        .max()
        .unwrap_or(0)
        .min(bytes.len());

    match find_subslice(&bytes, &needle, from) {
        Some((start, end)) => {
            let mut next = Vec::with_capacity(cursors.len() + 1);
            next.push(Cursor {
                head: end,
                anchor: Some(start),
                main: false,
            });
            next.extend(cursors);
            multi_store(session, next);
            session.multi_note_cursors(multi_total());
            (true, "added")
        }
        None => {
            session.multi_note_no_more_matches();
            (true, "none")
        }
    }
}

pub fn multi_add_all(session: &mut dyn Session) -> Outcome {
    multi_begin(session);
    let bytes = multi_bytes(session);
    let needle = match multi_needle(session, &bytes) {
        Some(needle) => needle,
        None => {
            session.multi_note_no_word();
            return (true, "none");
        }
    };

    let matches = find_all(&bytes, &needle);
    let cursors = multi_cursors(session);
    let have: Vec<usize> = cursors.iter().map(|c| c.head).collect();
    let added: Vec<Cursor> = matches
        .into_iter()
        .filter(|(_, end)| !have.contains(end))
        .map(|(start, end)| Cursor {
            head: end,
            anchor: Some(start),
            main: false,
        })
        .collect();

    let mut next = cursors;
    next.extend(added);
    multi_store(session, next);
    session.multi_note_cursors(multi_total());
    (true, "added")
}

pub fn multi_drop(session: &mut dyn Session) -> Outcome {
    let mut extras = extra_cursors();
    if extras.is_empty() {
        session.multi_note_only_main();
        (true, "none")
    } else {
        extras.pop();
        set_extra_cursors(extras);
        session.multi_note_cursors(multi_total());
        (true, "dropped")
    }
}

pub fn multi_clear(session: &mut dyn Session) -> Outcome {
    multi_clear_boxes();
    session.multi_note_cleared();
    (true, "cleared")
}

pub fn multi_cursor_mode(session: &mut dyn Session) -> Outcome {
    multi_begin(session);
    session.set_layer("cursor");
    session.multi_note_cursor_help();
    (true, "layer: cursor")
}

pub fn multi_cursor_leave(session: &mut dyn Session) -> Outcome {
    session.set_layer("visual");
    (true, "layer: visual")
}

pub fn multi_select_mode(session: &mut dyn Session) -> Outcome {
    multi_begin(session);
    let cursors = multi_cursors(session)
        .into_iter()
        .map(|c| Cursor {
            head: c.head,
            anchor: Some(c.anchor.unwrap_or(c.head)),
            main: c.main,
        })
        .collect();
    multi_store(session, cursors);
    set_raw_view(false);
    session.set_layer("select");
    session.multi_note_select_help();
    (true, "layer: select")
}

pub fn multi_extend(session: &mut dyn Session, motion: MotionKind) -> Outcome {
    multi_begin(session);
    let bytes = multi_bytes(session);
    let cursors = multi_cursors(session)
        .into_iter()
        .map(|c| Cursor {
            head: move_by(session, motion, &bytes, c.head),
            anchor: Some(c.anchor.unwrap_or(c.head)),
            main: c.main,
        })
        .collect();
    multi_store(session, cursors);
    set_raw_view(true);
    (true, "selected")
}

fn blockview_inside(blocks: &[Block], pos: usize) -> Option<Block> {
    blocks
        .iter()
        .copied()
        .find(|block| block.start <= pos && pos < block.end)
}

pub fn multi_block_cursor(blocks: &[Block], len: usize, cursor: Cursor, forward: bool) -> Cursor {
    let head = cursor.head;
    let anchor = cursor.anchor;
    let main = cursor.main;
    let lo = anchor.map_or(head, |a| a.min(head));
    let hi = anchor.map_or(head, |a| a.max(head));
    let selected = anchor.is_some_and(|a| a != head);

    if !selected {
        let block = blockview_inside(blocks, head).or_else(|| {
            if forward {
                blocks.iter().find(|b| b.start >= head).copied()
            } else {
                blocks.iter().rev().find(|b| b.end <= head).copied()
            }
        });

        match block {
            Some(block) => {
                let start = block.start;
                let end = len.min(block.end);
                if forward {
                    Cursor {
                        head: end,
                        anchor: Some(start),
                        main,
                    }
                } else {
                    Cursor {
                        head: start,
                        anchor: Some(end),
                        main,
                    }
                }
            }
            None => cursor,
        }
    } else if forward {
        blocks
            .iter()
            .find(|b| b.start >= hi)
            .copied()
            .map_or(cursor, |block| Cursor {
                head: len.min(block.end),
                anchor: Some(lo),
                main,
            })
    } else {
        blocks
            .iter()
            .rev()
            .find(|b| b.end <= lo)
            .copied()
            .map_or(cursor, |block| Cursor {
                head: block.start,
                anchor: Some(hi),
                main,
            })
    }
}

pub fn multi_block_step(session: &mut dyn Session, forward: bool) -> Outcome {
    multi_begin(session);
    match multi_blocks(session) {
        None => multi_extend(
            session,
            if forward {
                MotionKind::Down
            } else {
                MotionKind::Up
            },
        ),
        Some(blocks) => {
            let len = multi_bytes(session).len();
            let cursors = multi_cursors(session)
                .into_iter()
                .map(|c| multi_block_cursor(&blocks, len, c, forward))
                .collect();
            multi_store(session, cursors);
            set_raw_view(false);
            (true, "selected")
        }
    }
}

pub fn multi_cancel(session: &mut dyn Session) -> Outcome {
    set_main_anchor(None);
    let extras = extra_cursors()
        .into_iter()
        .map(|(head, _)| (head, None))
        .collect();
    set_extra_cursors(extras);
    set_raw_view(false);
    session.set_layer("visual");
    (true, "selection dropped")
}

fn multi_cut_range(session: &mut dyn Session, lo: usize, hi: usize) {
    if hi > lo {
        let mut args = HashMap::new();
        args.insert("at", lo.to_string());
        args.insert("count", (hi - lo).to_string());
        session.ask("delete-at", args);
    }
}

pub fn multi_edit_text(
    name: &str,
    orig: Orig,
    session: &mut dyn Session,
    words: &[String],
) -> Outcome {
    let mut cursors = multi_cursors(session);
    cursors.sort_by(|a, b| b.head.cmp(&a.head));

    let mut results = Vec::with_capacity(cursors.len());
    for cursor in cursors {
        let head = cursor.head;
        let anchor = cursor.anchor;
        let selected = anchor.is_some_and(|a| a != head);
        let lo = if selected {
            anchor.expect("selected cursor has an anchor").min(head)
        } else {
            head
        };
        let hi = if selected {
            anchor.expect("selected cursor has an anchor").max(head)
        } else {
            head
        };

        if selected {
            multi_cut_range(session, lo, hi);
        }
        session.move_to(lo);
        if !(selected && name == "delete") {
            orig(session, words);
        }
        let point = session.point();
        results.push((point, point as isize - hi as isize, cursor.main));
    }

    let mut out = Vec::with_capacity(results.len());
    let mut shift = 0isize;
    for (point, delta, main) in results.into_iter().rev() {
        let position = usize::try_from(point as isize + shift)
            .expect("edited cursor position must be non-negative");
        shift += delta;
        out.push(Cursor {
            head: position,
            anchor: None,
            main,
        });
    }

    multi_store(session, out);
    (true, "edited")
}

pub fn multi_move_all(name: &str, session: &mut dyn Session) -> Outcome {
    let bytes = multi_bytes(session);
    let motion = match name {
        "move-left" => MotionKind::Left,
        "move-right" => MotionKind::Right,
        "move-up" => MotionKind::Up,
        _ => MotionKind::Down,
    };

    let cursors = multi_cursors(session);
    let heads: Vec<usize> = cursors
        .iter()
        .map(|c| move_by(session, motion, &bytes, c.head))
        .collect();
    let next = cursors
        .into_iter()
        .zip(heads)
        .map(|(c, head)| Cursor {
            head,
            anchor: c.anchor,
            main: c.main,
        })
        .collect();
    multi_store(session, next);
    (true, "moved")
}

pub fn multi_edit(name: &str, orig: Orig, session: &mut dyn Session, words: &[String]) -> Outcome {
    if matches!(name, "type" | "delete") {
        multi_edit_text(name, orig, session, words)
    } else {
        multi_move_all(name, session)
    }
}

pub fn multi_reg(name: &'static str, command: Command) {
    MULTI_TABLE.with(|table| {
        table.borrow_mut().insert(name, command);
    });
}

fn find_subslice(haystack: &[u8], needle: &[u8], from: usize) -> Option<(usize, usize)> {
    if from > haystack.len() {
        return None;
    }
    if needle.is_empty() {
        return Some((from, from));
    }
    haystack[from..]
        .windows(needle.len())
        .position(|window| window == needle)
        .map(|offset| {
            let start = from + offset;
            (start, start + needle.len())
        })
}

fn find_all(haystack: &[u8], needle: &[u8]) -> Vec<(usize, usize)> {
    let mut matches = Vec::new();
    let mut from = 0;
    while from <= haystack.len() {
        match find_subslice(haystack, needle, from) {
            Some((start, end)) => {
                matches.push((start, end));
                from = if end > start { end } else { start + 1 };
            }
            None => break,
        }
    }
    matches
}

/// Registers the commands that `multi.rkt` installs at the bottom of the file.
/// Call this once when the command table is initialised.
pub fn install_multi_commands() {
    multi_reg("cursor-mode", multi_cursor_mode);
    multi_reg("cur-leave", multi_cursor_leave);
    multi_reg("cur-below", |s| multi_add_line(s, 1));
    multi_reg("cur-above", |s| multi_add_line(s, -1));
    multi_reg("cur-next-block", |s| multi_add_block(s, true));
    multi_reg("cur-prev-block", |s| multi_add_block(s, false));
    multi_reg("cur-next-match", multi_add_match);
    multi_reg("cur-all-matches", multi_add_all);
    multi_reg("cur-drop", multi_drop);
    multi_reg("cur-clear", multi_clear);
    multi_reg("select-mode", multi_select_mode);
    multi_reg("sel-left", |s| multi_extend(s, MotionKind::Left));
    multi_reg("sel-right", |s| multi_extend(s, MotionKind::Right));
    multi_reg("sel-up", |s| multi_extend(s, MotionKind::Up));
    multi_reg("sel-down", |s| multi_extend(s, MotionKind::Down));
    multi_reg("sel-word", |s| multi_extend(s, MotionKind::WordFwd));
    multi_reg("sel-word-back", |s| multi_extend(s, MotionKind::WordBack));
    multi_reg("sel-block-forward", |s| multi_block_step(s, true));
    multi_reg("sel-block-back", |s| multi_block_step(s, false));
    multi_reg("sel-next-match", multi_add_match);
    multi_reg("sel-all-matches", multi_add_all);
    multi_reg("sel-drop", multi_drop);
    multi_reg("sel-cancel", multi_cancel);

    MULTI_EDIT_HOOK.with(|hook| *hook.borrow_mut() = Some(multi_edit));
    // stays in Racket: multi-lit and multi-text-overlay are procedures from multi-draw.rkt.
    // MULTI_LIT_HOOK and MULTI_TEXT_HOOK are left for the caller to install.
}
