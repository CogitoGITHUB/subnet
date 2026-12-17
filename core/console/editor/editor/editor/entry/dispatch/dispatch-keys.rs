//! Translation of `entry/dispatch/dispatch-keys.rkt`.
//!
//! Exposes the same two command verbs:
//!
//! * [`routes_walk`] prints, for a layer, the route each of its keys resolves
//!   to;
//! * [`keys_verb`] resolves raw hex key codes to key names and prints the
//!   route for each name.

// The key decoder of the input layer: the same one the hot path answers
// `keys` requests with.
#[path = "../../input/read.rs"]
mod read;

// The editor's startup settings, for the baked keymap mode. `start-shared`
// asks the machine and narration layers for two small helpers; they are given
// here with the same meaning as in their own modules.
#[allow(dead_code)]
mod machine {
    pub mod directories_shared {
        use std::env;
        use std::path::PathBuf;

        /// The directory the editor keeps its state in.
        pub fn state_dir() -> PathBuf {
            let base = match env::var_os("XDG_STATE_HOME") {
                Some(value) if !value.is_empty() => PathBuf::from(value),
                _ => match env::var_os("HOME") {
                    Some(home) => PathBuf::from(home).join(".local").join("share"),
                    None => env::temp_dir(),
                },
            };
            base.join("editor")
        }
    }
}
#[allow(dead_code)]
mod narration {
    pub mod print_console_shared {
        /// Prints one line of narration.
        pub fn print_line(line: &str) {
            println!("{line}");
        }
    }
}
#[allow(dead_code)]
#[path = "../../devloop/start-shared.rs"]
mod devloop_start_shared;

// The layer key tables, from the tui modules that own them.
#[allow(dead_code)]
mod tables {
    pub mod bar_keys {
        include!("../../tui/bar/bar-keys-shared.rs");
    }
    pub mod blocks_keys {
        include!("../../tui/blocks/blocks-keys-shared.rs");
    }
    pub mod pins_keys {
        include!("../../tui/float/pins-keys-shared.rs");
    }
    pub mod multi_keys {
        include!("../../tui/multi/multi-keys-shared.rs");
    }
    pub mod split_keys {
        include!("../../tui/split/split-keys-shared.rs");
    }
    pub mod finder_keys {
        include!("../../tui/tabs/finder-keys-shared.rs");
    }
    pub mod marks_keys {
        include!("../../tui/marks/marks-keys-shared.rs");
    }
    pub mod search_keys {
        include!("../../tui/text/search-keys-shared.rs");
    }
    pub mod tabs_keys {
        include!("../../tui/tabs/tabs-keys-shared.rs");
    }
    pub mod undo_keys {
        include!("../../tui/undo/undo-keys-shared.rs");
    }
}

use devloop_start_shared::{baked_tables, mode};
use tables::bar_keys::{BAR_KEYS, BAR_LEVEL_KEYS};
use tables::blocks_keys::MOVE_KEYS;
use tables::finder_keys::FIND_KEYS;
use tables::marks_keys::{JUMP_KEYS, MARK_KEYS};
use tables::multi_keys::{CURSOR_KEYS, SELECT_KEYS};
use tables::pins_keys::PIN_KEYS;
use tables::search_keys::SEARCH_KEYS;
use tables::split_keys::SPLIT_KEYS;
use tables::tabs_keys::{TAB_KEYS, TAB_LEVEL_KEYS};
use tables::undo_keys::UNDO_KEYS;

// ---------------------------------------------------------------------------
// Translated functions
// ---------------------------------------------------------------------------

/// Walks the routes for a layer.
///
/// `args` is `(layer claims ...)`: the layer defaults to `"visual"`, and the
/// remaining strings are the program's claims.
pub fn routes_walk(args: &[String]) {
    let layer = args.first().map(String::as_str).unwrap_or("visual");
    let claims: &[String] = args.get(1..).unwrap_or(&[]);

    let reserved = reserved_prefix();

    let keys = if args.is_empty() {
        let mut keys = Vec::with_capacity(1);
        keys.push(reserved.to_string());
        keys.extend(keys_of(layer).into_iter().map(|(key, _)| key));
        keys
    } else {
        vec![reserved.to_string()]
    };

    let claims_text = if claims.is_empty() {
        "none".to_string()
    } else {
        claims.join(" ")
    };
    print_line(&format!(
        "layer: {layer}  program claims: {claims_text}  reserved prefix: {reserved}"
    ));

    let key_refs: Vec<&str> = keys.iter().map(String::as_str).collect();
    let claim_refs: Vec<&str> = claims.iter().map(String::as_str).collect();
    for answer in route_walk(&key_refs, &claim_refs, layer) {
        print_line(&route_line(&answer));
    }
}

