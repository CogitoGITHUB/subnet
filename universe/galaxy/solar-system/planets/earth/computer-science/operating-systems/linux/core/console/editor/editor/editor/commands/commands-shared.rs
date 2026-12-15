//! Command dispatch shared by the editor's command sets.
//!
//! Translation of `commands-shared.rkt`. The Racket file's `provide` also
//! re-exports items from sibling modules; in Rust those are public in their own
//! modules: session, make-session, session-file, session-journal, session-point,
//! session-selection, session-layer, session-level, the-point, move-to,
//! the-selection, select-from, select-off, selection-text, the-layer, set-layer!,
//! the-level, set-level!, the-view-top, set-view-top!, answer-line, session-text,
//! ask, extra-cursors, main-anchor, multi-raw-view, multi-file, multi-lit-hook,
//! multi-text-hook, multi-edit-hook, multi-live?, multi-raw?, multi-clear!,
//! multi-drop-selections!.

use std::collections::HashMap;
use std::sync::atomic::AtomicBool;
use std::sync::{LazyLock, Mutex};

// Sibling items used here. The module paths mirror the .rkt files required by
// the Racket source.
use super::session_shared::Session;
// Command handlers from the three command sets:
// sets/commands-edit-shared.rkt, sets/commands-layer-shared.rkt and
// sets/commands-page-shared.rkt.
use super::sets::commands_edit_shared::*;
use super::sets::commands_layer_shared::*;
use super::sets::commands_page_shared::*;

/// What a command returns: the Racket pair `(cons keep-going? line)`.
pub type Answer = (bool, String);

/// The signature of every command handler.
pub type Handler = fn(&mut Session, &[String]) -> Answer;

/// `command-help`.
pub fn command_help(_session: &mut Session, _words: &[String]) -> Answer {
    (true, COMMAND_NAMES.join(", "))
}

/// `command-quit`.
pub fn command_quit(_session: &mut Session, _words: &[String]) -> Answer {
    (false, String::from("bye"))
}

/// `command-send`.
pub fn command_send(_session: &mut Session, _words: &[String]) -> Answer {
    (
        true,
        String::from(
            "the send action is not built yet: the agent boundary lands with the AI link",
        ),
    )
}

/// `command-table`: the command names and their handlers.
///
/// The Racket hash literal is a Rust `HashMap`, built once and never mutated.
pub static COMMAND_TABLE: LazyLock<HashMap<&'static str, Handler>> = LazyLock::new(|| {
    let entries: [(&'static str, Handler); 28] = [
        ("insert", command_insert_words),
        ("type", command_type),
        ("save", command_save),
        ("journal", command_journal),
        ("replay", command_replay),
        ("help", command_help),
        ("quit", command_quit),
        ("move-up", command_move_up),
        ("move-down", command_move_down),
        ("move-left", command_move_left),
        ("move-right", command_move_right),
        ("delete", command_delete),
        ("select", command_select),
        ("send", command_send),
        ("mode", command_mode),
        ("menu-or-visual", command_menu_or_visual),
        ("visual-mode", command_visual_mode),
        ("write-mode", command_write_mode),
        ("select-mode", command_select_mode),
        ("level-up", command_level_up),
        ("view-up", command_view_up),
        ("view-down", command_view_down),
        ("blocks", command_blocks),
        ("block", command_block),
        ("check", command_check),
        ("next-block", command_next_block),
        ("block-end", command_block_end),
        ("kind", command_kind),
    ];
    entries.into_iter().collect()
});

/// `commands`: the lookup table used by dispatch.
///
/// The Racket mutable hash is a `Mutex` around a `HashMap`, so the table can be
/// changed at runtime while still being shared by every command set.
pub static COMMANDS: LazyLock<Mutex<HashMap<&'static str, Handler>>> =
    LazyLock::new(|| Mutex::new((*COMMAND_TABLE).clone()));

/// `command-names`, sorted the way Racket's `name<?` sorts them.
pub static COMMAND_NAMES: LazyLock<Vec<&'static str>> = LazyLock::new(|| {
    let commands = COMMANDS
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let mut names: Vec<&'static str> = commands.keys().copied().collect();
    names.sort_unstable();
    names
});

/// `words-of`.
pub fn words_of(line: &str) -> Vec<String> {
    line.split(' ')
        .filter(|word| !word.is_empty())
        .map(str::to_owned)
        .collect()
}

/// `run-command-words`.
pub fn run_command_words(session: &mut Session, name: &str, words: &[String]) -> Answer {
    let handler = COMMANDS
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .get(name)
        .copied();

    match handler {
        Some(handler) => handler(session, words),
        None => (
            true,
            format!(
                "there is no command named {name}; ask for one of: {}",
                COMMAND_NAMES.join(", ")
            ),
        ),
    }
}

/// `run-command`.
pub fn run_command(session: &mut Session, line: &str) -> Answer {
    let words = words_of(line);
    match words.split_first() {
        Some((name, rest)) => run_command_words(session, name, rest),
        None => (true, String::new()),
    }
}

/// `kind-filter`: which kind of item the visual layer is filtering on.
///
/// The Racket box is a `Mutex<String>`, shared by the module and mutable at
/// runtime.
pub static KIND_FILTER: LazyLock<Mutex<String>> =
    LazyLock::new(|| Mutex::new(String::from("any")));

/// `label-hook`: an optional function that labels a layer, or `None`.
///
/// The Racket box holds a procedure or `#f`; the Rust equivalent is a
/// `Mutex<Option<fn>>` so the hook can be set or replaced at runtime.
pub static LABEL_HOOK: LazyLock<Mutex<Option<fn(&str) -> Option<String>>>> =
    LazyLock::new(|| Mutex::new(None));

/// `mode-label`.
pub fn mode_label(layer: &str) -> String {
    let hook = *LABEL_HOOK
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    hook.and_then(|hook| hook(layer))
        .unwrap_or_else(|| mode_label_base(layer))
}

/// `mode-label-base`.
pub fn mode_label_base(layer: &str) -> String {
    match layer {
        "select" => String::from("visual selection"),
        "visual" => {
            let kind = KIND_FILTER
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            if *kind == "any" {
                String::from("visual general")
            } else {
                String::from("visual navigation")
            }
        }
        other => other.to_string(),
    }
}

/// `unsaved`: whether the current buffer has unsaved changes.
///
/// The Racket box of a boolean is an `AtomicBool`, so hooks and widgets can
/// read it without taking a lock.
pub static UNSAVED: AtomicBool = AtomicBool::new(false);
