//! One job: the split panes' state.
//!
//! A layout is a tree: a pane with an id, or a split with a direction, two
//! children and the share of the room the first child gets. The state keeps
//! that tree, the focused pane, the last id handed out, and the file each
//! pane shows. Walking the tree gives a pane's rectangle, its neighbour in a
//! direction, and the tree an operation makes: split, close, swap, resize,
//! flip, turn, equalise.
//!
//! Ids, sizes and ratios are integers, as the Racket side counts them. The
//! tree crosses the wire as JSON, its shape written out element by element.

#![allow(dead_code)]

use std::collections::BTreeMap;

use serde_json::Value;

/// The size the screen is taken to be when a neighbour is looked for.
pub const SCREEN_SIZE: i64 = 1000;

/// A layout: one pane, or a split of two layouts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Tree {
    Pane(i64),
    Split(String, Box<Tree>, Box<Tree>, i64),
}

/// A pane's place: its id and the cell it owns.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rect {
    pub id: i64,
    pub left: i64,
    pub top: i64,
    pub width: i64,
    pub height: i64,
}

/// The whole state: the tree, the focused pane, the last id, the files.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SplitState {
    pub tree: Tree,
    pub focus: i64,
    pub last_id: i64,
    pub files: BTreeMap<i64, Option<String>>,
}

impl SplitState {
    pub fn new() -> SplitState {
        SplitState {
            tree: layout_single(1),
            focus: 1,
            last_id: 1,
            files: BTreeMap::new(),
        }
    }

    /// The focused pane shows this file (or no file).
    pub fn file_set(&mut self, file: Option<String>) {
        self.files.insert(self.focus, file);
    }

    /// The file a pane shows, or none.
    pub fn file_of(&self, id: i64) -> Option<String> {
        self.files.get(&id).cloned().flatten()
    }

    /// Split the focused pane, give the new pane its file, focus it. The new
    /// pane's id is the answer.
    pub fn split_pane(&mut self, direction: &str) -> i64 {
        let id = self.last_id + 1;
        self.last_id = id;
        let file = self.file_of(self.focus);
        self.files.insert(id, file);
        self.tree = layout_split(&self.tree, self.focus, id, direction);
        self.focus = id;
        id
    }

    /// Close the focused pane; the first pane left takes the focus. False
    /// when it was the last pane.
    pub fn close_pane(&mut self) -> bool {
        match layout_close(&self.tree, self.focus) {
            None => false,
            Some(rest) => {
                self.files.remove(&self.focus);
                self.focus = layout_ids(&rest).first().copied().unwrap_or(1);
                self.tree = rest;
                true
            }
        }
    }

    /// The pane next to the focused one in a direction, or none.
    pub fn neighbour(&self, direction: &str) -> Option<i64> {
        layout_neighbour(&self.tree, self.focus, direction, SCREEN_SIZE, SCREEN_SIZE)
    }

    /// Focus the neighbour; false when there is none.
    pub fn focus_pane(&mut self, direction: &str) -> bool {
        match self.neighbour(direction) {
            Some(other) => {
                self.focus = other;
                true
            }
            None => false,
        }
    }

    /// Swap the focused pane with its neighbour; false when there is none.
    pub fn swap_pane(&mut self, direction: &str) -> bool {
        match self.neighbour(direction) {
            Some(other) => {
                self.tree = layout_swap(&self.tree, self.focus, other);
                true
            }
            None => false,
        }
    }

    /// Resize along an axis by a delta; true when the tree changed.
    pub fn resize_pane(&mut self, axis: &str, delta: i64) -> bool {
        let before = self.tree.clone();
        self.tree = layout_resize(&self.tree, self.focus, axis, delta);
        self.tree != before
    }

    /// Mirror the split around the focused pane.
    pub fn flip_pane(&mut self) -> bool {
        self.tree = layout_flip(&self.tree, self.focus);
        true
    }

    /// Turn the split around the focused pane from side by side to stacked.
    pub fn turn_pane(&mut self) -> bool {
        self.tree = layout_turn(&self.tree, self.focus);
        true
    }

