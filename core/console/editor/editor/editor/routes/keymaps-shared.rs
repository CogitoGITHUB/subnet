//! Shared keymap tables and lookups for the editor routes.

use crate::devloop::start_shared::{baked_tables, mode};
use crate::tui::float::pins_keys_shared::PIN_KEYS;

pub use crate::tui::bar::bar_keys_shared::{BAR_KEYS, BAR_LEVEL_KEYS};
pub use crate::tui::blocks::blocks_keys_shared::MOVE_KEYS;
pub use crate::tui::float::pins_keys_shared::CURSOR_KEYS;
pub use crate::tui::marks::marks_keys_shared::{JUMP_KEYS, MARK_KEYS};
pub use crate::tui::multi::multi_keys_shared::SELECT_KEYS;
pub use crate::tui::split::split_keys_shared::SPLIT_KEYS;
pub use crate::tui::tabs::finder_keys_shared::FIND_KEYS;
pub use crate::tui::tabs::tabs_keys_shared::{TAB_KEYS, TAB_LEVEL_KEYS};
pub use crate::tui::text::search_keys_shared::SEARCH_KEYS;
pub use crate::tui::undo::undo_keys_shared::UNDO_KEYS;

/// A key sequence paired with the action it triggers.
pub type Binding = (&'static str, &'static str);

/// The bindings of one layer.
pub type KeyList = &'static [Binding];

