//! One job: the undo tree -- the versions of a file as a tree of commits.
//!
//! Git's `rev-list --parents` gives every version and its parent, and `log`
//! gives each one's time and subject. From those this module builds the tree
//! (which version is a child of which, the roots, and every version in age
//! order), places it in rows and columns for the undo view, and walks it:
//! a version's parent, its next version, and the newest one.
//!
//! The meaning side keeps the tree as the Racket hashes and lists the undo
//! view reads; every answer about it is computed here and crosses the wire as
//! JSON, a list of entries rather than an object so any commit id can be a key.
#![allow(dead_code)]

use std::collections::HashMap;

use serde_json::Value;

/// One version in the tree: its commit id, the parent it has in the tree (or
/// none), its time in seconds and its subject line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Node {
    pub id: String,
    pub parent: Option<String>,
    pub time: i64,
    pub subject: String,
}

/// The undo tree of one file: its versions by id, the children of each id,
/// the roots, and every id from oldest to newest.
#[derive(Clone, Debug, Default)]
pub struct Tree {
    pub nodes: HashMap<String, Node>,
    pub kids: HashMap<String, Vec<String>>,
    pub roots: Vec<String>,
    pub order: Vec<String>,
}

/// A version is older when it has an earlier time; at the same time the
/// smaller id is older, so the order never depends on how git listed them.
pub fn older(a: &str, b: &str, nodes: &HashMap<String, Node>) -> bool {
    let ta = nodes.get(a).map(|node| node.time).unwrap_or(0);
    let tb = nodes.get(b).map(|node| node.time).unwrap_or(0);
    if ta == tb {
        a < b
    } else {
        ta < tb
    }
}

fn sort_ids(ids: &mut [String], nodes: &HashMap<String, Node>) {
    ids.sort_by(|a, b| {
        if older(a, b, nodes) {
            std::cmp::Ordering::Less
        } else if older(b, a, nodes) {
            std::cmp::Ordering::Greater
        } else {
            std::cmp::Ordering::Equal
        }
    });
}

impl Tree {
    /// The tree from the two texts git wrote: `rev-list --parents` lines and
    /// `log --format=%H%x09%at%x09%s` lines. A version whose parent is not in
    /// the tree is a root.
    pub fn from_history(revs: &str, meta: &str) -> Tree {
        let mut info: HashMap<String, (i64, String)> = HashMap::new();
        for line in meta.split('\n') {
            let fields: Vec<&str> = line.split('\t').collect();
            if fields.len() >= 3 {
                let time = fields[1].trim().parse::<i64>().unwrap_or(0);
                info.insert(fields[0].to_string(), (time, fields[2].to_string()));
            }
        }
        let mut nodes: HashMap<String, Node> = HashMap::new();
        for line in revs.split('\n') {
            let words: Vec<&str> = line.split_whitespace().collect();
            if words.is_empty() {
                continue;
            }
            let id = words[0].to_string();
            let (time, subject) = info.get(&id).cloned().unwrap_or((0, String::new()));
            nodes.insert(
                id.clone(),
                Node {
                    id,
                    parent: words.get(1).map(|parent| parent.to_string()),
                    time,
                    subject,
                },
            );
        }
        let mut kids: HashMap<String, Vec<String>> = HashMap::new();
        let mut roots: Vec<String> = Vec::new();
        for node in nodes.values() {
            match &node.parent {
                Some(parent) if nodes.contains_key(parent) => {
                    kids.entry(parent.clone()).or_default().push(node.id.clone());
                }
                _ => roots.push(node.id.clone()),
            }
        }
        for children in kids.values_mut() {
            sort_ids(children, &nodes);
        }
        sort_ids(&mut roots, &nodes);
        let mut order: Vec<String> = nodes.keys().cloned().collect();
        sort_ids(&mut order, &nodes);
        Tree {
            nodes,
            kids,
            roots,
            order,
        }
    }
}

/// Put one version at a column and row, then each of its children below it:
/// the first child on its own row, the next ones below the deepest row the
/// earlier children reached. Answers the last row used.
pub fn place(
    pos: &mut HashMap<String, (usize, usize)>,
    kids: &HashMap<String, Vec<String>>,
    id: &str,
    col: usize,
    row: usize,
) -> usize {
    pos.insert(id.to_string(), (col, row));
    let children = kids.get(id).cloned().unwrap_or_default();
    let mut first = true;
    let mut last = row;
    for child in children {
        let child_row = if first { row } else { last + 1 };
        let reached = place(pos, kids, &child, col + 1, child_row);
        first = false;
        last = last.max(reached);
    }
    last
}

