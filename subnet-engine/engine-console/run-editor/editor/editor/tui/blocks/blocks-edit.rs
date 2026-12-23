//! Block editing commands for the console editor TUI.

use std::collections::HashMap;
use std::rc::Rc;

/// A byte position in the page text.
pub type Point = usize;

/// A pair of byte positions.
pub type Span = (Point, Point);

/// The ranges returned by `blockview-ranges` and consumed by `blockview-target`.
pub type Ranges = Vec<Span>;

/// The result of a command handler.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CommandResult {
    /// The command was handled.
    Handled,
    /// The command was handled and produced a message.
    Message(String),
}

/// A block of the page.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Block {
    pub name: String,
    pub start: Point,
    pub end: Point,
}

/// A page of the runfile.
#[derive(Clone, Debug, Default)]
pub struct Page {
    pub blocks: Vec<Block>,
}

/// How the block under the point is edited.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EditMode {
    Raw,
    Text,
}

/// The four mutable cells shared by the block commands and the editor.
#[derive(Clone, Debug)]
pub struct Boxes {
    pub edit_start: Option<Point>,
    pub edit_lo: Option<Point>,
    pub edit_mode: EditMode,
    pub read_mode: bool,
}

impl Default for Boxes {
    fn default() -> Self {
        Self {
            edit_start: None,
            edit_lo: None,
            edit_mode: EditMode::Raw,
            read_mode: false,
        }
    }
}

/// The parameters read by the block commands.
#[derive(Clone, Copy, Debug, Default)]
pub struct Parameters {
    /// The blockview width, in columns.
    pub width: usize,
}

/// A command handler.
pub type Command = Rc<dyn Fn(&mut dyn Session, &[String]) -> CommandResult>;

/// The command table.
pub type Commands = HashMap<String, Command>;

/// The editor session and the host state the block commands use.
pub trait Session {
    /// The current point.
    fn point(&self) -> Point;

    /// Moves the point to `p`.
    fn move_to(&mut self, p: Point);

    /// The current layer.
    fn layer(&self) -> &str;

    /// Sets the current layer.
    fn set_layer(&mut self, layer: &str);

    /// The text of the session.
    fn text(&self) -> &str;

    /// The page of the runfile and journal, when one can be read.
    fn page(&self) -> Option<Page>;

    /// The blockview parameters.
    fn parameters(&self) -> Parameters;

    /// The blockview width.
    fn width(&self) -> usize {
        self.parameters().width
    }

    /// Whether blockview is running.
    fn run_active(&self) -> bool;

    /// Draws `blocks`.
    fn drawn(&self, blocks: Vec<Block>) -> Vec<Block>;

    /// Computes the ranges of `page` in `lines`.
    fn ranges(&self, page: &Page, lines: &[&str]) -> Ranges;

    /// The block at `point`.
    fn target(&self, blocks: &[Block], point: Point, ranges: &Ranges) -> Option<Block>;

    /// The block containing `point`.
    fn inside(&self, blocks: &[Block], point: Point) -> Option<Block>;

    /// Whether `block` is of the kind being edited.
    fn kind_match(&self, block: &Block) -> bool;

    /// The drawn view of `raw` at `width`.
    fn drawn_view(&self, raw: &str, width: usize) -> String;

    /// Clears the multi-selection.
    fn multi_clear(&mut self);

    /// The shared boxes.
    fn boxes(&self) -> &Boxes;

    /// The shared boxes, mutably.
    fn boxes_mut(&mut self) -> &mut Boxes;

    fn edit_start(&self) -> Option<Point> {
        self.boxes().edit_start
    }

    fn set_edit_start(&mut self, start: Option<Point>) {
        self.boxes_mut().edit_start = start;
    }

    fn edit_lo(&self) -> Option<Point> {
        self.boxes().edit_lo
    }

    fn set_edit_lo(&mut self, lo: Option<Point>) {
        self.boxes_mut().edit_lo = lo;
    }

    fn edit_mode(&self) -> EditMode {
        self.boxes().edit_mode
    }

    fn set_edit_mode(&mut self, mode: EditMode) {
        self.boxes_mut().edit_mode = mode;
    }

