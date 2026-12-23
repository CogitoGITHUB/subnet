// Split layout tree: panes arranged by nested splits with a ratio.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Direction {
    Left,
    Right,
    Up,
    Down,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Axis {
    Width,
    Height,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rect {
    pub id: String,
    pub left: i32,
    pub top: i32,
    pub width: i32,
    pub height: i32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SplitLayout {
    Pane {
        id: String,
    },
    Split {
        direction: Direction,
        first: Box<SplitLayout>,
        second: Box<SplitLayout>,
        ratio: i32,
    },
}

impl SplitLayout {
    fn is_pane(&self) -> bool {
        matches!(self, SplitLayout::Pane { .. })
    }
}

pub fn split_layout_single(id: &str) -> SplitLayout {
    SplitLayout::Pane { id: id.to_string() }
}

pub fn split_layout_split(
    tree: SplitLayout,
    focus_id: &str,
    new_id: &str,
    direction: Direction,
) -> SplitLayout {
    match tree {
        SplitLayout::Pane { id } => {
            if id == focus_id {
                SplitLayout::Split {
                    direction,
                    first: Box::new(SplitLayout::Pane { id }),
                    second: Box::new(SplitLayout::Pane {
                        id: new_id.to_string(),
                    }),
                    ratio: 50,
                }
            } else {
                SplitLayout::Pane { id }
            }
        }
        SplitLayout::Split {
            direction: split_direction,
            first,
            second,
            ratio,
        } => SplitLayout::Split {
            direction: split_direction,
            first: Box::new(split_layout_split(*first, focus_id, new_id, direction)),
            second: Box::new(split_layout_split(*second, focus_id, new_id, direction)),
            ratio,
        },
    }
}

pub fn split_layout_close(tree: SplitLayout, id: &str) -> Option<SplitLayout> {
    match tree {
        SplitLayout::Pane { id: pane_id } => {
            if pane_id == id {
                None
            } else {
                Some(SplitLayout::Pane { id: pane_id })
            }
        }
        SplitLayout::Split {
            direction,
            first,
            second,
            ratio,
        } => {
            let first_tree = split_layout_close(*first, id);
            let second_tree = split_layout_close(*second, id);
            match (first_tree, second_tree) {
                (None, second_tree) => second_tree,
                (first_tree, None) => first_tree,
                (Some(first_tree), Some(second_tree)) => Some(SplitLayout::Split {
                    direction,
                    first: Box::new(first_tree),
                    second: Box::new(second_tree),
                    ratio,
                }),
            }
        }
    }
}

pub fn split_layout_ids(tree: &SplitLayout) -> Vec<String> {
    match tree {
        SplitLayout::Pane { id } => vec![id.clone()],
        SplitLayout::Split { first, second, .. } => {
            let mut ids = split_layout_ids(first);
            ids.extend(split_layout_ids(second));
            ids
        }
    }
}

fn split_layout_first_size(size: i32, ratio: i32) -> i32 {
    (size * ratio / 100).min(size - 1).max(1)
}

pub fn split_layout_rects(
    tree: &SplitLayout,
    left: i32,
    top: i32,
    width: i32,
    height: i32,
) -> Vec<Rect> {
    match tree {
        SplitLayout::Pane { id } => vec![Rect {
            id: id.clone(),
            left,
            top,
            width,
            height,
        }],
        SplitLayout::Split {
            direction: Direction::Right,
            first,
            second,
            ratio,
        } => {
            let first_width = split_layout_first_size(width, *ratio);
            let mut rects = split_layout_rects(first, left, top, first_width, height);
            rects.extend(split_layout_rects(
                second,
                left + first_width,
                top,
                width - first_width,
                height,
            ));
            rects
        }
        SplitLayout::Split {
            first,
            second,
            ratio,
            ..
        } => {
            let first_height = split_layout_first_size(height, *ratio);
            let mut rects = split_layout_rects(first, left, top, width, first_height);
            rects.extend(split_layout_rects(
                second,
                left,
                top + first_height,
                width,
                height - first_height,
            ));
            rects
        }
    }
}

fn split_layout_overlap(start_a: i32, size_a: i32, start_b: i32, size_b: i32) -> bool {
    start_a < start_b + size_b && start_a + size_a > start_b
}

fn split_layout_adjacent(here: &Rect, other: &Rect, direction: Direction) -> bool {
    match direction {
        Direction::Left => {
            other.left + other.width == here.left
                && split_layout_overlap(other.top, other.height, here.top, here.height)
        }
        Direction::Right => {
            other.left == here.left + here.width
                && split_layout_overlap(other.top, other.height, here.top, here.height)
        }
        Direction::Up => {
            other.top + other.height == here.top
                && split_layout_overlap(other.left, other.width, here.left, here.width)
        }
        Direction::Down => {
            other.top == here.top + here.height
                && split_layout_overlap(other.left, other.width, here.left, here.width)
        }
    }
}

fn split_layout_distance(here: &Rect, other: &Rect, direction: Direction) -> i32 {
    match direction {
        Direction::Left | Direction::Right => {
            (here.left + here.width / 2 - (other.left + other.width / 2)).abs()
        }
        Direction::Up | Direction::Down => {
            (here.top + here.height / 2 - (other.top + other.height / 2)).abs()
        }
    }
}

pub fn split_layout_neighbour(
    tree: &SplitLayout,
    id: &str,
    direction: Direction,
    width: i32,
    height: i32,
) -> Option<String> {
    let rects = split_layout_rects(tree, 0, 0, width, height);
    let Some(here) = rects.iter().find(|rect| rect.id.as_str() == id) else {
        return None;
    };
    let candidates: Vec<&Rect> = rects
        .iter()
        .filter(|other| split_layout_adjacent(here, other, direction))
        .collect();
    candidates
        .into_iter()
        .min_by_key(|other| split_layout_distance(here, other, direction))
        .map(|rect| rect.id.clone())
}

fn split_layout_ratio_clamped(ratio: i32) -> i32 {
    ratio.clamp(10, 90)
}

fn split_layout_controls(tree: &SplitLayout, id: &str, direction: Direction) -> bool {
    match tree {
        SplitLayout::Pane { .. } => false,
        SplitLayout::Split {
            direction: split_direction,
            first,
            second,
            ..
        } => {
            (*split_direction == direction
                && split_layout_ids(tree)
                    .iter()
                    .any(|existing| existing.as_str() == id))
                || split_layout_controls(first, id, direction)
                || split_layout_controls(second, id, direction)
        }
    }
}

pub fn split_layout_resize(
    tree: SplitLayout,
    id: &str,
    axis: Axis,
    delta: i32,
) -> SplitLayout {
    let direction = match axis {
        Axis::Width => Direction::Right,
        Axis::Height => Direction::Down,
    };
    match tree {
        SplitLayout::Pane { .. } => tree,
        SplitLayout::Split {
            direction: split_direction,
            first,
            second,
            ratio,
        } => {
            let in_first = split_layout_ids(&first)
                .iter()
                .any(|existing| existing.as_str() == id);
            let in_second = split_layout_ids(&second)
                .iter()
                .any(|existing| existing.as_str() == id);
            if !in_first && !in_second {
                return SplitLayout::Split {
                    direction: split_direction,
                    first,
                    second,
                    ratio,
                };
            }
            let child = if in_first { &first } else { &second };
            if split_layout_controls(child, id, direction) {
                if in_first {
                    SplitLayout::Split {
                        direction: split_direction,
                        first: Box::new(split_layout_resize(*first, id, axis, delta)),
                        second,
                        ratio,
                    }
                } else {
                    SplitLayout::Split {
                        direction: split_direction,
                        first,
                        second: Box::new(split_layout_resize(*second, id, axis, delta)),
                        ratio,
                    }
                }
            } else if split_direction == direction {
                let resized = if in_first {
                    ratio + delta
                } else {
                    ratio - delta
                };
                SplitLayout::Split {
                    direction: split_direction,
                    first,
                    second,
                    ratio: split_layout_ratio_clamped(resized),
                }
            } else {
                SplitLayout::Split {
                    direction: split_direction,
                    first,
                    second,
                    ratio,
                }
            }
        }
    }
}

pub fn split_layout_swap(tree: SplitLayout, id_a: &str, id_b: &str) -> SplitLayout {
    match tree {
        SplitLayout::Pane { id } => {
            if id == id_a {
                SplitLayout::Pane {
                    id: id_b.to_string(),
                }
            } else if id == id_b {
                SplitLayout::Pane {
                    id: id_a.to_string(),
                }
            } else {
                SplitLayout::Pane { id }
            }
        }
        SplitLayout::Split {
            direction,
            first,
            second,
            ratio,
        } => SplitLayout::Split {
            direction,
            first: Box::new(split_layout_swap(*first, id_a, id_b)),
            second: Box::new(split_layout_swap(*second, id_a, id_b)),
            ratio,
        },
    }
}

fn split_layout_edit_parent<F>(tree: SplitLayout, id: &str, edit: &F) -> SplitLayout
where
    F: Fn(SplitLayout) -> SplitLayout,
{
    match tree {
        SplitLayout::Pane { .. } => tree,
        SplitLayout::Split {
            direction,
            first,
            second,
            ratio,
        } => {
            let is_target = |layout: &SplitLayout| match layout {
                SplitLayout::Pane { id: pane_id } => pane_id.as_str() == id,
                SplitLayout::Split { .. } => false,
            };
            if is_target(&first) || is_target(&second) {
                edit(SplitLayout::Split {
                    direction,
                    first,
                    second,
                    ratio,
                })
            } else {
                SplitLayout::Split {
                    direction,
                    first: Box::new(split_layout_edit_parent(*first, id, edit)),
                    second: Box::new(split_layout_edit_parent(*second, id, edit)),
                    ratio,
                }
            }
        }
    }
}

pub fn split_layout_flip(tree: SplitLayout, id: &str) -> SplitLayout {
    split_layout_edit_parent(tree, id, &|node| match node {
        SplitLayout::Split {
            direction,
            first,
            second,
            ratio,
        } => SplitLayout::Split {
            direction,
            first: second,
            second: first,
            ratio: 100 - ratio,
        },
        pane => pane,
    })
}

pub fn split_layout_turn(tree: SplitLayout, id: &str) -> SplitLayout {
    split_layout_edit_parent(tree, id, &|node| match node {
        SplitLayout::Split {
            direction,
            first,
            second,
            ratio,
        } => SplitLayout::Split {
            direction: match direction {
                Direction::Right => Direction::Down,
                _ => Direction::Right,
            },
            first,
            second,
            ratio,
        },
        pane => pane,
    })
}

pub fn split_layout_equalise(tree: SplitLayout) -> SplitLayout {
    if tree.is_pane() {
        tree
    } else {
        match tree {
            SplitLayout::Split {
                direction,
                first,
                second,
                ..
            } => SplitLayout::Split {
                direction,
                first: Box::new(split_layout_equalise(*first)),
                second: Box::new(split_layout_equalise(*second)),
                ratio: 50,
            },
            pane => pane,
        }
    }
}