/// Where every version goes, and how many rows and columns that takes: each
/// root starts a new block of rows, and a version sits one column right of
/// its parent.
pub fn layout(
    kids: &HashMap<String, Vec<String>>,
    roots: &[String],
) -> (HashMap<String, (usize, usize)>, usize, usize) {
    let mut pos = HashMap::new();
    let mut row = 0;
    for root in roots {
        row = place(&mut pos, kids, root, 0, row) + 1;
    }
    let rows = 1 + pos.values().map(|&(_, r)| r).max().unwrap_or(0);
    let cols = 1 + pos.values().map(|&(c, _)| c).max().unwrap_or(0);
    (pos, rows, cols)
}

/// A version's parent, when the parent is itself in the tree.
pub fn parent_of(nodes: &HashMap<String, Node>, id: &str) -> Option<String> {
    nodes
        .get(id)
        .and_then(|node| node.parent.clone())
        .filter(|parent| nodes.contains_key(parent))
}

/// The version after this one: the child the view prefers when it is still
/// there, else the last child. None at a leaf.
pub fn next_of(
    kids: &HashMap<String, Vec<String>>,
    prefer: &str,
    id: &str,
) -> Option<String> {
    let children = kids.get(id)?;
    if children.is_empty() {
        return None;
    }
    if !prefer.is_empty() && children.iter().any(|child| child == prefer) {
        return Some(prefer.to_string());
    }
    children.last().cloned()
}

/// The newest version: the last of the age order.
pub fn newest(order: &[String]) -> Option<String> {
    order.last().cloned()
}

fn items(text: &str) -> Vec<Value> {
    match serde_json::from_str::<Value>(text) {
        Ok(Value::Array(items)) => items,
        _ => Vec::new(),
    }
}

fn text_at(item: &Value, at: usize) -> String {
    item.get(at)
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string()
}

fn number_at(item: &Value, at: usize) -> usize {
    item.get(at).and_then(Value::as_u64).unwrap_or(0) as usize
}

/// The versions from the wire: `[id, parent, time, subject]` entries, a
/// parent of "" meaning none.
pub fn nodes_from_json(text: &str) -> HashMap<String, Node> {
    let mut nodes = HashMap::new();
    for item in items(text) {
        let id = text_at(&item, 0);
        if id.is_empty() {
            continue;
        }
        let parent = text_at(&item, 1);
        nodes.insert(
            id.clone(),
            Node {
                id,
                parent: if parent.is_empty() {
                    None
                } else {
                    Some(parent)
                },
                time: item.get(2).and_then(Value::as_i64).unwrap_or(0),
                subject: text_at(&item, 3),
            },
        );
    }
    nodes
}

/// The children from the wire: `[id, [child, ...]]` entries.
pub fn kids_from_json(text: &str) -> HashMap<String, Vec<String>> {
    let mut kids = HashMap::new();
    for item in items(text) {
        let id = text_at(&item, 0);
        if id.is_empty() {
            continue;
        }
        let children = match item.get(1) {
            Some(Value::Array(ids)) => ids
                .iter()
                .filter_map(|value| value.as_str().map(str::to_string))
                .collect(),
            _ => Vec::new(),
        };
        kids.insert(id, children);
    }
    kids
}

/// The positions from the wire: `[id, col, row]` entries.
pub fn pos_from_json(text: &str) -> HashMap<String, (usize, usize)> {
    let mut pos = HashMap::new();
    for item in items(text) {
        let id = text_at(&item, 0);
        if id.is_empty() {
            continue;
        }
        pos.insert(id, (number_at(&item, 1), number_at(&item, 2)));
    }
    pos
}

/// The ids from the wire: a JSON list of strings.
pub fn order_from_json(text: &str) -> Vec<String> {
    items(text)
        .iter()
        .filter_map(|value| value.as_str().map(str::to_string))
        .collect()
}

fn sorted_ids<'a, T>(map: &'a HashMap<String, T>) -> Vec<&'a String> {
    let mut ids: Vec<&String> = map.keys().collect();
    ids.sort();
    ids
}