    /// Give every split an equal share.
    pub fn equalise_panes(&mut self) -> bool {
        self.tree = layout_equalise(&self.tree);
        true
    }
}

impl Default for SplitState {
    fn default() -> SplitState {
        SplitState::new()
    }
}

/// A pane with this id.
pub fn layout_single(id: i64) -> Tree {
    Tree::Pane(id)
}

/// Split the pane with `focus` into itself and a new pane, in a direction.
pub fn layout_split(tree: &Tree, focus: i64, new_id: i64, direction: &str) -> Tree {
    match tree {
        Tree::Pane(id) => {
            if *id == focus {
                Tree::Split(
                    direction.to_string(),
                    Box::new(Tree::Pane(*id)),
                    Box::new(Tree::Pane(new_id)),
                    50,
                )
            } else {
                Tree::Pane(*id)
            }
        }
        Tree::Split(d, first, second, ratio) => Tree::Split(
            d.clone(),
            Box::new(layout_split(first, focus, new_id, direction)),
            Box::new(layout_split(second, focus, new_id, direction)),
            *ratio,
        ),
    }
}

/// The tree without the pane with this id; none when it was the last pane.
pub fn layout_close(tree: &Tree, id: i64) -> Option<Tree> {
    match tree {
        Tree::Pane(pane) => {
            if *pane == id {
                None
            } else {
                Some(Tree::Pane(*pane))
            }
        }
        Tree::Split(d, first, second, ratio) => {
            let first_tree = layout_close(first, id);
            let second_tree = layout_close(second, id);
            match (first_tree, second_tree) {
                (None, None) => None,
                (None, Some(rest)) => Some(rest),
                (Some(rest), None) => Some(rest),
                (Some(one), Some(two)) => {
                    Some(Tree::Split(d.clone(), Box::new(one), Box::new(two), *ratio))
                }
            }
        }
    }
}

/// Every pane id, left to right and top to bottom.
pub fn layout_ids(tree: &Tree) -> Vec<i64> {
    match tree {
        Tree::Pane(id) => vec![*id],
        Tree::Split(_, first, second, _) => {
            let mut ids = layout_ids(first);
            ids.extend(layout_ids(second));
            ids
        }
    }
}

/// The first child's size: its share, at least one cell and never all of it.
fn first_size(size: i64, ratio: i64) -> i64 {
    let share = size * ratio / 100;
    share.min(size - 1).max(1)
}

