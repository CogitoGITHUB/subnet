//! One job: the list of open layout buffers, and the layout each one holds.
//!
//! A buffer is a name and one layout tree; the list keeps the buffers in
//! order and remembers which one is current. Adding a buffer puts it right
//! after the current one and makes it current; closing one drops it and steps
//! back; next and previous wrap around; move swaps the current buffer with a
//! neighbour.
//!
//! The layout tree is `layout-tree-shared.rkt`'s: a tab, a strip of items
//! along an axis with sizes, or a state of a root, a focus path and a
//! direction. Values that belong to Racket (a tab id, a size) cross as the
//! text Racket wrote them, so an id of any shape and an exact size such as
//! 1/3 come back exactly as they went.
#![allow(dead_code)]

use serde_json::{json, Value};

/// A layout tree, as much of it as a buffer list carries.
#[derive(Debug, Clone, PartialEq)]
pub enum Layout {
    Tab { id: String },
    Strip {
        axis: String,
        items: Vec<Layout>,
        sizes: Vec<String>,
    },
    State {
        root: Box<Layout>,
        focus: Vec<usize>,
        direction: String,
    },
}

impl Layout {
    /// layout-new: one tab, no focus, growing to the right.
    pub fn new(id: &str) -> Layout {
        Layout::State {
            root: Box::new(Layout::Tab {
                id: id.to_string(),
            }),
            focus: Vec::new(),
            direction: "right".to_string(),
        }
    }

    /// layout-tab-ids: every tab id in the tree, in order.
    pub fn tab_ids(&self) -> Vec<String> {
        let mut ids = Vec::new();
        collect_ids(self, &mut ids);
        ids
    }

    pub fn to_json(&self) -> Value {
        match self {
            Layout::Tab { id } => json!({ "kind": "tab", "id": id }),
            Layout::Strip {
                axis,
                items,
                sizes,
            } => json!({
                "kind": "strip",
                "axis": axis,
                "items": items.iter().map(Layout::to_json).collect::<Vec<_>>(),
                "sizes": sizes,
            }),
            Layout::State {
                root,
                focus,
                direction,
            } => json!({
                "kind": "state",
                "root": root.to_json(),
                "focus": focus,
                "direction": direction,
            }),
        }
    }

    pub fn from_json(value: &Value) -> Option<Layout> {
        match value.get("kind")?.as_str()? {
            "tab" => Some(Layout::Tab {
                id: value.get("id")?.as_str()?.to_string(),
            }),
            "strip" => Some(Layout::Strip {
                axis: value.get("axis")?.as_str()?.to_string(),
                items: value
                    .get("items")?
                    .as_array()?
                    .iter()
                    .map(Layout::from_json)
                    .collect::<Option<Vec<_>>>()?,
                sizes: value
                    .get("sizes")?
                    .as_array()?
                    .iter()
                    .map(|size| size.as_str().map(str::to_string))
                    .collect::<Option<Vec<_>>>()?,
            }),
            "state" => Some(Layout::State {
                root: Box::new(Layout::from_json(value.get("root")?)?),
                focus: value
                    .get("focus")?
                    .as_array()?
                    .iter()
                    .map(|at| at.as_u64().map(|n| n as usize))
                    .collect::<Option<Vec<_>>>()?,
                direction: value.get("direction")?.as_str()?.to_string(),
            }),
            _ => None,
        }
    }
}

fn collect_ids(node: &Layout, ids: &mut Vec<String>) {
    match node {
        Layout::Tab { id } => ids.push(id.clone()),
        Layout::Strip { items, .. } => {
            for item in items {
                collect_ids(item, ids);
            }
        }
        Layout::State { root, .. } => collect_ids(root, ids),
    }
}

/// One buffer: the name the tabs show and the layout inside it.
#[derive(Debug, Clone, PartialEq)]
pub struct LayoutBuffer {
    pub name: String,
    pub layout: Layout,
}

/// The buffers in order and the current one's index.
#[derive(Debug, Clone, PartialEq)]
pub struct BufferList {
    pub buffers: Vec<LayoutBuffer>,
    pub current: usize,
}

impl BufferList {
    pub fn new(name: &str, layout: Layout) -> BufferList {
        BufferList {
            buffers: vec![LayoutBuffer {
                name: name.to_string(),
                layout,
            }],
            current: 0,
        }
    }