/// The versions as the wire carries them, in id order.
pub fn nodes_to_json(nodes: &HashMap<String, Node>) -> String {
    let entries: Vec<Value> = sorted_ids(nodes)
        .into_iter()
        .map(|id| {
            let node = &nodes[id];
            Value::Array(vec![
                Value::String(node.id.clone()),
                Value::String(node.parent.clone().unwrap_or_default()),
                Value::from(node.time),
                Value::String(node.subject.clone()),
            ])
        })
        .collect();
    Value::Array(entries).to_string()
}

/// The children as the wire carries them, in id order.
pub fn kids_to_json(kids: &HashMap<String, Vec<String>>) -> String {
    let entries: Vec<Value> = sorted_ids(kids)
        .into_iter()
        .map(|id| {
            let children: Vec<Value> = kids[id]
                .iter()
                .map(|child| Value::String(child.clone()))
                .collect();
            Value::Array(vec![Value::String(id.clone()), Value::Array(children)])
        })
        .collect();
    Value::Array(entries).to_string()
}

/// The positions as the wire carries them: `[id, col, row]` entries, in id
/// order.
pub fn pos_to_json(pos: &HashMap<String, (usize, usize)>) -> String {
    let entries: Vec<Value> = sorted_ids(pos)
        .into_iter()
        .map(|id| {
            let (col, row) = pos[id];
            Value::Array(vec![
                Value::String(id.clone()),
                Value::from(col),
                Value::from(row),
            ])
        })
        .collect();
    Value::Array(entries).to_string()
}

