//! Keymap model: named layers of key sequences and the commands they run.
//!
//! This mirrors the multiplexer's `routes/keymaps-shared.rkt`: every editor
//! layer owns a list of bindings, a binding is a sequence of key names plus a
//! command, and a pending chord is matched by prefix.

use std::sync::OnceLock;

/// One key sequence and the command it runs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Binding {
    pub keys: Vec<String>,
    pub command: String,
}

impl Binding {
    pub fn new(sequence: &str, command: &str) -> Self {
        Self {
            keys: sequence_of(sequence),
            command: String::from(command),
        }
    }

    /// The sequence as the bar shows it, e.g. `space b` -> `SPC b`.
    pub fn text(&self) -> String {
        self.keys
            .iter()
            .map(|key| kname(key))
            .collect::<Vec<String>>()
            .join(" ")
    }
}

/// Split a binding key such as `"space space"` into its names.
pub fn sequence_of(key: &str) -> Vec<String> {
    key.split_whitespace().map(String::from).collect()
}

/// The short name of a key: `space` is shown as `SPC`.
pub fn kname(name: &str) -> String {
    if name == "space" {
        String::from("SPC")
    } else {
        String::from(name)
    }
}

/// Layers the multiplexer knows about, in menu order.
pub const EDITOR_LAYERS: [&str; 16] = [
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
    "buffer",
];

/// The key that opens each layer, if any.
pub fn trigger_of(layer: &str) -> Option<&'static str> {
    match layer {
        "visual" | "select" | "move" | "bar" | "bar-level" | "tab" | "tab-level" | "tab-move"
        | "buffer-move" | "project" | "workspace" | "project-move" | "workspace-move" | "find"
        | "undo" | "cursor" | "pin" | "pane" | "buffer" => Some("space"),
        "write" => Some("a"),
        _ => None,
    }
}

/// A set of layers with their bindings.
#[derive(Clone, Debug, Default)]
pub struct Keymap {
    layers: Vec<(String, Vec<Binding>)>,
}

impl Keymap {
    pub fn new() -> Self {
        Self { layers: Vec::new() }
    }

    pub fn with_layer(mut self, name: &str, bindings: Vec<Binding>) -> Self {
        self.layers.push((String::from(name), bindings));
        self
    }

    pub fn keys_of(&self, layer: &str) -> &[Binding] {
        self.layers
            .iter()
            .find(|(name, _)| name == layer)
            .map(|(_, keys)| keys.as_slice())
            .unwrap_or(&[])
    }

    pub fn layer_names(&self) -> impl Iterator<Item = &str> {
        self.layers.iter().map(|(name, _)| name.as_str())
    }

    pub fn binding_of(&self, layer: &str, keys: &[String]) -> Option<&Binding> {
        self.keys_of(layer)
            .iter()
            .find(|binding| binding.keys == keys)
    }

    /// True when `keys` is a strict prefix of a longer binding in `layer`.
    pub fn prefix_of(&self, layer: &str, keys: &[String]) -> bool {
        self.keys_of(layer)
            .iter()
            .any(|binding| binding.keys.len() > keys.len() && binding.keys.starts_with(keys))
    }

    /// Bindings reachable after the pending chord, with the rest of the keys.
    pub fn following<'a>(
        &'a self,
        layer: &str,
        pending: &[String],
    ) -> Vec<(&'a Binding, Vec<String>)> {
        self.keys_of(layer)
            .iter()
            .filter(|binding| {
                binding.keys.len() > pending.len() && binding.keys.starts_with(pending)
            })
            .map(|binding| (binding, binding.keys[pending.len()..].to_vec()))
            .collect()
    }
}

/// The shared keymap, built once.
pub fn shared() -> &'static Keymap {
    static MAP: OnceLock<Keymap> = OnceLock::new();
    MAP.get_or_init(default_keymap)
}

fn bind(rows: &[(&str, &str)]) -> Vec<Binding> {
    rows.iter()
        .map(|(sequence, command)| Binding::new(sequence, command))
        .collect()
}