/// Every pane's rectangle, in a cell of the given size.
pub fn layout_rects(tree: &Tree, left: i64, top: i64, width: i64, height: i64) -> Vec<Rect> {
    match tree {
        Tree::Pane(id) => vec![Rect {
            id: *id,
            left,
            top,
            width,
            height,
        }],
        Tree::Split(d, first, second, ratio) => {
            if d.as_str() == "right" {
                let first_width = first_size(width, *ratio);
                let mut rects = layout_rects(first, left, top, first_width, height);
                rects.extend(layout_rects(
                    second,
                    left + first_width,
                    top,
                    width - first_width,
                    height,
                ));
                rects
            } else {
                let first_height = first_size(height, *ratio);
                let mut rects = layout_rects(first, left, top, width, first_height);
                rects.extend(layout_rects(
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
}

fn overlap(start_a: i64, size_a: i64, start_b: i64, size_b: i64) -> bool {
    start_a < start_b + size_b && start_a + size_a > start_b
}

fn adjacent(here: &Rect, other: &Rect, direction: &str) -> bool {
    match direction {
        "left" => {
            other.left + other.width == here.left
                && overlap(other.top, other.height, here.top, here.height)
        }
        "right" => {
            other.left == here.left + here.width
                && overlap(other.top, other.height, here.top, here.height)
        }
        "up" => {
            other.top + other.height == here.top
                && overlap(other.left, other.width, here.left, here.width)
        }
        _ => {
            other.top == here.top + here.height
                && overlap(other.left, other.width, here.left, here.width)
        }
    }
}

fn distance(here: &Rect, other: &Rect, direction: &str) -> i64 {
    if direction == "left" || direction == "right" {
        ((here.top + here.height / 2) - (other.top + other.height / 2)).abs()
    } else {
        ((here.left + here.width / 2) - (other.left + other.width / 2)).abs()
    }
}

/// The nearest pane beside this one in a direction, or none.
pub fn layout_neighbour(
    tree: &Tree,
    id: i64,
    direction: &str,
    width: i64,
    height: i64,
) -> Option<i64> {
    let rects = layout_rects(tree, 0, 0, width, height);
    let here = rects.iter().find(|rect| rect.id == id)?;
    let mut best: Option<(&Rect, i64)> = None;
    for other in rects.iter().filter(|other| adjacent(here, other, direction)) {
        let away = distance(here, other, direction);
        if best.map_or(true, |(_, best_away)| away < best_away) {
            best = Some((other, away));
        }
    }
    best.map(|(rect, _)| rect.id)
}

fn ratio_clamped(ratio: i64) -> i64 {
    ratio.max(10).min(90)
}

fn controls(tree: &Tree, id: i64, direction: &str) -> bool {
    match tree {
        Tree::Pane(_) => false,
        Tree::Split(d, first, second, _) => {
            (d.as_str() == direction && layout_ids(tree).contains(&id))
                || controls(first, id, direction)
                || controls(second, id, direction)
        }
    }
}

/// Resize the split that controls the pane along an axis.
pub fn layout_resize(tree: &Tree, id: i64, axis: &str, delta: i64) -> Tree {
    let direction = if axis == "width" { "right" } else { "down" };
    match tree {
        Tree::Pane(_) => tree.clone(),
        Tree::Split(d, first, second, ratio) => {
            let in_first = layout_ids(first).contains(&id);
            let in_second = layout_ids(second).contains(&id);
            if !in_first && !in_second {
                return tree.clone();
            }
            let child = if in_first { first } else { second };
            if controls(child, id, direction) {
                if in_first {
                    Tree::Split(
                        d.clone(),
                        Box::new(layout_resize(child, id, axis, delta)),
                        second.clone(),
                        *ratio,
                    )
                } else {
                    Tree::Split(
                        d.clone(),
                        first.clone(),
                        Box::new(layout_resize(child, id, axis, delta)),
                        *ratio,
                    )
                }
            } else if d.as_str() == direction {
                Tree::Split(
                    d.clone(),
                    first.clone(),
                    second.clone(),
                    ratio_clamped(if in_first {
                        *ratio + delta
                    } else {
                        *ratio - delta
                    }),
                )
            } else {
                tree.clone()
            }
        }
    }
}

/// Exchange two panes wherever they are.
pub fn layout_swap(tree: &Tree, id_a: i64, id_b: i64) -> Tree {
    match tree {
        Tree::Pane(id) => {
            if *id == id_a {
                Tree::Pane(id_b)
            } else if *id == id_b {
                Tree::Pane(id_a)
            } else {
                Tree::Pane(*id)
            }
        }
        Tree::Split(d, first, second, ratio) => Tree::Split(
            d.clone(),
            Box::new(layout_swap(first, id_a, id_b)),
            Box::new(layout_swap(second, id_a, id_b)),
            *ratio,
        ),
    }
}

/// Edit the parent of a pane: the split whose child is that pane.
fn edit_parent<F: Fn(&Tree) -> Tree>(tree: &Tree, id: i64, edit: &F) -> Tree {
    match tree {
        Tree::Pane(_) => tree.clone(),
        Tree::Split(d, first, second, ratio) => {
            if **first == Tree::Pane(id) || **second == Tree::Pane(id) {
                edit(tree)
            } else {
                Tree::Split(
                    d.clone(),
                    Box::new(edit_parent(first, id, edit)),
                    Box::new(edit_parent(second, id, edit)),
                    *ratio,
                )
            }
        }
    }
}

/// Mirror the split around a pane: the children trade places.
pub fn layout_flip(tree: &Tree, id: i64) -> Tree {
    edit_parent(tree, id, &|node| match node {
        Tree::Split(d, first, second, ratio) => Tree::Split(
            d.clone(),
            second.clone(),
            first.clone(),
            100 - *ratio,
        ),
        Tree::Pane(pane) => Tree::Pane(*pane),
    })
}

/// Turn the split around a pane: side by side becomes stacked.
pub fn layout_turn(tree: &Tree, id: i64) -> Tree {
    edit_parent(tree, id, &|node| match node {
        Tree::Split(d, first, second, ratio) => Tree::Split(
            (if d.as_str() == "right" { "down" } else { "right" }).to_string(),
            first.clone(),
            second.clone(),
            *ratio,
        ),
        Tree::Pane(pane) => Tree::Pane(*pane),
    })
}

/// Every split at half.
pub fn layout_equalise(tree: &Tree) -> Tree {
    match tree {
        Tree::Pane(_) => tree.clone(),
        Tree::Split(d, first, second, _) => Tree::Split(
            d.clone(),
            Box::new(layout_equalise(first)),
            Box::new(layout_equalise(second)),
            50,
        ),
    }
}

/// A tree as JSON: ["pane", id] or ["split", direction, first, second, ratio].
pub fn tree_to_json(tree: &Tree) -> Value {
    match tree {
        Tree::Pane(id) => Value::Array(vec![
            Value::String("pane".to_string()),
            Value::Number((*id).into()),
        ]),
        Tree::Split(d, first, second, ratio) => Value::Array(vec![
            Value::String("split".to_string()),
            Value::String(d.clone()),
            tree_to_json(first),
            tree_to_json(second),
            Value::Number((*ratio).into()),
        ]),
    }
}

/// A tree read from JSON, or none when the shape is not a tree.
pub fn tree_from_json(value: &Value) -> Option<Tree> {
    let fields = value.as_array()?;
    match fields.first()?.as_str()? {
        "pane" => Some(Tree::Pane(fields.get(1)?.as_i64()?)),
        "split" if fields.len() >= 5 => Some(Tree::Split(
            fields[1].as_str()?.to_string(),
            Box::new(tree_from_json(&fields[2])?),
            Box::new(tree_from_json(&fields[3])?),
            fields[4].as_i64()?,
        )),
        _ => None,
    }
}

/// The state as JSON: tree, focus, last id and the files as [id, file] pairs,
/// false for a pane with no file.
pub fn state_to_json(state: &SplitState) -> String {
    let files: Vec<Value> = state
        .files
        .iter()
        .map(|(id, file)| {
            Value::Array(vec![
                Value::Number((*id).into()),
                match file {
                    Some(file) => Value::String(file.clone()),
                    None => Value::Bool(false),
                },
            ])
        })
        .collect();
    let mut members = serde_json::Map::new();
    members.insert("tree".to_string(), tree_to_json(&state.tree));
    members.insert("focus".to_string(), Value::Number(state.focus.into()));
    members.insert(
        "last-id".to_string(),
        Value::Number(state.last_id.into()),
    );
    members.insert("files".to_string(), Value::Array(files));
    Value::Object(members).to_string()
}

/// The state read from JSON; a missing or broken field keeps its first value.
pub fn state_from_json(text: &str) -> SplitState {
    let value: Value = serde_json::from_str(text).unwrap_or(Value::Null);
    let mut state = SplitState::new();
    let members = match &value {
        Value::Object(members) => members,
        _ => return state,
    };
    if let Some(tree) = members.get("tree").and_then(tree_from_json) {
        state.tree = tree;
    }
    if let Some(focus) = members.get("focus").and_then(Value::as_i64) {
        state.focus = focus;
    }
    if let Some(last_id) = members.get("last-id").and_then(Value::as_i64) {
        state.last_id = last_id;
    }
    if let Some(Value::Array(files)) = members.get("files") {
        state.files.clear();
        for entry in files {
            if let Value::Array(pair) = entry {
                if let Some(id) = pair.first().and_then(Value::as_i64) {
                    let file = match pair.get(1) {
                        Some(Value::String(file)) => Some(file.clone()),
                        _ => None,
                    };
                    state.files.insert(id, file);
                }
            }
        }
    }
    state
}

fn arg<'a>(args: &'a [(String, String)], name: &str) -> &'a str {
    args.iter()
        .find(|(key, _)| key == name)
        .map(|(_, value)| value.as_str())
        .unwrap_or("")
}

fn number(text: &str) -> i64 {
    text.trim().parse::<i64>().unwrap_or(0)
}

fn truth(value: bool) -> String {
    if value {
        "1".to_string()
    } else {
        "0".to_string()
    }
}

/// One request: an action on a state. The answer is the state after it, and
/// the action's own fields (a new id, a file, whether it changed something).
pub fn call(
    state_json: &str,
    action: &str,
    args: &[(String, String)],
) -> (String, Vec<(String, String)>) {
    let mut state = state_from_json(state_json);
    let mut data: Vec<(String, String)> = Vec::new();
    match action {
        "file-set" => {
            let file = if arg(args, "has-file") == "1" {
                Some(arg(args, "file").to_string())
            } else {
                None
            };
            state.file_set(file);
        }
        "file-of" => match state.file_of(number(arg(args, "id"))) {
            Some(file) => {
                data.push(("has-file".to_string(), "1".to_string()));
                data.push(("file".to_string(), file));
            }
            None => {
                data.push(("has-file".to_string(), "0".to_string()));
                data.push(("file".to_string(), String::new()));
            }
        },
        "split" => {
            let id = state.split_pane(arg(args, "direction"));
            data.push(("id".to_string(), id.to_string()));
        }
        "close" => data.push(("ok".to_string(), truth(state.close_pane()))),
        "focus" => data.push(("ok".to_string(), truth(state.focus_pane(arg(args, "direction"))))),
        "swap" => data.push(("ok".to_string(), truth(state.swap_pane(arg(args, "direction"))))),
        "resize" => data.push((
            "ok".to_string(),
            truth(state.resize_pane(arg(args, "axis"), number(arg(args, "delta")))),
        )),
        "flip" => {
            state.flip_pane();
            data.push(("ok".to_string(), "1".to_string()));
        }
        "turn" => {
            state.turn_pane();
            data.push(("ok".to_string(), "1".to_string()));
        }
        "equalise" => {
            state.equalise_panes();
            data.push(("ok".to_string(), "1".to_string()));
        }
        _ => data.push(("ok".to_string(), "0".to_string())),
    }
    (state_to_json(&state), data)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pane(id: i64) -> Tree {
        Tree::Pane(id)
    }

    fn split(direction: &str, first: Tree, second: Tree, ratio: i64) -> Tree {
        Tree::Split(
            direction.to_string(),
            Box::new(first),
            Box::new(second),
            ratio,
        )
    }

    fn ratio_of(tree: &Tree) -> i64 {
        match tree {
            Tree::Pane(_) => 0,
            Tree::Split(_, _, _, ratio) => *ratio,
        }
    }

    #[test]
    fn a_new_state_is_one_pane() {
        let state = SplitState::new();
        assert_eq!(state.tree, pane(1));
        assert_eq!(state.focus, 1);
        assert_eq!(state.last_id, 1);
        assert!(state.files.is_empty());
    }

    #[test]
    fn splitting_right_puts_the_new_pane_second_and_focuses_it() {
        let mut state = SplitState::new();
        let id = state.split_pane("right");
        assert_eq!(id, 2);
        assert_eq!(state.tree, split("right", pane(1), pane(2), 50));
        assert_eq!(state.focus, 2);
        assert_eq!(state.last_id, 2);
    }

    #[test]
    fn splitting_down_nests_in_the_focused_pane() {
        let mut state = SplitState::new();
        state.split_pane("right");
        state.split_pane("down");
        assert_eq!(
            state.tree,
            split("right", pane(1), split("down", pane(2), pane(3), 50), 50)
        );
        assert_eq!(state.focus, 3);
    }

    #[test]
    fn a_new_pane_keeps_the_focused_file() {
        let mut state = SplitState::new();
        state.file_set(Some("one.txt".to_string()));
        let id = state.split_pane("right");
        assert_eq!(state.file_of(1), Some("one.txt".to_string()));
        assert_eq!(state.file_of(id), Some("one.txt".to_string()));
        assert_eq!(state.file_of(99), None);
    }

    #[test]
    fn setting_no_file_is_remembered_as_no_file() {
        let mut state = SplitState::new();
        state.file_set(None);
        assert_eq!(state.file_of(1), None);
        assert!(state.files.contains_key(&1));
    }

    #[test]
    fn closing_the_last_pane_is_refused() {
        let mut state = SplitState::new();
        assert!(!state.close_pane());
        assert_eq!(state.tree, pane(1));
    }

    #[test]
    fn closing_a_pane_drops_it_and_focuses_the_first_left() {
        let mut state = SplitState::new();
        state.split_pane("right");
        state.file_set(Some("two.txt".to_string()));
        assert!(state.close_pane());
        assert_eq!(state.tree, pane(1));
        assert_eq!(state.focus, 1);
        assert_eq!(state.file_of(2), None);
    }

    #[test]
    fn closing_a_middle_pane_keeps_the_rest() {
        let mut state = SplitState::new();
        state.split_pane("right");
        state.split_pane("down");
        state.focus = 2;
        assert!(state.close_pane());
        assert_eq!(state.tree, split("right", pane(1), pane(3), 50));
        assert_eq!(state.focus, 1);
    }

    #[test]
    fn a_neighbour_is_found_across_a_split() {
        let mut state = SplitState::new();
        state.split_pane("right");
        assert_eq!(state.neighbour("left"), Some(1));
        assert_eq!(state.neighbour("right"), None);
        assert_eq!(state.neighbour("up"), None);
        state.focus = 1;
        assert_eq!(state.neighbour("right"), Some(2));
        assert_eq!(state.neighbour("left"), None);
    }

    #[test]
    fn a_stacked_neighbour_is_above_or_below() {
        let mut state = SplitState::new();
        state.split_pane("down");
        assert_eq!(state.neighbour("up"), Some(1));
        state.focus = 1;
        assert_eq!(state.neighbour("down"), Some(2));
    }

    #[test]
    fn focusing_moves_only_when_there_is_a_neighbour() {
        let mut state = SplitState::new();
        state.split_pane("right");
        assert!(state.focus_pane("left"));
        assert_eq!(state.focus, 1);
        assert!(!state.focus_pane("left"));
        assert_eq!(state.focus, 1);
    }

    #[test]
    fn swapping_exchanges_the_two_panes() {
        let mut state = SplitState::new();
        state.split_pane("right");
        assert!(state.swap_pane("left"));
        assert_eq!(state.tree, split("right", pane(2), pane(1), 50));
        assert_eq!(state.focus, 2);
        assert!(!state.swap_pane("up"));
    }

    #[test]
    fn resizing_grows_the_side_holding_the_focus() {
        let mut state = SplitState::new();
        state.split_pane("right");
        assert!(state.resize_pane("width", 10));
        assert_eq!(state.tree, split("right", pane(1), pane(2), 40));
        state.focus = 1;
        assert!(state.resize_pane("width", 10));
        assert_eq!(state.tree, split("right", pane(1), pane(2), 50));
    }

    #[test]
    fn resizing_the_other_axis_does_nothing() {
        let mut state = SplitState::new();
        state.split_pane("right");
        assert!(!state.resize_pane("height", 10));
    }

    #[test]
    fn a_ratio_stays_between_ten_and_ninety() {
        let mut state = SplitState::new();
        state.split_pane("right");
        state.focus = 1;
        assert!(state.resize_pane("width", 1000));
        assert_eq!(ratio_of(&state.tree), 90);
        assert!(!state.resize_pane("width", 10));
        assert!(state.resize_pane("width", -1000));
        assert_eq!(ratio_of(&state.tree), 10);
    }

    #[test]
    fn flipping_mirrors_the_parent_of_the_focus() {
        let mut state = SplitState::new();
        state.split_pane("right");
        state.focus = 1;
        state.resize_pane("width", 10);
        assert_eq!(ratio_of(&state.tree), 60);
        assert!(state.flip_pane());
        assert_eq!(state.tree, split("right", pane(2), pane(1), 40));
    }

    #[test]
    fn turning_swaps_the_split_axis() {
        let mut state = SplitState::new();
        state.split_pane("right");
        assert!(state.turn_pane());
        assert_eq!(state.tree, split("down", pane(1), pane(2), 50));
        assert!(state.turn_pane());
        assert_eq!(state.tree, split("right", pane(1), pane(2), 50));
    }

    #[test]
    fn equalising_sets_every_ratio_to_half() {
        fn all_half(tree: &Tree) -> bool {
            match tree {
                Tree::Pane(_) => true,
                Tree::Split(_, first, second, ratio) => {
                    *ratio == 50 && all_half(first) && all_half(second)
                }
            }
        }
        let mut state = SplitState::new();
        state.split_pane("right");
        state.split_pane("down");
        state.focus = 1;
        state.resize_pane("width", 20);
        assert!(!all_half(&state.tree));
        assert!(state.equalise_panes());
        assert!(all_half(&state.tree));
    }

    #[test]
    fn ids_are_read_left_to_right_and_top_to_bottom() {
        let tree = split("right", split("down", pane(1), pane(2), 50), pane(3), 50);
        assert_eq!(layout_ids(&tree), vec![1, 2, 3]);
    }

    #[test]
    fn rectangles_share_the_screen_by_ratio() {
        let tree = split("right", pane(1), pane(2), 50);
        assert_eq!(
            layout_rects(&tree, 0, 0, 1000, 1000),
            vec![
                Rect {
                    id: 1,
                    left: 0,
                    top: 0,
                    width: 500,
                    height: 1000
                },
                Rect {
                    id: 2,
                    left: 500,
                    top: 0,
                    width: 500,
                    height: 1000
                },
            ]
        );
    }

    #[test]
    fn a_tiny_ratio_still_gives_the_first_pane_a_cell() {
        let tree = split("right", pane(1), pane(2), 1);
        let rects = layout_rects(&tree, 0, 0, 100, 10);
        assert_eq!(rects[0].width, 1);
        assert_eq!(rects[1].width, 99);
    }

    #[test]
    fn a_state_crosses_the_wire_as_json() {
        let mut state = SplitState::new();
        state.file_set(Some("a b.txt".to_string()));
        state.split_pane("right");
        state.resize_pane("width", 10);
        let text = state_to_json(&state);
        assert_eq!(state_from_json(&text), state);
    }

    #[test]
    fn a_file_with_no_file_crosses_the_wire_too() {
        let mut state = SplitState::new();
        state.file_set(None);
        let read = state_from_json(&state_to_json(&state));
        assert!(read.files.contains_key(&1));
        assert_eq!(read.file_of(1), None);
    }

    #[test]
    fn a_bad_state_text_reads_as_a_fresh_state() {
        assert_eq!(state_from_json("not json"), SplitState::new());
        assert_eq!(state_from_json("{}"), SplitState::new());
    }

    #[test]
    fn a_call_splits_and_answers_the_new_id() {
        let (after, data) = call(
            &state_to_json(&SplitState::new()),
            "split",
            &[("direction".to_string(), "right".to_string())],
        );
        let state = state_from_json(&after);
        assert_eq!(state.tree, split("right", pane(1), pane(2), 50));
        assert_eq!(state.focus, 2);
        assert!(data.contains(&("id".to_string(), "2".to_string())));
    }

    #[test]
    fn a_call_files_the_focused_pane() {
        let (after, _) = call(
            &state_to_json(&SplitState::new()),
            "file-set",
            &[
                ("file".to_string(), "x.txt".to_string()),
                ("has-file".to_string(), "1".to_string()),
            ],
        );
        let (_, data) = call(
            &after,
            "file-of",
            &[("id".to_string(), "1".to_string())],
        );
        assert!(data.contains(&("file".to_string(), "x.txt".to_string())));
        assert!(data.contains(&("has-file".to_string(), "1".to_string())));
    }

    #[test]
    fn a_call_that_changes_nothing_says_so() {
        let text = state_to_json(&SplitState::new());
        let (_, data) = call(&text, "close", &[]);
        assert_eq!(data, vec![("ok".to_string(), "0".to_string())]);
    }
}
