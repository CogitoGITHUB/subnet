//! The interactive state and event handling of the screen.
//!
//! `App` owns the input state, the declarative bar model and the float/menu
//! state. It takes crossterm key, mouse, resize and paste events and redraws
//! the layers from that state each frame.

use crate::bar_model::{BarModel, BarPlace, clock_date, clock_time};
use crate::box_actions::BoxAction;
use crate::input_state::{InputState, Modal, Mode};
use crate::keymap::{self, Keymap};
use crate::layers::{FloatOverlay, ModalDialog};
use crate::mouse::{MouseAction, MouseState};
use crossterm::event::{KeyCode, KeyEvent, KeyEventKind, MouseButton, MouseEvent, MouseEventKind};
use ratatui::Frame;
use ratatui::layout::Rect;

pub const FLOAT_NAMES: [&str; 4] = ["todo", "journal", "notes", "splash"];

/// The whole interactive app.
pub struct App {
    pub state: InputState,
    pub bar: BarModel,
    pub keymap: &'static Keymap,
    pub bar_open: bool,
    pub float_open: bool,
    pub float_index: usize,
    pub float_preset: usize,
    pub float_scroll: usize,
    pub notifications: bool,
    pub quit: bool,
    pub size: (u16, u16),
    pub hits: Vec<crate::box_actions::BoxHit>,
    pub mouse: MouseState,
}

impl Default for App {
    fn default() -> Self {
        Self::new()
    }
}

impl App {
    pub fn new() -> Self {
        let state = InputState::new_running();
        let mut bar = BarModel::new();
        bar.layer = String::from(state.layer_name());
        bar.tab = Some(crate::bar_model::TabStrip::new(
            vec![String::from("shell")],
            0,
        ));
        Self {
            state,
            bar,
            keymap: keymap::shared(),
            bar_open: true,
            float_open: false,
            float_index: 0,
            float_preset: 1,
            float_scroll: 0,
            notifications: true,
            quit: false,
            size: (80, 24),
            hits: Vec::new(),
            mouse: MouseState::new(),
        }
    }

    fn sync_bar(&mut self) {
        self.bar.layer = String::from(self.state.layer_name());
        self.bar.pending = self.state.key.pending.clone();
        self.bar.menu_pinned = self.state.menu_pinned || self.state.key.pinned;
        self.bar.unsaved = !self.state.text.is_empty();
        self.bar.short = std::env::current_dir()
            .ok()
            .and_then(|path| {
                path.file_name()
                    .map(|name| name.to_string_lossy().to_string())
            })
            .unwrap_or_default();
        self.bar.clock_time = clock_time();
        self.bar.clock_date = clock_date();
        self.bar.tab_place = match self.bar.place {
            BarPlace::Top => BarPlace::Top,
            BarPlace::Hidden => BarPlace::Hidden,
            _ => BarPlace::Bottom,
        };
    }

    /// Draw one frame from the current state.
    pub fn draw(&mut self, frame: &mut Frame) {
        let area = frame.area();
        self.size = (area.width, area.height);
        let background = crate::theme::bg();
        if background != ratatui::style::Color::Reset {
            frame.render_widget(
                ratatui::widgets::Block::default()
                    .style(ratatui::style::Style::default().bg(background)),
                area,
            );
        }
        self.sync_bar();
        let (hits, input) = crate::screen_draw::draw_content(
            frame,
            &self.state,
            crate::screen_draw::Reserve::default(),
        );
        self.hits = hits;
        crate::bar_view::draw_menu(frame, &self.state, area, input);
        crate::bar_view::draw_prompt(frame, &self.bar, area, input);
        if self.float_open {
            let rect = float_rect(area, self.float_preset);
            let rows = self.float_rows(rect);
            let overlay = FloatOverlay::new(&float_title(self.float_index), rows);
            frame.render_widget(&overlay, rect);
        }
        if let Some(modal) = &self.state.modal {
            let dialog = modal_dialog(modal);
            frame.render_widget(&dialog, area);
        }
        if self.notifications {
            crate::notify::draw_notify(frame, area);
        }
    }

