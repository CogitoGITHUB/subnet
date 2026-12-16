//! Gutter marks for the editor's line-number column.
//!
//! The gutter decides what to draw next to each line from the changed hunks of the
//! session's file and from the blocks of the page currently on screen: a hunk mark
//! on the lines a leaf block covers, `=` where several hunks meet, and `-` on the
//! line after a deletion.

use std::collections::HashMap;

/// A contiguous changed region of the file.
///
/// `start..=end` are line numbers and `mark` is what the gutter shows for the
/// region: `"+"` for an addition, `"-"` for a deletion, `"="` for a change.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hunk {
    pub start: i64,
    pub end: i64,
    pub mark: String,
}

impl Hunk {
    pub fn new(start: i64, end: i64, mark: impl Into<String>) -> Self {
        Self {
            start,
            end,
            mark: mark.into(),
        }
    }

    fn is_deletion(&self) -> bool {
        self.mark == "-"
    }
}

/// A block of the document outline.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Block {
    /// The block's kind, such as `"answer"`.
    pub name: String,
    /// The block's byte range in the document.
    pub start: i64,
    pub end: i64,
    /// The lines the block spans.
    pub start_line: i64,
    pub end_line: i64,
}

/// A line range: the first and the last line, both inclusive.
pub type LineRange = (usize, usize);

/// A page of the document, laid out for display.
pub trait Page {
    /// Every block on the page.
    fn blocks(&self) -> &[Block];

    /// The lines each block covers, keyed by the block's start offset.
    fn ranges(&self, lines: &[&str]) -> HashMap<i64, LineRange>;
}

/// The session state the gutter reads.
pub trait Session {
    /// The changed hunks of the session's file.
    fn hunks(&self) -> Vec<Hunk>;

    /// The page currently shown, when the document is open.
    fn page(&self) -> Option<&dyn Page>;
}

/// The mark to show for a hunk covering `lo..=hi`, if any.
///
/// A single non-deletion hunk keeps its own mark; overlapping hunks, or a lone
/// deletion, show `=` because they no longer point at one change.
pub fn mark_of(hunks: &[Hunk], lo: i64, hi: i64) -> Option<String> {
    let hit: Vec<&Hunk> = hunks
        .iter()
        .filter(|h| {
            h.start <= hi
                && h.end >= lo
                && (!h.is_deletion() || (h.start >= lo && h.start < hi))
        })
        .collect();
    match hit.as_slice() {
        [] => None,
        [only] if !only.is_deletion() => Some(only.mark.clone()),
        _ => Some("=".to_owned()),
    }
}

/// Whether `b` is a leaf block: no other non-answer block sits inside it.
pub fn is_leaf(blocks: &[Block], b: &Block) -> bool {
    !blocks.iter().any(|c| {
        !std::ptr::eq(c, b) && c.name != "answer" && c.start > b.start && c.end <= b.end
    })
}

/// Prefixes every line of `text` with its gutter mark.
pub fn gutter_apply(session: &dyn Session, text: &str) -> String {
    let lines: Vec<&str> = text.split('\n').collect();
    let hunks = session.hunks();
    let mut marks: HashMap<usize, String> = HashMap::new();

    if let Some(page) = session.page() {
        if !hunks.is_empty() {
            let blocks = page.blocks();
            let ranges = page.ranges(&lines);
            let mut drawn: Vec<&Block> = blocks
                .iter()
                .filter(|b| is_leaf(blocks, b) && ranges.contains_key(&b.start))
                .collect();
            drawn.sort_by_key(|b| b.start_line);

            for b in &drawn {
                if let Some(mark) = mark_of(&hunks, b.start_line, b.end_line) {
                    let (first, last) = ranges[&b.start];
                    for line in first..=last {
                        marks.insert(line, mark.clone());
                    }
                }
            }

            for h in hunks.iter().filter(|h| h.is_deletion()) {
                let at = h.start;
                let covered = drawn
                    .iter()
                    .any(|b| at >= b.start_line && at < b.end_line);
                if covered {
                    continue;
                }
                let target = drawn
                    .iter()
                    .copied()
                    .find(|b| b.start_line > at)
                    .or_else(|| drawn.last().copied());
                if let Some(target) = target {
                    let line = ranges[&target.start].0;
                    marks.entry(line).or_insert_with(|| "-".to_owned());
                }
            }
        }
    }

    lines
        .iter()
        .enumerate()
        .map(|(i, line)| {
            let mark = marks.get(&i).map(String::as_str).unwrap_or(" ");
            format!("{mark}{line}")
        })
        .collect::<Vec<_>>()
        .join("\n")
}
