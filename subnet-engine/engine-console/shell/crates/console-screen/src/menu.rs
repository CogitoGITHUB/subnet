//! Menu model: the keys menu built from the keymap.
//!
//! The multiplexer builds its menu from the active layer's bindings: the
//! remaining keys after a pending chord, a table of the layers one can switch
//! to, and one box per command group. This module keeps that as data
//! (`MenuData`) and can also lay it out as text rows.

use crate::keymap::{EDITOR_LAYERS, Keymap, kname};
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::Style;
use ratatui::widgets::{Clear, Paragraph, Widget};

/// One command's group and the short label the menu shows.
pub struct Group {
    pub command: &'static str,
    pub group: &'static str,
    pub label: &'static str,
}

const GROUPS: &[Group] = &[
    Group {
        command: "scroll-up",
        group: "move",
        label: "scroll up",
    },
    Group {
        command: "scroll-down",
        group: "move",
        label: "scroll down",
    },
    Group {
        command: "page-up",
        group: "move",
        label: "page up",
    },
    Group {
        command: "page-down",
        group: "move",
        label: "page down",
    },
    Group {
        command: "buffer-layer",
        group: "view",
        label: "buffers",
    },
    Group {
        command: "buffer-move-mode",
        group: "view",
        label: "move buffers",
    },
    Group {
        command: "buffer-move-back",
        group: "view",
        label: "back to buffer",
    },
    Group {
        command: "buffer-previous",
        group: "view",
        label: "buffer before",
    },
    Group {
        command: "buffer-next",
        group: "view",
        label: "buffer after",
    },
    Group {
        command: "buffer-new",
        group: "view",
        label: "new buffer",
    },
    Group {
        command: "buffer-close",
        group: "view",
        label: "close buffer",
    },
    Group {
        command: "buffer-rename",
        group: "view",
        label: "rename buffer",
    },
    Group {
        command: "buffer-move-left",
        group: "view",
        label: "move buffer left",
    },
    Group {
        command: "buffer-move-right",
        group: "view",
        label: "move buffer right",
    },
    Group {
        command: "pane-layer",
        group: "view",
        label: "panes",
    },
    Group {
        command: "editor-layer",
        group: "view",
        label: "editor",
    },
    Group {
        command: "shell-layer",
        group: "view",
        label: "shell",
    },
    Group {
        command: "project-layer",
        group: "view",
        label: "projects",
    },
    Group {
        command: "workspace-layer",
        group: "view",
        label: "workspaces",
    },
    Group {
        command: "project-remove",
        group: "go",
        label: "delete project",
    },
    Group {
        command: "workspace-remove",
        group: "go",
        label: "delete workspace",
    },
    Group {
        command: "workspace-prev",
        group: "go",
        label: "workspace before",
    },
    Group {
        command: "workspace-next",
        group: "go",
        label: "workspace after",
    },
    Group {
        command: "workspace-new",
        group: "go",
        label: "new workspace",
    },
    Group {
        command: "workspace-rename",
        group: "go",
        label: "rename workspace",
    },
    Group {
        command: "project-close",
        group: "go",
        label: "hide project",
    },
    Group {
        command: "workspace-close",
        group: "go",
        label: "hide workspace",
    },
    Group {
        command: "project-open",
        group: "go",
        label: "show hidden projects",
    },
    Group {
        command: "workspace-open",
        group: "go",
        label: "show hidden workspaces",
    },
    Group {
        command: "save",
        group: "file",
        label: "save",
    },
    Group {
        command: "quit",
        group: "file",
        label: "quit",
    },
    Group {
        command: "send",
        group: "file",
        label: "send",
    },
    Group {
        command: "check",
        group: "file",
        label: "check",
    },
    Group {
        command: "undo-mode",
        group: "view",
        label: "undo tree",
    },
    Group {
        command: "level-up",
        group: "page",
        label: "more rows",
    },
    Group {
        command: "next-block",
        group: "blocks",
        label: "next",
    },
    Group {
        command: "block-end",
        group: "blocks",
        label: "block end",
    },
    Group {
        command: "blocks",
        group: "blocks",
        label: "list",
    },
    Group {
        command: "focus-toggle",
        group: "view",
        label: "focus",
    },
    Group {
        command: "explorer",
        group: "view",
        label: "explorer",
    },
    Group {
        command: "block-up",
        group: "move",
        label: "block up",
    },
    Group {
        command: "view-up",
        group: "move",
        label: "view up",
    },
    Group {
        command: "view-down",
        group: "move",
        label: "view down",
    },
    Group {
        command: "pin-mode",
        group: "view",
        label: "pin-mode",
    },
    Group {
        command: "pin-add",
        group: "view",
        label: "pin-add",
    },
    Group {
        command: "pin-delete",
        group: "view",
        label: "pin-delete",
    },
    Group {
        command: "pin-next",
        group: "view",
        label: "pin-next",
    },
    Group {
        command: "pin-prev",
        group: "view",
        label: "pin-prev",
    },
    Group {
        command: "pin-top",
        group: "view",
        label: "pin-top",
    },
    Group {
        command: "pin-bottom",
        group: "view",
        label: "pin-bottom",
    },
    Group {
        command: "pin-hide",
        group: "view",
        label: "pin-hide",
    },
    Group {
        command: "pin-keep",
        group: "view",
        label: "pin-keep",
    },
    Group {
        command: "pin-earlier",
        group: "view",
        label: "pin-earlier",
    },
    Group {
        command: "pin-later",
        group: "view",
        label: "pin-later",
    },
    Group {
        command: "block-down",
        group: "move",
        label: "block down",
    },
    Group {
        command: "move-left",
        group: "move",
        label: "left",
    },
    Group {
        command: "move-right",
        group: "move",
        label: "right",
    },
    Group {
        command: "move-up",
        group: "move",
        label: "up",
    },
    Group {
        command: "move-down",
        group: "move",
        label: "down",
    },
    Group {
        command: "block-move-up",
        group: "move",
        label: "move block up",
    },
    Group {
        command: "block-move-down",
        group: "move",
        label: "move block down",
    },
    Group {
        command: "block-edit",
        group: "edit",
        label: "edit raw",
    },
    Group {
        command: "block-text",
        group: "edit",
        label: "edit text",
    },
    Group {
        command: "delete",
        group: "edit",
        label: "backspace",
    },
    Group {
        command: "kind-any",
        group: "kind",
        label: "any block",
    },
    Group {
        command: "kind-paragraph",
        group: "kind",
        label: "paragraph",
    },
    Group {
        command: "kind-section",
        group: "kind",
        label: "section",
    },
    Group {
        command: "kind-code",
        group: "kind",
        label: "code",
    },
    Group {
        command: "kind-comment",
        group: "kind",
        label: "comment",
    },
    Group {
        command: "kind-title",
        group: "kind",
        label: "title",
    },
    Group {
        command: "kind-todo",
        group: "todo",
        label: "any todo",
    },
    Group {
        command: "kind-todo-open",
        group: "todo",
        label: "open todo",
    },
    Group {
        command: "kind-todo-done",
        group: "todo",
        label: "done todo",
    },
    Group {
        command: "tab-move-mode",
        group: "move",
        label: "move tabs",
    },
    Group {
        command: "tab-move-back",
        group: "leave",
        label: "back to tab",
    },
    Group {
        command: "tab-rename",
        group: "go",
        label: "rename tab",
    },
    Group {
        command: "project-move-mode",
        group: "move",
        label: "move projects",
    },
    Group {
        command: "project-move-back",
        group: "leave",
        label: "back to project",
    },
    Group {
        command: "workspace-move-mode",
        group: "move",
        label: "move workspaces",
    },
    Group {
        command: "workspace-move-back",
        group: "leave",
        label: "back to workspace",
    },
    Group {
        command: "tab-prev",
        group: "go",
        label: "tab before",
    },
    Group {
        command: "tab-next",
        group: "go",
        label: "tab after",
    },
    Group {
        command: "tab-open",
        group: "go",
        label: "open next page",
    },
    Group {
        command: "tab-close",
        group: "go",
        label: "close tab",
    },
    Group {
        command: "bar-place-next",
        group: "place",
        label: "next place",
    },
    Group {
        command: "bar-bottom",
        group: "place",
        label: "bottom",
    },
    Group {
        command: "bar-top",
        group: "place",
        label: "top",
    },
    Group {
        command: "bar-left",
        group: "place",
        label: "left",
    },
    Group {
        command: "bar-right",
        group: "place",
        label: "right",
    },
    Group {
        command: "bar-sides",
        group: "place",
        label: "sides",
    },
    Group {
        command: "tab-place-next",
        group: "place",
        label: "other place",
    },
    Group {
        command: "tab-top",
        group: "place",
        label: "top",
    },
    Group {
        command: "tab-bottom",
        group: "place",
        label: "bottom",
    },
    Group {
        command: "tab-join",
        group: "place",
        label: "share edge",
    },
    Group {
        command: "bar-style",
        group: "style",
        label: "docked or floating",
    },
    Group {
        command: "bar-hide",
        group: "style",
        label: "hide or show",
    },
    Group {
        command: "tab-hide",
        group: "style",
        label: "hide or show",
    },
    Group {
        command: "bar-less",
        group: "level",
        label: "hide one part",
    },
    Group {
        command: "bar-more",
        group: "level",
        label: "show one part",
    },
    Group {
        command: "tab-less",
        group: "level",
        label: "hide one level",
    },
    Group {
        command: "tab-more",
        group: "level",
        label: "show one level",
    },
    Group {
        command: "bar-level-mode",
        group: "level",
        label: "level adjuster",
    },
    Group {
        command: "tab-level-mode",
        group: "level",
        label: "level adjuster",
    },
    Group {
        command: "cursor-mode",
        group: "view",
        label: "cursors",
    },
    Group {
        command: "cur-leave",
        group: "cursor",
        label: "back",
    },
    Group {
        command: "cur-below",
        group: "cursor",
        label: "line below",
    },
    Group {
        command: "cur-above",
        group: "cursor",
        label: "line above",
    },
    Group {
        command: "cur-next-block",
        group: "cursor",
        label: "next block",
    },
    Group {
        command: "cur-prev-block",
        group: "cursor",
        label: "block before",
    },
    Group {
        command: "cur-next-match",
        group: "cursor",
        label: "next match",
    },
    Group {
        command: "cur-all-matches",
        group: "cursor",
        label: "all matches",
    },
    Group {
        command: "cur-drop",
        group: "cursor",
        label: "drop last",
    },
    Group {
        command: "cur-clear",
        group: "cursor",
        label: "clear",
    },
    Group {
        command: "sel-left",
        group: "select",
        label: "left",
    },
    Group {
        command: "sel-right",
        group: "select",
        label: "right",
    },
    Group {
        command: "sel-up",
        group: "select",
        label: "up",
    },
    Group {
        command: "sel-down",
        group: "select",
        label: "down",
    },
    Group {
        command: "sel-word",
        group: "select",
        label: "word",
    },
    Group {
        command: "sel-word-back",
        group: "select",
        label: "word back",
    },
    Group {
        command: "sel-block-forward",
        group: "select",
        label: "block after",
    },
    Group {
        command: "sel-block-back",
        group: "select",
        label: "block before",
    },
    Group {
        command: "sel-next-match",
        group: "select",
        label: "next match",
    },
    Group {
        command: "sel-all-matches",
        group: "select",
        label: "all matches",
    },
    Group {
        command: "sel-drop",
        group: "select",
        label: "drop last",
    },
    Group {
        command: "sel-cancel",
        group: "select",
        label: "drop selection",
    },
    Group {
        command: "copy",
        group: "edit",
        label: "copy",
    },
    Group {
        command: "cut",
        group: "edit",
        label: "cut",
    },
    Group {
        command: "paste",
        group: "edit",
        label: "paste",
    },
    Group {
        command: "undo-back",
        group: "undo",
        label: "back",
    },
    Group {
        command: "undo-forward",
        group: "undo",
        label: "forward",
    },
    Group {
        command: "undo-up",
        group: "undo",
        label: "branch above",
    },
    Group {
        command: "undo-down",
        group: "undo",
        label: "branch below",
    },
    Group {
        command: "undo-branch-back",
        group: "undo",
        label: "last branch point",
    },
    Group {
        command: "undo-branch-forward",
        group: "undo",
        label: "next branch point",
    },
    Group {
        command: "undo-tip",
        group: "undo",
        label: "branch end",
    },
    Group {
        command: "undo-mark",
        group: "undo",
        label: "mark",
    },
    Group {
        command: "undo-unmark",
        group: "undo",
        label: "unmark",
    },
    Group {
        command: "undo-diff",
        group: "undo",
        label: "diff",
    },
    Group {
        command: "undo-live",
        group: "undo",
        label: "live file",
    },
    Group {
        command: "undo-keep",
        group: "undo",
        label: "keep",
    },
    Group {
        command: "undo-cancel",
        group: "undo",
        label: "roll back",
    },
    Group {
        command: "float-toggle",
        group: "float",
        label: "show hide",
    },
    Group {
        command: "float-todo",
        group: "float",
        label: "to-do",
    },
    Group {
        command: "float-journal",
        group: "float",
        label: "journal",
    },
    Group {
        command: "float-notes",
        group: "float",
        label: "notes",
    },
    Group {
        command: "float-size",
        group: "float",
        label: "next size",
    },
    Group {
        command: "float-grow",
        group: "float",
        label: "bigger",
    },
    Group {
        command: "float-shrink",
        group: "float",
        label: "smaller",
    },
    Group {
        command: "open-tui-settings",
        group: "app",
        label: "tui settings",
    },
    Group {
        command: "open-git",
        group: "app",
        label: "git",
    },
    Group {
        command: "open-ssh",
        group: "app",
        label: "ssh",
    },
    Group {
        command: "open-jump",
        group: "app",
        label: "jump",
    },
    Group {
        command: "open-website",
        group: "app",
        label: "web",
    },
    Group {
        command: "open-opencode",
        group: "app",
        label: "opencode",
    },
    Group {
        command: "open-tui-hcom",
        group: "app",
        label: "hcom",
    },
    Group {
        command: "open-tui-rmp",
        group: "app",
        label: "rmp",
    },
    Group {
        command: "open-tui-ghgrab",
        group: "app",
        label: "ghgrab",
    },
    Group {
        command: "open-tui-tuicr",
        group: "app",
        label: "tuicr",
    },
    Group {
        command: "open-tui-fzf-tui",
        group: "app",
        label: "fzf-tui",
    },
    Group {
        command: "open-tui-shell-history",
        group: "app",
        label: "history",
    },
    Group {
        command: "open-tui-ssh-manager",
        group: "app",
        label: "ssh manager",
    },
    Group {
        command: "open-tui-git-tui",
        group: "app",
        label: "git TUI",
    },
    Group {
        command: "pane-focus-left",
        group: "focus",
        label: "left",
    },
    Group {
        command: "pane-focus-right",
        group: "focus",
        label: "right",
    },
    Group {
        command: "pane-focus-up",
        group: "focus",
        label: "up",
    },
    Group {
        command: "pane-focus-down",
        group: "focus",
        label: "down",
    },
    Group {
        command: "pane-split-right",
        group: "split",
        label: "right",
    },
    Group {
        command: "pane-split-down",
        group: "split",
        label: "down",
    },
    Group {
        command: "pane-close",
        group: "split",
        label: "close pane",
    },
    Group {
        command: "pane-swap-left",
        group: "swap",
        label: "move left",
    },
    Group {
        command: "pane-swap-right",
        group: "swap",
        label: "move right",
    },
    Group {
        command: "pane-swap-up",
        group: "swap",
        label: "move up",
    },
    Group {
        command: "pane-swap-down",
        group: "swap",
        label: "move down",
    },
    Group {
        command: "pane-grow-width",
        group: "size",
        label: "wider",
    },
    Group {
        command: "pane-shrink-width",
        group: "size",
        label: "narrower",
    },
    Group {
        command: "pane-grow-height",
        group: "size",
        label: "taller",
    },
    Group {
        command: "pane-shrink-height",
        group: "size",
        label: "shorter",
    },
    Group {
        command: "pane-flip",
        group: "layout",
        label: "mirror",
    },
    Group {
        command: "pane-turn",
        group: "layout",
        label: "turn split",
    },
    Group {
        command: "pane-equalise",
        group: "layout",
        label: "equal sizes",
    },
    Group {
        command: "project-prev",
        group: "go",
        label: "project before",
    },
    Group {
        command: "project-next",
        group: "go",
        label: "project after",
    },
    Group {
        command: "project-move-left",
        group: "move",
        label: "project left",
    },
    Group {
        command: "project-move-right",
        group: "move",
        label: "project right",
    },
    Group {
        command: "workspace-move-left",
        group: "move",
        label: "workspace left",
    },
    Group {
        command: "workspace-move-right",
        group: "move",
        label: "workspace right",
    },
    Group {
        command: "project-new",
        group: "go",
        label: "new project",
    },
    Group {
        command: "project-rename",
        group: "go",
        label: "rename project",
    },
    Group {
        command: "workspace-new",
        group: "go",
        label: "new workspace",
    },
    Group {
        command: "workspace-rename",
        group: "go",
        label: "rename workspace",
    },
    Group {
        command: "leave-write",
        group: "leave",
        label: "save and leave",
    },
    Group {
        command: "mode",
        group: "leave",
        label: "other layer",
    },
];

