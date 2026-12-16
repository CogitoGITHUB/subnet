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
}

impl Tab {
    fn other(self) -> Self {
        match self {
            Self::Styles => Self::Settings,
            Self::Settings => Self::Styles,
        }
    }
}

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
            reload_tx,
            reload_rx,
        };
        if let Some(active) = &app.active {
            if let Some(index) = app.themes.iter().position(|theme| theme == active) {
                app.style_sel = index;
            }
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
            KeyCode::Tab => self.tab = self.tab.other(),
            KeyCode::BackTab => self.tab = self.tab.other(),
            KeyCode::Char('1') => self.tab = Tab::Styles,
            KeyCode::Char('2') => self.tab = Tab::Settings,
            _ => match self.tab {
                Tab::Styles => self.on_styles_key(key),
                Tab::Settings => self.on_settings_key(key),
            },
        }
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
}
