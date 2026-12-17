//! Console-style chrome state.
//!
//! `Bar` is the interactive state: the bar model (mode, keys, clock, save,
//! date, tab strip, prompt) plus the menu state (open, prefix filter, selected
//! item, pending chord). `MuxChrome` keeps one `Bar` per client, feeds it from
//! zellij events and hands it to the renderer. `MuxApp` is the engine around the
//! chrome that the native client and server drive.

use std::collections::BTreeMap;

use crate::data::*;
use crate::input::actions::Action;

use crate::mux::mux_bar::BarModel;
use crate::mux::mux_box::Row;
use crate::mux::mux_menu::{self, whichkey_rows, MenuModel, PickerModel, PickerOutcome};

pub use crate::mux::rail::{
    AgentEntry, AgentState, FileEntry, GitStatus, HostEntry, HostStatus, Rail, RailSection,
    RailSide,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MuxRole {
    TabBar,
    StatusBar,
    CompactBar,
    ModeHints,
    Rail,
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
    /// The session rail: agents, files, git and hosts, shown beside the panes.
    pub rail: Rail,
    /// The command palette or go-to picker, when one is over the bar.
    pub picker: Option<PickerModel>,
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

    /// The session rail of a client, when it has one.
    pub fn rail(&self, client_id: ClientId) -> Option<&Rail> {
        self.clients.get(&client_id).map(|client| &client.bar.rail)
    }

    /// The session rail of a client, to feed it agents, files, git and hosts.
    pub fn rail_mut(&mut self, client_id: ClientId) -> &mut Rail {
        &mut self.clients.entry(client_id).or_default().bar.rail
    }

    /// The rail's rows for a client: nothing while the rail is hidden.
    pub fn rail_rows(&self, rows: usize, cols: usize, client_id: ClientId) -> Vec<Row> {
        self.clients
            .get(&client_id)
            .map(|client| client.bar.rail.rows(cols.max(6), rows.max(1)))
            .unwrap_or_default()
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

    pub fn open_menu(&mut self, client_id: ClientId) {
        let client = self.clients.entry(client_id).or_default();
        client.bar.menu.open = true;
        client.bar.refresh(&client.mode_info, &client.tabs);
    }

    pub fn close_menu(&mut self, client_id: ClientId) {
        let client = self.clients.entry(client_id).or_default();
        client.bar.menu.open = false;
        client.bar.menu.prefix.clear();
        client.bar.menu.selected = 0;
        client.bar.refresh(&client.mode_info, &client.tabs);
    }

    /// Put a picker over a client's bar, or take it away again.
    pub fn open_picker(&mut self, client_id: ClientId, picker: PickerModel) {
        let client = self.clients.entry(client_id).or_default();
        client.bar.picker = Some(picker);
        client.bar.refresh(&client.mode_info, &client.tabs);
    }

    pub fn close_picker(&mut self, client_id: ClientId) {
        let client = self.clients.entry(client_id).or_default();
        client.bar.picker = None;
        client.bar.refresh(&client.mode_info, &client.tabs);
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
        if key.bare_key == BareKey::Char('r') && key.key_modifiers.contains(&KeyModifier::Ctrl) {
            let open = client.bar.rail.toggle();
            client.bar.menu.status = Some(if open { "rail" } else { "no rail" }.to_owned());
            client.bar.refresh(&client.mode_info, &client.tabs);
            return KeyOutcome::Changed;
        }
        if client.bar.picker.is_some() {
            let picker_outcome = client
                .bar
                .picker
                .as_mut()
                .map(|picker| picker.input(key))
                .unwrap_or_default();
            let (outcome, done) = match picker_outcome {
                PickerOutcome::Ignored => (KeyOutcome::Ignored, false),
                PickerOutcome::Changed => (KeyOutcome::Changed, false),
                PickerOutcome::Close => (KeyOutcome::Close, true),
                PickerOutcome::Run(action) => (KeyOutcome::Run(action), true),
            };
            if done {
                client.bar.picker = None;
            }
            client.bar.refresh(&client.mode_info, &client.tabs);
            return outcome;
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
        if let Some(picker) = &client.bar.picker {
            let mut lines = picker.rows(cols, rows);
            lines.truncate(rows);
            return lines;
        }
        let menu = self.menu(client_id);
        let model = &client.bar.model;
        let mut lines = match role {
            MuxRole::TabBar => model.tab_rows(cols, rows),
            MuxRole::StatusBar => {
                if client.bar.menu.pending.is_empty() {
                    model.status_rows(cols, rows, &menu)
                } else {
                    whichkey_rows(&client.mode_info, &client.bar.menu.pending, cols, rows)
                }
            },
            MuxRole::CompactBar => model.compact_rows(cols, rows),
            MuxRole::ModeHints => {
                whichkey_rows(&client.mode_info, &client.bar.menu.pending, cols, rows)
            },
            MuxRole::Rail => client.bar.rail.rows(cols, rows),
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

/// The engine around the chrome: one client's bar plus the role it draws as.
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

impl MuxApp {
    pub fn new(client_id: ClientId, role: MuxRole) -> Self {
        MuxApp {
            client_id,
            role,
            ..Default::default()
        }
    }

    pub fn set_client(&mut self, client_id: ClientId) {
        self.client_id = client_id;
    }

    pub fn set_role(&mut self, role: MuxRole) {
        self.role = role;
    }

    pub fn open_menu(&mut self) {
        self.chrome.open_menu(self.client_id);
    }

    pub fn close_menu(&mut self) {
        self.chrome.close_menu(self.client_id);
    }

    pub fn open_picker(&mut self, picker: PickerModel) {
        self.chrome.open_picker(self.client_id, picker);
    }

    pub fn close_picker(&mut self) {
        self.chrome.close_picker(self.client_id);
    }

    pub fn mode_update(&mut self, mode_info: &ModeInfo) {
        self.chrome.mode_update(self.client_id, mode_info);
    }

    pub fn tab_update(&mut self, tabs: &[TabInfo]) {
        self.chrome.tab_update(self.client_id, tabs);
    }

    pub fn keybinds_update(&mut self, keybinds: &KeybindsVec) {
        self.chrome.keybinds_update(self.client_id, keybinds);
    }

    pub fn handle_key(&mut self, key: &KeyWithModifier) -> KeyOutcome {
        self.last_outcome = self.chrome.handle_key(self.client_id, key);
        self.last_outcome.clone()
    }

    pub fn rail(&self) -> Option<&Rail> {
        self.chrome.rail(self.client_id)
    }

    pub fn rail_mut(&mut self) -> &mut Rail {
        self.chrome.rail_mut(self.client_id)
    }

    pub fn toggle_rail(&mut self) -> bool {
        self.chrome.rail_mut(self.client_id).toggle()
    }

    pub fn rail_rows(&self, rows: usize, cols: usize) -> Vec<Row> {
        self.chrome.rail_rows(rows, cols, self.client_id)
    }

    pub fn lines_for(&self, rows: usize, cols: usize) -> Vec<crate::mux::mux_box::Row> {
        self.chrome.lines_for(self.role, rows, cols, self.client_id)
    }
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
        chrome.rail_mut(1).show();
        for role in [
            MuxRole::TabBar,
            MuxRole::StatusBar,
            MuxRole::CompactBar,
            MuxRole::ModeHints,
            MuxRole::Rail,
        ] {
            assert!(
                !chrome.lines_for(role, 4, 40, 1).is_empty(),
                "role {:?} drew nothing",
                role
            );
        }
        chrome.handle_key(1, &key("b"));
        let marked = Row::joined(&chrome.lines_for(MuxRole::ModeHints, 8, 60, 1), "\n");
        assert!(marked.contains("keys after b"));
    }

    #[test]
    fn ctrl_r_toggles_the_rail() {
        let mut chrome = chrome();
        assert!(chrome.rail_rows(4, 26, 1).is_empty());
        let key = KeyWithModifier::new(BareKey::Char('r')).with_ctrl_modifier();
        assert_eq!(chrome.handle_key(1, &key), KeyOutcome::Changed);
        assert!(chrome.bar(1).unwrap().rail.is_open());
        assert!(!chrome.rail_rows(4, 26, 1).is_empty());
        chrome.handle_key(1, &key);
        assert!(!chrome.bar(1).unwrap().rail.is_open());
    }

    #[test]
    fn an_open_rail_leaves_the_bar_rows_alone() {
        let mut chrome = chrome();
        let before = chrome.lines_for(MuxRole::StatusBar, 4, 40, 1);
        chrome.rail_mut(1).show();
        let after = chrome.lines_for(MuxRole::StatusBar, 4, 40, 1);
        assert_eq!(before, after);
    }
}