const GROUP_ORDER: &[&str] = &[
    "file", "page", "blocks", "view", "move", "edit", "kind", "todo", "go", "app", "float",
    "place", "style", "level", "focus", "split", "swap", "size", "layout", "keys", "leave",
];

pub fn group_of(command: &str) -> &'static str {
    GROUPS
        .iter()
        .find(|entry| entry.command == command)
        .map(|entry| entry.group)
        .unwrap_or("keys")
}

pub fn label_of(command: &str) -> &str {
    GROUPS
        .iter()
        .find(|entry| entry.command == command)
        .map(|entry| entry.label)
        .unwrap_or(command)
}

pub fn group_rank(group: &str) -> usize {
    GROUP_ORDER
        .iter()
        .position(|name| *name == group)
        .unwrap_or(GROUP_ORDER.len())
}

/// True when the command switches to a layer the menu already lists.
pub fn mode_key(command: &str, layers: &[&str]) -> bool {
    layers.iter().any(|layer| {
        let suffix = format!("{}-mode", layer);
        command.ends_with(suffix.as_str())
    })
}

/// The key that opens `layer`, if the visual layer binds one.
pub fn enter_key(keymap: &Keymap, layer: &str) -> Option<String> {
    let suffix = format!("{}-mode", layer);
    keymap
        .keys_of("visual")
        .iter()
        .find(|binding| binding.command.ends_with(suffix.as_str()))
        .map(|binding| binding.text())
}

