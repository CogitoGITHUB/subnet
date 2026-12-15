//! Layer (and view/level) commands shared by the command sets.
//!
//! Each command returns `(handled, message)`, the Rust form of the Racket
//! `(cons #t "...")`.

use std::sync::{Mutex, MutexGuard};

/// The editor session these commands act on.
///
/// The Rust equivalent of the session struct from `session-shared.rkt`: a
/// trait exposing just the accessors the commands use (`the-layer`,
/// `set-layer!`, `the-level`, `set-level!`, `the-view-top`, `set-view-top!`),
/// so both the editor's session type and a plain in-memory session can drive
/// these commands.
pub trait Session {
    /// The current layer name (`"write"`, `"visual"`, `"select"`, ...).
    fn layer(&self) -> &str;

    /// Set the current layer.
    fn set_layer(&mut self, layer: &str);

    /// The current level.
    fn level(&self) -> i64;

    /// Set the level and return the value now in effect.
    fn set_level(&mut self, level: i64) -> i64;

    /// The first visible line.
    fn view_top(&self) -> i64;

    /// Scroll to the given line and return the value now in effect.
    fn set_view_top(&mut self, line: i64) -> i64;
}

/// Whether the command menu is pinned open.
///
/// The Racket `menu-pinned` box from `bar-state-shared.rkt` is a mutable cell
/// shared across threads; its Rust equivalent is a mutex-guarded boolean.
static MENU_PINNED: Mutex<bool> = Mutex::new(false);

/// Lock [`MENU_PINNED`], recovering the value if a previous holder panicked
/// while the lock was held.
fn menu_pinned() -> MutexGuard<'static, bool> {
    MENU_PINNED
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Toggle between the write and visual layers.
pub fn command_mode(session: &mut dyn Session, _words: &[String]) -> (bool, String) {
    let next = if session.layer() == "write" {
        "visual"
    } else {
        "write"
    };
    session.set_layer(next);
    (true, format!("layer: {next}"))
}

/// In the visual layer, toggle the pinned menu; otherwise enter visual.
pub fn command_menu_or_visual(session: &mut dyn Session, _words: &[String]) -> (bool, String) {
    if session.layer() == "visual" {
        let mut pinned = menu_pinned();
        *pinned = !*pinned;
        let message = if *pinned { "menu: open" } else { "menu: closed" };
        (true, message.to_string())
    } else {
        session.set_layer("visual");
        (true, "layer: visual".to_string())
    }
}

/// Enter the visual layer.
pub fn command_visual_mode(session: &mut dyn Session, _words: &[String]) -> (bool, String) {
    session.set_layer("visual");
    (true, "layer: visual".to_string())
}

/// Enter the write layer.
pub fn command_write_mode(session: &mut dyn Session, _words: &[String]) -> (bool, String) {
    session.set_layer("write");
    (true, "layer: write".to_string())
}

/// Enter the select layer.
pub fn command_select_mode(session: &mut dyn Session, _words: &[String]) -> (bool, String) {
    session.set_layer("select");
    (true, "layer: select".to_string())
}

/// Go one level up, capped at level 3.
pub fn command_level_up(session: &mut dyn Session, _words: &[String]) -> (bool, String) {
    let next = std::cmp::min(3, session.level() + 1);
    let level = session.set_level(next);
    (true, format!("level: {level}"))
}

/// Scroll the view one line up.
pub fn command_view_up(session: &mut dyn Session, _words: &[String]) -> (bool, String) {
    let next = session.view_top() - 1;
    let line = session.set_view_top(next);
    (true, format!("view line: {line}"))
}

/// Scroll the view one line down.
pub fn command_view_down(session: &mut dyn Session, _words: &[String]) -> (bool, String) {
    let next = session.view_top() + 1;
    let line = session.set_view_top(next);
    (true, format!("view line: {line}"))
}