/// Resolves hex key codes for a layer and prints the route of every key name.
///
/// `args` is `(layer hex ...)`: the layer defaults to `"visual"`.
pub fn keys_verb(args: &[String]) {
    let layer = args.first().map(String::as_str).unwrap_or("visual");
    let hexes: &[String] = args.get(1..).unwrap_or(&[]);

    for hex in hexes {
        let names = key_names(&hex_to_bytes(hex));
        if names.is_empty() {
            print_line(&format!("{hex} -> no key"));
        } else {
            for name in names {
                let answer = route_of_key(&name, &[], layer);
                let first = &answer.0;
                let second = if answer.1.is_empty() {
                    "-"
                } else {
                    answer.1.as_str()
                };
                print_line(&format!("{name} -> {first} {second}"));
            }
        }
    }
}

/// Prints one line to the console.
fn print_line(line: &str) {
    use std::io::Write;

    let stdout = std::io::stdout();
    let mut output = stdout.lock();
    writeln!(output, "{line}").expect("writing to stdout");
}

// ---------------------------------------------------------------------------
// Keymaps (routes/keymaps-shared.rkt)
// ---------------------------------------------------------------------------

/// A key sequence paired with the action it triggers.
type Binding = (String, String);

/// The bindings of one layer.
type KeyList = Vec<Binding>;

/// A layer name paired with its bindings.
type Keymap = (String, KeyList);

/// A layer's key table as written in a tui module.
type StaticKeys = &'static [(&'static str, &'static str)];

/// The bindings of one static table, as owned pairs.
fn owned(keys: &[(&str, &str)]) -> KeyList {
    keys.iter()
        .map(|(key, action)| (key.to_string(), action.to_string()))
        .collect()
}

/// The multiplexer's reserved prefix.
const RESERVED_PREFIX: &str = "f1";