/// Layers one can switch to from the menu.
pub fn reachable_layers(keymap: &Keymap) -> Vec<&'static str> {
    EDITOR_LAYERS
        .iter()
        .copied()
        .filter(|layer| enter_key(keymap, layer).is_some())
        .collect()
}

pub fn mode_label(layer: &str, kind_filter: &str) -> String {
    match layer {
        "select" => String::from("visual selection"),
        "visual" => {
            if kind_filter == "any" {
                String::from("visual general")
            } else {
                String::from("visual navigation")
            }
        }
        other => String::from(other),
    }
}

pub fn cut(text: &str, width: usize) -> String {
    text.chars().take(width).collect()
}

pub fn pad(text: &str, width: usize) -> String {
    let mut out = cut(text, width);
    let used = out.chars().count();
    out.push_str(&" ".repeat(width.saturating_sub(used)));
    out
}

/// One menu row that runs a command: the key chord left to type, its label and
/// the command it runs. The overlay draws these as cells; the floating picker
/// lists them as lines.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MenuEntry {
    pub keys: String,
    pub label: String,
    pub command: String,
}

impl MenuEntry {
    pub fn new(keys: &str, label: &str, command: &str) -> Self {
        Self {
            keys: String::from(keys),
            label: String::from(label),
            command: String::from(command),
        }
    }
}

