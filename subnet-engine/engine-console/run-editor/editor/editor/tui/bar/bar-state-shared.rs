//! One job: the state the bar's parts share, and the names its keys show.
//!
//! The bar's state is one `BarState` -- where it sits, its style, how many
//! rows it keeps, which side has the focus -- shared by the whole process
//! behind a mutex, the way the Racket boxes were shared before this moved.
//! The Racket shim keeps its boxes: a box every caller mutates is a Racket
//! object no other process can reach. It reads the values they start from
//! here, so this is the one place those values are written.

use std::sync::{Mutex, OnceLock};

/// The bar's parts, in the order they show.
pub const BAR_ORDER: [&str; 5] = ["mode", "keys", "time", "save", "date"];

/// The places the bar may dock at.
pub const BAR_PLACES: [&str; 5] = ["bottom", "top", "left", "right", "sides"];

/// Where the bar starts: docked at the bottom, drawn as a docked bar.
pub const BAR_PLACE_DEFAULT: &str = "bottom";
pub const BAR_SAVED_DEFAULT: &str = "bottom";
pub const BAR_STYLE_DEFAULT: &str = "docked";

/// How many rows the bar starts with.
pub const BAR_COUNT_DEFAULT: i64 = 5;

/// A key as the bar shows it: the space bar is "SPC", every other key its
/// own name.
pub fn bar_kname(s: &str) -> &str {
    if s == "space" {
        "SPC"
    } else {
        s
    }
}

/// The bar's state: the value of every box the module exports.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BarState {
    pub bar_place: String,
    pub bar_saved: String,
    pub bar_style: String,
    pub bar_count: i64,
    pub focus_on: bool,
    pub split_panes_on: bool,
    pub title_rows: Vec<String>,
    pub pin_bottom_rows: Vec<String>,
    pub name_prompt: bool,
    pub menu_pinned: bool,
}

impl Default for BarState {
    fn default() -> Self {
        BarState {
            bar_place: BAR_PLACE_DEFAULT.to_string(),
            bar_saved: BAR_SAVED_DEFAULT.to_string(),
            bar_style: BAR_STYLE_DEFAULT.to_string(),
            bar_count: BAR_COUNT_DEFAULT,
            focus_on: false,
            split_panes_on: false,
            title_rows: Vec::new(),
            pin_bottom_rows: Vec::new(),
            name_prompt: false,
            menu_pinned: false,
        }
    }
}

impl BarState {
    pub fn new() -> Self {
        Self::default()
    }
}

fn shared() -> &'static Mutex<BarState> {
    static BAR: OnceLock<Mutex<BarState>> = OnceLock::new();
    BAR.get_or_init(|| Mutex::new(BarState::new()))
}

fn with<R>(ask: impl FnOnce(&mut BarState) -> R) -> R {
    ask(&mut shared().lock().unwrap_or_else(|poison| poison.into_inner()))
}

/// One flag as the wire writes it.
fn flag(value: bool) -> String {
    if value {
        "1".to_string()
    } else {
        "0".to_string()
    }
}

pub fn bar_place() -> String {
    with(|bar| bar.bar_place.clone())
}

pub fn set_bar_place(value: &str) {
    with(|bar| bar.bar_place = value.to_string())
}

pub fn bar_saved() -> String {
    with(|bar| bar.bar_saved.clone())
}

pub fn set_bar_saved(value: &str) {
    with(|bar| bar.bar_saved = value.to_string())
}

pub fn bar_style() -> String {
    with(|bar| bar.bar_style.clone())
}

pub fn set_bar_style(value: &str) {
    with(|bar| bar.bar_style = value.to_string())
}

pub fn bar_count() -> i64 {
    with(|bar| bar.bar_count)
}

pub fn set_bar_count(value: i64) {
    with(|bar| bar.bar_count = value)
}

pub fn focus_on() -> bool {
    with(|bar| bar.focus_on)
}

pub fn set_focus_on(value: bool) {
    with(|bar| bar.focus_on = value)
}

pub fn split_panes_on() -> bool {
    with(|bar| bar.split_panes_on)
}

pub fn set_split_panes_on(value: bool) {
    with(|bar| bar.split_panes_on = value)
}

pub fn title_rows() -> Vec<String> {
    with(|bar| bar.title_rows.clone())
}

pub fn set_title_rows(rows: Vec<String>) {
    with(|bar| bar.title_rows = rows)
}

pub fn pin_bottom_rows() -> Vec<String> {
    with(|bar| bar.pin_bottom_rows.clone())
}

pub fn set_pin_bottom_rows(rows: Vec<String>) {
    with(|bar| bar.pin_bottom_rows = rows)
}

pub fn name_prompt() -> bool {
    with(|bar| bar.name_prompt)
}

