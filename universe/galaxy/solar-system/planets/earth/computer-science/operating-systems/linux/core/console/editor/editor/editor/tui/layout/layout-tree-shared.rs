//! Shared layout tree for the TUI.
//!
//! A layout is a tree of tabs and strips. A strip lays its children out along
//! one axis with fractional sizes; a tab is a leaf holding an id. The state
//! remembers which leaf is focused as a path from the root, and the direction
//! the next split should take.

/// A leaf of the layout tree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LayoutTab<T> {
    pub id: T,
}

/// An inner node that lays its children out along one axis.
#[derive(Debug, Clone, PartialEq)]
pub struct LayoutStrip<T> {
    pub axis: Axis,
    pub items: Vec<LayoutNode<T>>,
    pub sizes: Vec<f64>,
}

/// Either a leaf or an inner node.
#[derive(Debug, Clone, PartialEq)]
pub enum LayoutNode<T> {
    Tab(LayoutTab<T>),
    Strip(LayoutStrip<T>),
}

/// The layout root, the focused leaf and the direction of the next split.
#[derive(Debug, Clone, PartialEq)]
pub struct LayoutState<T> {
    pub root: LayoutNode<T>,
    pub focus: Option<Vec<usize>>,
    pub direction: Direction,
}

/// A placed pane, clipped to the visible area.
#[derive(Debug, Clone, PartialEq)]
pub struct LayoutRect<T> {
    pub id: T,
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
    pub cut_x: i32,
    pub cut_y: i32,
    pub full_width: i32,
    pub full_height: i32,
}

/// The axis a strip lays its children along.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Axis {
    Horizontal,
    Vertical,
}

/// The direction of a split or focus move.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    Left,
    Right,
    Up,
    Down,
}

/// The sizes a pane cycles through with [`layout_cycle_size`].
pub const LAYOUT_SIZE_PRESETS: [f64; 4] = [1.0 / 3.0, 1.0 / 2.0, 2.0 / 3.0, 1.0];

/// Which edge to descend to when focusing a neighbour.
#[derive(Debug, Clone, Copy)]
enum Edge {
    First,
    Last,
}

/// A pane placed in the full, unclipped layout.
#[derive(Debug, Clone)]
struct FullRect<T> {
    id: T,
    x: i32,
    y: i32,
    width: i32,
    height: i32,
}

/// A fresh layout holding a single tab.
pub fn layout_new<T>(id: T) -> LayoutState<T> {
    LayoutState {
        root: LayoutNode::Tab(LayoutTab { id }),
        focus: None,
        direction: Direction::Right,
    }
}

fn direction_axis(direction: Direction) -> Axis {
    match direction {
        Direction::Left | Direction::Right => Axis::Horizontal,
        Direction::Up | Direction::Down => Axis::Vertical,
    }
}

fn direction_after(direction: Direction) -> bool {
    matches!(direction, Direction::Right | Direction::Down)
}

fn as_strip<T>(node: &LayoutNode<T>) -> &LayoutStrip<T> {
    match node {
        LayoutNode::Strip(strip) => strip,
        LayoutNode::Tab(_) => panic!("expected a strip, found a tab"),
    }
}

fn node_at<'a, T>(node: &'a LayoutNode<T>, path: &[usize]) -> &'a LayoutNode<T> {
    match path.split_first() {
        None => node,
        Some((&index, rest)) => node_at(&as_strip(node).items[index], rest),
    }
}

fn node_replace<T>(node: LayoutNode<T>, path: &[usize], replacement: LayoutNode<T>) -> LayoutNode<T> {
    match path.split_first() {
        None => replacement,
        Some((&index, rest)) => match node {
            LayoutNode::Strip(mut strip) => {
                let child = strip.items.remove(index);
                let child = node_replace(child, rest, replacement);
                strip.items.insert(index, child);
                LayoutNode::Strip(strip)
            }
            LayoutNode::Tab(_) => panic!("cannot descend into a tab"),
        },
    }
}

fn list_insert<T: Clone>(items: &[T], index: usize, value: T) -> Vec<T> {
    let mut out = Vec::with_capacity(items.len() + 1);
    out.extend_from_slice(&items[..index]);
    out.push(value);
    out.extend_from_slice(&items[index..]);
    out
}

fn list_remove<T: Clone>(items: &[T], index: usize) -> Vec<T> {
    let mut out = Vec::with_capacity(items.len() - 1);
    out.extend_from_slice(&items[..index]);
    out.extend_from_slice(&items[index + 1..]);
    out
}