/// A table section or a boxed group of cells.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MenuSection {
    Table {
        title: String,
        headers: Vec<String>,
        rows: Vec<Vec<String>>,
    },
    Group {
        title: String,
        cells: Vec<String>,
    },
}

/// The keys menu as data: a title plus its sections.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MenuData {
    pub title: String,
    pub width: usize,
    pub pinned: bool,
    pub sections: Vec<MenuSection>,
}

/// Build the menu for `layer`, after `pending` keys.
pub fn menu_data(
    keymap: &Keymap,
    layer: &str,
    pending: &[String],
    width: usize,
    kind_filter: &str,
) -> MenuData {
    let following: Vec<(String, &str)> = keymap
        .following(layer, pending)
        .into_iter()
        .map(|(binding, rest)| {
            (
                rest.iter()
                    .map(|key| kname(key))
                    .collect::<Vec<String>>()
                    .join(" "),
                binding.command.as_str(),
            )
        })
        .collect();
    let reachable = reachable_layers(keymap);
    let switch_to: Vec<&str> = reachable
        .iter()
        .copied()
        .filter(|name| *name != layer)
        .collect();
    let (mode_headers, mode_rows) = mode_rows(keymap, &switch_to, width);
    let shown: Vec<(String, &str)> = following
        .into_iter()
        .filter(|(_, command)| !mode_key(command, &reachable))
        .collect();
    let key_width = shown
        .iter()
        .map(|(keys, _)| keys.chars().count())
        .max()
        .unwrap_or(1)
        .max(1);
    let mut names: Vec<&'static str> = Vec::new();
    for (_, command) in &shown {
        let group = group_of(command);
        if !names.contains(&group) {
            names.push(group);
        }
    }
    names.sort_by_key(|group| group_rank(*group));
    let mut sections = vec![MenuSection::Table {
        title: String::from("modes · switch to"),
        headers: mode_headers,
        rows: mode_rows,
    }];
    if layer == "visual" {
        let pick_cells: Vec<String> = keymap
            .keys_of("visual")
            .iter()
            .filter(|binding| binding.command.starts_with("kind-") && binding.keys.len() == 1)
            .map(|binding| format!("{} > {}", binding.keys[0], label_of(&binding.command)))
            .collect();
        if !pick_cells.is_empty() {
            sections.push(MenuSection::Group {
                title: String::from("pick · h t move between"),
                cells: menu_cells(&pick_cells, width.saturating_sub(8)),
            });
        }
        let screen_cells: Vec<String> = [
            "t h > between boxes",
            "d n > command or output",
            "e > expand box",
            "s > mark box",
            "c > box",
            "p > pair",
            "a > marked",
            "x > clear input box",
            "y > last output",
            "Y > last pair",
            "f > full input",
            "/ > search",
            "i > insert",
        ]
        .iter()
        .map(|cell| String::from(*cell))
        .collect();
        if std::env::var_os("CONSOLE_PANE_PROGRAM").is_some() {
            sections.push(MenuSection::Group {
                title: String::from("screen · keys in the pane"),
                cells: menu_cells(&screen_cells, width.saturating_sub(8)),
            });
        }
    }
    for group in names {
        let cells: Vec<String> = shown
            .iter()
            .filter(|(_, command)| group_of(command) == group)
            .map(|(keys, command)| format!("{} > {}", pad(keys, key_width), label_of(command)))
            .collect();
        sections.push(MenuSection::Group {
            title: String::from(group),
            cells: menu_cells(&cells, width.saturating_sub(8)),
        });
    }
    let after = if pending.is_empty() {
        String::from("keys")
    } else {
        format!(
            "keys after {}",
            pending
                .iter()
                .map(|key| kname(key))
                .collect::<Vec<String>>()
                .join(" ")
        )
    };
    MenuData {
        title: format!(
            "{} [{}] · {}",
            mode_label(layer, kind_filter),
            kind_filter,
            after
        ),
        width,
        pinned: false,
        sections,
    }
}

