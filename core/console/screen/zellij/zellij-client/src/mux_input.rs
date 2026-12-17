//! The client-side owner of the console-style mux interface.
//!
//! Zellij tracks the active [`InputMode`] and interprets keys on the server, but
//! the base mode and the raw key events arrive here first. This keeps the mux
//! menu in step with that base mode and, while the menu is open, turns a key
//! into the [`Action`] it selects so the client can dispatch it locally.
//!
//! Over the menu sit three pickers: the command palette (`Ctrl p`), go-to
//! (`Ctrl g`, again to cycle tab, pane and workspace) and which-key, which is
//! the menu's own box while a prefix waits for the rest of its keys.

use zellij_utils::data::{
    BareKey, InputMode, KeyModifier, KeyWithModifier, KeybindsVec, ModeInfo, TabInfo,
};
use zellij_utils::mux::mux_menu::{
    whichkey_rows, PaneTarget, PickKind, PickerModel, PickerOutcome,
};
use zellij_utils::mux::{KeyOutcome, MuxApp, MuxRole, Row};

use crate::ClientId;
use zellij_utils::input::actions::Action;

/// Which picker is over the mux, if any.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Overlay {
    #[default]
    None,
    Palette,
    Goto(PickKind),
}

/// One client's mux interface. A native client serves one client, so this owns
/// a single chrome instead of a map of them.
pub struct MuxInput {
    app: MuxApp,
    client_id: ClientId,
    mode: InputMode,
    menu_open: bool,
    keybinds: KeybindsVec,
    tabs: Vec<TabInfo>,
    panes: Vec<PaneTarget>,
    workspaces: Vec<String>,
    overlay: Overlay,
    palette: PickerModel,
    goto: PickerModel,
}

impl MuxInput {
    pub fn new(client_id: ClientId, mode: InputMode) -> Self {
        MuxInput {
            app: MuxApp::new(client_id, MuxRole::StatusBar),
            client_id,
            mode,
            menu_open: false,
            keybinds: KeybindsVec::new(),
            tabs: Vec::new(),
            panes: Vec::new(),
            workspaces: Vec::new(),
            overlay: Overlay::None,
            palette: PickerModel::default(),
            goto: PickerModel::default(),
        }
    }

    pub fn mode(&self) -> InputMode {
        self.mode
    }

    fn mode_info(&self) -> ModeInfo {
        ModeInfo {
            mode: self.mode,
            keybinds: self.keybinds.clone(),
            ..Default::default()
        }
    }

    /// Refill both pickers after their sources changed.
    fn rebuild(&mut self) {
        let mode_info = self.mode_info();
        self.palette = PickerModel::palette(&mode_info, &self.tabs, &self.panes, &self.workspaces);
        let kind = match self.overlay {
            Overlay::Goto(kind) => kind,
            _ => PickKind::Tab,
        };
        self.goto = PickerModel::goto(kind, &mode_info, &self.tabs, &self.panes, &self.workspaces);
    }

    /// Feed the base mode and the current keybindings to the mux models.
    pub fn mode_update(&mut self, mode: InputMode, keybinds: &KeybindsVec) {
        self.mode = mode;
        self.keybinds = keybinds.clone();
        let mode_info = self.mode_info();
        self.app.mode_update(&mode_info);
        self.rebuild();
    }

    pub fn tab_update(&mut self, tabs: &[TabInfo]) {
        self.tabs = tabs.to_vec();
        self.app.tab_update(tabs);
        self.rebuild();
    }

    pub fn keybinds_update(&mut self, keybinds: &KeybindsVec) {
        self.keybinds = keybinds.clone();
        self.app.keybinds_update(keybinds);
        self.rebuild();
    }

    /// The panes a picker can jump to, as the server lists them.
    pub fn pane_update(&mut self, panes: &[PaneTarget]) {
        self.panes = panes.to_vec();
        self.rebuild();
    }

