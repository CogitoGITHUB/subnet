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

/// Layers the shell knows about, in menu order.
pub const EDITOR_LAYERS: [&str; 4] = ["visual", "write", "find", "ai"];

/// The key that opens each layer, if any.
pub fn trigger_of(layer: &str) -> Option<&'static str> {
    match layer {
        "visual" | "find" => Some("space"),
        "write" => Some("i"),
        "ai" => Some("a"),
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

/// The shell's keymap: the layers and chords the screen actually routes.
pub fn default_keymap() -> Keymap {
    let mut visual = bind(&[
        ("i", "write-mode"),
        ("/", "find-mode"),
        ("space space", "menu-or-visual"),
        ("space f", "float-toggle"),
        ("space 1", "float-todo"),
        ("space 2", "float-journal"),
        ("space 3", "float-notes"),
        ("u", "open-tui-settings"),
        ("a", "ai-mode"),
        ("o", "open-opencode"),
        ("space j", "open-jump"),
        ("space w", "open-website"),
        ("escape", "visual-mode"),
        ("q", "quit"),
    ]);
    visual.extend(crate::command_runner::tui_packages().into_iter().map(
        |(package, _, sequence)| {
            Binding::new(sequence, &format!("open-tui-{package}"))
        },
    ));
    Keymap::new()
        .with_layer("visual", visual)
        .with_layer(
            "write",
            bind(&[("space space", "visual-mode"), ("escape", "visual-mode")]),
        )
        .with_layer("find", bind(&[("escape", "visual-mode")]))
        .with_layer(
            "ai",
            bind(&[
                ("i", "ai-insert"),
                ("enter", "ai-send"),
                ("escape", "ai-cancel"),
                ("pageup", "ai-scroll-up"),
                ("pagedown", "ai-scroll-down"),
                ("up", "ai-scroll-up"),
                ("down", "ai-scroll-down"),
                ("tab", "ai-next-block"),
                ("shift-tab", "ai-prev-block"),
                ("alt-e", "ai-expand"),
                ("y", "ai-approve"),
                ("n", "ai-deny"),
                ("ctrl-p", "ai-history-prev"),
                ("ctrl-n", "ai-history-next"),
                ("alt-y", "ai-copy"),
                ("alt-m", "ai-mode-cycle"),
                ("alt-l", "ai-model-cycle"),
                ("alt-p", "ai-pick-sessions"),
                ("ctrl-r", "ai-refresh"),
                ("alt-s", "ai-save"),
                ("alt-n", "ai-new-session"),
                ("alt-q", "ai-leave"),
                ("space space", "ai-menu"),
                ("space s", "ai-send"),
                ("space n", "ai-new-session"),
                ("space p", "ai-pick-sessions"),
                ("space m", "ai-model-cycle"),
                ("space b", "ai-mode-cycle"),
                ("space y", "ai-copy"),
                ("space w", "ai-save"),
                ("space e", "ai-expand"),
                ("space c", "ai-cancel"),
                ("space q", "ai-leave"),
                ("space i", "ai-insert"),
            ]),
        )
        .with_layer(
            "ai-write",
            bind(&[
                ("enter", "ai-send"),
                ("shift-enter", "ai-newline"),
                ("alt-enter", "ai-newline"),
                ("ctrl-j", "ai-newline"),
                ("escape", "ai-visual"),
                ("ctrl-p", "ai-history-prev"),
                ("ctrl-n", "ai-history-next"),
            ]),
        )
}