/// The mode-switch table: layers in columns with the key that opens each.
pub fn mode_rows(
    keymap: &Keymap,
    layers: &[&str],
    width: usize,
) -> (Vec<String>, Vec<Vec<String>>) {
    let pairs: Vec<(String, String)> = layers
        .iter()
        .map(|layer| {
            (
                String::from(*layer),
                enter_key(keymap, layer).unwrap_or_else(|| String::from("-")),
            )
        })
        .collect();
    let name_w = pairs
        .iter()
        .map(|(name, _)| name.chars().count())
        .max()
        .unwrap_or(4)
        .max(4);
    let key_w = pairs
        .iter()
        .map(|(_, key)| key.chars().count())
        .max()
        .unwrap_or(3)
        .max(3);
    let two = pairs.len() > 1 && width.saturating_sub(1) >= 2 * (name_w + key_w + 6);
    if two {
        let rows_n = (pairs.len() + 1) / 2;
        let left: Vec<(String, String)> = pairs.iter().take(rows_n).cloned().collect();
        let right: Vec<(String, String)> = pairs.iter().skip(rows_n).cloned().collect();
        let headers = vec![
            String::from("mode"),
            String::from("key"),
            String::from("mode"),
            String::from("key"),
        ];
        let mut rows = Vec::new();
        for index in 0..rows_n {
            let (ln, lk) = &left[index];
            let (rn, rk) = if index < right.len() {
                right[index].clone()
            } else {
                (String::new(), String::new())
            };
            rows.push(vec![ln.clone(), lk.clone(), rn, rk]);
        }
        (headers, rows)
    } else {
        (
            vec![String::from("mode"), String::from("key")],
            pairs
                .into_iter()
                .map(|(name, key)| vec![name, key])
                .collect(),
        )
    }
}

