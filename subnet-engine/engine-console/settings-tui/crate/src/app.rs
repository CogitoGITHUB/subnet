//! The state of the TUI and the keys it understands.

use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::Duration;

use crossterm::event::{Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use ratatui::DefaultTerminal;

use crate::settings::{self, Commit, Settings};
use crate::style::{self, ThemeColors};
use crate::ui;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    Styles,
    Settings,
    Profiles,
    Opencode,
}

impl Tab {
    fn other(self) -> Self {
        match self {
            Self::Styles => Self::Settings,
            Self::Settings => Self::Profiles,
            Self::Profiles => Self::Opencode,
            Self::Opencode => Self::Styles,
        }
    }
}

/// What the OpenCode tab can do to the background server: (action, meaning),
/// run as `opencode service ACTION`.
pub const OPENCODE_ACTIONS: &[(&str, &str)] = &[
    ("status", "show the server address"),
    ("start", "start the server"),
    ("stop", "stop the server"),
    ("restart", "restart the server"),
];

/// What the Profiles tab can ask console-server: (request, meaning). The
/// request is one `profiles` word on its socket, which starts the identity
/// server on demand.
pub const PROFILES_ACTIONS: &[(&str, &str)] = &[
    ("status", "identity server state (starts it on demand)"),
    ("identities", "the profiles here and accounts signed in"),
    ("current", "the identity of this terminal"),
    ("groups", "groups on the identity server"),
    ("token", "whether this terminal is signed in"),
    ("pair", "where to sign in or set the admin password"),
];

pub struct App {
    pub tab: Tab,
    pub quit: bool,
    pub hide: bool,
    pub theme: ThemeColors,
    pub style_dir: Option<PathBuf>,
    pub themes: Vec<String>,
    pub active: Option<String>,
    pub style_sel: usize,
    pub style_status: String,
    pub settings: Option<Settings>,
    pub order: Vec<&'static str>,
    pub settings_sel: usize,
    pub editing: Option<String>,
    pub settings_status: String,
    pub opencode_sel: usize,
    pub opencode_status: String,
    pub profiles_sel: usize,
    pub profiles_status: String,
    reload_tx: Sender<bool>,
    reload_rx: Receiver<bool>,
}

impl App {
    pub fn new(tab: Tab) -> Self {
        let style_dir = style::style_dir();
        let themes = style_dir
            .as_deref()
            .map(style::theme_names)
            .unwrap_or_default();
        let active = style_dir.as_deref().and_then(style::active_theme);
        let theme = style::load_theme(style_dir.as_deref());
        let settings = {
            let path = settings::settings_path();
            path.is_file().then(|| Settings::load(path))
        };
        let (reload_tx, reload_rx) = mpsc::channel();
        let mut app = Self {
            tab,
            quit: false,
            hide: false,
            theme,
            style_dir,
            themes,
            active,
            style_sel: 0,
            style_status: String::new(),
            settings,
            order: settings::order(),
            settings_sel: 0,
            editing: None,
            settings_status: String::new(),
            opencode_sel: 0,
            opencode_status: String::new(),
            profiles_sel: 0,
            profiles_status: String::new(),
            reload_tx,
            reload_rx,
        };
        if let Some(active) = &app.active {
            if let Some(index) = app.themes.iter().position(|theme| theme == active) {
                app.style_sel = index;
            }
        }
        if app.tab == Tab::Opencode {
            app.refresh_opencode_status();
        }
        if app.tab == Tab::Profiles {
            app.refresh_profiles_status();
        }
        app
    }

    pub fn run(&mut self, terminal: &mut DefaultTerminal) -> std::io::Result<()> {
        while !self.quit {
            terminal.draw(|frame| ui::draw(frame, self))?;
            if crossterm::event::poll(Duration::from_millis(200))? {
                if let Event::Key(key) = crossterm::event::read()? {
                    if key.kind == KeyEventKind::Press {
                        self.on_key(key);
                    }
                }
            }
            self.on_tick();
        }
        Ok(())
    }

    fn on_tick(&mut self) {
        while let Ok(answered) = self.reload_rx.try_recv() {
            self.settings_status = if answered {
                "saved".to_string()
            } else {
                "not running".to_string()
            };
        }
        if self.editing.is_none() {
            if let Some(settings) = self.settings.as_mut() {
                settings.reload_if_changed();
            }
        }
    }