fn wrap_split<T: Clone>(old: LayoutNode<T>, fresh: LayoutNode<T>, axis: Axis, after: bool) -> LayoutNode<T> {
    LayoutNode::Strip(LayoutStrip {
        axis,
        items: if after { vec![old, fresh] } else { vec![fresh, old] },
        sizes: vec![0.5, 0.5],
    })
}

fn path_descend<T>(root: &LayoutNode<T>, path: &[usize], edge: Edge) -> Vec<usize> {
    match node_at(root, path) {
        LayoutNode::Tab(_) => path.to_vec(),
        LayoutNode::Strip(strip) => {
            let index = match edge {
                Edge::First => 0,
                Edge::Last => strip.items.len() - 1,
            };
            let mut next = path.to_vec();
            next.push(index);
            path_descend(root, &next, edge)
        }
    }
}

/// Splits the focused pane, putting `new_id` on the given side.
pub fn layout_split<T: Clone>(state: &LayoutState<T>, new_id: T, direction: Direction) -> LayoutState<T> {
    let root = &state.root;
    let keep = state.direction;
    let axis = direction_axis(direction);
    let after = direction_after(direction);
    let fresh = LayoutNode::Tab(LayoutTab { id: new_id });
    let new_index = if after { 1 } else { 0 };

    let Some(focus) = state.focus.as_deref().filter(|focus| !focus.is_empty()) else {
        return LayoutState {
            root: wrap_split(root.clone(), fresh, axis, after),
            focus: Some(vec![new_index]),
            direction: keep,
        };
    };

    let parent_path = &focus[..focus.len() - 1];
    let index = *focus.last().unwrap();
    let parent = as_strip(node_at(root, parent_path));

    if axis == parent.axis {
        let half = parent.sizes[index] / 2.0;
        let at = if after { index + 1 } else { index };
        let mut sizes = parent.sizes.clone();
        sizes[index] = half;
        let sizes = list_insert(&sizes, at, half);
        let items = list_insert(&parent.items, at, fresh);
        let mut next_focus = parent_path.to_vec();
        next_focus.push(at);
        LayoutState {
            root: node_replace(
                root.clone(),
                parent_path,
                LayoutNode::Strip(LayoutStrip { axis, items, sizes }),
            ),
            focus: Some(next_focus),
            direction: keep,
        }
    } else {
        let old = parent.items[index].clone();
        let mut next_focus = focus.to_vec();
        next_focus.push(new_index);
        LayoutState {
            root: node_replace(root.clone(), focus, wrap_split(old, fresh, axis, after)),
            focus: Some(next_focus),
            direction: keep,
        }
    }
}

/// Closes the focused pane and gives its size to a neighbour.
pub fn layout_close<T: Clone>(state: &LayoutState<T>) -> LayoutState<T> {
    let root = &state.root;
    let Some(focus) = state.focus.as_deref().filter(|focus| !focus.is_empty()) else {
        return state.clone();
    };

    let parent_path = &focus[..focus.len() - 1];
    let index = *focus.last().unwrap();
    let parent = as_strip(node_at(root, parent_path));
    let axis = parent.axis;
    let items = parent.items.clone();
    let mut sizes = parent.sizes.clone();
    let neighbor = if index > 0 { index - 1 } else { 1 };
    let gained = sizes[neighbor] + sizes[index];
    sizes[neighbor] = gained;

    let remaining_items = list_remove(&items, index);
    let remaining_sizes = list_remove(&sizes, index);
    let collapsed = remaining_items.len() == 1;
    let rebuilt = if collapsed {
        remaining_items.into_iter().next().unwrap()
    } else {
        LayoutNode::Strip(LayoutStrip {
            axis,
            items: remaining_items,
            sizes: remaining_sizes,
        })
    };

    let new_root = node_replace(root.clone(), parent_path, rebuilt);
    let neighbor_path = if collapsed {
        parent_path.to_vec()
    } else {
        let mut path = parent_path.to_vec();
        path.push(if index > 0 { index - 1 } else { 0 });
        path
    };
    let edge = if index > 0 { Edge::Last } else { Edge::First };
    let next_focus = path_descend(&new_root, &neighbor_path, edge);

    LayoutState {
        root: new_root,
        focus: Some(next_focus),
        direction: state.direction,
    }
}

