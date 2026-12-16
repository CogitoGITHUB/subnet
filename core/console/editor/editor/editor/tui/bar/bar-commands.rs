//! Bar commands.
//!
//! The shared bar state is [`BarState`] and the command table is a
//! [`HashMap`] filled by [`register_commands`].

use std::collections::HashMap;

/// A command's answer: whether it succeeded and the message to show.
pub type CommandResult = (bool, String);

/// The editor session.
///
/// The bar commands only need the active layer; the rest of the session is
/// owned by the editor's session module.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Session {
    pub layer: String,
}

impl Session {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn layer(&self) -> &str {
        &self.layer
    }

    pub fn set_layer(&mut self, layer: &str) {
        self.layer.clear();
        self.layer.push_str(layer);
    }
}

/// The bar state shared by the bar widgets and its commands.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BarState {
    pub place: String,
    pub saved: String,
    pub style: String,
    pub count: usize,
    pub order: Vec<String>,
    pub places: Vec<String>,
    pub focus_on: bool,
}

/// A command in the shared command table.
pub type Command = fn(&mut BarState, &mut Session, &[&str]) -> CommandResult;

pub fn put_place(state: &mut BarState, p: &str) {
    state.place = p.to_string();
    state.saved = p.to_string();
}

pub fn command_bar_mode(
    _state: &mut BarState,
    session: &mut Session,
    _words: &[&str],
) -> CommandResult {
    session.set_layer("bar");
    (true, "layer: bar".to_string())
}

pub fn command_bar_level_mode(
    _state: &mut BarState,
    session: &mut Session,
    _words: &[&str],
) -> CommandResult {
    session.set_layer("bar-level");
    (true, "layer: bar-level".to_string())
}

pub fn command_bar_place_next(
    state: &mut BarState,
    _session: &mut Session,
    _words: &[&str],
) -> CommandResult {
    let now = if state.place == "hidden" {
        state.saved.clone()
    } else {
        state.place.clone()
    };
    let next = match state.places.iter().position(|p| p == &now) {
        Some(i) if i + 1 < state.places.len() => state.places[i + 1].clone(),
        // Wrap to the first place when the current one is last or unknown.
        _ => state.places.first().cloned().unwrap_or_default(),
    };
    put_place(state, &next);
    (true, format!("bar: {}", next))
}

pub fn command_bar_bottom(
    state: &mut BarState,
    _session: &mut Session,
    _words: &[&str],
) -> CommandResult {
    put_place(state, "bottom");
    (true, "bar: bottom".to_string())
}

pub fn command_bar_top(
    state: &mut BarState,
    _session: &mut Session,
    _words: &[&str],
) -> CommandResult {
    put_place(state, "top");
    (true, "bar: top".to_string())
}

pub fn command_bar_left(
    state: &mut BarState,
    _session: &mut Session,
    _words: &[&str],
) -> CommandResult {
    put_place(state, "left");
    (true, "bar: left".to_string())
}

pub fn command_bar_right(
    state: &mut BarState,
    _session: &mut Session,
    _words: &[&str],
) -> CommandResult {
    put_place(state, "right");
    (true, "bar: right".to_string())
}

pub fn command_bar_sides(
    state: &mut BarState,
    _session: &mut Session,
    _words: &[&str],
) -> CommandResult {
    put_place(state, "sides");
    (true, "bar: sides".to_string())
}

pub fn command_bar_style(
    state: &mut BarState,
    _session: &mut Session,
    _words: &[&str],
) -> CommandResult {
    state.style = if state.style == "docked" {
        "floating".to_string()
    } else {
        "docked".to_string()
    };
    (true, format!("bar: {}", state.style))
}

pub fn command_bar_hide(
    state: &mut BarState,
    _session: &mut Session,
    _words: &[&str],
) -> CommandResult {
    if state.place == "hidden" {
        state.place = state.saved.clone();
    } else {
        state.saved = state.place.clone();
        state.place = "hidden".to_string();
    }
    (true, format!("bar: {}", state.place))
}

pub fn command_bar_less(
    state: &mut BarState,
    _session: &mut Session,
    _words: &[&str],
) -> CommandResult {
    state.count = state.count.saturating_sub(1);
    (true, format!("bar level: {}", state.count))
}

pub fn command_bar_more(
    state: &mut BarState,
    _session: &mut Session,
    _words: &[&str],
) -> CommandResult {
    state.count = (state.count + 1).min(state.order.len());
    (true, format!("bar level: {}", state.count))
}

pub fn command_focus_toggle(
    state: &mut BarState,
    _session: &mut Session,
    _words: &[&str],
) -> CommandResult {
    state.focus_on = !state.focus_on;
    set_focus_colours(state.focus_on);
    (
        true,
        if state.focus_on {
            "focus: on"
        } else {
            "focus: off"
        }
        .to_string(),
    )
}

/// Mirrors the focus colour flag into the process environment so that
/// redraws and child programs see it.
#[allow(unused_unsafe)]
fn set_focus_colours(on: bool) {
    // The editor runs bar commands on its own thread, so nothing else reads
    // or writes the environment concurrently.
    unsafe {
        if on {
            std::env::set_var("CONSOLE_FOCUS_COLOURS", "1");
        } else {
            std::env::remove_var("CONSOLE_FOCUS_COLOURS");
        }
    }
}

/// Fills the shared command table.
pub fn register_commands(commands: &mut HashMap<&'static str, Command>) {
    commands.insert("bar-mode", command_bar_mode);
    commands.insert("bar-level-mode", command_bar_level_mode);
    commands.insert("bar-place-next", command_bar_place_next);
    commands.insert("bar-bottom", command_bar_bottom);
    commands.insert("bar-top", command_bar_top);
    commands.insert("bar-left", command_bar_left);
    commands.insert("bar-right", command_bar_right);
    commands.insert("bar-sides", command_bar_sides);
    commands.insert("bar-style", command_bar_style);
    commands.insert("bar-hide", command_bar_hide);
    commands.insert("bar-less", command_bar_less);
    commands.insert("bar-more", command_bar_more);
    commands.insert("focus-toggle", command_focus_toggle);
}