    fn on_key(&mut self, key: KeyEvent) {
        if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('c') {
            self.quit = true;
            return;
        }
        if self.editing.is_some() {
            self.on_edit_key(key);
            return;
        }
        match key.code {
            KeyCode::Char('q') => self.quit = true,
            KeyCode::Tab => {
                let next = self.tab.other();
                self.switch(next);
            }
            KeyCode::BackTab => {
                let next = self.tab.other();
                self.switch(next);
            }
            KeyCode::Char('1') => self.switch(Tab::Styles),
            KeyCode::Char('2') => self.switch(Tab::Settings),
            KeyCode::Char('3') => self.switch(Tab::Profiles),
            KeyCode::Char('4') => self.switch(Tab::Opencode),
            _ => match self.tab {
                Tab::Styles => self.on_styles_key(key),
                Tab::Settings => self.on_settings_key(key),
                Tab::Profiles => self.on_profiles_key(key),
                Tab::Opencode => self.on_opencode_key(key),
            },
        }
    }

    /// Moves to a tab, asking the opencode server its address on the way in
    /// so the tab is never showing a stale one.
    fn switch(&mut self, tab: Tab) {
        if tab == Tab::Opencode && self.tab != Tab::Opencode {
            self.refresh_opencode_status();
        }
        if tab == Tab::Profiles && self.tab != Tab::Profiles {
            self.refresh_profiles_status();
        }
        self.tab = tab;
    }

    fn on_styles_key(&mut self, key: KeyEvent) {
        match key.code {
            KeyCode::Up | KeyCode::Char('k') => self.move_theme(-1),
            KeyCode::Down | KeyCode::Char('j') => self.move_theme(1),
            KeyCode::Home => self.style_sel = 0,
            KeyCode::End => self.style_sel = self.themes.len().saturating_sub(1),
            KeyCode::Enter => self.set_active(),
            _ => {}
        }
    }

    fn move_theme(&mut self, direction: isize) {
        let count = self.themes.len();
        if count == 0 {
            return;
        }
        self.style_sel = (self.style_sel as isize + direction).rem_euclid(count as isize) as usize;
    }

    fn set_active(&mut self) {
        let Some(dir) = self.style_dir.clone() else {
            self.style_status = "no theme dir".to_string();
            return;
        };
        let Some(name) = self.themes.get(self.style_sel).cloned() else {
            return;
        };
        if !dir.join(format!("{name}.style")).is_file() {
            self.style_status = format!("no theme: {name}");
            return;
        }
        match std::fs::write(dir.join("active"), format!("{name}\n")) {
            Ok(()) => {
                self.active = Some(name.clone());
                self.style_status = format!("active: {name}");
                self.theme = style::load_theme(Some(&dir));
                style::notify_theme_sync(&name);
            }
            Err(error) => self.style_status = format!("could not write active: {error}"),
        }
    }

    fn on_settings_key(&mut self, key: KeyEvent) {
        if self.settings.is_none() {
            return;
        }
        match key.code {
            KeyCode::Up | KeyCode::Char('h') => self.move_setting(-1),
            KeyCode::Down | KeyCode::Char('t') => self.move_setting(1),
            KeyCode::Left | KeyCode::Char('n') => self.change(-1.0),
            KeyCode::Right | KeyCode::Char('s') => self.change(1.0),
            KeyCode::Enter => self.editing = Some(String::new()),
            KeyCode::Char('e') => {
                self.hide = true;
                self.quit = true;
            }
            _ => {}
        }
    }

    fn move_setting(&mut self, direction: isize) {
        let count = self.order.len();
        if count == 0 {
            return;
        }
        self.settings_sel =
            (self.settings_sel as isize + direction).rem_euclid(count as isize) as usize;
    }

