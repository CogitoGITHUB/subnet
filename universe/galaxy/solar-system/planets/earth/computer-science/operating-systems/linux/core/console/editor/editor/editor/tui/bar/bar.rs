//! Bar layout and shared command tables for the editor TUI.
//!
//! A bar plan is built from the current session, shared bar state and a small
//! set of host services. The host services are abstracted by [`BarDeps`] so
//! this module does not depend on the rest of the editor.

use std::cell::{Cell, RefCell};
use std::path::Path;
use std::sync::Mutex;

/// The session data the bar reads.
pub trait Session {
    fn layer(&self) -> &str;
    fn file(&self) -> &Path;
}

/// Opaque token carried through the command loop and handed back to the bar.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Pending;

/// Snapshot of the repository state used when rendering git information.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct GitInfo;

/// Shared settings and mutable state used by the bar.
///
/// Each field represents one of the bar's shared variables. `Cell` and
/// `RefCell` provide interior mutability without requiring the whole state to
/// be borrowed mutably while a plan is built.
#[derive(Debug, Default)]
pub struct BarState {
    pub place: RefCell<String>,
    pub count: Cell<usize>,
    pub order: Vec<String>,
    pub tab_place: RefCell<String>,
    pub tab_joined: Cell<bool>,
    pub focus_on: Cell<bool>,
    pub unsaved: Cell<bool>,
    pub git_info: RefCell<GitInfo>,
    pub split_panes_on: Cell<bool>,
    pub title_rows: RefCell<Vec<String>>,
    pub pin_bottom_rows: RefCell<Vec<String>>,
    pub bar_style: RefCell<String>,
}

/// A command table that is materialized on first use.
///
/// `module` is the logical module that provides the commands. Rust resolves
/// module paths at compile time, so the table itself needs no runtime
/// reference to its defining module.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LazyLayer {
    pub module: &'static str,
    pub name: &'static str,
    pub unavailable: &'static str,
    pub commands: &'static [&'static str],
}

pub static UNDO_TABLE: LazyLayer = LazyLayer {
    module: "undo",
    name: "undo",
    unavailable: "undo is not available",
    commands: &[
        "undo-mode",
        "undo-back",
        "undo-forward",
        "undo-up",
        "undo-down",
        "undo-branch-back",
        "undo-branch-forward",
        "undo-tip",
        "undo-mark",
        "undo-unmark",
        "undo-diff",
        "undo-live",
        "undo-keep",
        "undo-cancel",
    ],
};

fn no_undo_rows(_width: usize, _height: usize) -> Vec<String> {
    Vec::new()
}

/// Mutable global hook used by the undo layer to supply its row view.
///
/// The mutex is the shared mutable cell: it allows the hook to be replaced
/// while other parts of the editor read it.
pub static UNDO_ROWS_HOOK: Mutex<fn(usize, usize) -> Vec<String>> =
    Mutex::new(no_undo_rows as fn(usize, usize) -> Vec<String>);

pub static MULTI_TABLE: LazyLayer = LazyLayer {
    module: "multi",
    name: "cursors",
    unavailable: "cursors are not available",
    commands: &[
        "cursor-mode",
        "cur-leave",
        "cur-below",
        "cur-above",
        "cur-next-block",
        "cur-prev-block",
        "cur-next-match",
        "cur-all-matches",
        "cur-drop",
        "cur-clear",
        "select-mode",
        "sel-left",
        "sel-right",
        "sel-up",
        "sel-down",
        "sel-word",
        "sel-word-back",
        "sel-block-forward",
        "sel-block-back",
        "sel-next-match",
        "sel-all-matches",
        "sel-drop",
        "sel-cancel",
    ],
};

pub static CLIP_TABLE: LazyLayer = LazyLayer {
    module: "clip",
    name: "clip",
    unavailable: "copy and paste are not available",
    commands: &["copy", "cut", "paste"],
};