/// Moves the focus to the neighbouring pane in the given direction.
pub fn layout_focus<T: Clone>(state: &LayoutState<T>, direction: Direction) -> LayoutState<T> {
    let root = &state.root;
    let Some(focus) = state.focus.as_deref().filter(|focus| !focus.is_empty()) else {
        return state.clone();
    };
    let axis = direction_axis(direction);
    let step: isize = if direction_after(direction) { 1 } else { -1 };

    let mut depth = focus.len() as isize - 1;
    while depth >= 0 {
        let level = depth as usize;
        let parent_path = &focus[..level];
        let parent = as_strip(node_at(root, parent_path));
        let target = focus[level] as isize + step;
        if axis == parent.axis && target >= 0 && (target as usize) < parent.items.len() {
            let mut path = parent_path.to_vec();
            path.push(target as usize);
            let edge = if step == 1 { Edge::First } else { Edge::Last };
            return LayoutState {
                root: root.clone(),
                focus: Some(path_descend(root, &path, edge)),
                direction: state.direction,
            };
        }
        depth -= 1;
    }
    state.clone()
}

/// Swaps the focused pane with its neighbour in the given direction.
pub fn layout_move<T: Clone>(state: &LayoutState<T>, direction: Direction) -> LayoutState<T> {
    let root = &state.root;
    let Some(focus) = state.focus.as_deref().filter(|focus| !focus.is_empty()) else {
        return state.clone();
    };
    let axis = direction_axis(direction);
    let step: isize = if direction_after(direction) { 1 } else { -1 };

    let parent_path = &focus[..focus.len() - 1];
    let parent = as_strip(node_at(root, parent_path));
    let index = *focus.last().unwrap();
    let target = index as isize + step;

    if axis == parent.axis && target >= 0 && (target as usize) < parent.items.len() {
        let target = target as usize;
        let strip_axis = parent.axis;
        let mut items = parent.items.clone();
        items.swap(index, target);
        let mut sizes = parent.sizes.clone();
        sizes.swap(index, target);
        let mut next_focus = parent_path.to_vec();
        next_focus.push(target);
        LayoutState {
            root: node_replace(
                root.clone(),
                parent_path,
                LayoutNode::Strip(LayoutStrip {
                    axis: strip_axis,
                    items,
                    sizes,
                }),
            ),
            focus: Some(next_focus),
            direction: state.direction,
        }
    } else {
        state.clone()
    }
}

/// Cycles the focused pane through [`LAYOUT_SIZE_PRESETS`].
pub fn layout_cycle_size<T: Clone>(state: &LayoutState<T>) -> LayoutState<T> {
    let root = &state.root;
    let Some(focus) = state.focus.as_deref().filter(|focus| !focus.is_empty()) else {
        return state.clone();
    };
    let parent_path = &focus[..focus.len() - 1];
    let index = *focus.last().unwrap();
    let parent = as_strip(node_at(root, parent_path));
    let size = parent.sizes[index];
    let next = LAYOUT_SIZE_PRESETS
        .iter()
        .copied()
        .find(|preset| *preset > size)
        .unwrap_or(LAYOUT_SIZE_PRESETS[0]);
    let strip_axis = parent.axis;
    let items = parent.items.clone();
    let mut sizes = parent.sizes.clone();
    sizes[index] = next;

    LayoutState {
        root: node_replace(
            root.clone(),
            parent_path,
            LayoutNode::Strip(LayoutStrip {
                axis: strip_axis,
                items,
                sizes,
            }),
        ),
        focus: Some(focus.to_vec()),
        direction: state.direction,
    }
}

/// Sets the direction the next split takes.
pub fn layout_set_direction<T: Clone>(state: &LayoutState<T>, direction: Direction) -> LayoutState<T> {
    LayoutState {
        root: state.root.clone(),
        focus: state.focus.clone(),
        direction,
    }
}

/// Every tab id in the layout, in tree order.
pub fn layout_tab_ids<T: Clone>(state: &LayoutState<T>) -> Vec<T> {
    fn collect<T: Clone>(node: &LayoutNode<T>, out: &mut Vec<T>) {
        match node {
            LayoutNode::Tab(tab) => out.push(tab.id.clone()),
            LayoutNode::Strip(strip) => {
                for item in &strip.items {
                    collect(item, out);
                }
            }
        }
    }

    let mut ids = Vec::new();
    collect(&state.root, &mut ids);
    ids
}