pub fn set_name_prompt(value: bool) {
    with(|bar| bar.name_prompt = value)
}

pub fn menu_pinned() -> bool {
    with(|bar| bar.menu_pinned)
}

pub fn set_menu_pinned(value: bool) {
    with(|bar| bar.menu_pinned = value)
}

/// The state as the names and texts the wire carries: every exported value,
/// the order of the parts and the places the bar may dock at.
pub fn facts() -> Vec<(String, String)> {
    fn pair(name: &str, value: String) -> (String, String) {
        (name.to_string(), value)
    }
    with(|bar| {
        vec![
            pair("bar-place", bar.bar_place.clone()),
            pair("bar-saved", bar.bar_saved.clone()),
            pair("bar-style", bar.bar_style.clone()),
            pair("bar-count", bar.bar_count.to_string()),
            pair("focus-on", flag(bar.focus_on)),
            pair("split-panes-on", flag(bar.split_panes_on)),
            pair("name-prompt", flag(bar.name_prompt)),
            pair("menu-pinned", flag(bar.menu_pinned)),
            pair("bar-order", BAR_ORDER.join(" ")),
            pair("bar-places", BAR_PLACES.join(" ")),
        ]
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The shared state is one value for the whole process, so the tests that
    /// change it take turns instead of running beside each other.
    static TURN: Mutex<()> = Mutex::new(());

    fn fresh() -> std::sync::MutexGuard<'static, ()> {
        let held = TURN.lock().unwrap_or_else(|poison| poison.into_inner());
        *shared().lock().unwrap_or_else(|poison| poison.into_inner()) = BarState::new();
        held
    }

    #[test]
    fn the_defaults_are_what_the_bar_starts_with() {
        let bar = BarState::new();
        assert_eq!(bar.bar_place, "bottom");
        assert_eq!(bar.bar_saved, "bottom");
        assert_eq!(bar.bar_style, "docked");
        assert_eq!(bar.bar_count, 5);
        assert!(!bar.focus_on);
        assert!(!bar.split_panes_on);
        assert!(bar.title_rows.is_empty());
        assert!(bar.pin_bottom_rows.is_empty());
        assert!(!bar.name_prompt);
        assert!(!bar.menu_pinned);
    }

    #[test]
    fn a_key_name_shows_the_space_bar_as_spc() {
        assert_eq!(bar_kname("space"), "SPC");
        assert_eq!(bar_kname("enter"), "enter");
        assert_eq!(bar_kname(""), "");
        assert_eq!(bar_kname("é"), "é");
    }

    #[test]
    fn the_order_and_the_places_keep_their_shape() {
        assert_eq!(BAR_ORDER, ["mode", "keys", "time", "save", "date"]);
        assert_eq!(BAR_PLACES, ["bottom", "top", "left", "right", "sides"]);
    }

    #[test]
    fn the_shared_state_keeps_what_is_set() {
        let _held = fresh();
        set_bar_place("top");
        set_bar_saved("left");
        set_bar_style("floating");
        set_bar_count(3);
        set_focus_on(true);
        set_split_panes_on(true);
        set_title_rows(vec!["title".to_string()]);
        set_pin_bottom_rows(vec!["pinned".to_string()]);
        set_name_prompt(true);
        set_menu_pinned(true);

        assert_eq!(bar_place(), "top");
        assert_eq!(bar_saved(), "left");
        assert_eq!(bar_style(), "floating");
        assert_eq!(bar_count(), 3);
        assert!(focus_on());
        assert!(split_panes_on());
        assert_eq!(title_rows(), vec!["title".to_string()]);
        assert_eq!(pin_bottom_rows(), vec!["pinned".to_string()]);
        assert!(name_prompt());
        assert!(menu_pinned());
    }

    #[test]
    fn the_facts_name_every_exported_value() {
        let _held = fresh();
        let all = facts();
        let value_of = |name: &str| {
            all.iter()
                .find(|(key, _)| key == name)
                .map(|(_, value)| value.clone())
                .unwrap_or_default()
        };
        assert_eq!(value_of("bar-place"), "bottom");
        assert_eq!(value_of("bar-saved"), "bottom");
        assert_eq!(value_of("bar-style"), "docked");
        assert_eq!(value_of("bar-count"), "5");
        assert_eq!(value_of("focus-on"), "0");
        assert_eq!(value_of("split-panes-on"), "0");
        assert_eq!(value_of("name-prompt"), "0");
        assert_eq!(value_of("menu-pinned"), "0");
        assert_eq!(value_of("bar-order"), "mode keys time save date");
        assert_eq!(value_of("bar-places"), "bottom top left right sides");
        set_focus_on(true);
        let changed = facts();
        assert!(changed.contains(&("focus-on".to_string(), "1".to_string())));
    }
}