/// Host services used by the bar.
///
/// These operations belong to other parts of the editor. Keeping them behind a
/// trait lets the layout logic be exercised with a small fake implementation.
pub trait BarDeps {
    fn tab_strip(&self, width: usize) -> String;
    fn rule_line(&self, left: &str, right: &str, width: usize) -> String;
    /// `fill` is the extra argument this file passes as `""`.
    fn edge_line(&self, left: &str, right: &str, label: &str, fill: &str, width: usize) -> String;
    fn git_refresh_maybe(&self, dir: &str, again: bool);
    fn bar_rows(
        &self,
        layer: &str,
        short: &str,
        pending: &Pending,
        git: &GitInfo,
        width: usize,
        names: &[String],
    ) -> Vec<String>;
    fn tab_rows(&self, file: &str, width: usize, again: bool) -> Vec<String>;
    fn join_edge(&self, line: &str) -> String;
    fn strip_lines(
        &self,
        names: &[String],
        layer: &str,
        git: &GitInfo,
        height: usize,
        docked: bool,
    ) -> Vec<String>;
    fn draw_at(&self, lines: &[String], row: usize, col: usize) -> String;
    fn white(&self, text: &str) -> String;
}

/// The context the bar receives: shared state plus host services.
pub struct Bar<'a> {
    pub deps: &'a dyn BarDeps,
    pub state: &'a BarState,
}

/// A row of the bar layout.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BarPlan {
    pub left: usize,
    pub right: usize,
    pub top: usize,
    pub bottom: usize,
    pub text: String,
    pub overlay: String,
    pub line: bool,
}