    fn read_mode(&self) -> bool {
        self.boxes().read_mode
    }

    fn set_read_mode(&mut self, read_mode: bool) {
        self.boxes_mut().read_mode = read_mode;
    }

    /// The command table.
    fn commands(&self) -> &Commands;

    /// The command table, mutably.
    fn commands_mut(&mut self) -> &mut Commands;
}

/// Looks up a command by name in `session`'s table and runs it.
pub fn run_command(session: &mut dyn Session, name: &str, words: &[String]) -> CommandResult {
    let Some(command) = session.commands().get(name).cloned() else {
        return CommandResult::Handled;
    };
    command(session, words)
}

/// Clamps the point into the block that starts at `start`.
pub fn blockview_clamp(session: &mut dyn Session, start: Point) {
    let Some(page) = session.page() else {
        return;
    };
    let Some(block) = page.blocks.into_iter().find(|b| b.start == start) else {
        return;
    };

    let point = session.point();
    let lo = session.edit_lo().unwrap_or(0);
    if point < lo {
        session.move_to(lo);
    } else {
        let hi = blockview_hi(session, &block);
        if point > hi {
            session.move_to(hi);
        }
    }
}

/// Runs `run`, then clamps the point when a block edit is active.
pub fn block_guard(
    session: &mut dyn Session,
    line: &str,
    run: impl FnOnce(&mut dyn Session) -> CommandResult,
) -> CommandResult {
    let start = session.edit_start();
    let writing = session.layer() == "write";
    match start {
        Some(start) if writing => {
            if line == "delete" && session.point() <= session.edit_lo().unwrap_or(0) {
                CommandResult::Handled
            } else {
                let result = run(&mut *session);
                blockview_clamp(session, start);
                result
            }
        }
        _ => run(session),
    }
}

/// Whether a line begins with one of the `answer` block's declaration prefixes.
fn is_declaration(line: &[u8]) -> bool {
    line.starts_with(b"for: ") || line.starts_with(b"asked: ") || line.starts_with(b"state: ")
}

/// Skips `for:`, `asked:` and `state:` declaration lines from `from` up to `end`.
fn blockview_skip_declarations(bs: &[u8], from: usize, end: usize) -> usize {
    let mut i = from;
    loop {
        let nl = (i..end).find(|&j| bs.get(j) == Some(&b'\n'));
        match nl {
            Some(nl) if is_declaration(&bs[i..nl]) => i = nl + 1,
            _ => return i,
        }
    }
}

/// The first content position of block `b` in `raw`.
pub fn blockview_first_content(raw: &str, b: &Block) -> Point {
    let bs = raw.as_bytes();
    let end = b.end.min(bs.len());

    let mut i = b.start;
    let lo = loop {
        if i >= end {
            break b.start;
        }
        if bs[i] == b'\n' {
            break end.min(i + 1);
        }
        i += 1;
    };

    if b.name == "answer" {
        blockview_skip_declarations(bs, lo, end)
    } else {
        lo
    }
}

/// Steps the point from block to block, or runs the fallback command when no page is readable.
pub fn blockview_step(
    session: &mut dyn Session,
    words: &[String],
    direction: i32,
    fallback: &str,
) -> CommandResult {
    let page = if session.run_active() {
        session.page()
    } else {
        None
    };
    let Some(page) = page else {
        return run_command(session, fallback, words);
    };

    let blocks: Vec<Block> = session
        .drawn(page.blocks)
        .into_iter()
        .filter(|b| session.kind_match(b))
        .collect();

    let point = session.point();
    let here = session.inside(&blocks, point).map(|b| b.start);

    let candidates: Vec<&Block> = match (here, direction) {
        (Some(here), d) if d > 0 => blocks.iter().filter(|b| b.start > here).collect(),
        (Some(here), d) if d < 0 => blocks.iter().filter(|b| b.start < here).collect(),
        (_, d) if d > 0 => blocks.iter().filter(|b| b.start > point).collect(),
        _ => blocks.iter().filter(|b| b.start < point).collect(),
    };

    let target = if direction > 0 {
        candidates.into_iter().min_by_key(|b| b.start)
    } else {
        candidates.into_iter().max_by_key(|b| b.start)
    };
    let Some(target) = target else {
        return CommandResult::Message("no block there".to_owned());
    };

    session.move_to(target.start);
    CommandResult::Message(format!("block: {}", target.name))
}