/// A layer name paired with its bindings.
pub type Keymap = (&'static str, KeyList);

pub const RESERVED_PREFIX: &str = "f1";

pub const EDITOR_LAYERS: &[&str] = &[
    "visual",
    "write",
    "select",
    "move",
    "undo",
    "cursor",
    "bar",
    "bar-level",
    "tab",
    "tab-level",
    "find",
    "pin",
    "pane",
    "project",
    "workspace",
    "float",
    "mark",
    "mark-jump",
    "search",
];

pub const TRIGGER_OF: &[(&str, &str)] = &[
    ("visual", "space"),
    ("write", "tab"),
    ("select", "space"),
    ("move", "space"),
    ("bar", "space"),
    ("bar-level", "space"),
    ("tab", "space"),
    ("tab-level", "space"),
    ("tab-move", "space"),
    ("project-move", "space"),
    ("workspace-move", "space"),
    ("find", "space"),
    ("undo", "space"),
    ("cursor", "space"),
    ("pin", "space"),
    ("pane", "space"),
    ("project", "space"),
    ("workspace", "space"),
    ("float", "space"),
    ("mark", "space"),
    ("mark-jump", "'"),
];

pub const FLOAT_KEYS: KeyList = &[
    ("1", "float-todo"),
    ("2", "float-journal"),
    ("3", "float-notes"),
    ("z", "float-size"),
    ("m", "float-grow"),
    ("b", "float-shrink"),
    ("a", "float-capture"),
    ("x", "float-back"),
    ("0", "float-back"),
    ("escape", "float-back"),
    ("space space", "float-back"),
];

pub const PROJECT_KEYS: KeyList = &[
    ("h", "project-prev"),
    ("t", "project-next"),
    ("left", "project-prev"),
    ("right", "project-next"),
    ("m", "project-move-mode"),
    ("H", "project-move-left"),
    ("T", "project-move-right"),
    ("c", "project-close"),
    ("o", "project-open"),
    ("n", "project-new"),
    ("d", "project-remove"),
    ("r", "project-rename"),
    ("p", "tab-place-next"),
    ("u", "tab-top"),
    ("b", "tab-bottom"),
    ("j", "tab-join"),
    ("x", "tab-hide"),
    ("v", "tab-level-mode"),
    ("escape", "visual-mode"),
];

pub const WORKSPACE_KEYS: KeyList = &[
    ("h", "workspace-prev"),
    ("t", "workspace-next"),
    ("left", "workspace-prev"),
    ("right", "workspace-next"),
    ("m", "workspace-move-mode"),
    ("H", "workspace-move-left"),
    ("T", "workspace-move-right"),
    ("c", "workspace-close"),
    ("o", "workspace-open"),
    ("n", "workspace-new"),
    ("d", "workspace-remove"),
    ("r", "workspace-rename"),
    ("p", "tab-place-next"),
    ("u", "tab-top"),
    ("b", "tab-bottom"),
    ("j", "tab-join"),
    ("x", "tab-hide"),
    ("v", "tab-level-mode"),
    ("escape", "visual-mode"),
];

pub const NORMAL_KEYS: KeyList = &[
    ("w", "block-edit"),
    ("h", "block-up"),
    ("t", "block-down"),
    ("n", "move-left"),
    ("s", "move-right"),
    ("m", "block-move-mode"),
    ("a", "kind-any"),
    ("p", "kind-paragraph"),
    ("e", "kind-section"),
    ("c", "kind-code"),
    ("k", "kind-comment"),
    ("l", "kind-title"),
    ("x", "kind-todo"),
    ("o", "kind-todo-open"),
    ("d", "kind-todo-done"),
    ("i", "block-text"),
    ("g", "view-up"),
    ("r", "view-down"),
    ("T", "view-page-up"),
    ("H", "view-page-down"),
    ("pageup", "view-page-up"),
    ("pagedown", "view-page-down"),
    ("space v", "select-mode"),
    ("space c", "cursor-mode"),
    ("space y", "copy"),
    ("space p", "paste"),
    ("space d", "cut"),
    ("space s", "save"),
    ("space q", "quit"),
    ("q", "quit"),
    ("space u", "undo-mode"),
    ("space ?", "explorer"),
    ("space g", "send"),
    ("space b", "bar-mode"),
    ("space t", "tab-mode"),
    ("space z", "focus-toggle"),
    ("space /", "find-mode"),
    ("/", "search-mode"),
    ("?", "search-mode"),
    ("*", "search-word"),
    ("space k", "check"),
    ("space n", "next-block"),
    ("space e", "block-end"),
    ("space o", "pin-mode"),
    ("space w", "pane-mode"),
    ("space x", "float-mode"),
    ("space a", "float-capture"),
    ("space j", "project-mode"),
    ("space l", "workspace-mode"),
    ("space m", "mark-mode"),
    ("'", "mark-jump-mode"),
    ("C-o", "jump-back"),
    ("C-i", "jump-forward"),
    ("up", "block-up"),
    ("down", "block-down"),
    ("left", "move-left"),
    ("right", "move-right"),
    ("escape", "visual-mode"),
    ("backspace", "delete"),
];

pub const INSERT_KEYS: KeyList = &[
    ("tab tab", "mode"),
    ("tab s", "save"),
    ("tab p", "paste"),
    ("tab b", "blocks"),
    ("escape", "leave-write"),
    ("up", "move-up"),
    ("down", "move-down"),
    ("left", "move-left"),
    ("right", "move-right"),
    ("backspace", "delete"),
];

pub const TAB_MOVE_KEYS: KeyList = &[
    ("h", "tab-move-left"),
    ("s", "tab-move-right"),
    ("left", "tab-move-left"),
    ("right", "tab-move-right"),
    ("n", "tab-top"),
    ("up", "tab-top"),
    ("t", "tab-bottom"),
    ("down", "tab-bottom"),
    ("space space", "tab-move-back"),
    ("escape", "tab-move-back"),
];

pub const PROJECT_MOVE_KEYS: KeyList = &[
    ("h", "project-move-left"),
    ("s", "project-move-right"),
    ("left", "project-move-left"),
    ("right", "project-move-right"),
    ("space space", "project-move-back"),
    ("escape", "project-move-back"),
];

pub const WORKSPACE_MOVE_KEYS: KeyList = &[
    ("h", "workspace-move-left"),
    ("s", "workspace-move-right"),
    ("left", "workspace-move-left"),
    ("right", "workspace-move-right"),
    ("space space", "workspace-move-back"),
    ("escape", "workspace-move-back"),
];

/// The layer keymaps, using the baked tables when the editor runs in baked mode.
pub fn keymaps() -> Vec<Keymap> {
    if mode() == "baked" {
        if let Some(tables) = baked_tables() {
            return tables;
        }
    }

    vec![
        ("visual", NORMAL_KEYS),
        ("write", INSERT_KEYS),
        ("select", SELECT_KEYS),
        ("move", MOVE_KEYS),
        ("bar", BAR_KEYS),
        ("bar-level", BAR_LEVEL_KEYS),
        ("tab", TAB_KEYS),
        ("tab-level", TAB_LEVEL_KEYS),
        ("tab-move", TAB_MOVE_KEYS),
        ("project-move", PROJECT_MOVE_KEYS),
        ("workspace-move", WORKSPACE_MOVE_KEYS),
        ("find", FIND_KEYS),
        ("undo", UNDO_KEYS),
        ("cursor", CURSOR_KEYS),
        ("pin", PIN_KEYS),
        ("pane", SPLIT_KEYS),
        ("project", PROJECT_KEYS),
        ("workspace", WORKSPACE_KEYS),
        ("float", FLOAT_KEYS),
        ("mark", MARK_KEYS),
        ("mark-jump", JUMP_KEYS),
        ("search", SEARCH_KEYS),
    ]
}

/// The bindings of a layer, with a menu/visual fallback on `space space`.
pub fn keys_of(layer: &str) -> Vec<Binding> {
    let mut plain = keys_of_plain(layer);
    if plain.is_empty() || plain.iter().any(|(key, _)| *key == "space space") {
        plain
    } else {
        plain.push(("space space", "menu-or-visual"));
        plain
    }
}

/// The bindings of a layer without the menu/visual fallback.
pub fn keys_of_plain(layer: &str) -> Vec<Binding> {
    keymaps()
        .into_iter()
        .find(|(name, _)| *name == layer)
        .map(|(_, keys)| keys.to_vec())
        .unwrap_or_default()
}

/// The action bound to `key` in `layer`, if any.
pub fn binding_of(layer: &str, key: &str) -> Option<&'static str> {
    keys_of(layer)
        .into_iter()
        .find(|(bound, _)| *bound == key)
        .map(|(_, action)| action)
}

/// Splits a binding's key sequence into its non-empty names.
pub fn sequence_of(key: &str) -> Vec<&str> {
    key.split(' ').filter(|name| !name.is_empty()).collect()
}

/// Whether some binding in `layer` starts with `names` and continues past it.
pub fn prefix_of(layer: &str, names: &[&str]) -> bool {
    keys_of(layer).iter().any(|(key, _)| {
        let wanted = sequence_of(key);
        wanted.len() > names.len() && wanted[..names.len()] == names[..]
    })
}