/// Pack cells into rows as wide as `inner`.
pub fn menu_cells(cells: &[String], inner: usize) -> Vec<String> {
    let widest = cells
        .iter()
        .map(|cell| cell.chars().count())
        .max()
        .unwrap_or(1);
    let cell_width = widest + 2;
    let per_row = ((inner + 2) / cell_width).max(1);
    cells
        .chunks(per_row)
        .map(|chunk| {
            let row: String = chunk
                .iter()
                .map(|cell| pad(cell, cell_width))
                .collect::<Vec<String>>()
                .join("");
            row.trim_end().to_string()
        })
        .collect()
}

/// A bordered box with a title edge.
pub fn menu_box(title: &str, lines: &[String], width: usize) -> Vec<String> {
    if width < 4 {
        return Vec::new();
    }
    let inner = width - 4;
    let head = format!("╭─ {} ", title);
    let head = cut(&head, width.saturating_sub(1));
    let fill = width.saturating_sub(head.chars().count() + 1);
    let mut out = vec![format!("{}{}╮", head, "─".repeat(fill))];
    for line in lines {
        out.push(format!("│ {} │", pad(line, inner)));
    }
    out.push(format!("╰{}╯", "─".repeat(width.saturating_sub(2))));
    out
}

/// A bordered table with a title edge.
pub fn menu_table(
    title: &str,
    headers: &[String],
    rows: &[Vec<String>],
    width: usize,
) -> Vec<String> {
    let columns = headers.len().max(1);
    let mut natural = vec![0usize; columns];
    for (index, header) in headers.iter().enumerate() {
        natural[index] = natural[index].max(header.chars().count());
    }
    for row in rows {
        for (index, cell) in row.iter().enumerate().take(columns) {
            natural[index] = natural[index].max(cell.chars().count());
        }
    }
    let base: usize = natural.iter().copied().sum::<usize>() + 3 * columns + 1;
    let extra = width.saturating_sub(base);
    let name_cols = ((columns + 1) / 2).max(1);
    let widths: Vec<usize> = natural
        .iter()
        .enumerate()
        .map(|(index, size)| {
            if index % 2 == 0 {
                size + extra / name_cols + usize::from(index / 2 < extra % name_cols)
            } else {
                *size
            }
        })
        .collect();
    let total: usize = widths.iter().copied().sum::<usize>() + 3 * columns + 1;
    let head = format!("╭─ {} ", title);
    let head = cut(&head, total.saturating_sub(1));
    let mut out = vec![format!(
        "{}{}╮",
        head,
        "─".repeat(total.saturating_sub(head.chars().count() + 1))
    )];
    let row_line = |cells: &[String]| {
        let mut line = String::from("│");
        for (index, size) in widths.iter().enumerate() {
            let cell = cells.get(index).map(String::as_str).unwrap_or("");
            line.push_str(&format!(" {} │", pad(cell, *size)));
        }
        line
    };
    out.push(row_line(headers));
    let mut rule = String::from("├");
    for (index, size) in widths.iter().enumerate() {
        if index > 0 {
            rule.push('┼');
        }
        rule.push_str(&"─".repeat(*size + 2));
    }
    rule.push('┤');
    out.push(rule);
    for row in rows {
        out.push(row_line(row));
    }
    let mut bottom = String::from("╰");
    for (index, size) in widths.iter().enumerate() {
        if index > 0 {
            bottom.push('┴');
        }
        bottom.push_str(&"─".repeat(*size + 2));
    }
    bottom.push('╯');
    out.push(bottom);
    out
}