/// The ids as the wire carries them.
pub fn order_to_json(order: &[String]) -> String {
    let entries: Vec<Value> = order
        .iter()
        .map(|id| Value::String(id.clone()))
        .collect();
    Value::Array(entries).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn version(id: &str, parent: Option<&str>, time: i64) -> Node {
        Node {
            id: id.to_string(),
            parent: parent.map(str::to_string),
            time,
            subject: format!("{} subject", id),
        }
    }

    fn sample() -> HashMap<String, Node> {
        let mut nodes = HashMap::new();
        for node in [
            version("a", None, 1),
            version("b", Some("a"), 2),
            version("c", Some("a"), 3),
            version("d", Some("b"), 4),
        ] {
            nodes.insert(node.id.clone(), node);
        }
        nodes
    }

    #[test]
    fn a_history_becomes_a_tree() {
        let revs = "d b\nb a\nc a\na\n";
        let meta = "a\t1\tfirst\nb\t2\tsecond\nc\t3\tthird\nd\t4\tfourth\n";
        let tree = Tree::from_history(revs, meta);
        assert_eq!(tree.order, vec!["a", "b", "c", "d"]);
        assert_eq!(tree.roots, vec!["a"]);
        assert_eq!(tree.kids["a"], vec!["b", "c"]);
        assert_eq!(tree.kids["b"], vec!["d"]);
        assert!(!tree.kids.contains_key("d"));
        assert_eq!(tree.nodes["d"].parent.as_deref(), Some("b"));
        assert_eq!(tree.nodes["d"].time, 4);
        assert_eq!(tree.nodes["d"].subject, "fourth");
    }

    #[test]
    fn a_parent_outside_the_tree_makes_a_root() {
        let tree = Tree::from_history("y x\nx ghost\n", "x\t2\tx\ny\t1\ty\n");
        assert_eq!(tree.order, vec!["y", "x"]);
        assert_eq!(tree.roots, vec!["x"]);
        assert_eq!(tree.kids["x"], vec!["y"]);
        assert_eq!(tree.nodes["y"].parent.as_deref(), Some("x"));
    }

    #[test]
    fn the_same_time_orders_by_id() {
        let tree = Tree::from_history("z\ny\n", "z\t5\tz\ny\t5\ty\n");
        assert_eq!(tree.order, vec!["y", "z"]);
        assert_eq!(tree.roots, vec!["y", "z"]);
        assert!(older("y", "z", &tree.nodes));
        assert!(!older("z", "y", &tree.nodes));
    }

    #[test]
    fn a_version_without_a_log_line_has_no_time_or_subject() {
        let tree = Tree::from_history("a\nb\n", "a\t7\tseventh\n");
        assert_eq!(tree.order, vec!["b", "a"]);
        assert_eq!(tree.nodes["b"].time, 0);
        assert_eq!(tree.nodes["b"].subject, "");
        assert_eq!(tree.nodes["a"].time, 7);
        // A short log line is ignored, like a line of fewer than three fields.
        let tree = Tree::from_history("c\n", "c\t9\n");
        assert_eq!(tree.nodes["c"].time, 0);
    }

    #[test]
    fn a_tree_is_placed_in_rows_and_columns() {
        let nodes = sample();
        let mut kids: HashMap<String, Vec<String>> = HashMap::new();
        kids.insert("a".to_string(), vec!["b".to_string(), "c".to_string()]);
        kids.insert("b".to_string(), vec!["d".to_string()]);
        let roots = vec!["a".to_string()];
        let (pos, rows, cols) = layout(&kids, &roots);
        assert_eq!(pos["a"], (0, 0));
        assert_eq!(pos["b"], (1, 0));
        assert_eq!(pos["d"], (2, 0));
        assert_eq!(pos["c"], (1, 1));
        assert_eq!((rows, cols), (2, 3));
        assert_eq!(nodes.len(), 4);
    }

    #[test]
    fn each_root_starts_a_new_block_of_rows() {
        let kids: HashMap<String, Vec<String>> = HashMap::new();
        let roots = vec!["a".to_string(), "e".to_string()];
        let (pos, rows, cols) = layout(&kids, &roots);
        assert_eq!(pos["a"], (0, 0));
        assert_eq!(pos["e"], (0, 1));
        assert_eq!((rows, cols), (2, 1));
    }

    #[test]
    fn placing_keeps_what_was_there_and_answers_the_last_row() {
        let kids: HashMap<String, Vec<String>> = HashMap::new();
        let mut pos = HashMap::new();
        pos.insert("old".to_string(), (9, 9));
        assert_eq!(place(&mut pos, &kids, "a", 0, 0), 0);
        assert_eq!(pos["a"], (0, 0));
        assert_eq!(pos["old"], (9, 9));
    }

    #[test]
    fn a_parent_is_answered_only_when_it_is_in_the_tree() {
        let nodes = sample();
        assert_eq!(parent_of(&nodes, "d").as_deref(), Some("b"));
        assert_eq!(parent_of(&nodes, "a"), None);
        assert_eq!(parent_of(&nodes, "no-such-version"), None);
        let mut nodes = nodes;
        nodes.insert("x".to_string(), version("x", Some("ghost"), 0));
        assert_eq!(parent_of(&nodes, "x"), None);
    }

    #[test]
    fn the_next_version_prefers_the_chosen_child() {
        let mut kids: HashMap<String, Vec<String>> = HashMap::new();
        kids.insert("a".to_string(), vec!["b".to_string(), "c".to_string()]);
        assert_eq!(next_of(&kids, "b", "a").as_deref(), Some("b"));
        assert_eq!(next_of(&kids, "", "a").as_deref(), Some("c"));
        // A preference that is gone falls back to the last child.
        assert_eq!(next_of(&kids, "z", "a").as_deref(), Some("c"));
        assert_eq!(next_of(&kids, "b", "d"), None);
        kids.insert("leaf".to_string(), Vec::new());
        assert_eq!(next_of(&kids, "b", "leaf"), None);
    }

    #[test]
    fn the_newest_is_the_last_of_the_order() {
        let order = vec!["a".to_string(), "b".to_string(), "c".to_string()];
        assert_eq!(newest(&order).as_deref(), Some("c"));
        assert_eq!(newest(&[]), None);
    }

    #[test]
    fn the_tree_crosses_the_wire_as_json() {
        let tree = Tree::from_history("d b\nb a\nc a\na\n", "a\t1\tfirst\nd\t4\tfourth\n");
        let nodes = nodes_from_json(&nodes_to_json(&tree.nodes));
        assert_eq!(nodes, tree.nodes);
        let kids = kids_from_json(&kids_to_json(&tree.kids));
        assert_eq!(kids, tree.kids);
        let order = order_from_json(&order_to_json(&tree.order));
        assert_eq!(order, tree.order);
        let mut pos = HashMap::new();
        pos.insert("a".to_string(), (0, 0));
        pos.insert("b".to_string(), (1, 2));
        assert_eq!(pos_from_json(&pos_to_json(&pos)), pos);
        assert!(nodes_from_json("not json").is_empty());
        assert!(kids_from_json("{}").is_empty());
    }

    #[test]
    fn a_node_carries_its_parent_as_empty_text_for_none() {
        let node = version("a", None, 3);
        let mut nodes = HashMap::new();
        nodes.insert("a".to_string(), node);
        let text = nodes_to_json(&nodes);
        assert!(text.contains("\"\""));
        assert_eq!(nodes_from_json(&text)["a"].parent, None);
    }
}
