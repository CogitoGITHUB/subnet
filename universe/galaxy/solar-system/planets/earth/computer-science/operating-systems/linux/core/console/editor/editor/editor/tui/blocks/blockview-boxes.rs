// One job: which block a point is in, and which blocks the view draws. The
// Racket side keeps the block structs and the hide hook
// (tui/blocks/blockview-boxes.rkt) and asks the hot path with the rows as
// "name<TAB>depth<TAB>start<TAB>end" lines; the two keep the same answers as
// indices into the rows they sent.

#[derive(Clone, Debug, PartialEq)]
pub struct BlockRow {
    pub name: String,
    pub depth: i64,
    pub start: i64,
    pub end: i64,
    pub hidden: bool,
    pub line: i64,
}

pub fn parse_blocks(text: &str) -> Vec<BlockRow> {
    text.lines()
        .filter_map(|line| {
            let parts: Vec<&str> = line.split('\t').collect();
            if parts.len() < 4 {
                return None;
            }
            Some(BlockRow {
                name: parts[0].to_string(),
                depth: parts[1].parse().ok()?,
                start: parts[2].parse().ok()?,
                end: parts[3].parse().ok()?,
                hidden: parts.get(4) == Some(&"1"),
                line: parts.get(5).and_then(|l| l.parse().ok()).unwrap_or(0),
            })
        })
        .collect()
}

fn argmax<T: Copy>(items: &[T], key: impl Fn(&T) -> i64) -> Option<T> {
    let mut best: Option<T> = None;
    for item in items {
        best = match best {
            None => Some(*item),
            Some(current) => {
                if key(item) > key(&current) {
                    Some(*item)
                } else {
                    Some(current)
                }
            }
        };
    }
    best
}

/// The index of the innermost block holding the point, if any.
pub fn inside(blocks: &[BlockRow], point: i64) -> Option<usize> {
    let hits: Vec<usize> = blocks
        .iter()
        .enumerate()
        .filter(|(_, b)| b.start <= point && point < b.end)
        .map(|(i, _)| i)
        .collect();
    argmax(&hits, |i| blocks[*i].depth)
}

/// The index of the innermost block holding the point among the ones the
/// view has a drawn range for.
pub fn target(blocks: &[BlockRow], point: i64, range_starts: &[i64]) -> Option<usize> {
    let kept: Vec<BlockRow> = blocks
        .iter()
        .filter(|b| range_starts.contains(&b.start))
        .cloned()
        .collect();
    inside(&kept, point).map(|i| kept[i].start as usize)
}

/// The index of the nearest shallower block that contains the block, if any.
pub fn parent(blocks: &[BlockRow], index: usize) -> Option<usize> {
    let b = &blocks[index];
    let ups: Vec<usize> = blocks
        .iter()
        .enumerate()
        .filter(|(i, p)| {
            *i != index
                && p.depth == b.depth - 1
                && p.start <= b.start
                && p.end >= b.end
        })
        .map(|(i, _)| i)
        .collect();
    argmax(&ups, |i| blocks[*i].start)
}

/// The indices of the blocks the view draws: a chapter whose first child is
/// a title hides the chapter line and that title, and hidden blocks are out.
pub fn drawn(blocks: &[BlockRow]) -> Vec<usize> {
    let mut hidden: Vec<i64> = Vec::new();
    for b in blocks.iter().filter(|b| b.name == "chapter") {
        let kids: Vec<&BlockRow> = blocks
            .iter()
            .filter(|k| k.depth == b.depth + 1 && k.start >= b.start && k.end <= b.end)
            .collect();
        if let Some(first) = kids.iter().min_by_key(|k| k.start) {
            if first.name == "title" {
                hidden.push(first.start);
            }
        }
    }
    blocks
        .iter()
        .enumerate()
        .filter(|(_, b)| !b.hidden && !hidden.contains(&b.start))
        .map(|(i, _)| i)
        .collect()
}

