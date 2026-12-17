//! Multiplexer-style chrome for the bars plugin.
//!
//! `Bar` is the interactive state: the bar model (mode, keys, clock, save,
//! date, tab strip, prompt) plus the menu state (open, prefix filter, selected
//! item, pending chord). `MuxChrome` keeps one `Bar` per client, feeds it from
//! zellij events and draws it. `MuxApp` is the plugin-shaped engine around the
//! chrome, and the bars plugin's shared update loops drive it.

use std::cell::RefCell;
use std::collections::BTreeMap;

use zellij_tile::prelude::actions::Action;
use zellij_tile::prelude::*;

use crate::mux_bar::BarModel;
use crate::mux_box::Row;
use crate::mux_menu::{self, MenuModel};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MuxRole {
    TabBar,
    StatusBar,
    CompactBar,
    ModeHints,
}

impl Default for MuxRole {
    fn default() -> Self {
        MuxRole::StatusBar
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MenuState {
    /// Whether the menu is showing.
    pub open: bool,
    /// The keys typed so far, used to filter the menu.
    pub prefix: Vec<String>,
    /// The index of the selected entry in the filtered menu.
    pub selected: usize,
    /// The chord the user has typed, kept after the menu closes.
    pub pending: Vec<String>,
    /// A short note about the last menu action.
    pub status: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum KeyOutcome {
    #[default]
    Ignored,
    Changed,
    Run(Action),
    Close,
}

impl MenuState {
    fn step(&mut self, delta: isize, count: usize) {
        if count == 0 {
            self.selected = 0;
            return;
        }
        self.open = true;
        let current = self.selected.min(count - 1) as isize;
        self.selected = (current + delta).rem_euclid(count as isize) as usize;
    }

    /// Handle one key against the current menu. `count` is the number of
    /// entries the menu shows after filtering.
    pub fn handle_key(
        &mut self,
        key: &KeyWithModifier,
        menu: &MenuModel,
        count: usize,
    ) -> KeyOutcome {
        match key.bare_key {
            BareKey::Esc => {
                if !self.prefix.is_empty() {
                    self.prefix.clear();
                    self.pending.clear();
                    self.selected = 0;
                    KeyOutcome::Changed
                } else if self.open {
                    self.open = false;
                    KeyOutcome::Close
                } else {
                    KeyOutcome::Ignored
                }
            },
            BareKey::Up => {
                self.step(-1, count);
                KeyOutcome::Changed
            },
            BareKey::Down => {
                self.step(1, count);
                KeyOutcome::Changed
            },
            BareKey::Tab => {
                let delta = if key.key_modifiers.contains(&KeyModifier::Shift) {
                    -1
                } else {
                    1
                };
                self.step(delta, count);
                KeyOutcome::Changed
            },
            BareKey::Backspace => {
                if self.prefix.pop().is_some() {
                    self.pending = self.prefix.clone();
                    self.selected = 0;
                    self.open = true;
                    KeyOutcome::Changed
                } else {
                    KeyOutcome::Ignored
                }
            },
            BareKey::Enter => {
                if !self.open {
                    self.open = true;
                    self.selected = 0;
                    KeyOutcome::Changed
                } else if let Some(action) = menu.selected_action() {
                    self.pending = self.prefix.clone();
                    self.open = false;
                    self.prefix.clear();
                    self.selected = 0;
                    self.status = Some(format!("ran {}", mux_menu::action_label(&action)));
                    KeyOutcome::Run(action)
                } else {
                    KeyOutcome::Ignored
                }
            },
            _ => {
                if key
                    .key_modifiers
                    .iter()
                    .any(|modifier| !matches!(modifier, KeyModifier::Shift))
                {
                    return KeyOutcome::Ignored;
                }
                self.open = true;
                self.prefix.push(mux_menu::key_name(key));
                self.pending = self.prefix.clone();
                self.selected = 0;
                KeyOutcome::Changed
            },
        }
    }
}

/// The interactive bar: its model and its menu.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Bar {
    /// Mode, keys, clock, save, date, tab strip and prompt.
    pub model: BarModel,
    /// Open/closed, prefix filter, selection and pending chord.
    pub menu: MenuState,
    /// Whether the session has unsaved state.
    pub save: bool,
    /// The draft typed into a rename prompt.
    pub prompt_input: String,
    /// Whether the draft has been touched, so an empty draft is shown too.
    pub prompt_edited: bool,
}

impl Bar {
    pub fn refresh(&mut self, mode_info: &ModeInfo, tabs: &[TabInfo]) {
        self.model = BarModel::from_mode_info(mode_info, tabs, &self.menu.pending);
        self.model.save = self.save;
        if let Some(prompt) = self.model.prompt.as_mut() {
            if self.prompt_edited {
                prompt.value = self.prompt_input.clone();
            }
        }
    }
}

#[derive(Default)]
struct Client {
    mode_info: ModeInfo,
    tabs: Vec<TabInfo>,
    bar: Bar,
}

/// One interactive `Bar` per client.
#[derive(Default)]
pub struct MuxChrome {
    clients: BTreeMap<ClientId, Client>,
}

impl MuxChrome {
    pub fn mode_update(&mut self, client_id: ClientId, mode_info: &ModeInfo) {
        let client = self.clients.entry(client_id).or_default();
        if client.mode_info.mode != mode_info.mode {
            client.bar.prompt_input.clear();
            client.bar.prompt_edited = false;
            client.bar.menu.prefix.clear();
            client.bar.menu.pending.clear();
            client.bar.menu.selected = 0;
            client.bar.menu.open = false;
        }
        let mut next = mode_info.clone();
        if next.keybinds.is_empty() {
            next.keybinds = client.mode_info.keybinds.clone();
        }
        client.mode_info = next;
        client.bar.refresh(&client.mode_info, &client.tabs);
    }

    pub fn keybinds_update(&mut self, client_id: ClientId, keybinds: &KeybindsVec) {
        let client = self.clients.entry(client_id).or_default();
        client.mode_info.keybinds = keybinds.clone();
        client.bar.refresh(&client.mode_info, &client.tabs);
    }

    pub fn tab_update(&mut self, client_id: ClientId, tabs: &[TabInfo]) {
        let client = self.clients.entry(client_id).or_default();
        client.tabs = tabs.to_vec();
        client.bar.refresh(&client.mode_info, &client.tabs);
    }

    pub fn bar(&self, client_id: ClientId) -> Option<&Bar> {
        self.clients.get(&client_id).map(|client| &client.bar)
    }

    pub fn menu(&self, client_id: ClientId) -> MenuModel {
        let Some(client) = self.clients.get(&client_id) else {
            return MenuModel::from_entries(&ModeInfo::default(), Vec::new(), &[], "any");
        };
        let base = MenuModel::from_mode_info(
            &client.mode_info,
            &client.bar.menu.prefix,
            &client.bar.model.kind_filter,
        );
        let count = base.visible_entries().len();
        let selected = if client.bar.menu.open && count > 0 {
            Some(client.bar.menu.selected.min(count - 1))
        } else {
            None
        };
        base.with_selected(selected)
    }

    /// Feed one key to a client's bar. Returns what the bar wants the caller
    /// to do, without running anything itself so it stays testable.
    pub fn handle_key(&mut self, client_id: ClientId, key: &KeyWithModifier) -> KeyOutcome {
        let client = self.clients.entry(client_id).or_default();
        if key.bare_key == BareKey::Char('s') && key.key_modifiers.contains(&KeyModifier::Ctrl) {
            client.bar.save = !client.bar.save;
            client.bar.menu.status =
                Some(if client.bar.save { "unsaved" } else { "saved" }.to_owned());
            client.bar.refresh(&client.mode_info, &client.tabs);
            return KeyOutcome::Changed;
        }
        if prompt_mode(client.mode_info.mode) {
            let changed = match key.bare_key {
                BareKey::Char(c) if key.key_modifiers.is_empty() => {
                    client.bar.prompt_input.push(c);
                    true
                },
                BareKey::Backspace => {
                    client.bar.prompt_input.pop();
                    true
                },
                BareKey::Esc => {
                    client.bar.prompt_input.clear();
                    true
                },
                _ => false,
            };
            if changed {
                client.bar.prompt_edited = true;
                client.bar.refresh(&client.mode_info, &client.tabs);
                return KeyOutcome::Changed;
            }
        }
        let base = MenuModel::from_mode_info(
            &client.mode_info,
            &client.bar.menu.prefix,
            &client.bar.model.kind_filter,
        );
        let count = base.visible_entries().len();
        let selected = if count == 0 {
            None
        } else {
            Some(client.bar.menu.selected.min(count - 1))
        };
        let menu = base.with_selected(selected);
        let outcome = client.bar.menu.handle_key(key, &menu, count);
        client.bar.refresh(&client.mode_info, &client.tabs);
        outcome
    }

    pub fn lines_for(
        &self,
        role: MuxRole,
        rows: usize,
        cols: usize,
        client_id: ClientId,
    ) -> Vec<Row> {
        let rows = rows.max(1);
        let cols = cols.max(4);
        let Some(client) = self.clients.get(&client_id) else {
            return Vec::new();
        };
        let menu = self.menu(client_id);
        let model = &client.bar.model;
        let mut lines = match role {
            MuxRole::TabBar => model.tab_rows(cols, rows),
            MuxRole::StatusBar => model.status_rows(cols, rows, &menu),
            MuxRole::CompactBar => model.compact_rows(cols, rows),
            MuxRole::ModeHints => menu.menu_lines(cols),
        };
        lines.truncate(rows);
        lines
    }
}

fn prompt_mode(mode: InputMode) -> bool {
    matches!(
        mode,
        InputMode::RenameTab | InputMode::RenameSession | InputMode::RenamePane
    )
}

fn print_lines(lines: &[Row]) {
    if lines.is_empty() {
        return;
    }
    print!("{}", Row::joined(lines, "\n"));
}

/// The plugin-shaped engine. In this crate the bars plugin is a
/// `ZellijSharedPlugin` (a crate can register only one plugin entry point), so
/// the shared update loop drives this engine instead of registering it again.
#[derive(Default)]
pub struct MuxApp {
    chrome: MuxChrome,
    role: MuxRole,
    client_id: ClientId,
    last_outcome: KeyOutcome,
}

impl MuxApp {
    pub fn chrome(&self) -> &MuxChrome {
        &self.chrome
    }

    pub fn chrome_mut(&mut self) -> &mut MuxChrome {
        &mut self.chrome
    }

    pub fn last_outcome(&self) -> &KeyOutcome {
        &self.last_outcome
    }
}

impl ZellijPlugin for MuxApp {
    fn load(&mut self, _configuration: BTreeMap<String, String>) {
        subscribe(&[
            EventType::Key,
            EventType::ModeUpdate,
            EventType::TabUpdate,
            EventType::InitialKeybinds,
        ]);
    }

    fn update(&mut self, event: Event) -> bool {
        match event {
            Event::Key(key) => {
                self.last_outcome = self.chrome.handle_key(self.client_id, &key);
                !matches!(self.last_outcome, KeyOutcome::Ignored)
            },
            Event::ModeUpdate(mode_info) => {
                self.chrome.mode_update(self.client_id, &mode_info);
                true
            },
            Event::TabUpdate(tabs) => {
                self.chrome.tab_update(self.client_id, &tabs);
                true
            },
            Event::InitialKeybinds(keybinds) => {
                self.chrome.keybinds_update(self.client_id, &keybinds);
                true
            },
            _ => false,
        }
    }

    fn render(&mut self, rows: usize, cols: usize) {
        let lines = self.chrome.lines_for(self.role, rows, cols, self.client_id);
        print_lines(&lines);
    }
}

thread_local! {
    static APP: RefCell<MuxApp> = RefCell::new(MuxApp::default());
}

pub fn mode_update(client_id: ClientId, mode_info: &ModeInfo) {
    APP.with(|app| {
        let mut app = app.borrow_mut();
        app.client_id = client_id;
        app.update(Event::ModeUpdate(mode_info.clone()));
    });
}

pub fn tab_update(client_id: ClientId, tabs: &[TabInfo]) {
    APP.with(|app| {
        let mut app = app.borrow_mut();
        app.client_id = client_id;
        app.update(Event::TabUpdate(tabs.to_vec()));
    });
}

pub fn keybinds_update(client_id: ClientId, keybinds: &KeybindsVec) {
    APP.with(|app| {
        let mut app = app.borrow_mut();
        app.client_id = client_id;
        app.update(Event::InitialKeybinds(keybinds.clone()));
    });
}

/// Handle a key and run the command it selects, if any.
pub fn handle_key(client_id: ClientId, key: &KeyWithModifier) -> bool {
    let outcome = APP.with(|app| {
        let mut app = app.borrow_mut();
        app.client_id = client_id;
        app.update(Event::Key(key.clone()));
        app.last_outcome.clone()
    });
    match outcome {
        KeyOutcome::Run(action) => {
            run_action(action, BTreeMap::new());
            true
        },
        KeyOutcome::Changed | KeyOutcome::Close => true,
        KeyOutcome::Ignored => false,
    }
}

pub fn render(role: MuxRole, rows: usize, cols: usize, client_id: ClientId) {
    APP.with(|app| {
        let mut app = app.borrow_mut();
        app.role = role;
        app.client_id = client_id;
        app.render(rows, cols);
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(name: &str) -> KeyWithModifier {
        match name {
            "space" => KeyWithModifier::new(BareKey::Char(' ')),
            "esc" => KeyWithModifier::new(BareKey::Esc),
            "enter" => KeyWithModifier::new(BareKey::Enter),
            "up" => KeyWithModifier::new(BareKey::Up),
            "down" => KeyWithModifier::new(BareKey::Down),
            "backspace" => KeyWithModifier::new(BareKey::Backspace),
            other => KeyWithModifier::new(BareKey::Char(other.chars().next().unwrap())),
        }
    }

    fn chrome() -> MuxChrome {
        let mut chrome = MuxChrome::default();
        let mode_info = ModeInfo {
            mode: InputMode::Normal,
            keybinds: vec![(
                InputMode::Normal,
                vec![
                    (
                        KeyWithModifier::new(BareKey::Char('b')),
                        vec![Action::ToggleTab],
                    ),
                    (KeyWithModifier::new(BareKey::Char('q')), vec![Action::Quit]),
                ],
            )],
            ..Default::default()
        };
        chrome.mode_update(1, &mode_info);
        chrome.tab_update(
            1,
            &[TabInfo {
                position: 0,
                name: "shell".to_owned(),
                active: true,
                ..Default::default()
            }],
        );
        chrome
    }

    #[test]
    fn a_key_opens_the_menu_and_filters_it() {
        let mut chrome = chrome();
        assert_eq!(chrome.handle_key(1, &key("b")), KeyOutcome::Changed);
        let bar = chrome.bar(1).unwrap();
        assert!(bar.menu.open);
        assert_eq!(bar.menu.prefix, vec!["b"]);
        assert_eq!(chrome.menu(1).visible_entries().len(), 1);
    }

    #[test]
    fn the_selection_moves_and_wraps() {
        let mut chrome = chrome();
        chrome.handle_key(1, &key("enter"));
        assert_eq!(chrome.bar(1).unwrap().menu.selected, 0);
        chrome.handle_key(1, &key("down"));
        assert_eq!(chrome.bar(1).unwrap().menu.selected, 1);
        chrome.handle_key(1, &key("down"));
        assert_eq!(chrome.bar(1).unwrap().menu.selected, 0);
        chrome.handle_key(1, &key("up"));
        assert_eq!(chrome.bar(1).unwrap().menu.selected, 1);
    }

    #[test]
    fn enter_runs_the_selected_command() {
        let mut chrome = chrome();
        chrome.handle_key(1, &key("b"));
        let outcome = chrome.handle_key(1, &key("enter"));
        assert!(matches!(outcome, KeyOutcome::Run(Action::ToggleTab)));
    }

    #[test]
    fn escape_clears_the_prefix_before_it_closes() {
        let mut chrome = chrome();
        chrome.handle_key(1, &key("b"));
        assert_eq!(chrome.handle_key(1, &key("esc")), KeyOutcome::Changed);
        assert!(chrome.bar(1).unwrap().menu.open);
        assert!(chrome.bar(1).unwrap().menu.prefix.is_empty());
        assert_eq!(chrome.handle_key(1, &key("esc")), KeyOutcome::Close);
        assert!(!chrome.bar(1).unwrap().menu.open);
    }

    #[test]
    fn backspace_walks_the_prefix_back() {
        let mut chrome = chrome();
        chrome.handle_key(1, &key("b"));
        assert_eq!(chrome.handle_key(1, &key("backspace")), KeyOutcome::Changed);
        assert!(chrome.bar(1).unwrap().menu.prefix.is_empty());
    }

    #[test]
    fn ctrl_s_toggles_the_save_cell() {
        let mut chrome = chrome();
        let key = KeyWithModifier::new(BareKey::Char('s')).with_ctrl_modifier();
        assert_eq!(chrome.handle_key(1, &key), KeyOutcome::Changed);
        assert!(chrome.bar(1).unwrap().model.save);
        chrome.handle_key(1, &key);
        assert!(!chrome.bar(1).unwrap().model.save);
    }

    #[test]
    fn a_prompt_collects_typed_text() {
        let mut chrome = MuxChrome::default();
        chrome.mode_update(
            1,
            &ModeInfo {
                mode: InputMode::RenameTab,
                ..Default::default()
            },
        );
        chrome.handle_key(1, &key("x"));
        chrome.handle_key(1, &key("backspace"));
        chrome.handle_key(1, &key("y"));
        assert_eq!(chrome.bar(1).unwrap().prompt_input, "y");
    }

    #[test]
    fn every_role_reacts_to_state() {
        let mut chrome = chrome();
        for role in [
            MuxRole::TabBar,
            MuxRole::StatusBar,
            MuxRole::CompactBar,
            MuxRole::ModeHints,
        ] {
            assert!(
                !chrome.lines_for(role, 4, 40, 1).is_empty(),
                "role {:?} drew nothing",
                role
            );
        }
        chrome.handle_key(1, &key("b"));
        let marked = Row::joined(&chrome.lines_for(MuxRole::ModeHints, 8, 60, 1), "\n");
        assert!(marked.contains('▸'));
    }
}
