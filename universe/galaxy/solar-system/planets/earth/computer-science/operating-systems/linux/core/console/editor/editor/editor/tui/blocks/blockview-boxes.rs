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
}
