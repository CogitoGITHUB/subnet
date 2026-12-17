//! The multiplexer's keys menu, generated from the zellij keymap.
//!
//! The menu is a model first: the bindings of the current mode become command
//! groups, a prefix filters the bindings that are still reachable, and the
//! modes reachable by a mode switch get their own table with the key that
//! enters each one. The boxed rows are drawn from that model.

use zellij_tile::prelude::actions::Action;
use zellij_tile::prelude::*;

use crate::mux_box::{self, Row, RowRole};

pub const MENU_GROUP_ORDER: [&str; 19] = [
    "file", "page", "blocks", "view", "move", "edit", "kind", "todo", "go", "place", "style",
    "level", "focus", "split", "swap", "size", "layout", "keys", "leave",
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MenuEntry {
    /// The keys of the binding, one element per key.
    pub sequence: Vec<String>,
    /// The short command name shown after `>`.
    pub command: String,
    /// The command group the entry belongs to.
    pub group: String,
    /// What running the entry does, when the keymap provided an action.
    pub action: Option<Action>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModeSwitch {
    pub mode: String,
    pub key: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommandGroup {
    pub name: String,
    pub cells: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MenuNode {
    Table {
        title: String,
        headers: Vec<String>,
        rows: Vec<Vec<String>>,
    },
    Group {
        name: String,
        cells: Vec<String>,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MenuModel {
    pub layer: String,
    pub title: String,
    pub kind_filter: String,
    pub modes: Vec<ModeSwitch>,
    pub groups: Vec<CommandGroup>,
    pub pending: Vec<String>,
    /// The filtered entries in the order the groups show them.
    pub entries: Vec<MenuEntry>,
    /// The entry marked in the menu, if a menu is open.
    pub selected: Option<usize>,
}

pub fn mode_name(mode: InputMode) -> &'static str {
    match mode {
        InputMode::Normal => "normal",
        InputMode::Locked => "locked",
        InputMode::Resize => "resize",
        InputMode::Pane => "pane",
        InputMode::Tab => "tab",
        InputMode::Scroll => "scroll",
        InputMode::EnterSearch => "search",
        InputMode::Search => "search",
        InputMode::RenameTab => "rename-tab",
        InputMode::RenamePane => "rename-pane",
        InputMode::Session => "session",
        InputMode::Move => "move",
        InputMode::Prompt => "prompt",
        InputMode::Tmux => "tmux",
        InputMode::RenameSession => "rename-session",
    }
}

pub fn mode_label(mode: InputMode) -> String {
    mode_name(mode).to_uppercase()
}

/// The zellij spelling of a key, with the multiplexer's short name for space.
pub fn key_name(key: &KeyWithModifier) -> String {
    let mut out = String::new();
    for modifier in &key.key_modifiers {
        out.push_str(&modifier.to_string());
        out.push(' ');
    }
    match key.bare_key {
        BareKey::Char(' ') => out.push_str("SPC"),
        ref bare => out.push_str(&bare.to_string()),
    }
    out
}

fn direction_name(direction: Option<Direction>) -> String {
    match direction {
        Some(direction) => format!("{:?}", direction).to_lowercase(),
        None => "here".to_owned(),
    }
}

/// The multiplexer's short label for an action.
pub fn action_label(action: &Action) -> String {
    match action {
        Action::Quit => "quit".to_owned(),
        Action::Detach => "detach".to_owned(),
        Action::SaveSession => "save session".to_owned(),
        Action::DumpScreen { .. } => "dump screen".to_owned(),
        Action::DumpLayout => "dump layout".to_owned(),
        Action::ScrollUp => "scroll up".to_owned(),
        Action::ScrollDown => "scroll down".to_owned(),
        Action::PageScrollUp => "page up".to_owned(),
        Action::PageScrollDown => "page down".to_owned(),
        Action::HalfPageScrollUp => "half page up".to_owned(),
        Action::HalfPageScrollDown => "half page down".to_owned(),
        Action::ScrollToTop => "top".to_owned(),
        Action::ScrollToBottom => "bottom".to_owned(),
        Action::MoveFocus { direction } => format!("focus {}", direction_name(Some(*direction))),
        Action::MoveFocusOrTab { direction } => {
            format!("focus {} or tab", direction_name(Some(*direction)))
        },
        Action::MovePane { direction } => format!("move pane {}", direction_name(*direction)),
        Action::MovePaneBackwards => "move pane back".to_owned(),
        Action::Resize { resize, direction } => format!(
            "{} {}",
            match resize {
                Resize::Increase => "grow",
                Resize::Decrease => "shrink",
            },
            direction_name(*direction)
        ),
        Action::NewPane { direction, .. } => {
            format!("split {}", direction_name(*direction))
        },
        Action::NewTiledPane { direction, .. } => {
            format!("split {}", direction_name(*direction))
        },
        Action::NewFloatingPane { .. } => "float pane".to_owned(),
        Action::NewStackedPane { .. } => "stack pane".to_owned(),
        Action::NewInPlacePane { .. } => "in place pane".to_owned(),
        Action::CloseFocus => "close pane".to_owned(),
        Action::ToggleFocusFullscreen => "fullscreen".to_owned(),
        Action::ToggleFocusNoUiFullscreen => "fullscreen no ui".to_owned(),
        Action::TogglePaneEmbedOrFloating => "float or embed".to_owned(),
        Action::ToggleFloatingPanes => "floating panes".to_owned(),
        Action::ToggleActiveSyncTab => "sync panes".to_owned(),
        Action::TogglePaneFrames => "pane frames".to_owned(),
        Action::ToggleStackListOrientation => "stack titles".to_owned(),
        Action::NewTab { .. } => "new tab".to_owned(),
        Action::GoToNextTab => "tab after".to_owned(),
        Action::GoToPreviousTab => "tab before".to_owned(),
        Action::CloseTab => "close tab".to_owned(),
        Action::GoToTab { index } => format!("tab {}", index),
        Action::GoToTabName { name, .. } => format!("tab {}", name),
        Action::ToggleTab => "next tab".to_owned(),
        Action::MoveTab { direction } => format!("move tab {}", direction_name(Some(*direction))),
        Action::SwitchToMode { input_mode } => format!("{} mode", mode_name(*input_mode)),
        Action::SwitchModeForAllClients { input_mode } => {
            format!("{} mode all", mode_name(*input_mode))
        },
        Action::EditScrollback { .. } => "edit scrollback".to_owned(),
        Action::Search { .. } => "search".to_owned(),
        Action::Copy => "copy".to_owned(),
        Action::Paste { .. } => "paste".to_owned(),
        Action::RenameTab { .. } => "rename tab".to_owned(),
        Action::RenameTerminalPane { .. }
        | Action::RenamePluginPane { .. }
        | Action::RenamePaneByPaneId { .. }
        | Action::StartRenamePaneByPaneId { .. } => "rename pane".to_owned(),
        Action::RenameSession { .. } => "rename session".to_owned(),
        action if action.launches_plugin("session-manager") => "sessions".to_owned(),
        action if action.launches_plugin("plugin-manager") => "plugins".to_owned(),
        action if action.launches_plugin("configuration") => "settings".to_owned(),
        action if action.launches_plugin("zellij:about") => "about".to_owned(),
        Action::ToggleSessionCard => "inbox".to_owned(),
        Action::NoOp => "no op".to_owned(),
        Action::FocusNextPane => "focus next".to_owned(),
        Action::FocusPreviousPane => "focus before".to_owned(),
        Action::FocusLastPane => "focus last".to_owned(),
        Action::SwitchFocus => "focus pane".to_owned(),
        other => format!("{:?}", other).to_lowercase(),
    }
}

/// The multiplexer's command group for an action.
pub fn group_of(action: &Action) -> &'static str {
    match action {
        Action::Quit
        | Action::Detach
        | Action::SaveSession
        | Action::DumpScreen { .. }
        | Action::DumpLayout => "file",
        Action::ScrollUp
        | Action::ScrollDown
        | Action::PageScrollUp
        | Action::PageScrollDown
        | Action::HalfPageScrollUp
        | Action::HalfPageScrollDown
        | Action::ScrollToTop
        | Action::ScrollToBottom
        | Action::ScrollUpAt { .. }
        | Action::ScrollDownAt { .. }
        | Action::ScrollToPreviousPrompt
        | Action::ScrollToNextPrompt => "page",
        Action::MoveFocus { .. }
        | Action::MoveFocusOrTab { .. }
        | Action::FocusNextPane
        | Action::FocusPreviousPane
        | Action::FocusLastPane
        | Action::SwitchFocus => "focus",
        Action::MovePane { .. } | Action::MovePaneBackwards | Action::MoveTab { .. } => "move",
        Action::Resize { .. } => "size",
        Action::NewPane { .. }
        | Action::NewTiledPane { .. }
        | Action::NewFloatingPane { .. }
        | Action::NewStackedPane { .. }
        | Action::NewInPlacePane { .. }
        | Action::CloseFocus => "split",
        Action::ToggleFocusFullscreen
        | Action::ToggleFocusNoUiFullscreen
        | Action::TogglePaneEmbedOrFloating
        | Action::ToggleFloatingPanes
        | Action::ToggleActiveSyncTab
        | Action::TogglePaneFrames
        | Action::ToggleStackListOrientation => "layout",
        Action::NewTab { .. }
        | Action::GoToNextTab
        | Action::GoToPreviousTab
        | Action::CloseTab
        | Action::GoToTab { .. }
        | Action::GoToTabName { .. }
        | Action::ToggleTab
        | Action::RenameTab { .. }
        | Action::RenameSession { .. } => "go",
        action if action.launches_plugin("session-manager") => "go",
        Action::SwitchToMode { .. } | Action::SwitchModeForAllClients { .. } => "leave",
        Action::EditScrollback { .. } | Action::Copy | Action::Paste { .. } => "edit",
        Action::Search { .. } | Action::ToggleSessionCard => "view",
        action
            if action.launches_plugin("plugin-manager")
                || action.launches_plugin("configuration")
                || action.launches_plugin("zellij:about") =>
        {
            "view"
        },
        _ => "keys",
    }
}

pub fn group_rank(name: &str) -> usize {
    MENU_GROUP_ORDER
        .iter()
        .position(|group| *group == name)
        .unwrap_or(MENU_GROUP_ORDER.len())
}

fn is_mode_switch(action: &Action, reachable: &[InputMode]) -> bool {
    matches!(action, Action::SwitchToMode { input_mode } if reachable.contains(input_mode))
}

/// The key that enters `target`, looked up in normal mode like the
/// multiplexer's enter-key.
pub fn enter_key(mode_info: &ModeInfo, target: InputMode) -> Option<String> {
    mode_info
        .get_keybinds_for_mode(InputMode::Normal)
        .iter()
        .find_map(|(key, actions)| {
            actions
                .iter()
                .any(|action| matches!(action, Action::SwitchToMode { input_mode } if *input_mode == target))
                .then(|| key_name(key))
        })
}

pub fn reachable_modes(mode_info: &ModeInfo) -> Vec<InputMode> {
    let mut modes: Vec<InputMode> = mode_info
        .keybinds
        .iter()
        .flat_map(|(mode, bindings)| {
            std::iter::once(*mode).chain(bindings.iter().flat_map(|(_, actions)| {
                actions.iter().filter_map(|action| match action {
                    Action::SwitchToMode { input_mode } => Some(*input_mode),
                    _ => None,
                })
            }))
        })
        .collect();
    modes.sort();
    modes.dedup();
    modes
}

impl MenuModel {
    pub fn from_mode_info(mode_info: &ModeInfo, pending: &[String], kind_filter: &str) -> Self {
        let reachable = reachable_modes(mode_info);
        let entries: Vec<MenuEntry> = mode_info
            .get_keybinds_for_mode(mode_info.mode)
            .into_iter()
            .filter_map(|(key, actions)| {
                let action = actions.first()?;
                if is_mode_switch(action, &reachable) {
                    return None;
                }
                Some(MenuEntry {
                    sequence: vec![key_name(&key)],
                    command: action_label(action),
                    group: group_of(action).to_owned(),
                    action: Some(action.clone()),
                })
            })
            .collect();
        Self::from_entries(mode_info, entries, pending, kind_filter)
    }

    pub fn from_entries(
        mode_info: &ModeInfo,
        entries: Vec<MenuEntry>,
        pending: &[String],
        kind_filter: &str,
    ) -> Self {
        let reachable = reachable_modes(mode_info);
        let modes: Vec<ModeSwitch> = reachable
            .iter()
            .filter(|mode| **mode != mode_info.mode)
            .filter_map(|mode| {
                enter_key(mode_info, *mode).map(|key| ModeSwitch {
                    mode: mode_name(*mode).to_owned(),
                    key,
                })
            })
            .collect();
        let following: Vec<MenuEntry> = entries
            .into_iter()
            .filter(|entry| prefix_of(&entry.sequence, pending))
            .collect();
        let key_width = following
            .iter()
            .map(|entry| mux_box::char_len(&entry.sequence.join(" ")))
            .max()
            .unwrap_or(1)
            .max(1);
        let mut names: Vec<String> = Vec::new();
        for entry in &following {
            if !names.contains(&entry.group) {
                names.push(entry.group.clone());
            }
        }
        names.sort_by_key(|name| group_rank(name));
        let groups: Vec<CommandGroup> = names
            .into_iter()
            .map(|name| {
                let cells: Vec<String> = following
                    .iter()
                    .filter(|entry| entry.group == name)
                    .map(|entry| {
                        format!(
                            "{} > {}",
                            mux_box::box_pad(&entry.sequence.join(" "), key_width),
                            entry.command
                        )
                    })
                    .collect();
                CommandGroup { name, cells }
            })
            .collect();
        let entries: Vec<MenuEntry> = groups
            .iter()
            .flat_map(|group| {
                following
                    .iter()
                    .filter(|entry| entry.group == group.name)
                    .cloned()
            })
            .collect();
        let after = if pending.is_empty() {
            "keys".to_owned()
        } else {
            format!("keys after {}", pending.join(" "))
        };
        MenuModel {
            layer: mode_name(mode_info.mode).to_owned(),
            title: format!(
                "{} [{}] · {}",
                mode_label(mode_info.mode),
                kind_filter,
                after
            ),
            kind_filter: kind_filter.to_owned(),
            modes,
            groups,
            pending: pending.to_vec(),
            entries,
            selected: None,
        }
    }

    pub fn with_selected(mut self, selected: Option<usize>) -> Self {
        self.selected = selected;
        self
    }

    pub fn visible_entries(&self) -> &[MenuEntry] {
        &self.entries
    }

    pub fn selected_action(&self) -> Option<Action> {
        self.selected
            .and_then(|index| self.entries.get(index))
            .and_then(|entry| entry.action.clone())
    }

    /// Rewrap the group cells for a given menu width, marking the selection.
    pub fn groups_at(&self, width: usize) -> Vec<CommandGroup> {
        let mut index = 0;
        self.groups
            .iter()
            .map(|group| {
                let cells: Vec<String> = group
                    .cells
                    .iter()
                    .map(|cell| {
                        let cell = if Some(index) == self.selected {
                            format!("▸ {}", cell)
                        } else {
                            cell.clone()
                        };
                        index += 1;
                        cell
                    })
                    .collect();
                CommandGroup {
                    name: group.name.clone(),
                    cells: menu_cells(&cells, width.saturating_sub(8)),
                }
            })
            .collect()
    }

    pub fn mode_rows(&self, width: usize) -> (Vec<String>, Vec<Vec<String>>) {
        let pairs: Vec<(String, String)> = self
            .modes
            .iter()
            .map(|mode| (mode.mode.clone(), mode.key.clone()))
            .collect();
        let name_w = pairs
            .iter()
            .map(|(name, _)| mux_box::char_len(name))
            .max()
            .unwrap_or(0)
            .max(4);
        let key_w = pairs
            .iter()
            .map(|(_, key)| mux_box::char_len(key))
            .max()
            .unwrap_or(0)
            .max(3);
        let two = pairs.len() > 1 && width.saturating_sub(1) >= 2 * (name_w + key_w + 6);
        if two {
            let rows_n = (pairs.len() + 1) / 2;
            let left = &pairs[..rows_n];
            let right = &pairs[rows_n..];
            let mut rows = Vec::new();
            for i in 0..rows_n {
                let mut row = vec![left[i].0.clone(), left[i].1.clone()];
                if i < right.len() {
                    row.push(right[i].0.clone());
                    row.push(right[i].1.clone());
                } else {
                    row.push(String::new());
                    row.push(String::new());
                }
                rows.push(row);
            }
            (
                vec![
                    "mode".to_owned(),
                    "key".to_owned(),
                    "mode".to_owned(),
                    "key".to_owned(),
                ],
                rows,
            )
        } else {
            let rows = pairs
                .into_iter()
                .map(|(name, key)| vec![name, key])
                .collect();
            (vec!["mode".to_owned(), "key".to_owned()], rows)
        }
    }

    pub fn main_box(&self, width: usize) -> Vec<String> {
        let mut lines = self.pick_boxes(width);
        for group in self.groups_at(width) {
            lines.extend(menu_box(&group.name, &group.cells, width.saturating_sub(4)));
        }
        menu_box(&self.title, &lines, width)
    }

    pub fn main_box_rows(&self, width: usize) -> Vec<Row> {
        let mut lines: Vec<Row> = Vec::new();
        for line in self.pick_boxes(width) {
            lines.push(classify(line));
        }
        for group in self.groups_at(width) {
            for line in menu_box(&group.name, &group.cells, width.saturating_sub(4)) {
                lines.push(classify(line));
            }
        }
        if lines.is_empty() {
            lines.push(Row::dim("no keys"));
        }
        menu_box(&self.title, &Row::texts(&lines), width)
            .into_iter()
            .map(classify)
            .collect()
    }

    fn pick_boxes(&self, _width: usize) -> Vec<String> {
        // zellij has no block kinds; the multiplexer's pick box stays empty
        // until a kind filter exists here too.
        Vec::new()
    }

    /// The menu box: the mode-switch table, then the group boxes inside the
    /// title box. The pending chord is part of the title, like the
    /// multiplexer's `keys after …`.
    pub fn menu_lines(&self, width: usize) -> Vec<Row> {
        let (headers, rows) = self.mode_rows(width);
        let mut lines = menu_table_rows("modes · switch to", &headers, &rows, width);
        lines.extend(self.main_box_rows(width));
        lines
    }

    pub fn menu_text(&self, width: usize) -> String {
        Row::joined(&self.menu_lines(width), "\n")
    }

    pub fn menu_data(&self, width: usize) -> (String, Vec<MenuNode>) {
        let (headers, rows) = self.mode_rows(width);
        let mut nodes = vec![MenuNode::Table {
            title: "modes · switch to".to_owned(),
            headers,
            rows,
        }];
        for group in self.groups_at(width) {
            nodes.push(MenuNode::Group {
                name: group.name,
                cells: group.cells,
            });
        }
        (self.title.clone(), nodes)
    }
}

pub fn prefix_of(sequence: &[String], pending: &[String]) -> bool {
    // An exact match stays visible: zellij bindings are usually one key, so
    // `pending` often names a complete binding rather than only a prefix.
    sequence.len() >= pending.len() && sequence.iter().take(pending.len()).eq(pending.iter())
}

pub fn menu_box(title: &str, lines: &[String], width: usize) -> Vec<String> {
    let inner = width.saturating_sub(4).max(1);
    let mut out = vec![mux_box::titled_top(title, width)];
    out.extend(
        lines
            .iter()
            .map(|line| format!("│ {} │", mux_box::box_pad(line, inner))),
    );
    out.push(mux_box::box_bottom(width));
    out
}

pub fn menu_table(
    title: &str,
    headers: &[String],
    rows: &[Vec<String>],
    width: usize,
) -> Vec<String> {
    let n = headers.len();
    if n == 0 {
        return Vec::new();
    }
    let natural: Vec<usize> = (0..n)
        .map(|i| {
            std::iter::once(headers)
                .chain(rows.iter().map(|row| row.as_slice()))
                .map(|row| mux_box::char_len(row.get(i).map(|c| c.as_str()).unwrap_or("")))
                .max()
                .unwrap_or(0)
        })
        .collect();
    let extra = width.saturating_sub(natural.iter().sum::<usize>() + 3 * n + 1);
    let name_cols = (n + 1) / 2;
    let ws: Vec<usize> = natural
        .iter()
        .enumerate()
        .map(|(i, w)| {
            if i % 2 == 0 {
                w + extra / name_cols + if (i / 2) < extra % name_cols { 1 } else { 0 }
            } else {
                *w
            }
        })
        .collect();
    let total: usize = ws.iter().sum::<usize>() + 3 * n + 1;
    let line = |l: &str, m: &str, r: &str| {
        let parts: Vec<String> = ws.iter().map(|w| "─".repeat(w + 2)).collect();
        format!("{}{}{}", l, parts.join(m), r)
    };
    let row = |cells: &[String]| {
        let parts: Vec<String> = cells
            .iter()
            .zip(ws.iter())
            .map(|(cell, w)| format!(" {} ", mux_box::box_pad(cell, *w)))
            .collect();
        format!("│{}│", parts.join("│"))
    };
    let head = format!("╭─ {} ", title);
    let top = format!(
        "{}{}╮",
        head,
        "─".repeat(total.saturating_sub(mux_box::char_len(&head) + 1))
    );
    let mut out = vec![top, row(headers), line("├", "┼", "┤")];
    out.extend(rows.iter().map(|row_cells| row(row_cells)));
    out.push(line("╰", "┴", "╯"));
    out
}

pub fn menu_cells(cells: &[String], inner: usize) -> Vec<String> {
    if cells.is_empty() {
        return Vec::new();
    }
    let cw = 2 + cells
        .iter()
        .map(|cell| mux_box::char_len(cell))
        .max()
        .unwrap_or(0)
        .max(1);
    let per = ((inner + 2) / cw).max(1);
    cells
        .chunks(per)
        .map(|chunk| {
            chunk
                .iter()
                .map(|cell| mux_box::box_pad(cell, cw))
                .collect::<String>()
                .trim_end()
                .to_owned()
        })
        .collect()
}

/// The role a drawn box row plays, read from the row itself: a marked cell is
/// the selection, a row carrying box edges is a border, the rest is body text.
pub fn classify(line: String) -> Row {
    let role = if line.contains('▸') {
        RowRole::Selected
    } else if line.chars().any(|c| matches!(c, '╭' | '╰' | '├')) {
        RowRole::Border
    } else {
        RowRole::Text
    };
    Row { text: line, role }
}

/// Wrap cells into rows that fit `inner`, keeping each row's strongest role.
pub fn menu_rows(cells: &[Row], inner: usize) -> Vec<Row> {
    if cells.is_empty() {
        return Vec::new();
    }
    let cw = 2 + cells
        .iter()
        .map(|cell| mux_box::char_len(&cell.text))
        .max()
        .unwrap_or(0)
        .max(1);
    let per = ((inner + 2) / cw).max(1);
    cells
        .chunks(per)
        .map(|chunk| {
            let mut text = String::new();
            let mut role = RowRole::Text;
            for cell in chunk {
                text.push_str(&mux_box::box_pad(&cell.text, cw));
                if cell.role == RowRole::Selected {
                    role = RowRole::Selected;
                } else if cell.role == RowRole::Error && role != RowRole::Selected {
                    role = RowRole::Error;
                }
            }
            Row {
                text: text.trim_end().to_owned(),
                role,
            }
        })
        .collect()
}

/// `menu_table` with the role of each row: headers dim, edges borders.
pub fn menu_table_rows(
    title: &str,
    headers: &[String],
    rows: &[Vec<String>],
    width: usize,
) -> Vec<Row> {
    let drawn = menu_table(title, headers, rows, width);
    let last = drawn.len().saturating_sub(1);
    drawn
        .into_iter()
        .enumerate()
        .map(|(index, line)| {
            let role = if index == 0 || index == 2 || index == last {
                RowRole::Border
            } else if index == 1 {
                RowRole::Dim
            } else {
                RowRole::Text
            };
            Row { text: line, role }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(name: &str) -> KeyWithModifier {
        match name {
            "space" => KeyWithModifier::new(BareKey::Char(' ')),
            other => KeyWithModifier::new(BareKey::Char(other.chars().next().unwrap())),
        }
    }

    fn mode_info_with(mode: InputMode, bindings: Vec<(&str, Action)>) -> ModeInfo {
        let mut table: Vec<(KeyWithModifier, Vec<Action>)> = bindings
            .into_iter()
            .map(|(k, action)| (key(k), vec![action]))
            .collect();
        table.push((
            key("p"),
            vec![Action::SwitchToMode {
                input_mode: InputMode::Pane,
            }],
        ));
        let mut keybinds: KeybindsVec = Vec::new();
        keybinds.push((mode, table));
        if mode != InputMode::Normal {
            keybinds.push((
                InputMode::Normal,
                vec![(
                    key("p"),
                    vec![Action::SwitchToMode {
                        input_mode: InputMode::Pane,
                    }],
                )],
            ));
        }
        ModeInfo {
            mode,
            keybinds,
            ..Default::default()
        }
    }

    #[test]
    fn keys_use_the_short_name_for_space() {
        assert_eq!(key_name(&key("space")), "SPC");
        assert_eq!(key_name(&key("b")), "b");
    }

    #[test]
    fn a_prefix_filters_the_bindings_that_are_still_reachable() {
        let entries = vec![
            MenuEntry {
                sequence: vec!["SPC".into(), "b".into()],
                command: "buffers".into(),
                group: "view".into(),
                action: None,
            },
            MenuEntry {
                sequence: vec!["SPC".into(), "w".into()],
                command: "panes".into(),
                group: "view".into(),
                action: None,
            },
            MenuEntry {
                sequence: vec!["i".into()],
                command: "write mode".into(),
                group: "leave".into(),
                action: None,
            },
        ];
        let model = MenuModel::from_entries(
            &mode_info_with(InputMode::Normal, vec![]),
            entries,
            &["SPC".into(), "b".into()],
            "any",
        );
        assert_eq!(model.groups.len(), 1);
        assert_eq!(model.groups[0].cells.len(), 1);
        assert!(model.groups[0].cells[0].contains("b > buffers"));
    }

    #[test]
    fn the_mode_switch_table_names_the_key_that_enters_each_mode() {
        let model = MenuModel::from_entries(
            &mode_info_with(InputMode::Normal, vec![]),
            vec![],
            &[],
            "any",
        );
        assert_eq!(
            model.modes,
            vec![ModeSwitch {
                mode: "pane".into(),
                key: "p".into(),
            }]
        );
        let (headers, rows) = model.mode_rows(40);
        assert_eq!(headers, vec!["mode", "key"]);
        assert_eq!(rows, vec![vec!["pane".to_owned(), "p".to_owned()]]);
    }

    #[test]
    fn groups_follow_the_multiplexer_order() {
        let model = MenuModel::from_entries(
            &mode_info_with(InputMode::Normal, vec![]),
            vec![
                MenuEntry {
                    sequence: vec!["q".into()],
                    command: "quit".into(),
                    group: "file".into(),
                    action: None,
                },
                MenuEntry {
                    sequence: vec!["h".into()],
                    command: "focus left".into(),
                    group: "focus".into(),
                    action: None,
                },
            ],
            &[],
            "any",
        );
        let names: Vec<&str> = model.groups.iter().map(|g| g.name.as_str()).collect();
        assert_eq!(names, vec!["file", "focus"]);
    }

    #[test]
    fn the_selected_cell_is_marked_in_its_group() {
        let model = MenuModel::from_entries(
            &mode_info_with(InputMode::Normal, vec![]),
            vec![
                MenuEntry {
                    sequence: vec!["q".into()],
                    command: "quit".into(),
                    group: "file".into(),
                    action: None,
                },
                MenuEntry {
                    sequence: vec!["h".into()],
                    command: "focus left".into(),
                    group: "focus".into(),
                    action: None,
                },
            ],
            &[],
            "any",
        )
        .with_selected(Some(1));
        let cells: Vec<String> = model
            .groups_at(40)
            .into_iter()
            .flat_map(|group| group.cells)
            .collect();
        assert!(cells.iter().any(|cell| cell.contains("▸ h > focus left")));
        assert!(cells.iter().all(|cell| !cell.contains("▸ q > quit")));
    }

    #[test]
    fn a_menu_box_is_a_closed_box() {
        let lines = menu_box("keys", &["a > b".to_owned()], 12);
        assert_eq!(lines.len(), 3);
        assert!(lines[0].starts_with("╭─ keys "));
        assert_eq!(mux_box::char_len(&lines[0]), 12);
        assert_eq!(lines[1], "│ a > b    │");
        assert_eq!(lines[2], "╰──────────╯");
    }

    #[test]
    fn cells_wrap_into_rows_that_fit_the_inner_width() {
        let cells = vec!["aa".to_owned(), "bb".to_owned(), "cc".to_owned()];
        let rows = menu_cells(&cells, 12);
        assert_eq!(rows, vec!["aa  bb  cc"]);
        let rows = menu_cells(&cells, 8);
        assert_eq!(rows, vec!["aa  bb", "cc"]);
    }

    #[test]
    fn a_table_pads_its_name_columns_to_the_width() {
        let headers = vec!["mode".to_owned(), "key".to_owned()];
        let rows = vec![vec!["pane".to_owned(), "p".to_owned()]];
        let lines = menu_table("modes", &headers, &rows, 30);
        assert_eq!(lines.len(), 5);
        assert!(lines[0].starts_with("╭─ modes "));
        assert!(lines[1].starts_with("│ mode"));
        assert_eq!(mux_box::char_len(&lines[0]), mux_box::char_len(&lines[1]));
    }

    #[test]
    fn menu_data_lists_the_table_before_the_groups() {
        let model = MenuModel::from_entries(
            &mode_info_with(InputMode::Normal, vec![]),
            vec![MenuEntry {
                sequence: vec!["q".into()],
                command: "quit".into(),
                group: "file".into(),
                action: None,
            }],
            &[],
            "any",
        );
        let (title, nodes) = model.menu_data(30);
        assert!(title.starts_with("NORMAL [any]"));
        assert!(matches!(nodes[0], MenuNode::Table { .. }));
        assert!(matches!(nodes[1], MenuNode::Group { .. }));
    }

    #[test]
    fn action_labels_and_groups_come_from_the_action() {
        assert_eq!(
            action_label(&Action::MoveFocus {
                direction: Direction::Left
            }),
            "focus left"
        );
        assert_eq!(
            group_of(&Action::MoveFocus {
                direction: Direction::Left
            }),
            "focus"
        );
        assert_eq!(
            group_of(&Action::SwitchToMode {
                input_mode: InputMode::Pane
            }),
            "leave"
        );
    }
}