    fn float_rows(&mut self, rect: Rect) -> Vec<String> {
        let all = float_lines(self.float_index);
        let inner = (rect.height as usize).saturating_sub(2);
        let max = all.len().saturating_sub(inner);
        self.float_scroll = self.float_scroll.min(max);
        all.into_iter()
            .skip(self.float_scroll)
            .take(inner)
            .collect()
    }

    /// Handle a key event.
    pub fn on_key(&mut self, key: KeyEvent) {
        if key.kind != KeyEventKind::Press {
            return;
        }
        if self.bar.prompt.is_some() {
            self.prompt_key(key);
            return;
        }
        if self.state.menu_shown() && !self.float_open {
            match key.code {
                KeyCode::Up => {
                    self.state.menu_scroll = self.state.menu_scroll.saturating_sub(1);
                    return;
                }
                KeyCode::Down => {
                    self.state.menu_scroll += 1;
                    return;
                }
                KeyCode::PageUp => {
                    self.state.menu_scroll = self.state.menu_scroll.saturating_sub(10);
                    return;
                }
                KeyCode::PageDown => {
                    self.state.menu_scroll += 10;
                    return;
                }
                _ => {}
            }
        }
        let base = self.state.mode == Mode::Visual
            && self.state.key.pending.is_empty()
            && !self.state.modal_open();
        if base {
            if self.float_open {
                match key.code {
                    KeyCode::Esc => {
                        self.float_open = false;
                        return;
                    }
                    KeyCode::Tab => {
                        self.float_index = (self.float_index + 1) % FLOAT_NAMES.len();
                        self.float_scroll = 0;
                        return;
                    }
                    KeyCode::Char(c @ '1'..='5') => {
                        self.float_index = c as usize - '1' as usize;
                        self.float_scroll = 0;
                        return;
                    }
                    KeyCode::Up => {
                        self.float_scroll = self.float_scroll.saturating_sub(1);
                        return;
                    }
                    KeyCode::Down => {
                        self.float_scroll += 1;
                        return;
                    }
                    KeyCode::PageUp => {
                        self.float_scroll = self.float_scroll.saturating_sub(10);
                        return;
                    }
                    KeyCode::PageDown => {
                        self.float_scroll += 10;
                        return;
                    }
                    _ => {}
                }
            }
            match key.code {
                KeyCode::Char('F') => {
                    self.float_open = !self.float_open;
                    return;
                }
                KeyCode::Char('P') => {
                    self.state.menu_pinned = !self.state.menu_pinned;
                    self.open_menu_float();
                    return;
                }
                KeyCode::Char('R') => {
                    let name = self
                        .bar
                        .tab
                        .as_ref()
                        .and_then(|tab| tab.names.get(tab.index))
                        .cloned()
                        .unwrap_or_default();
                    self.bar.prompt = Some(crate::bar_model::BarPrompt::new(
                        "tab",
                        &name,
                        "return renames",
                    ));
                    return;
                }
                KeyCode::Char('N') => {
                    crate::notify::toggle_shown();
                    self.notifications = crate::notify::shown();
                    return;
                }
                KeyCode::Char('B') => {
                    self.bar_open = !self.bar_open;
                    if self.bar_open && self.bar.place == BarPlace::Bottom {
                        self.bar.set_place(BarPlace::Top);
                    }
                    return;
                }
                KeyCode::Char('V') => {
                    self.bar.next_place();
                    return;
                }
                KeyCode::Char('C') => {
                    self.bar.toggle_style();
                    return;
                }
                KeyCode::Char('X') => {
                    let flat = self.state.focus;
                    self.state.close_box(flat);
                    return;
                }
                KeyCode::Char('E') => {
                    let flat = self.state.focus;
                    self.edit_box(flat);
                    return;
                }
                KeyCode::Char('-') => {
                    self.bar.less();
                    return;
                }
                KeyCode::Char('+') => {
                    self.bar.more();
                    return;
                }
                KeyCode::Tab => {
                    let total = self.state.pairs.len() * 2;
                    if total > 0 {
                        self.state.focus = (self.state.focus + 1) % total;
                        return;
                    }
                }
                KeyCode::Esc => {
                    if self.float_open {
                        self.float_open = false;
                        return;
                    }
                    if !self.state.key.pending.is_empty() {
                        self.state.key.pending.clear();
                        return;
                    }
                    self.state.menu_open = false;
                    self.state.key.layer = String::from("visual");
                    self.state.mode = Mode::Visual;
                    return;
                }
                _ => {}
            }
        }
        self.state.press(key);
        self.apply_command_effects();
        self.open_menu_float();
        self.quit |= self.state.quit;
    }