/// Lay the menu out as text rows: the mode table, then every command group
/// inside one box titled with the layer, the prefix and the pinned flag.
pub fn menu_text(data: &MenuData) -> Vec<String> {
    let mut out = Vec::new();
    let mut groups: Vec<String> = Vec::new();
    let inner = data.width.saturating_sub(4);
    for section in &data.sections {
        match section {
            MenuSection::Table {
                title,
                headers,
                rows,
            } => {
                out.extend(menu_table(title, headers, rows, data.width));
            }
            MenuSection::Group { title, cells } => {
                groups.extend(menu_box(title, cells, inner));
            }
        }
    }
    if !groups.is_empty() {
        let title = if data.pinned {
            format!("{} · pinned", data.title)
        } else {
            data.title.clone()
        };
        out.extend(menu_box(&title, &groups, data.width));
    }
    out
}

/// Center the menu inside `width`.
pub fn menu_float(lines: &[String], width: usize) -> Vec<String> {
    let widest = lines
        .iter()
        .map(|line| line.chars().count())
        .max()
        .unwrap_or(0);
    let pad = " ".repeat(width.saturating_sub(widest) / 2);
    lines
        .iter()
        .map(|line| format!("{}{}", pad, line))
        .collect()
}

/// The visible window of the menu, and the row the cursor lands on.
pub fn menu_screen(lines: &[String], top: usize, height: usize) -> (Vec<String>, usize) {
    let visible = height.saturating_sub(1).max(1);
    let count = lines.len().min(visible);
    let before = (visible - count) / 2;
    let lead = top.saturating_sub(1);
    let mut out: Vec<String> = (0..lead + before).map(|_| String::new()).collect();
    out.extend(lines.iter().take(count).cloned());
    out.extend((0..visible - count - before).map(|_| String::new()));
    (out, lead + before)
}

/// A ratatui widget that draws the menu from [`MenuData`].
pub struct MenuWidget<'a> {
    pub data: &'a MenuData,
    pub scroll: usize,
}

impl Widget for MenuWidget<'_> {
    fn render(self, area: Rect, buf: &mut Buffer) {
        let lines = menu_text(self.data);
        if lines.is_empty() || area.height == 0 {
            return;
        }
        let visible = area.height as usize;
        let max = lines.len().saturating_sub(visible);
        let scroll = self.scroll.min(max);
        let shown: Vec<String> = lines.into_iter().skip(scroll).take(visible).collect();
        let height = shown.len() as u16;
        let rect = Rect {
            x: area.x,
            y: area.y + area.height.saturating_sub(height) / 2,
            width: area.width,
            height,
        };
        Clear.render(rect, buf);
        Paragraph::new(shown.join("\n"))
            .style(Style::default().fg(crate::theme::text()))
            .render(rect, buf);
    }
}
