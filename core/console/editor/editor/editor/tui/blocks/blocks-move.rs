//! Port of `blocks-move.rkt`: moving a block up or down in the block view.
//!
//! The session, the blockview helpers and the document bridge live in other
//! modules of the editor; this file names what it needs from them in the
//! `Session` trait and works on the `Block` and `Page` shapes below.

use std::collections::HashMap;

/// A block of the page, as blockview sees it: its name, its nesting depth and
/// the byte range it covers in the session text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Block {
    pub name: String,
    pub depth: usize,
    pub start: usize,
    pub end: usize,
}

/// A page of the runfile: the blocks blockview draws.
#[derive(Clone, Debug)]
pub struct Page {
    pub blocks: Vec<Block>,
}

/// A command's answer: a success flag and the message to show.
pub type Reply = (bool, String);

/// The editor session, as the block commands use it: its own state, the
/// blockview helpers it calls and the document bridge. Commands receive it
/// mutably because moving a block edits the text and the point.
pub trait Session {
    fn run(&self) -> bool;
    fn file(&self) -> &str;
    fn journal(&self) -> Option<&str>;
    fn text(&self) -> &str;
    fn point(&self) -> usize;
    fn page_of(&self, file: &str, journal: Option<&str>) -> Option<Page>;
    fn drawn(&self, blocks: &[Block]) -> Vec<Block>;
    fn inside(&self, drawn: &[Block], point: usize) -> Option<Block>;
    fn parent<'a>(&self, blocks: &'a [Block], b: &Block) -> Option<&'a Block>;
    fn ask(&mut self, command: &str, args: &HashMap<&str, String>);
    fn move_to(&mut self, position: usize);
    fn set_layer(&mut self, layer: &str);
}

/// The siblings of `b`: blocks at the same depth, under the same parent, that
/// are not an answer or a title, in page order.
pub fn blockview_siblings<'a>(
    session: &dyn Session,
    blocks: &'a [Block],
    b: &Block,
) -> Vec<&'a Block> {
    let parent = session.parent(blocks, b);
    let mut siblings: Vec<&Block> = blocks
        .iter()
        .filter(|&k| {
            k.depth == b.depth
                && k.name != "answer"
                && k.name != "title"
                && session.parent(blocks, k) == parent
        })
        .collect();
    siblings.sort_by_key(|k| k.start);
    siblings
}

/// Decode `bytes` as UTF-8, replacing each byte that is not part of a valid
/// sequence with `?`.
fn decode(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len());
    let mut rest = bytes;
    while let Some(&first) = rest.first() {
        let width = match first {
            0x00..=0x7f => 1,
            0xc2..=0xdf => 2,
            0xe0..=0xef => 3,
            0xf0..=0xf4 => 4,
            _ => 0,
        };
        if width > 0 && rest.len() >= width {
            if let Ok(s) = std::str::from_utf8(&rest[..width]) {
                if let Some(c) = s.chars().next() {
                    out.push(c);
                    rest = &rest[width..];
                    continue;
                }
            }
        }
        out.push('?');
        rest = &rest[1..];
    }
    out
}

/// Move the block at point one place up (`direction` < 0) or down.
pub fn blockview_move(session: &mut dyn Session, direction: isize) -> Reply {
    let got = if session.run() {
        session.page_of(session.file(), session.journal())
    } else {
        None
    };
    let Some(page) = got else {
        return (true, "block move needs a page of the runfile".to_string());
    };

    let text = session.text().to_string();
    let bs = text.as_bytes();
    let cur = session.inside(&session.drawn(&page.blocks), session.point());
    let sibs = match &cur {
        Some(cur) => blockview_siblings(session, &page.blocks, cur),
        None => Vec::new(),
    };
    let (cur, idx) = match cur {
        Some(cur) => match sibs.iter().position(|k| k.start == cur.start) {
            Some(idx) => (cur, idx),
            None => return (true, "no block can move here".to_string()),
        },
        None => return (true, "no block can move here".to_string()),
    };
    let other_idx = idx as isize + direction;
    if other_idx < 0 || other_idx as usize >= sibs.len() {
        return (true, "no block there to swap with".to_string());
    }

    let other = sibs[other_idx as usize];
    let (a, b) = if direction < 0 {
        (other, &cur)
    } else {
        (&cur, other)
    };
    let a0 = a.start;
    let a1 = a.end.min(bs.len());
    let b0 = b.start;
    let b1 = b.end.min(bs.len());
    let piece = |lo: usize, hi: usize| decode(&bs[lo..hi]);

    let mut delete = HashMap::new();
    delete.insert("at", a0.to_string());
    delete.insert("count", (b1 - a0).to_string());
    session.ask("delete-at", &delete);

    let mut insert = HashMap::new();
    insert.insert("at", a0.to_string());
    insert.insert(
        "text",
        format!("{}{}{}", piece(b0, b1), piece(a1, b0), piece(a0, a1)),
    );
    session.ask("insert-at", &insert);

    session.move_to(if direction < 0 { a0 } else { a0 + (b1 - a1) });

    (
        true,
        format!(
            "moved the {} block {}",
            cur.name,
            if direction < 0 { "up" } else { "down" }
        ),
    )
}

/// A block command: the session and the words typed after it.
pub type Command = fn(&mut dyn Session, &[String]) -> Reply;

/// The command table: command names to their handlers.
pub type Commands = HashMap<&'static str, Command>;

pub fn blockview_command_move_up(session: &mut dyn Session, _words: &[String]) -> Reply {
    blockview_move(session, -1)
}

pub fn blockview_command_move_down(session: &mut dyn Session, _words: &[String]) -> Reply {
    blockview_move(session, 1)
}

pub fn blockview_command_move_mode(session: &mut dyn Session, _words: &[String]) -> Reply {
    session.set_layer("move");
    (true, "layer: move".to_string())
}

/// Register the three move commands in the command table.
pub fn register(commands: &mut Commands) {
    commands.insert("block-move-up", blockview_command_move_up);
    commands.insert("block-move-down", blockview_command_move_down);
    commands.insert("block-move-mode", blockview_command_move_mode);
}