    /// Show the keys menu in a floating zellij pane when one can open; the
    /// overlay stays the fallback. True when the floating picker ran.
    fn open_menu_float(&mut self) -> bool {
        let entries = if self.state.mode == Mode::Ai {
            if self.state.ai.pending.is_empty() {
                return false;
            }
            crate::ai::leader_entries(&self.state.ai)
        } else {
            if !self.state.menu_shown() {
                return false;
            }
            crate::menu_shell::shell_entries(
                self.keymap,
                self.state.layer_name(),
                &self.state.key.pending,
            )
        };
        match crate::menu_float::pick(&entries) {
            crate::menu_float::Pick::Unavailable => false,
            crate::menu_float::Pick::Cancelled => {
                self.clear_menu_state();
                true
            }
            crate::menu_float::Pick::Chosen(command) => {
                self.clear_menu_state();
                self.run_menu_command(&command);
                true
            }
        }
    }

    /// The menu is a one-shot picker once it leaves the screen.
    fn clear_menu_state(&mut self) {
        self.state.key.pending.clear();
        self.state.key.pinned = false;
        self.state.menu_pinned = false;
        self.state.menu_open = false;
        self.state.ai.pending.clear();
    }

    /// Run a picked entry's command as the key that would have run it.
    fn run_menu_command(&mut self, command: &str) {
        if self.state.mode == Mode::Ai {
            self.state.ai.command(command);
            if self.state.ai.take_leave() {
                self.state.apply_command("ai-leave");
            }
        } else {
            self.state.apply_command(command);
            self.apply_command_effects();
        }
    }

    /// Edit the pending bar prompt; return applies the name to the tab.
    fn prompt_key(&mut self, key: KeyEvent) {
        match key.code {
            KeyCode::Esc => self.bar.prompt = None,
            KeyCode::Enter => {
                let text = self
                    .bar
                    .prompt
                    .as_ref()
                    .map(|prompt| prompt.text.clone())
                    .unwrap_or_default();
                self.bar.prompt = None;
                if let Some(tab) = self.bar.tab.as_mut() {
                    if let Some(name) = tab.names.get_mut(tab.index) {
                        *name = text;
                    }
                }
            }
            KeyCode::Backspace => {
                if let Some(prompt) = self.bar.prompt.as_mut() {
                    prompt.text.pop();
                }
            }
            KeyCode::Char(c) => {
                if let Some(prompt) = self.bar.prompt.as_mut() {
                    prompt.text.push(c);
                }
            }
            _ => {}
        }
    }

