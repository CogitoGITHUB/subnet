//! The client-side owner of the console-style mux interface.
//!
//! Zellij tracks the active [`InputMode`] and interprets keys on the server, but
//! the base mode and the raw key events arrive here first. This keeps the mux
//! menu in step with that base mode and, while the menu is open, turns a key
//! into the [`Action`] it selects so the client can dispatch it locally.

use zellij_utils::data::{InputMode, KeyWithModifier, KeybindsVec, ModeInfo, TabInfo};
use zellij_utils::mux::{KeyOutcome, MuxApp, MuxRole};

use crate::ClientId;
use zellij_utils::input::actions::Action;

/// One client's mux interface. A native client serves one client, so this owns
/// a single chrome instead of a map of them.
pub struct MuxInput {
    app: MuxApp,
    mode: InputMode,
    menu_open: bool,
}

impl MuxInput {
    pub fn new(client_id: ClientId, mode: InputMode) -> Self {
        MuxInput {
            app: MuxApp::new(client_id, MuxRole::StatusBar),
            mode,
            menu_open: false,
        }
    }

    pub fn mode(&self) -> InputMode {
        self.mode
    }

    /// Feed the base mode and the current keybindings to the mux models.
    pub fn mode_update(&mut self, mode: InputMode, keybinds: &KeybindsVec) {
        self.mode = mode;
        let mode_info = ModeInfo {
            mode,
            keybinds: keybinds.clone(),
            ..Default::default()
        };
        self.app.mode_update(&mode_info);
    }

    pub fn tab_update(&mut self, tabs: &[TabInfo]) {
        self.app.tab_update(tabs);
    }

    pub fn keybinds_update(&mut self, keybinds: &KeybindsVec) {
        self.app.keybinds_update(keybinds);
    }

    pub fn open_menu(&mut self) {
        self.menu_open = true;
        self.app.open_menu();
    }

    pub fn close_menu(&mut self) {
        self.menu_open = false;
        self.app.close_menu();
    }

    pub fn menu_open(&self) -> bool {
        self.menu_open
    }

    pub fn lines(&self, rows: usize, cols: usize) -> Vec<String> {
        self.app.lines_for(rows, cols)
    }

    /// Handle one key. Returns [`KeyOutcome::Ignored`] when the menu is closed,
    /// so the caller forwards the key as usual; otherwise the key belongs to
    /// the menu and the caller should not forward it.
    pub fn handle_key(&mut self, key: &KeyWithModifier) -> KeyOutcome {
        if !self.menu_open {
            return KeyOutcome::Ignored;
        }
        let outcome = self.app.handle_key(key);
        match outcome {
            KeyOutcome::Run(action) => {
                self.menu_open = false;
                KeyOutcome::Run(action)
            },
            KeyOutcome::Close => {
                self.menu_open = false;
                KeyOutcome::Close
            },
            KeyOutcome::Changed => KeyOutcome::Changed,
            // A key the menu does not use still belongs to the open menu.
            KeyOutcome::Ignored => KeyOutcome::Changed,
        }
    }
}

/// What the input handler should do with a key once the mux has seen it.
pub enum MuxKey {
    Forward,
    Consume,
    Dispatch(Action),
}

impl From<KeyOutcome> for MuxKey {
    fn from(outcome: KeyOutcome) -> Self {
        match outcome {
            KeyOutcome::Ignored => MuxKey::Forward,
            KeyOutcome::Changed | KeyOutcome::Close => MuxKey::Consume,
            KeyOutcome::Run(action) => MuxKey::Dispatch(action),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use zellij_utils::data::BareKey;

    fn key(name: &str) -> KeyWithModifier {
        KeyWithModifier::new(BareKey::Char(name.chars().next().unwrap()))
    }

    fn input() -> MuxInput {
        let keybinds: KeybindsVec = vec![(
            InputMode::Normal,
            vec![
                (key("b"), vec![Action::ToggleTab]),
                (key("q"), vec![Action::Quit]),
            ],
        )];
        let mut input = MuxInput::new(1, InputMode::Normal);
        input.mode_update(InputMode::Normal, &keybinds);
        input.tab_update(&[TabInfo {
            position: 0,
            name: "shell".to_owned(),
            active: true,
            ..Default::default()
        }]);
        input
    }

    #[test]
    fn a_closed_menu_forwards_every_key() {
        let mut input = input();
        assert!(matches!(
            MuxKey::from(input.handle_key(&key("b"))),
            MuxKey::Forward
        ));
    }

    #[test]
    fn an_open_menu_owns_its_keys() {
        let mut input = input();
        input.open_menu();
        assert!(matches!(
            MuxKey::from(input.handle_key(&key("b"))),
            MuxKey::Consume
        ));
        assert!(input.menu_open());
    }

    #[test]
    fn enter_dispatches_the_selected_action() {
        let mut input = input();
        input.open_menu();
        input.handle_key(&key("b"));
        match MuxKey::from(input.handle_key(&KeyWithModifier::new(BareKey::Enter))) {
            MuxKey::Dispatch(Action::ToggleTab) => {},
            _ => panic!("expected the selected action"),
        }
        assert!(!input.menu_open());
    }

    #[test]
    fn escape_closes_the_menu() {
        let mut input = input();
        input.open_menu();
        assert!(matches!(
            MuxKey::from(input.handle_key(&KeyWithModifier::new(BareKey::Esc))),
            MuxKey::Consume
        ));
        assert!(!input.menu_open());
    }
}