fn layout_path_of<T: PartialEq>(root: &LayoutNode<T>, id: &T) -> Option<Vec<usize>> {
    fn go<T: PartialEq>(node: &LayoutNode<T>, path: &[usize], id: &T) -> Option<Vec<usize>> {
        match node {
            LayoutNode::Tab(tab) => {
                if &tab.id == id {
                    Some(path.to_vec())
                } else {
                    None
                }
            }
            LayoutNode::Strip(strip) => {
                for (index, item) in strip.items.iter().enumerate() {
                    let mut child_path = path.to_vec();
                    child_path.push(index);
                    if let Some(found) = go(item, &child_path, id) {
                        return Some(found);
                    }
                }
                None
            }
        }
    }

    go(root, &[], id)
}

/// Focuses the tab with the given id, if it exists.
pub fn layout_focus_id<T: Clone + PartialEq>(state: &LayoutState<T>, id: &T) -> LayoutState<T> {
    match layout_path_of(&state.root, id) {
        Some(path) => LayoutState {
            root: state.root.clone(),
            focus: Some(path),
            direction: state.direction,
        },
        None => state.clone(),
    }
}

/// The id of the focused tab.
pub fn layout_focused_id<T: Clone>(state: &LayoutState<T>) -> T {
    let path = state.focus.as_deref().unwrap_or(&[]);
    match node_at(&state.root, path) {
        LayoutNode::Tab(tab) => tab.id.clone(),
        LayoutNode::Strip(_) => panic!("the focus points at a strip"),
    }
}

fn strip_edges(sizes: &[f64], along: i32) -> Vec<i32> {
    let mut edges = vec![0];
    let mut cumulative = 0.0;
    for size in sizes {
        cumulative += size;
        edges.push((along as f64 * cumulative).round() as i32);
    }
    edges
}

fn strip_offset(edges: &[i32], along: i32, total: i32, focus_index: Option<usize>) -> i32 {
    match focus_index {
        None => 0,
        Some(_) if total <= along => 0,
        Some(focus_index) => {
            let centre = (edges[focus_index] + edges[focus_index + 1]) / 2;
            (total - along).min(centre - along / 2).max(0)
        }
    }
}

fn place_node<T: Clone>(
    node: &LayoutNode<T>,
    focus: Option<&[usize]>,
    x: i32,
    y: i32,
    width: i32,
    height: i32,
) -> Vec<FullRect<T>> {
    match node {
        LayoutNode::Tab(tab) => vec![FullRect {
            id: tab.id.clone(),
            x,
            y,
            width,
            height,
        }],
        LayoutNode::Strip(strip) => {
            let horizontal = strip.axis == Axis::Horizontal;
            let along = if horizontal { width } else { height };
            let edges = strip_edges(&strip.sizes, along);
            let focus_index = focus.and_then(|focus| focus.first().copied());
            let offset = strip_offset(&edges, along, *edges.last().unwrap(), focus_index);
            let mut rects = Vec::new();
            for (index, item) in strip.items.iter().enumerate() {
                let start = edges[index] - offset;
                let extent = edges[index + 1] - edges[index];
                let child_focus = if focus_index == Some(index) {
                    focus.map(|focus| &focus[1..])
                } else {
                    None
                };
                if horizontal {
                    rects.extend(place_node(item, child_focus, x + start, y, extent, height));
                } else {
                    rects.extend(place_node(item, child_focus, x, y + start, width, extent));
                }
            }
            rects
        }
    }
}

fn clip_rect<T>(full: FullRect<T>, width: i32, height: i32) -> Option<LayoutRect<T>> {
    let FullRect {
        id,
        x,
        y,
        width: w,
        height: h,
    } = full;
    let left = x.max(0);
    let top = y.max(0);
    let right = (x + w).min(width);
    let bottom = (y + h).min(height);
    if right > left && bottom > top {
        Some(LayoutRect {
            id,
            x: left,
            y: top,
            width: right - left,
            height: bottom - top,
            cut_x: left - x,
            cut_y: top - y,
            full_width: w,
            full_height: h,
        })
    } else {
        None
    }
}

/// Every visible pane, clipped to `width` by `height`.
pub fn layout_rects<T: Clone>(state: &LayoutState<T>, width: i32, height: i32) -> Vec<LayoutRect<T>> {
    place_node(&state.root, state.focus.as_deref(), 0, 0, width, height)
        .into_iter()
        .filter_map(|full| clip_rect(full, width, height))
        .collect()
}