/// One drawn box: its first and last line, and the boxes inside it.
#[derive(Clone, Debug, PartialEq)]
pub struct DrawnBox {
    pub from: usize,
    pub to: usize,
    pub kids: Vec<DrawnBox>,
}

fn prefix_of(depth: usize) -> String {
    "│ ".repeat(depth)
}

fn label_after(rest: &str) -> bool {
    match rest.strip_prefix("╰─") {
        Some(after) => match after.strip_prefix('┤') {
            Some(after2) => after2.starts_with(' '),
            None => after.starts_with(' '),
        },
        None => false,
    }
}

fn end_of(lines: &[String], from: usize, limit: usize, depth: usize) -> Option<usize> {
    let prefix = prefix_of(depth);
    let mut labelled = false;
    let mut j = from + 1;
    while j < limit {
        let line = &lines[j];
        if let Some(rest) = line.strip_prefix(&prefix) {
            if rest.starts_with('╰') {
                if !labelled && label_after(rest) {
                    labelled = true;
                    j += 1;
                    continue;
                }
                return Some(j);
            }
        }
        j += 1;
    }
    None
}

/// The boxes drawn in the lines, nested, starting at the given depth.
pub fn boxes(lines: &[String], from: usize, limit: usize, depth: usize) -> Vec<DrawnBox> {
    let top = format!("{}╭─", prefix_of(depth));
    let mut out: Vec<DrawnBox> = Vec::new();
    let mut i = from;
    while i < limit {
        if lines[i].starts_with(&top) {
            match end_of(lines, i, limit, depth) {
                Some(end) => {
                    out.push(DrawnBox {
                        from: i,
                        to: end,
                        kids: boxes(lines, i + 1, end, depth + 1),
                    });
                    i = end + 1;
                }
                None => i += 1,
            }
        } else {
            i += 1;
        }
    }
    out
}

fn kids(blocks: &[BlockRow], b: usize) -> Vec<usize> {
    let parent = &blocks[b];
    blocks
        .iter()
        .enumerate()
        .filter(|(i, k)| {
            *i != b
                && k.depth == parent.depth + 1
                && k.start >= parent.start
                && k.end <= parent.end
        })
        .map(|(i, _)| i)
        .collect()
}

fn seen(blocks: &[BlockRow], b: usize) -> Vec<usize> {
    let mut shown: Vec<usize> = kids(blocks, b)
        .into_iter()
        .filter(|k| !blocks[*k].hidden)
        .collect();
    if blocks[b].name == "chapter" && !shown.is_empty() && blocks[shown[0]].name == "title" {
        shown.remove(0);
    }
    shown
}

fn assign(
    blocks: &[BlockRow],
    wanted: &[usize],
    drawn: &[DrawnBox],
    ranges: &mut Vec<(i64, usize, usize)>,
) {
    if wanted.len() != drawn.len() {
        return;
    }
    for (b, bx) in wanted.iter().zip(drawn.iter()) {
        ranges.push((blocks[*b].start, bx.from, bx.to));
        if !bx.kids.is_empty() {
            assign(blocks, &seen(blocks, *b), &bx.kids, ranges);
        }
    }
}