impl Bar<'_> {
    /// Builds the top edge of the file area.
    pub fn file_edge(&self, width: usize) -> String {
        let s = self.deps.tab_strip(width);
        if s.is_empty() {
            self.deps.rule_line("╭", "╮", width)
        } else {
            self.deps.edge_line("╭", "╮", &s, "", width)
        }
    }

    /// Computes the bar layout for one frame.
    pub fn bar_plan_of(
        &self,
        session: &dyn Session,
        pending: &Pending,
        width: usize,
        height: usize,
        again: bool,
    ) -> BarPlan {
        let state = self.state;
        let deps = self.deps;

        let layer = session.layer();
        let file = session.file();
        let short = match file.file_name() {
            Some(name) => name.to_string_lossy().into_owned(),
            None => file.to_string_lossy().into_owned(),
        };
        let cwd = std::env::current_dir().unwrap_or_default();
        let absolute = if file.is_absolute() {
            file.to_path_buf()
        } else {
            cwd.join(file)
        };
        let dir = absolute
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_else(|| cwd.clone());
        let dir = dir.to_string_lossy().into_owned();

        let want = state.place.borrow().clone();
        let place = if (want.as_str() == "bottom" || want.as_str() == "top") && height < 14 {
            "line".to_string()
        } else {
            want
        };

        let names: Vec<String> = {
            let count = state.count.get();
            state
                .order
                .iter()
                .take(state.order.len().min(count))
                .cloned()
                .collect()
        };

        let tabs_on = height >= 16 && state.tab_place.borrow().as_str() != "hidden";

        if state.focus_on.get() {
            return BarPlan {
                left: 0,
                right: 0,
                top: 0,
                bottom: 0,
                text: String::new(),
                overlay: String::new(),
                line: false,
            };
        }

        if !state.unsaved.get() && place.as_str() != "line" && place.as_str() != "hidden" {
            deps.git_refresh_maybe(&dir, again);
        }

        let g = state.git_info.borrow().clone();

        let undo_lines: Vec<String> = if layer == "undo" {
            let hook = *UNDO_ROWS_HOOK.lock().unwrap();
            hook(width, height)
        } else {
            Vec::new()
        };

        let bar_lines: Vec<String> = if place.as_str() == "bottom" || place.as_str() == "top" {
            let rows = deps.bar_rows(layer, &short, pending, &g, width, &names);
            let limit = height.saturating_sub(4);
            if rows.len() > limit {
                rows.into_iter().take(limit).collect()
            } else {
                rows
            }
        } else {
            Vec::new()
        };

        let tab_lines: Vec<String> = if tabs_on && bar_lines.len() <= 8 {
            deps.tab_rows(absolute.to_string_lossy().as_ref(), width, again)
        } else {
            Vec::new()
        };

        let group = |where_: &str| -> Vec<String> {
            let t: &[String] = if tabs_on && state.tab_place.borrow().as_str() == where_ {
                &tab_lines
            } else {
                &[]
            };
            let b: &[String] = if place.as_str() == where_ {
                &bar_lines
            } else {
                &[]
            };
            if !t.is_empty() && !b.is_empty() && state.tab_joined.get() {
                let mut out: Vec<String> = t[..t.len() - 1].to_vec();
                out.push(deps.join_edge(&b[0]));
                out.extend(b[1..].iter().cloned());
                out
            } else {
                let mut out = t.to_vec();
                out.extend_from_slice(b);
                out
            }
        };

        let top_lines: Vec<String> = if state.split_panes_on.get() {
            group("top")
        } else {
            let mut lines = group("top");
            lines.extend(state.title_rows.borrow().iter().cloned());
            lines.push(self.file_edge(width));
            lines
        };

        let bottom_lines: Vec<String> = {
            let g0 = if !undo_lines.is_empty() {
                undo_lines.clone()
            } else {
                group("bottom")
            };
            if undo_lines.is_empty() && place.as_str() == "line" {
                g0
            } else if state.split_panes_on.get() {
                g0
            } else {
                let mut lines = Vec::new();
                lines.push(deps.rule_line("╰", "╯", width));
                lines.extend(state.pin_bottom_rows.borrow().iter().cloned());
                lines.extend(g0);
                lines
            }
        };

        let top_n = top_lines.len();
        let sh = 3.max(
            height
                .saturating_sub(top_n)
                .saturating_sub(bottom_lines.len()),
        );

        let left_names: Vec<String> = if place.as_str() == "left" {
            names.clone()
        } else if place.as_str() == "sides" {
            names
                .iter()
                .filter(|n| {
                    let n = n.as_str();
                    n == "mode" || n == "keys" || (n == "save" && state.unsaved.get())
                })
                .cloned()
                .collect()
        } else {
            Vec::new()
        };

        let right_names: Vec<String> = if place.as_str() == "right" {
            names.clone()
        } else if place.as_str() == "sides" {
            names
                .iter()
                .filter(|n| {
                    let n = n.as_str();
                    n == "time" || n == "date"
                })
                .cloned()
                .collect()
        } else {
            Vec::new()
        };

        let docked = state.bar_style.borrow().as_str() == "docked"
            && width
                .saturating_sub(if left_names.is_empty() { 0 } else { 5 })
                .saturating_sub(if right_names.is_empty() { 0 } else { 5 })
                >= 20;

        let lines_l = deps.strip_lines(&left_names, layer, &g, sh, docked);
        let lines_r = deps.strip_lines(&right_names, layer, &g, sh, docked);

        let split = state.split_panes_on.get();
        let mut drawn = String::new();
        drawn.push_str(&deps.draw_at(&top_lines, 1, 1));
        if !lines_l.is_empty() {
            drawn.push_str(&deps.draw_at(&lines_l, top_n + 1, 1));
        }
        if !lines_r.is_empty() {
            drawn.push_str(&deps.draw_at(
                &lines_r,
                top_n + 1,
                width.saturating_sub(4).max(1),
            ));
        }
        if lines_l.is_empty() && !split {
            let edges = vec!["│".to_string(); sh];
            drawn.push_str(&deps.draw_at(&edges, top_n + 1, 1));
        }
        if lines_r.is_empty() && !split {
            let edges = vec!["│".to_string(); sh];
            drawn.push_str(&deps.draw_at(&edges, top_n + 1, width));
        }

        let line = place.as_str() == "line" && undo_lines.is_empty();

        BarPlan {
            left: if docked && !lines_l.is_empty() {
                5
            } else if lines_l.is_empty() {
                if split {
                    0
                } else {
                    1
                }
            } else {
                0
            },
            right: if docked && !lines_r.is_empty() {
                5
            } else if lines_r.is_empty() {
                if split {
                    0
                } else {
                    1
                }
            } else {
                0
            },
            top: top_n,
            bottom: if line { 1 } else { bottom_lines.len() },
            text: bottom_lines.join("\n"),
            overlay: if drawn.is_empty() {
                String::new()
            } else {
                deps.white(&drawn)
            },
            line,
        }
    }
}