/// The default keymap, following the multiplexer's key tables.
pub fn default_keymap() -> Keymap {
    Keymap::new()
        .with_layer(
            "visual",
            bind(&[
                ("i", "write-mode"),
                ("space space", "menu-or-visual"),
                ("space b", "buffer-layer"),
                ("space w", "pane-layer"),
                ("space e", "editor-layer"),
                ("space s", "shell-layer"),
                ("space p", "project-layer"),
                ("space k", "workspace-layer"),
                ("t", "scroll-up"),
                ("h", "scroll-down"),
                ("T", "page-up"),
                ("H", "page-down"),
                ("q", "quit"),
                ("a", "kind-any"),
                ("p", "kind-paragraph"),
                ("e", "kind-section"),
                ("c", "kind-code"),
                ("k", "kind-comment"),
                ("l", "kind-title"),
                ("x", "kind-todo"),
                ("o", "kind-todo-open"),
                ("d", "kind-todo-done"),
                ("escape", "visual-mode"),
            ]),
        )
        .with_layer(
            "write",
            bind(&[("space space", "visual-mode"), ("escape", "visual-mode")]),
        )
        .with_layer(
            "select",
            bind(&[
                ("space space", "mode"),
                ("space v", "sel-cancel"),
                ("n", "sel-left"),
                ("s", "sel-right"),
                ("left", "sel-left"),
                ("right", "sel-right"),
                ("up", "sel-up"),
                ("down", "sel-down"),
                ("w", "sel-word"),
                ("b", "sel-word-back"),
                ("h", "sel-block-back"),
                ("t", "sel-block-forward"),
                ("a", "kind-any"),
                ("p", "kind-paragraph"),
                ("e", "kind-section"),
                ("c", "kind-code"),
                ("k", "kind-comment"),
                ("l", "kind-title"),
                ("x", "kind-todo"),
                ("o", "kind-todo-open"),
                ("d", "kind-todo-done"),
                ("y", "copy"),
                ("space y", "copy"),
                ("space d", "cut"),
                ("space p", "paste"),
                ("j", "sel-next-match"),
                ("v", "sel-all-matches"),
                ("r", "sel-drop"),
                ("escape", "sel-cancel"),
            ]),
        )
        .with_layer(
            "move",
            bind(&[
                ("h", "block-move-up"),
                ("t", "block-move-down"),
                ("up", "block-move-up"),
                ("down", "block-move-down"),
                ("escape", "visual-mode"),
            ]),
        )
        .with_layer(
            "undo",
            bind(&[
                ("h", "undo-back"),
                ("t", "undo-forward"),
                ("n", "undo-up"),
                ("s", "undo-down"),
                ("a", "undo-branch-back"),
                ("w", "undo-branch-forward"),
                ("e", "undo-tip"),
                ("m", "undo-mark"),
                ("u", "undo-unmark"),
                ("d", "undo-diff"),
                ("l", "undo-live"),
                ("k", "undo-keep"),
                ("return", "undo-keep"),
                ("y", "copy"),
                ("up", "move-up"),
                ("down", "move-down"),
                ("left", "move-left"),
                ("right", "move-right"),
                ("escape", "undo-cancel"),
            ]),
        )
        .with_layer(
            "cursor",
            bind(&[
                ("t", "cur-next-block"),
                ("h", "cur-prev-block"),
                ("down", "cur-below"),
                ("up", "cur-above"),
                ("left", "move-left"),
                ("right", "move-right"),
                ("j", "cur-next-match"),
                ("v", "cur-all-matches"),
                ("r", "cur-drop"),
                ("z", "cur-clear"),
                ("f", "write-mode"),
                ("s", "select-mode"),
                ("a", "kind-any"),
                ("p", "kind-paragraph"),
                ("e", "kind-section"),
                ("c", "kind-code"),
                ("k", "kind-comment"),
                ("l", "kind-title"),
                ("x", "kind-todo"),
                ("o", "kind-todo-open"),
                ("d", "kind-todo-done"),
                ("escape", "cur-leave"),
            ]),
        )
        .with_layer(
            "bar",
            bind(&[
                ("p", "bar-place-next"),
                ("b", "bar-bottom"),
                ("u", "bar-top"),
                ("l", "bar-left"),
                ("r", "bar-right"),
                ("s", "bar-sides"),
                ("d", "bar-style"),
                ("x", "bar-hide"),
                ("left", "bar-left"),
                ("right", "bar-right"),
                ("up", "bar-top"),
                ("down", "bar-bottom"),
                ("v", "bar-level-mode"),
                ("escape", "visual-mode"),
            ]),
        )
        .with_layer(
            "bar-level",
            bind(&[
                ("h", "bar-less"),
                ("t", "bar-more"),
                ("left", "bar-less"),
                ("right", "bar-more"),
                ("escape", "bar-mode"),
            ]),
        )
        .with_layer(
            "tab",
            bind(&[
                ("h", "tab-prev"),
                ("t", "tab-next"),
                ("left", "tab-prev"),
                ("right", "tab-next"),
                ("o", "tab-open"),
                ("m", "tab-move-mode"),
                ("r", "tab-rename"),
                ("d", "tab-close"),
                ("s", "tab-next"),
                ("H", "tab-move-left"),
                ("T", "tab-move-right"),
                ("c", "tab-close"),
                ("p", "tab-place-next"),
                ("u", "tab-top"),
                ("b", "tab-bottom"),
                ("j", "tab-join"),
                ("x", "tab-hide"),
                ("v", "tab-level-mode"),
                ("escape", "visual-mode"),
            ]),
        )
        .with_layer(
            "tab-level",
            bind(&[
                ("h", "tab-less"),
                ("t", "tab-more"),
                ("left", "tab-less"),
                ("right", "tab-more"),
                ("escape", "tab-mode"),
            ]),
        )
        .with_layer(
            "tab-move",
            bind(&[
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
            ]),
        )
        .with_layer(
            "project",
            bind(&[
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
                ("r", "project-rename"),
                ("d", "project-remove"),
                ("p", "tab-place-next"),
                ("u", "tab-top"),
                ("b", "tab-bottom"),
                ("j", "tab-join"),
                ("x", "tab-hide"),
                ("v", "tab-level-mode"),
                ("escape", "visual-mode"),
            ]),
        )
        .with_layer(
            "project-move",
            bind(&[
                ("h", "project-move-left"),
                ("s", "project-move-right"),
                ("left", "project-move-left"),
                ("right", "project-move-right"),
                ("space space", "project-move-back"),
                ("escape", "project-move-back"),
            ]),
        )
        .with_layer(
            "workspace",
            bind(&[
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
                ("r", "workspace-rename"),
                ("d", "workspace-remove"),
                ("p", "tab-place-next"),
                ("u", "tab-top"),
                ("b", "tab-bottom"),
                ("j", "tab-join"),
                ("x", "tab-hide"),
                ("v", "tab-level-mode"),
                ("escape", "visual-mode"),
            ]),
        )
        .with_layer(
            "workspace-move",
            bind(&[
                ("h", "workspace-move-left"),
                ("s", "workspace-move-right"),
                ("left", "workspace-move-left"),
                ("right", "workspace-move-right"),
                ("space space", "workspace-move-back"),
                ("escape", "workspace-move-back"),
            ]),
        )
        .with_layer(
            "buffer",
            bind(&[
                ("h", "buffer-previous"),
                ("t", "buffer-next"),
                ("n", "buffer-new"),
                ("c", "buffer-close"),
                ("d", "buffer-close"),
                ("r", "buffer-rename"),
                ("m", "buffer-move-mode"),
                ("H", "buffer-move-left"),
                ("T", "buffer-move-right"),
                ("escape", "visual-mode"),
            ]),
        )
        .with_layer(
            "buffer-move",
            bind(&[
                ("h", "buffer-move-left"),
                ("s", "buffer-move-right"),
                ("left", "buffer-move-left"),
                ("right", "buffer-move-right"),
                ("space space", "buffer-move-back"),
                ("escape", "buffer-move-back"),
            ]),
        )
        .with_layer(
            "find",
            bind(&[
                ("f t", "find-file-text"),
                ("f b", "find-file-blocks"),
                ("f d", "find-file-todos"),
                ("p t", "find-project-text"),
                ("p b", "find-project-blocks"),
                ("p d", "find-project-todos"),
                ("p n", "find-project-files"),
                ("w t", "find-workspace-text"),
                ("w b", "find-workspace-blocks"),
                ("w d", "find-workspace-todos"),
                ("w n", "find-workspace-files"),
                ("escape", "visual-mode"),
            ]),
        )
        .with_layer(
            "pin",
            bind(&[
                ("a", "pin-add"),
                ("d", "pin-delete"),
                ("h", "pin-prev"),
                ("t", "pin-next"),
                ("u", "pin-top"),
                ("b", "pin-bottom"),
                ("n", "pin-earlier"),
                ("s", "pin-later"),
                ("x", "pin-hide"),
                ("left", "pin-prev"),
                ("up", "pin-prev"),
                ("right", "pin-next"),
                ("down", "pin-next"),
                ("f", "pin-keep"),
                ("escape", "visual-mode"),
            ]),
        )
        .with_layer(
            "pane",
            bind(&[
                ("h", "pane-focus-left"),
                ("s", "pane-focus-right"),
                ("t", "pane-focus-down"),
                ("n", "pane-focus-up"),
                ("v", "pane-split-right"),
                ("w", "pane-split-down"),
                ("c", "pane-close"),
                ("d", "pane-close"),
                ("H", "pane-swap-left"),
                ("T", "pane-swap-down"),
                ("N", "pane-swap-up"),
                ("S", "pane-swap-right"),
                ("f", "float-toggle"),
                ("1", "float-todo"),
                ("2", "float-journal"),
                ("3", "float-notes"),
                ("e", "float-settings"),
                ("z", "float-size"),
                ("g", "float-grow"),
                ("k", "float-shrink"),
                ("escape", "visual-mode"),
            ]),
        )
}