    pub fn current_index(&self) -> usize {
        self.current
    }

    pub fn current(&self) -> Option<&LayoutBuffer> {
        self.buffers.get(self.current)
    }

    /// update-current: the current buffer keeps its name and takes a new layout.
    pub fn update_current(mut self, layout: Layout) -> BufferList {
        if let Some(buffer) = self.buffers.get_mut(self.current) {
            buffer.layout = layout;
        }
        self
    }

    /// add: a buffer right after the current one becomes current.
    pub fn add(mut self, name: &str, layout: Layout) -> BufferList {
        let at = (self.current + 1).min(self.buffers.len());
        self.buffers.insert(
            at,
            LayoutBuffer {
                name: name.to_string(),
                layout,
            },
        );
        self.current = at;
        self
    }

    /// next: the buffer after the current one, wrapping to the first.
    pub fn next(mut self) -> BufferList {
        let count = self.buffers.len();
        if count > 0 {
            self.current = (self.current + 1) % count;
        }
        self
    }

    /// previous: the buffer before the current one, wrapping to the last.
    pub fn previous(mut self) -> BufferList {
        let count = self.buffers.len();
        if count > 0 {
            self.current = (self.current + count - 1) % count;
        }
        self
    }

    /// close: drop the current buffer; the last one is never dropped.
    pub fn close(mut self) -> BufferList {
        if self.buffers.len() <= 1 {
            return self;
        }
        let index = self.current;
        self.buffers.remove(index);
        self.current = if index > 0 { index - 1 } else { 0 };
        self
    }

    /// rename: only the current buffer changes its name.
    pub fn rename(mut self, name: &str) -> BufferList {
        if let Some(buffer) = self.buffers.get_mut(self.current) {
            buffer.name = name.to_string();
        }
        self
    }

    pub fn names(&self) -> Vec<String> {
        self.buffers.iter().map(|b| b.name.clone()).collect()
    }

    /// tab-ids: the tab ids of the current buffer's layout.
    pub fn tab_ids(&self) -> Vec<String> {
        match self.current() {
            Some(buffer) => buffer.layout.tab_ids(),
            None => Vec::new(),
        }
    }

    /// move: swap the current buffer with the one delta away, when there is one.
    pub fn move_current(mut self, delta: i64) -> BufferList {
        let from = self.current as i64;
        let to = from + delta;
        if to < 0 || to >= self.buffers.len() as i64 {
            return self;
        }
        self.buffers.swap(from as usize, to as usize);
        self.current = to as usize;
        self
    }

    pub fn to_json(&self) -> Value {
        json!({
            "buffers": self
                .buffers
                .iter()
                .map(|buffer| json!({
                    "name": buffer.name,
                    "layout": buffer.layout.to_json(),
                }))
                .collect::<Vec<_>>(),
            "current": self.current,
        })
    }

    pub fn to_text(&self) -> String {
        self.to_json().to_string()
    }

    pub fn from_json(value: &Value) -> Option<BufferList> {
        Some(BufferList {
            buffers: value
                .get("buffers")?
                .as_array()?
                .iter()
                .map(|row| {
                    Some(LayoutBuffer {
                        name: row.get("name")?.as_str()?.to_string(),
                        layout: Layout::from_json(row.get("layout")?)?,
                    })
                })
                .collect::<Option<Vec<_>>>()?,
            current: value.get("current")?.as_u64()? as usize,
        })
    }

    pub fn from_text(text: &str) -> Option<BufferList> {
        BufferList::from_json(&serde_json::from_str(text).ok()?)
    }
}

fn layout_from_text(text: &str) -> Option<Layout> {
    Layout::from_json(&serde_json::from_str(text).ok()?)
}