    /// Apply the named command the input state just ran to the bar or float.
    fn apply_command_effects(&mut self) {
        let command = self.state.notice.clone();
        match command.as_str() {
            "bar-place-next" => {
                self.bar.next_place();
            }
            "bar-bottom" => self.bar.set_place(BarPlace::Bottom),
            "bar-top" => self.bar.set_place(BarPlace::Top),
            "bar-left" => self.bar.set_place(BarPlace::Left),
            "bar-right" => self.bar.set_place(BarPlace::Right),
            "bar-sides" => self.bar.set_place(BarPlace::Sides),
            "bar-hide" => {
                self.bar.toggle_hidden();
            }
            "bar-style" => {
                self.bar.toggle_style();
            }
            "bar-less" => {
                self.bar.less();
            }
            "bar-more" => {
                self.bar.more();
            }
            "float-toggle" => {
                self.float_open = !self.float_open;
            }
            "float-todo" => {
                self.float_open = true;
                self.float_index = 0;
                self.float_scroll = 0;
            }
            "float-journal" => {
                self.float_open = true;
                self.float_index = 1;
                self.float_scroll = 0;
            }
            "float-notes" => {
                self.float_open = true;
                self.float_index = 2;
                self.float_scroll = 0;
            }
            "float-size" => {
                self.float_preset = (self.float_preset + 1) % 4;
            }
            "float-grow" => {
                self.float_preset = (self.float_preset + 1).min(3);
            }
            "float-shrink" => {
                self.float_preset = self.float_preset.saturating_sub(1);
            }
            "open-settings" => crate::command_runner::toggle_tui_settings(),
            "open-tui-settings" => crate::command_runner::toggle_tui_settings(),
            "open-git" => crate::command_runner::request_fullscreen(&format!(
                "{} git-tui",
                crate::command_runner::self_bin().display()
            )),
            "open-ssh" => crate::command_runner::request_fullscreen(&format!(
                "{} ssh-manager",
                crate::command_runner::self_bin().display()
            )),
            // A child process cannot switch this shell, so profiles is not
            // opened as a TUI package: the picker chooses, and the plan it
            // returns is applied here, in the shell itself.
            "open-tui-profiles" => {
                self.state.notice = crate::profiles::pick_and_switch();
            }
            command if command.starts_with("open-tui-") => {
                let package = &command["open-tui-".len()..];
                if let Some((_, executable, _)) = crate::command_runner::tui_packages()
                    .into_iter()
                    .find(|(name, _, _)| *name == package)
                {
                    crate::command_runner::request_fullscreen(executable);
                }
            }
            "open-jump" => crate::command_runner::request_jump(),
            "open-website" => {
                self.state.notice = crate::command_runner::open_website();
            }
            "open-opencode" => crate::command_runner::request_fullscreen("opencode"),
            "quit" => crate::command_runner::quit_key(&mut self.quit),
            _ => {}
        }
    }

    /// Handle a mouse event: wheel scrolls the top overlay, clicks act on boxes.
    pub fn on_mouse(&mut self, event: MouseEvent) {
        if self.state.modal_open() {
            return;
        }
        let action = self.mouse.handle(event, &self.hits, &self.state);
        match action {
            MouseAction::Wheel(delta) => {
                if self.float_open {
                    self.float_scroll =
                        (self.float_scroll as isize + delta as isize).max(0) as usize;
                } else if self.state.menu_open {
                    self.state.menu_scroll =
                        (self.state.menu_scroll as isize + delta as isize).max(0) as usize;
                } else {
                    crate::bar_view::scroll_any(delta as isize);
                }
            }
            MouseAction::Focus(flat) => {
                self.state.focus = flat;
            }
            MouseAction::Box(flat, action) => self.box_action(flat, action),
            MouseAction::Mark(first, last) => self.state.mark_range(first, last),
            MouseAction::Copy(text) => {
                if !text.is_empty() {
                    let lines = text.lines().count();
                    self.state.pending_copy = Some(text);
                    self.state.notice = format!("copied {} lines", lines);
                }
            }
            MouseAction::Ignored => {
                if !matches!(event.kind, MouseEventKind::Down(MouseButton::Left)) {
                    return;
                }
                let height = self.size.1.max(1);
                if event.row < 3 || event.row >= height.saturating_sub(3) {
                    self.state.menu_open = !self.state.menu_open;
                } else if self.float_open {
                    self.float_index = (self.float_index + 1) % FLOAT_NAMES.len();
                    self.float_scroll = 0;
                }
            }
        }
    }

    fn box_action(&mut self, flat: usize, action: BoxAction) {
        self.state.focus = flat;
        match action {
            BoxAction::Close => self.state.close_box(flat),
            BoxAction::Expand => self.state.toggle_expand(),
            BoxAction::Info => self.state.toggle_info(),
            BoxAction::Edit => self.edit_box(flat),
        }
    }

    /// Open the focused box in the editor, through `runtd`.
    fn edit_box(&mut self, flat: usize) {
        let Some(pair) = self.state.pairs.get(flat / 2) else {
            return;
        };
        let current = if flat % 2 == 0 {
            &pair.command
        } else {
            &pair.output
        };
        match crate::box_actions::edit_file(flat, &current.title, &current.rows) {
            Ok(path) => {
                crate::command_runner::request_fullscreen(&format!("runtd {}", path.display()));
                self.state.notice = format!("editing {}", path.display());
            }
            Err(error) => self.state.notice = format!("edit failed: {}", error),
        }
    }