    fn selected_key(&self) -> &'static str {
        self.order
            .get(self.settings_sel)
            .copied()
            .unwrap_or("width")
    }

    fn change(&mut self, direction: f64) {
        let key = self.selected_key();
        let saved = match self.settings.as_mut() {
            Some(settings) => {
                settings.bump(key, direction);
                settings.save()
            }
            None => return,
        };
        self.after_change(saved);
    }

    fn after_change(&mut self, saved: std::io::Result<()>) {
        match saved {
            Ok(()) => {
                self.settings_status = "saved".to_string();
                settings::spawn_reload(self.reload_tx.clone());
            }
            Err(error) => self.settings_status = format!("could not save: {error}"),
        }
    }

    fn on_edit_key(&mut self, key: KeyEvent) {
        match key.code {
            KeyCode::Esc => self.editing = None,
            KeyCode::Enter => self.commit(),
            KeyCode::Backspace => {
                if let Some(buf) = self.editing.as_mut() {
                    buf.pop();
                }
            }
            KeyCode::Char(c) if !c.is_control() => {
                if let Some(buf) = self.editing.as_mut() {
                    buf.push(c);
                }
            }
            _ => {}
        }
    }

    fn commit(&mut self) {
        let Some(buf) = self.editing.take() else {
            return;
        };
        let key = self.selected_key();
        let Some(settings) = self.settings.as_mut() else {
            return;
        };
        match settings.commit(key, &buf) {
            Commit::Done => {
                let saved = settings.save();
                self.after_change(saved);
            }
            Commit::NotANumber => self.settings_status = "not a number".to_string(),
            Commit::Empty => self.settings_status = "empty, not changed".to_string(),
        }
    }

    fn on_opencode_key(&mut self, key: KeyEvent) {
        match key.code {
            KeyCode::Up | KeyCode::Char('k') => self.move_opencode(-1),
            KeyCode::Down | KeyCode::Char('j') => self.move_opencode(1),
            KeyCode::Enter | KeyCode::Char('r') => self.run_opencode_action(),
            _ => {}
        }
    }

    fn move_opencode(&mut self, direction: isize) {
        let count = OPENCODE_ACTIONS.len();
        if count == 0 {
            return;
        }
        self.opencode_sel =
            (self.opencode_sel as isize + direction).rem_euclid(count as isize) as usize;
    }

    /// Runs the selected `opencode service` action and keeps its answer.
    fn run_opencode_action(&mut self) {
        let Some((action, _)) = OPENCODE_ACTIONS.get(self.opencode_sel).copied() else {
            return;
        };
        match std::process::Command::new("opencode")
            .args(["service", action])
            .output()
        {
            Ok(output) => {
                let answer = answer_of(&output);
                if action == "status" {
                    self.opencode_status = answer;
                } else {
                    self.refresh_opencode_status();
                    self.opencode_status = format!("{action}: {answer}  |  {}", self.opencode_status);
                }
            }
            Err(_) => self.opencode_status = "opencode not found".to_string(),
        }
    }

    fn on_profiles_key(&mut self, key: KeyEvent) {
        match key.code {
            KeyCode::Up | KeyCode::Char('k') => self.move_profiles(-1),
            KeyCode::Down | KeyCode::Char('j') => self.move_profiles(1),
            KeyCode::Enter | KeyCode::Char('r') => self.run_profiles_action(),
            _ => {}
        }
    }

    fn move_profiles(&mut self, direction: isize) {
        let count = PROFILES_ACTIONS.len();
        if count == 0 {
            return;
        }
        self.profiles_sel =
            (self.profiles_sel as isize + direction).rem_euclid(count as isize) as usize;
    }

    /// Asks console-server one profiles request and keeps its answer.
    fn run_profiles_action(&mut self) {
        let Some((action, _)) = PROFILES_ACTIONS.get(self.profiles_sel).copied() else {
            return;
        };
        self.profiles_status = match crate::server::ask(&format!("profiles {action}")) {
            Ok(answer) if !answer.is_empty() => answer,
            Ok(_) => "no answer".to_string(),
            Err(error) => error,
        };
    }

    /// The identity server's state, starting it on demand through
    /// console-server the way a shell would.
    fn refresh_profiles_status(&mut self) {
        self.profiles_status = match crate::server::ask("profiles status") {
            Ok(answer) if !answer.is_empty() => answer,
            Ok(_) => "no answer".to_string(),
            Err(error) => error,
        };
    }

    /// Asks the server for its address; the same server every shell uses.
    fn refresh_opencode_status(&mut self) {
        match std::process::Command::new("opencode")
            .args(["service", "status"])
            .output()
        {
            Ok(output) => self.opencode_status = answer_of(&output),
            Err(_) => self.opencode_status = "opencode not found".to_string(),
        }
    }
}

/// What a finished command said: its output, or its error, or its exit state.
fn answer_of(output: &std::process::Output) -> String {
    let out = String::from_utf8_lossy(&output.stdout).trim().to_string();
    let err = String::from_utf8_lossy(&output.stderr).trim().to_string();
    if !out.is_empty() {
        out
    } else if !err.is_empty() {
        err
    } else if output.status.success() {
        "ok".to_string()
    } else {
        format!("exited {}", output.status)
    }
}