/// One request from the wire: an action, the state it acts on, and the name,
/// layout or delta it may need. The answer is a key and its JSON text.
pub fn answer(
    action: &str,
    state: &str,
    name: &str,
    layout: &str,
    delta: i64,
) -> Option<(&'static str, String)> {
    if action == "new" {
        let fresh = BufferList::new(name, layout_from_text(layout)?);
        return Some(("state", fresh.to_text()));
    }
    let state = BufferList::from_text(state)?;
    match action {
        "update-current" => Some(("state", state.update_current(layout_from_text(layout)?).to_text())),
        "add" => Some(("state", state.add(name, layout_from_text(layout)?).to_text())),
        "next" => Some(("state", state.next().to_text())),
        "previous" => Some(("state", state.previous().to_text())),
        "close" => Some(("state", state.close().to_text())),
        "rename" => Some(("state", state.rename(name).to_text())),
        "names" => Some(("names", serde_json::to_string(&state.names()).ok()?)),
        "current-index" => Some(("index", state.current_index().to_string())),
        "tab-ids" => Some(("ids", serde_json::to_string(&state.tab_ids()).ok()?)),
        "move" => Some(("state", state.move_current(delta).to_text())),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state(names: &[&str], tab_ids: &[&str], current: usize) -> BufferList {
        BufferList {
            buffers: names
                .iter()
                .zip(tab_ids)
                .map(|(name, id)| LayoutBuffer {
                    name: name.to_string(),
                    layout: Layout::new(id),
                })
                .collect(),
            current,
        }
    }

    fn names(list: &BufferList) -> Vec<&str> {
        list.buffers.iter().map(|b| b.name.as_str()).collect()
    }

    #[test]
    fn a_new_list_holds_one_buffer() {
        let list = BufferList::new("main", Layout::new("1"));
        assert_eq!(list.current, 0);
        assert_eq!(names(&list), vec!["main"]);
        assert_eq!(list.current_index(), 0);
        assert_eq!(list.tab_ids(), vec!["1"]);
    }

    #[test]
    fn the_current_layout_can_be_replaced() {
        let list = state(&["a", "b"], &["1", "2"], 1);
        let layout = Layout::Strip {
            axis: "horizontal".to_string(),
            items: vec![Layout::Tab {
                id: "2".to_string(),
            }],
            sizes: vec!["1/2".to_string()],
        };
        let changed = list.update_current(layout);
        assert_eq!(changed.buffers[1].name, "b");
        assert_eq!(changed.buffers[1].layout.tab_ids(), vec!["2"]);
        assert_eq!(changed.buffers[0], state(&["a"], &["1"], 0).buffers[0]);
    }

    #[test]
    fn add_lands_after_the_current_one_and_takes_focus() {
        let list = state(&["a", "b"], &["1", "2"], 0).add("c", Layout::new("3"));
        assert_eq!(names(&list), vec!["a", "c", "b"]);
        assert_eq!(list.current, 1);
        // At the end there is nothing after the current one, so it appends.
        let list = state(&["a"], &["1"], 0).add("b", Layout::new("2"));
        assert_eq!(names(&list), vec!["a", "b"]);
        assert_eq!(list.current, 1);
    }

    #[test]
    fn next_and_previous_wrap_around() {
        let list = state(&["a", "b", "c"], &["1", "2", "3"], 2);
        assert_eq!(list.clone().next().current, 0);
        assert_eq!(list.clone().previous().current, 1);
        assert_eq!(state(&["a"], &["1"], 0).next().current, 0);
        assert_eq!(state(&["a"], &["1"], 0).previous().current, 0);
    }

    #[test]
    fn close_steps_back_and_keeps_one() {
        let list = state(&["a", "b", "c"], &["1", "2", "3"], 2).close();
        assert_eq!(names(&list), vec!["a", "b"]);
        assert_eq!(list.current, 1);
        let list = state(&["a", "b", "c"], &["1", "2", "3"], 0).close();
        assert_eq!(names(&list), vec!["b", "c"]);
        assert_eq!(list.current, 0);
        let list = state(&["a", "b"], &["1", "2"], 1).close();
        assert_eq!(names(&list), vec!["a"]);
        assert_eq!(list.current, 0);
        let only = state(&["a"], &["1"], 0);
        assert_eq!(only.clone().close(), only);
    }

    #[test]
    fn rename_touches_only_the_current_buffer() {
        let list = state(&["a", "b"], &["1", "2"], 1).rename("mine");
        assert_eq!(names(&list), vec!["a", "mine"]);
        assert_eq!(list.current, 1);
    }

    #[test]
    fn move_swaps_within_the_list_and_refuses_the_edges() {
        let list = state(&["a", "b", "c"], &["1", "2", "3"], 0).move_current(1);
        assert_eq!(names(&list), vec!["b", "a", "c"]);
        assert_eq!(list.current, 1);
        let list = state(&["a", "b", "c"], &["1", "2", "3"], 2).move_current(-2);
        assert_eq!(names(&list), vec!["c", "b", "a"]);
        assert_eq!(list.current, 0);
        let list = state(&["a", "b"], &["1", "2"], 0);
        assert_eq!(list.clone().move_current(-1), list);
        assert_eq!(list.clone().move_current(2), list);
    }

    #[test]
    fn tab_ids_walk_the_whole_tree() {
        let layout = Layout::State {
            root: Box::new(Layout::Strip {
                axis: "horizontal".to_string(),
                items: vec![
                    Layout::Tab {
                        id: "1".to_string(),
                    },
                    Layout::State {
                        root: Box::new(Layout::Strip {
                            axis: "vertical".to_string(),
                            items: vec![
                                Layout::Tab {
                                    id: "2".to_string(),
                                },
                                Layout::Tab {
                                    id: "3".to_string(),
                                },
                            ],
                            sizes: vec!["1/3".to_string(), "2/3".to_string()],
                        }),
                        focus: vec![1],
                        direction: "down".to_string(),
                    },
                ],
                sizes: vec!["1/2".to_string(), "1/2".to_string()],
            }),
            focus: vec![1, 0],
            direction: "right".to_string(),
        };
        assert_eq!(layout.tab_ids(), vec!["1", "2", "3"]);
    }

    #[test]
    fn a_layout_keeps_what_racket_wrote() {
        let layout = Layout::State {
            root: Box::new(Layout::Strip {
                axis: "vertical".to_string(),
                items: vec![Layout::Tab {
                    id: "#(struct:tab \"x\")".to_string(),
                }],
                sizes: vec!["1/3".to_string(), "0.5".to_string()],
            }),
            focus: vec![0, 2],
            direction: "down".to_string(),
        };
        assert_eq!(Layout::from_json(&layout.to_json()), Some(layout));
    }

    #[test]
    fn a_list_goes_to_json_and_back() {
        let list = state(&["a", "b"], &["1", "2"], 1);
        assert_eq!(BufferList::from_text(&list.to_text()), Some(list));
        assert_eq!(BufferList::from_text("not json"), None);
        assert_eq!(BufferList::from_text("{}"), None);
    }

    #[test]
    fn an_action_names_its_answer() {
        let list = state(&["a", "b"], &["1", "2"], 0);
        let layout = Layout::new("3").to_json().to_string();
        let (key, text) = answer("new", "", "c", &layout, 0).unwrap();
        assert_eq!(key, "state");
        assert_eq!(BufferList::from_text(&text).unwrap().names(), vec!["c"]);
        let (key, text) = answer("add", &list.to_text(), "c", &layout, 0).unwrap();
        assert_eq!(key, "state");
        let added = BufferList::from_text(&text).unwrap();
        assert_eq!(added.names(), vec!["a", "c", "b"]);
        assert_eq!(added.current, 1);
        let (key, text) = answer("next", &list.to_text(), "", "", 0).unwrap();
        assert_eq!(key, "state");
        assert_eq!(BufferList::from_text(&text).unwrap().current, 1);
        let (key, text) = answer("names", &list.to_text(), "", "", 0).unwrap();
        assert_eq!(key, "names");
        assert_eq!(text, "[\"a\",\"b\"]");
        let (key, text) = answer("current-index", &list.to_text(), "", "", 0).unwrap();
        assert_eq!((key, text.as_str()), ("index", "0"));
        let (key, text) = answer("tab-ids", &list.to_text(), "", "", 0).unwrap();
        assert_eq!(key, "ids");
        assert_eq!(text, "[\"1\"]");
        let (key, text) = answer("move", &list.to_text(), "", "", 1).unwrap();
        assert_eq!(key, "state");
        assert_eq!(BufferList::from_text(&text).unwrap().names(), vec!["b", "a"]);
        assert_eq!(answer("nonsense", &list.to_text(), "", "", 0), None);
        assert_eq!(answer("next", "not json", "", "", 0), None);
    }
}