/// Each top block's start with the drawn lines its box covers: the ranges
/// the view works with, as (start, from, to).
pub fn ranges(blocks: &[BlockRow], lines: &[String]) -> Vec<(i64, usize, usize)> {
    let drawn = boxes(lines, 0, lines.len(), 0);
    let top: Vec<usize> = blocks
        .iter()
        .enumerate()
        .filter(|(_, b)| b.depth == 0 && b.name != "answer" && !b.hidden)
        .map(|(i, _)| i)
        .collect();
    let mut ranges = Vec::new();
    assign(blocks, &top, &drawn, &mut ranges);
    ranges
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rows() -> Vec<BlockRow> {
        // title 0..5, paragraph 1..3 inside it, chapter 5..10 with title 6..7
        parse_blocks(
            "title\t0\t0\t5\nparagraph\t1\t1\t3\nchapter\t0\t5\t10\ntitle\t1\t6\t7",
        )
    }

    #[test]
    fn a_row_is_four_fields() {
        assert_eq!(rows().len(), 4);
        assert_eq!(parse_blocks("broken"), Vec::<BlockRow>::new());
    }

    #[test]
    fn the_innermost_block_holds_the_point() {
        let b = rows();
        assert_eq!(inside(&b, 2), Some(1));
        assert_eq!(inside(&b, 4), Some(0));
        assert_eq!(inside(&b, 6), Some(3));
        assert_eq!(inside(&b, 11), None);
    }

    #[test]
    fn only_the_blocks_with_a_range_count() {
        let b = rows();
        assert_eq!(target(&b, 2, &[0, 5]), Some(0));
        assert_eq!(target(&b, 2, &[1]), Some(1));
        assert_eq!(target(&b, 2, &[]), None);
    }

    #[test]
    fn the_parent_is_the_shallower_block_that_contains_it() {
        let b = rows();
        assert_eq!(parent(&b, 1), Some(0));
        assert_eq!(parent(&b, 3), Some(2));
        assert_eq!(parent(&b, 0), None);
    }

    #[test]
    fn a_chapter_with_a_title_draws_from_the_title() {
        let b = rows();
        assert_eq!(drawn(&b), vec![0, 1, 2]);
        let no_title = parse_blocks("chapter\t0\t0\t5\nparagraph\t1\t1\t3");
        assert_eq!(drawn(&no_title), vec![0, 1]);
    }

    #[test]
    fn a_hidden_row_is_not_drawn() {
        let b = parse_blocks("title\t0\t0\t5\t1\nparagraph\t1\t1\t3");
        assert_eq!(drawn(&b), vec![1]);
    }

    fn lines(text: &str) -> Vec<String> {
        text.split('\n').map(|l| l.to_string()).collect()
    }

    #[test]
    fn a_box_is_from_its_top_to_its_close() {
        let l = lines("╭─┤ a ├──╮\n│ hello\n╰───────╯\ntext");
        let b = boxes(&l, 0, l.len(), 0);
        assert_eq!(b.len(), 1);
        assert_eq!((b[0].from, b[0].to), (0, 2));
        assert!(b[0].kids.is_empty());
    }

    #[test]
    fn a_box_inside_a_box_is_a_kid() {
        let l = lines("╭─┤ a ├──╮\n│ ╭─┤ b ├╮\n│ ╰─────╯\n╰───────╯");
        let b = boxes(&l, 0, l.len(), 0);
        assert_eq!((b[0].from, b[0].to), (0, 3));
        assert_eq!((b[0].kids[0].from, b[0].kids[0].to), (1, 2));
    }

    #[test]
    fn a_labelled_close_is_not_the_end() {
        let l = lines("╭─┤ a ├──╮\n│ text\n╰─┤ label ├╮\n╰─────────╯");
        let b = boxes(&l, 0, l.len(), 0);
        assert_eq!((b[0].from, b[0].to), (0, 3));
    }

    #[test]
    fn a_top_block_takes_its_box() {
        let l = lines("╭─┤ a ├──╮\n│ hello\n╰───────╯");
        let b = parse_blocks("paragraph\t0\t0\t2");
        assert_eq!(ranges(&b, &l), vec![(0, 0, 2)]);
    }

    #[test]
    fn a_chapter_drops_its_title_kid() {
        let l = lines("╭─┤ a ├──╮\n│ ╭─┤ t ├╮\n│ ╰─────╯\n╰───────╯");
        let b = parse_blocks("chapter\t0\t0\t3\ntitle\t1\t1\t2");
        // the chapter is assigned; seen drops the title, so the kid box has no block
        assert_eq!(ranges(&b, &l), vec![(0, 0, 3)]);
    }

    #[test]
    fn an_answer_is_not_a_top_block() {
        let l = lines("╭─┤ a ├──╮\n│ hello\n╰───────╯");
        let b = parse_blocks("answer\t0\t0\t2");
        assert_eq!(ranges(&b, &l), vec![]);
    }
}