/// `block-up`.
pub fn blockview_command_up(session: &mut dyn Session, words: &[String]) -> CommandResult {
    blockview_step(session, words, -1, "view-up")
}

/// `block-down`.
pub fn blockview_command_down(session: &mut dyn Session, words: &[String]) -> CommandResult {
    blockview_step(session, words, 1, "view-down")
}

/// `block-edit`: opens the block at the point for editing.
pub fn blockview_command_edit(session: &mut dyn Session, _words: &[String]) -> CommandResult {
    let page = if session.run_active() {
        session.page()
    } else {
        None
    };
    let Some(page) = page else {
        return CommandResult::Message(
            "block edit needs a page of the runfile that can be read".to_owned(),
        );
    };

    let raw = session.text().to_owned();
    let width = session.width();
    let drawn = session.drawn_view(&raw, width);
    let lines: Vec<&str> = drawn.split('\n').collect();
    let ranges = session.ranges(&page, &lines);
    let point = session.point();
    let target = session.target(&page.blocks, point, &ranges);

    session.set_layer("write");

    match target {
        Some(target) => {
            session.set_edit_start(Some(target.start));
            session.set_edit_mode(if target.name == "answer" {
                EditMode::Text
            } else {
                EditMode::Raw
            });
            let first = blockview_first_content(&raw, &target);
            session.set_edit_lo(Some(if target.name == "answer" {
                first
            } else {
                target.start
            }));
            session.move_to(first);
            CommandResult::Message(format!(
                "editing the {} block: escape draws the page again",
                target.name
            ))
        }
        None => {
            session.set_edit_start(None);
            CommandResult::Message("no block is lit here: the whole page is open to write".to_owned())
        }
    }
}

/// The handler registered for `block-edit`: toggles read mode or starts a block edit.
pub fn blockview_command_edit_toggle(
    session: &mut dyn Session,
    words: &[String],
) -> CommandResult {
    if session.read_mode() {
        session.set_read_mode(false);
        CommandResult::Message("writing mode: all details shown".to_owned())
    } else {
        blockview_command_edit(session, words)
    }
}

/// The span of block `b`'s content in `raw`, if it has one.
pub fn blockview_content(raw: &str, b: &Block) -> Option<Span> {
    let bs = raw.as_bytes();
    let end = b.end.min(bs.len());
    let lo = blockview_first_content(raw, b);

    let mut trimmed = end;
    while trimmed > lo && bs[trimmed - 1] == b'\n' {
        trimmed -= 1;
    }

    let mut last_start = trimmed;
    loop {
        if last_start <= lo {
            last_start = lo;
            break;
        }
        if bs[last_start - 1] == b'\n' {
            break;
        }
        last_start -= 1;
    }

    if last_start > lo {
        Some((lo, last_start - 1))
    } else {
        None
    }
}

/// The highest point the point may take inside block `b`.
pub fn blockview_hi(session: &dyn Session, b: &Block) -> Point {
    let span = if session.edit_mode() == EditMode::Text {
        blockview_content(session.text(), b)
    } else {
        None
    };
    match span {
        Some((_, hi)) => hi,
        None => b.end,
    }
}

/// Registers this module's handlers in a command table.
pub fn register(commands: &mut Commands) {
    commands.insert("block-up".to_owned(), Rc::new(blockview_command_up));
    commands.insert("block-down".to_owned(), Rc::new(blockview_command_down));
    commands.insert(
        "block-edit".to_owned(),
        Rc::new(blockview_command_edit_toggle),
    );

    if let Some(orig) = commands.get("block-edit").cloned() {
        commands.insert(
            "block-edit".to_owned(),
            Rc::new(move |session, words| {
                session.multi_clear();
                orig(session, words)
            }),
        );
    }
}