    /// The workspaces (sessions here) a picker can jump to.
    pub fn workspace_update(&mut self, workspaces: &[String]) {
        self.workspaces = workspaces.to_vec();
        self.rebuild();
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

    pub fn overlay(&self) -> Overlay {
        self.overlay
    }

    pub fn overlay_open(&self) -> bool {
        self.overlay != Overlay::None
    }

    pub fn close_overlay(&mut self) {
        self.overlay = Overlay::None;
    }

    pub fn open_palette(&mut self) {
        self.overlay = Overlay::Palette;
        self.palette.reset();
    }

    /// Open go-to already filtered to `kind`; anything that is not a place
    /// opens on tabs.
    pub fn open_goto(&mut self, kind: PickKind) {
        let kind = match kind {
            PickKind::Pane => PickKind::Pane,
            PickKind::Workspace => PickKind::Workspace,
            _ => PickKind::Tab,
        };
        self.overlay = Overlay::Goto(kind);
        self.goto = PickerModel::goto(
            kind,
            &self.mode_info(),
            &self.tabs,
            &self.panes,
            &self.workspaces,
        );
    }

    pub fn palette(&self) -> &PickerModel {
        &self.palette
    }

    pub fn goto(&self) -> &PickerModel {
        &self.goto
    }

    pub fn lines(&self, rows: usize, cols: usize) -> Vec<Row> {
        match self.overlay {
            Overlay::Palette => self.palette.rows(cols, rows),
            Overlay::Goto(_) => self.goto.rows(cols, rows),
            Overlay::None => {
                if let Some(view) = self.whichkey_view(rows, cols) {
                    return view;
                }
                self.app.lines_for(rows, cols)
            },
        }
    }

    /// The which-key box while a prefix waits, from the menu's own pending chord.
    fn whichkey_view(&self, rows: usize, cols: usize) -> Option<Vec<Row>> {
        let bar = self.app.chrome().bar(self.client_id)?;
        if !bar.menu.open && bar.menu.pending.is_empty() {
            return None;
        }
        Some(whichkey_rows(
            &self.mode_info(),
            &bar.menu.pending,
            cols,
            rows,
        ))
    }

    /// Handle one key. Returns [`KeyOutcome::Ignored`] when neither a picker nor
    /// the menu is open, so the caller forwards the key as usual; otherwise the
    /// key belongs to the mux and the caller should not forward it.
    pub fn handle_key(&mut self, key: &KeyWithModifier) -> KeyOutcome {
        if self.overlay != Overlay::None {
            return self.picker_key(key);
        }
        if is_ctrl(key, 'p') {
            self.open_palette();
            return KeyOutcome::Changed;
        }
        if is_ctrl(key, 'g') {
            self.open_goto(PickKind::Tab);
            return KeyOutcome::Changed;
        }
        if is_ctrl(key, 'r') {
            self.app.toggle_rail();
            return KeyOutcome::Changed;
        }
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

    fn picker_key(&mut self, key: &KeyWithModifier) -> KeyOutcome {
        if is_ctrl(key, 'p') {
            self.open_palette();
            return KeyOutcome::Changed;
        }
        if is_ctrl(key, 'g') {
            let kind = match self.overlay {
                Overlay::Goto(PickKind::Tab) => PickKind::Pane,
                Overlay::Goto(PickKind::Pane) => PickKind::Workspace,
                Overlay::Goto(_) => PickKind::Tab,
                Overlay::None | Overlay::Palette => PickKind::Tab,
            };
            self.open_goto(kind);
            return KeyOutcome::Changed;
        }
        let outcome = match self.overlay {
            Overlay::Palette => self.palette.input(key),
            Overlay::Goto(_) => self.goto.input(key),
            Overlay::None => PickerOutcome::Ignored,
        };
        match outcome {
            PickerOutcome::Ignored | PickerOutcome::Changed => KeyOutcome::Changed,
            PickerOutcome::Close => {
                self.overlay = Overlay::None;
                KeyOutcome::Close
            },
            PickerOutcome::Run(action) => {
                self.overlay = Overlay::None;
                KeyOutcome::Run(action)
            },
        }
    }
}

fn is_ctrl(key: &KeyWithModifier, character: char) -> bool {
    key.bare_key == BareKey::Char(character) && key.key_modifiers.contains(&KeyModifier::Ctrl)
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

    #[test]
    fn ctrl_p_opens_the_palette_and_escape_closes_it() {
        let mut input = input();
        let ctrl_p = KeyWithModifier::new(BareKey::Char('p')).with_ctrl_modifier();
        assert_eq!(input.handle_key(&ctrl_p), KeyOutcome::Changed);
        assert_eq!(input.overlay(), Overlay::Palette);
        assert_eq!(
            input.handle_key(&KeyWithModifier::new(BareKey::Esc)),
            KeyOutcome::Close
        );
        assert_eq!(input.overlay(), Overlay::None);
    }

    #[test]
    fn the_palette_draws_as_a_box_and_filters_its_rows() {
        let mut input = input();
        input.open_palette();
        assert_eq!(input.lines(6, 30).len(), 6);
        input.handle_key(&key("q"));
        let text = Row::joined(&input.lines(6, 30), "\n");
        assert!(text.contains("quit"));
    }

    #[test]
    fn ctrl_g_opens_go_to_on_tabs() {
        let mut input = input();
        let ctrl_g = KeyWithModifier::new(BareKey::Char('g')).with_ctrl_modifier();
        assert_eq!(input.handle_key(&ctrl_g), KeyOutcome::Changed);
        assert_eq!(input.overlay(), Overlay::Goto(PickKind::Tab));
        let text = Row::joined(&input.lines(6, 30), "\n");
        assert!(text.contains("shell"));
    }

    #[test]
    fn go_to_enter_jumps_to_the_selected_tab() {
        let mut input = input();
        input.open_goto(PickKind::Tab);
        match input.handle_key(&KeyWithModifier::new(BareKey::Enter)) {
            KeyOutcome::Run(Action::GoToTab { index }) => assert_eq!(index, 1),
            other => panic!("expected a tab jump, got {:?}", other),
        }
        assert_eq!(input.overlay(), Overlay::None);
    }
}