    /// A resize just records the new size; ratatui reflows on the next draw.
    pub fn on_resize(&mut self, width: u16, height: u16) {
        self.size = (width, height);
    }

    /// Bracketed paste goes into the input state.
    pub fn on_paste(&mut self, text: &str) {
        self.state.paste(text);
    }
}

fn modal_dialog(modal: &Modal) -> ModalDialog {
    let lines: Vec<&str> = modal.lines.iter().map(String::as_str).collect();
    let buttons: Vec<&str> = modal.buttons.iter().map(String::as_str).collect();
    let mut dialog = ModalDialog::new(&modal.title, &lines, &buttons);
    dialog.focus = modal.focus;
    dialog.pinned = modal.pinned;
    dialog
}

fn float_rect(area: Rect, preset: usize) -> Rect {
    let share = [40usize, 60, 80, 100][preset.min(3)];
    let columns = area.width as usize;
    let rows = area.height as usize;
    let width = columns
        .min(12)
        .max(if share == 100 {
            columns
        } else if columns < 100 {
            columns.saturating_sub(2)
        } else {
            columns * share / 100
        })
        .min(columns);
    let height = rows.min(5).max(rows * share / 100).min(rows);
    Rect {
        x: area.x + ((columns - width) / 2) as u16,
        y: area.y + ((rows - height) / 2) as u16,
        width: width as u16,
        height: height as u16,
    }
}

fn float_title(index: usize) -> String {
    let tabs = FLOAT_NAMES
        .iter()
        .enumerate()
        .map(|(at, name)| {
            if at == index {
                format!("[{}]", name)
            } else {
                String::from(*name)
            }
        })
        .collect::<Vec<String>>()
        .join(" ");
    format!("{}  tab next  esc close", tabs)
}

fn home(name: &str) -> String {
    let root = std::env::var("HOME").unwrap_or_default();
    format!("{}/{}", root, name)
}

fn read_lines(path: &str) -> Option<Vec<String>> {
    let text = std::fs::read_to_string(path).ok()?;
    let lines: Vec<String> = text.lines().map(String::from).collect();
    if lines.is_empty() { None } else { Some(lines) }
}

fn newest_in(directory: &str, suffix: &str) -> Option<String> {
    let entries = std::fs::read_dir(directory).ok()?;
    let mut best: Option<String> = None;
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        if name.ends_with(suffix) {
            let path = entry.path().to_string_lossy().to_string();
            if best
                .as_ref()
                .map(|old| path.as_str() > old.as_str())
                .unwrap_or(true)
            {
                best = Some(path);
            }
        }
    }
    best
}

fn float_lines(index: usize) -> Vec<String> {
    match index {
        0 => read_lines(&home("console/screen/todo.run")).unwrap_or_else(|| {
            vec![
                String::from("to-do"),
                String::from("nothing saved yet"),
                String::from("write it to ~/console/screen/todo.run"),
            ]
        }),
        1 => newest_in(&home("journal"), ".run")
            .and_then(|path| read_lines(&path))
            .unwrap_or_else(|| vec![String::from("journal"), String::from("no entry for today")]),
        2 => read_lines(&home("notes.run"))
            .unwrap_or_else(|| vec![String::from("notes"), String::from("nothing saved yet")]),
        3 => vec![
            String::from("keys"),
            String::from("F  float    1-5  float tab"),
            String::from("B  bar      V  bar place"),
            String::from("- +  bar level     C  bar style"),
            String::from("P  pin menu    N  notifications"),
            String::from("?  dialog      Tab  focus next box"),
        ],
        _ => vec![
            String::from("settings"),
            format!("bar place   {}", BarPlace::Bottom.name()),
            format!("bar items   {}", crate::bar_model::BAR_ORDER.len()),
            format!(
                "style dir   {}",
                crate::theme::dir()
                    .map(|path| path.display().to_string())
                    .unwrap_or_else(|| String::from("not found"))
            ),
        ],
    }
}