const FLOAT_KEYS: StaticKeys = &[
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

const PROJECT_KEYS: StaticKeys = &[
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

const WORKSPACE_KEYS: StaticKeys = &[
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

const NORMAL_KEYS: StaticKeys = &[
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

const INSERT_KEYS: StaticKeys = &[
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

const TAB_MOVE_KEYS: StaticKeys = &[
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

const PROJECT_MOVE_KEYS: StaticKeys = &[
    ("h", "project-move-left"),
    ("s", "project-move-right"),
    ("left", "project-move-left"),
    ("right", "project-move-right"),
    ("space space", "project-move-back"),
    ("escape", "project-move-back"),
];

const WORKSPACE_MOVE_KEYS: StaticKeys = &[
    ("h", "workspace-move-left"),
    ("s", "workspace-move-right"),
    ("left", "workspace-move-left"),
    ("right", "workspace-move-right"),
    ("space space", "workspace-move-back"),
    ("escape", "workspace-move-back"),
];

/// The layer keymaps, using the baked tables when the editor runs in baked mode.
fn keymaps() -> Vec<Keymap> {
    if mode() == "baked" {
        if let Some(tables) = baked_tables() {
            return baked_keymaps(&tables);
        }
    }

    vec![
        ("visual".to_string(), owned(NORMAL_KEYS)),
        ("write".to_string(), owned(INSERT_KEYS)),
        ("select".to_string(), owned(SELECT_KEYS)),
        ("move".to_string(), owned(MOVE_KEYS)),
        ("bar".to_string(), owned(BAR_KEYS)),
        ("bar-level".to_string(), owned(BAR_LEVEL_KEYS)),
        ("tab".to_string(), owned(TAB_KEYS)),
        ("tab-level".to_string(), owned(TAB_LEVEL_KEYS)),
        ("tab-move".to_string(), owned(TAB_MOVE_KEYS)),
        ("project-move".to_string(), owned(PROJECT_MOVE_KEYS)),
        ("workspace-move".to_string(), owned(WORKSPACE_MOVE_KEYS)),
        ("find".to_string(), owned(FIND_KEYS)),
        ("undo".to_string(), owned(UNDO_KEYS)),
        ("cursor".to_string(), owned(CURSOR_KEYS)),
        ("pin".to_string(), owned(PIN_KEYS)),
        ("pane".to_string(), owned(SPLIT_KEYS)),
        ("project".to_string(), owned(PROJECT_KEYS)),
        ("workspace".to_string(), owned(WORKSPACE_KEYS)),
        ("float".to_string(), owned(FLOAT_KEYS)),
        ("mark".to_string(), owned(MARK_KEYS)),
        ("mark-jump".to_string(), owned(JUMP_KEYS)),
        ("search".to_string(), owned(SEARCH_KEYS)),
    ]
}

/// The baked keymap tables as layer keymaps: `((layer (key action) ...) ...)`.
fn baked_keymaps(tables: &devloop_start_shared::Sexp) -> Vec<Keymap> {
    use devloop_start_shared::Sexp;

    fn text(value: &Sexp) -> Option<String> {
        match value {
            Sexp::Str(text) => Some(text.clone()),
            Sexp::Symbol(name) => Some(name.clone()),
            _ => None,
        }
    }

    let Sexp::List(entries) = tables else {
        return Vec::new();
    };
    entries
        .iter()
        .filter_map(|entry| {
            let Sexp::List(pair) = entry else {
                return None;
            };
            if pair.len() < 2 {
                return None;
            }
            let layer = text(&pair[0])?;
            let Sexp::List(keys) = &pair[1] else {
                return None;
            };
            let bindings = keys
                .iter()
                .filter_map(|binding| {
                    let Sexp::List(pair) = binding else {
                        return None;
                    };
                    if pair.len() < 2 {
                        return None;
                    }
                    Some((text(&pair[0])?, text(&pair[1])?))
                })
                .collect();
            Some((layer, bindings))
        })
        .collect()
}

/// The bindings of a layer, with a menu/visual fallback on `space space`.
pub fn keys_of(layer: &str) -> Vec<Binding> {
    let mut plain = keys_of_plain(layer);
    if plain.is_empty() || plain.iter().any(|(key, _)| key == "space space") {
        plain
    } else {
        plain.push(("space space".to_string(), "menu-or-visual".to_string()));
        plain
    }
}

/// The bindings of a layer without the menu/visual fallback.
fn keys_of_plain(layer: &str) -> Vec<Binding> {
    keymaps()
        .into_iter()
        .find(|(name, _)| name == layer)
        .map(|(_, keys)| keys)
        .unwrap_or_default()
}

/// The action bound to `key` in `layer`, if any.
pub fn binding_of(layer: &str, key: &str) -> Option<String> {
    keys_of(layer)
        .into_iter()
        .find(|(bound, _)| bound == key)
        .map(|(_, action)| action)
}

fn reserved_prefix() -> &'static str {
    RESERVED_PREFIX
}

// ---------------------------------------------------------------------------
// Routing (routes/routes.rkt)
// ---------------------------------------------------------------------------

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
struct Routing {
    key: String,
    owner: &'static str,
    meaning: Option<String>,
}

impl Routing {
    fn new(key: impl Into<String>, owner: &'static str, meaning: Option<String>) -> Self {
        Self {
            key: key.into(),
            owner,
            meaning,
        }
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
fn route_key(key: &str, program_claims: &[&str], layer: &str) -> Routing {
    if key == RESERVED_PREFIX {
        return Routing::new(key, "multiplexer", None);
    }
    if program_claims.contains(&key) {
        return Routing::new(key, "program", None);
    }
    if let Some(bound) = binding_of(layer, key) {
        return Routing::new(key, "editor", Some(bound));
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
fn route_walk(keys: &[&str], program_claims: &[&str], layer: &str) -> Vec<Routing> {
    keys.iter()
        .map(|key| route_key(key, program_claims, layer))
        .collect()
}

/// Render one routing as `key -> owner meaning`, with `-` for no meaning.
fn route_line(answer: &Routing) -> String {
    format!(
        "{} -> {} {}",
        answer.key,
        answer.owner,
        answer.meaning.as_deref().unwrap_or("-")
    )
}

// ---------------------------------------------------------------------------
// Keyboard (routes/keyboard.rkt)
// ---------------------------------------------------------------------------

/// A key routed to a layer and a binding: `(layer, binding)`.
type KeyRoute = (String, String);

/// Routes a key to a layer and binding.
fn route_of_key(key: &str, _program_claims: &[&str], layer: &str) -> KeyRoute {
    if let Some(bound) = binding_of(layer, key) {
        (layer.to_owned(), bound)
    } else if layer == "write" && text_key(key) {
        (layer.to_owned(), key.to_owned())
    } else {
        ("unclaimed".to_owned(), String::new())
    }
}

/// Whether `key` is a single printable text key.
fn text_key(key: &str) -> bool {
    key.chars().count() == 1
        && !key.starts_with("C-")
        && !key.starts_with("M-")
        && !key.starts_with("S-")
}

/// Decodes a hexadecimal string into bytes, the way the hot path does.
fn hex_to_bytes(hex: &str) -> Vec<u8> {
    read::from_hex(hex)
}

/// Returns the names of the keys in `bytes`, decoded as the hot path decodes
/// them.
fn key_names(bytes: &[u8]) -> Vec<String> {
    let mut reader = read::new_reader();
    read::push(&mut reader, bytes);

    let mut names = Vec::new();
    while let Some(key) = read::next_key(&mut reader) {
        names.push(key.name);
    }
    names
}

/// Whether some binding in `layer` starts with `names` and continues past it.
pub fn prefix_of(layer: &str, names: &[String]) -> bool {
    keys_of(layer).iter().any(|(key, _)| {
        let wanted: Vec<&str> = key.split(' ').filter(|name| !name.is_empty()).collect();
        wanted.len() > names.len()
            && wanted[..names.len()]
                .iter()
                .zip(names)
                .all(|(wanted, name)| *wanted == name.as_str())
    })
}
