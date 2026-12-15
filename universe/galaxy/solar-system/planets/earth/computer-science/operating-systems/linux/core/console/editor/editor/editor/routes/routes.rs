//! Key routing between the multiplexer, running programs and the editor.

pub use super::keymaps_shared::{keys_of, EDITOR_LAYERS, RESERVED_PREFIX};
use super::keymaps_shared::binding_of;

/// The owners a key can be routed to, from the outermost layer inwards.
pub const LAYERS: &[&str] = &["multiplexer", "program", "editor", "unclaimed"];

const NAMED_KEYS: &[&str] = &[
    "escape",
    "return",
    "tab",
    "space",
    "backspace",
    "delete",
    "up",
    "down",
    "left",
    "right",
    "home",
    "end",
    "pageup",
    "pagedown",
];

const NAMED_TEXT: &[(&str, &str)] = &[("space", " "), ("return", "\n")];

/// A single routing decision: which key was routed, who owns it, and what it
/// means once it gets there.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Routing {
    key: String,
    owner: &'static str,
    meaning: Option<String>,
}

impl Routing {
    pub fn new(key: impl Into<String>, owner: &'static str, meaning: Option<String>) -> Self {
        Self {
            key: key.into(),
            owner,
            meaning,
        }
    }

    pub fn key(&self) -> &str {
        &self.key
    }

    pub fn owner(&self) -> &str {
        self.owner
    }

    pub fn meaning(&self) -> Option<&str> {
        self.meaning.as_deref()
    }
}

/// The text a key inserts, if it inserts any.
pub fn text_of(key: &str) -> Option<&str> {
    for &(name, text) in NAMED_TEXT {
        if name == key {
            return Some(text);
        }
    }
    if NAMED_KEYS.contains(&key) {
        return None;
    }
    if key.starts_with("C-") || key.starts_with("M-") || key.starts_with("S-") {
        return None;
    }
    if key.chars().count() == 1 {
        return Some(key);
    }
    None
}

/// Route one key through the multiplexer, the program's claims and a layer of
/// the editor's keymaps.
pub fn route_key(key: &str, program_claims: &[&str], layer: &str) -> Routing {
    if key == RESERVED_PREFIX {
        return Routing::new(key, "multiplexer", None);
    }
    if program_claims.contains(&key) {
        return Routing::new(key, "program", None);
    }
    if let Some(bound) = binding_of(layer, key) {
        return Routing::new(key, "editor", Some(bound.to_owned()));
    }
    if layer == "write" {
        return match text_of(key) {
            Some(text) => Routing::new(key, "editor", Some(text.to_owned())),
            None => Routing::new(key, "unclaimed", None),
        };
    }
    Routing::new(key, "unclaimed", None)
}

/// Route a sequence of keys, keeping their order.
pub fn route_walk(keys: &[&str], program_claims: &[&str], layer: &str) -> Vec<Routing> {
    keys.iter()
        .map(|key| route_key(key, program_claims, layer))
        .collect()
}

/// Render one routing as `key -> owner meaning`, with `-` for no meaning.
pub fn route_line(answer: &Routing) -> String {
    let key = answer.key();
    let owner = answer.owner();
    let meaning = answer.meaning();
    format!("{} -> {} {}", key, owner, meaning.unwrap_or("-"))
}

/// Every binding of every editor layer as `(layer, key, meaning)`.
pub fn route_commands() -> Vec<(&'static str, &'static str, &'static str)> {
    EDITOR_LAYERS
        .iter()
        .flat_map(|layer| {
            keys_of(layer)
                .iter()
                .map(move |&(key, meaning)| (*layer, key, meaning))
        })
        .collect()
}

/// Every binding whose key is the reserved multiplexer prefix, as
/// `(layer, key)`.
pub fn reserved_prefix_collisions() -> Vec<(&'static str, &'static str)> {
    EDITOR_LAYERS
        .iter()
        .flat_map(|layer| {
            keys_of(layer)
                .iter()
                .filter(|binding| binding.0 == RESERVED_PREFIX)
                .map(move |&(key, _)| (*layer, key))
        })
        .collect()
}
