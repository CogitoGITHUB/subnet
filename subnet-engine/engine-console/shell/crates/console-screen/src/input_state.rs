use crate::box_frame::BoxFrame;
use crate::command_runner::{start_line, RunningJob};
use crate::history_view::{filter_rows, load_database_rows, unique_commands, HistoryRow};
use crate::pair_screen::{sample_pairs, CommandPair};
use crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Visual,
    Insert,
    Search,
    Ai,
}

/// The layer and pending chord the key router is in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeyState {
    pub layer: String,
    pub pending: Vec<String>,
    pub pinned: bool,
}

impl Default for KeyState {
    fn default() -> Self {
        Self::new()
    }
}

impl KeyState {
    pub fn new() -> Self {
        Self {
            layer: String::from("visual"),
            pending: Vec::new(),
            pinned: false,
        }
    }

    /// What the bar shows while a chord is pending.
    pub fn pending_text(&self) -> String {
        if self.pending.is_empty() {
            String::new()
        } else {
            format!(
                "waiting after {}",
                self.pending
                    .iter()
                    .map(|key| crate::keymap::kname(key))
                    .collect::<Vec<String>>()
                    .join(" ")
            )
        }
    }

    pub fn pinned_flag(&self) -> &'static str {
        if self.pinned {
            "1"
        } else {
            "0"
        }
    }
}

/// A modal dialog layer: it takes every key until it closes.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Modal {
    pub title: String,
    pub lines: Vec<String>,
    pub buttons: Vec<String>,
    pub focus: usize,
    pub pinned: bool,
}

impl Modal {
    pub fn new(title: &str, lines: &[&str], buttons: &[&str]) -> Self {
        Self {
            title: String::from(title),
            lines: lines.iter().map(|line| String::from(*line)).collect(),
            buttons: buttons.iter().map(|button| String::from(*button)).collect(),
            focus: 0,
            pinned: false,
        }
    }

    pub fn pinned(mut self, pinned: bool) -> Self {
        self.pinned = pinned;
        self
    }
}

/// What a key did to a pending chord.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Chord {
    /// The key extends the chord; wait for more.
    Continue,
    /// The chord completed and runs this command.
    Command(String),
    /// The key is not part of the chord; the pending keys are dropped.
    None,
}

pub struct InputState {
    pub mode: Mode,
    pub key: KeyState,
    pub modal: Option<Modal>,
    pub menu_pinned: bool,
    pub menu_open: bool,
    pub menu_scroll: usize,
    pub text: String,
    pub history: Vec<String>,
    pub cursor: Option<usize>,
    pub pairs: Vec<CommandPair>,
    pub quit: bool,
    pub run_commands: bool,
    pub focus: usize,
    pub marked: Vec<usize>,
    pub search_rows: Vec<HistoryRow>,
    pub search_matches: Vec<(usize, Vec<usize>)>,
    pub search_index: usize,
    pub search_from: Mode,
    pub search_saved: String,
    pub pending_copy: Option<String>,
    pub notice: String,
    pub notice_age: u32,
    pub job: Option<RunningJob>,
    pub tick: usize,
    pub block_until_job_done: bool,
    pub expanded: Vec<usize>,
    pub infos: Vec<Option<crate::pair_screen::PairInfo>>,
    pub info_open: Vec<usize>,
    pub comp_open: bool,
    pub comp_items: Vec<String>,
    pub comp_index: usize,
    pub ai: crate::ai::AiState,
}

impl Default for InputState {
    fn default() -> Self {
        Self::new()
    }
}

impl InputState {
    pub fn new() -> Self {
        let history = ["ls shell", "cargo build -j 4", "echo hello"]
            .iter()
            .map(|line| String::from(*line))
            .collect();
        Self {
            infos: Vec::new(),
            info_open: Vec::new(),
            comp_open: false,
            comp_items: Vec::new(),
            comp_index: 0,
            mode: Mode::Visual,
            key: KeyState::new(),
            modal: None,
            menu_pinned: false,
            menu_open: false,
            menu_scroll: 0,
            text: String::new(),
            history,
            cursor: None,
            pairs: sample_pairs(),
            quit: false,
            run_commands: false,
            focus: 5,
            marked: Vec::new(),
            search_rows: Vec::new(),
            search_matches: Vec::new(),
            search_index: 0,
            search_from: Mode::Visual,
            search_saved: String::new(),
            pending_copy: None,
            notice: String::new(),
            notice_age: 0,
            job: None,
            tick: 0,
            block_until_job_done: false,
            expanded: Vec::new(),
            ai: crate::ai::AiState::new(),
        }
    }

    pub fn new_running() -> Self {
        let mut state = Self::new();
        state.pairs.clear();
        state.focus = 0;
        state.history.clear();
        state.run_commands = true;
        state
    }

    /// The layer the key router is in; the input mode is the base layer.
    pub fn layer_name(&self) -> &str {
        let base = match self.mode {
            Mode::Visual => "visual",
            Mode::Insert => "write",
            Mode::Search => "find",
            Mode::Ai => "ai",
        };
        match self.key.layer.as_str() {
            "" | "visual" | "write" | "find" | "ai" => base,
            other => other,
        }
    }

    /// True when the keys menu has something to show.
    pub fn menu_shown(&self) -> bool {
        self.mode == Mode::Visual
            && (!self.key.pending.is_empty() || self.menu_pinned || self.key.pinned)
    }

    /// Run the effect of a named command, as far as the screen knows it.
    pub fn apply_command(&mut self, command: &str) {
        self.notice = String::from(command);
        match command {
            "write-mode" => {
                self.mode = Mode::Insert;
                self.key.layer = String::from("write");
            }
            "visual-mode" | "menu-or-visual" => {
                self.mode = Mode::Visual;
                self.key.layer = String::from("visual");
            }
            "find-mode" => {
                self.mode = Mode::Search;
                self.key.layer = String::from("find");
            }
            "ai-mode" => {
                self.mode = Mode::Ai;
                self.key.layer = String::from("ai");
                self.ai.open();
            }
            "ai-leave" => {
                if let Some(path) = self.ai.save_transcript() {
                    self.notice = format!("AI transcript saved to {}", path.display());
                }
                self.mode = Mode::Visual;
                self.key.layer = String::from("visual");
            }
            _ => {
                if let Some(name) = command.strip_suffix("-layer") {
                    self.key.layer = String::from(name);
                } else if let Some(name) = command.strip_suffix("-mode") {
                    self.key.layer = String::from(name);
                }
            }
        }
    }

    fn dispatch_tui_command(&mut self, command: &str) -> bool {
        if command == "open-tui-settings" {
            crate::command_runner::toggle_tui_settings();
            return true;
        }
        let Some(package) = command.strip_prefix("open-tui-") else {
            return false;
        };
        if let Err(error) = crate::command_runner::request_tui_package(package) {
            self.notice = error;
        }
        true
    }

    /// Feed one key name to the pending chord.
    pub fn route_chord(&mut self, name: &str) -> Chord {
        let layer = String::from(self.layer_name());
        let mut pending = self.key.pending.clone();
        pending.push(String::from(name));
        let map = crate::keymap::shared();
        if let Some(binding) = map.binding_of(&layer, &pending) {
            self.key.pending.clear();
            return Chord::Command(binding.command.clone());
        }
        if map.prefix_of(&layer, &pending) {
            self.key.pending = pending;
            return Chord::Continue;
        }
        self.key.pending.clear();
        Chord::None
    }

    pub fn pin_toggle(&mut self) {
        self.key.pinned = !self.key.pinned;
    }

    pub fn open_modal(&mut self, modal: Modal) {
        self.modal = Some(modal);
    }

    pub fn close_modal(&mut self) {
        self.modal = None;
    }

    pub fn modal_open(&self) -> bool {
        self.modal.is_some()
    }

    fn modal_key(&mut self, key: &KeyEvent) {
        let (mut focus, count) = match self.modal.as_ref() {
            Some(modal) => (modal.focus, modal.buttons.len()),
            None => return,
        };
        match key.code {
            KeyCode::Tab | KeyCode::Right | KeyCode::Char('t') | KeyCode::Char('h') => {
                focus = if count == 0 { 0 } else { (focus + 1) % count };
            }
            KeyCode::BackTab | KeyCode::Left => {
                focus = if count == 0 {
                    0
                } else {
                    (focus + count - 1) % count
                };
            }
            KeyCode::Esc | KeyCode::Char('n') => {
                self.modal = None;
                return;
            }
            KeyCode::Enter | KeyCode::Char(' ') => {
                self.modal = None;
                if focus == 0 {
                    self.quit = true;
                }
                return;
            }
            KeyCode::Char('p') => {
                if let Some(modal) = self.modal.as_mut() {
                    modal.pinned = !modal.pinned;
                }
                return;
            }
            _ => return,
        }
        if let Some(modal) = self.modal.as_mut() {
            modal.focus = focus;
        }
    }

    fn rows_of_box(&self, flat: usize) -> Option<Vec<String>> {
        let pair = self.pairs.get(flat / 2)?;
        if flat % 2 == 0 {
            Some(pair.command.rows.clone())
        } else {
            Some(pair.output.rows.clone())
        }
    }

    fn copy_boxes(&mut self, key: &str) {
        let text = match key {
            "c" => self.rows_of_box_c(self.focus).map(|rows| rows.join("\n")),
            "D" => {
                let first = self.focus - self.focus % 2;
                let mut rows = self.rows_of_box(first).unwrap_or_default();
                rows.extend(self.rows_of_box(first + 1).unwrap_or_default());
                Some(rows.join("\n"))
            }
            _ => {
                let mut order = self.marked.clone();
                order.sort();
                let parts: Vec<String> = order
                    .iter()
                    .filter_map(|flat| self.rows_of_box(*flat))
                    .map(|rows| rows.join("\n"))
                    .collect();
                if parts.is_empty() {
                    None
                } else {
                    Some(parts.join("\n\n"))
                }
            }
        };
        match text {
            Some(text) => {
                self.notice = self.copy_notice(text.lines().count(), self.copy_running(key));
                self.pending_copy = Some(text);
            }
            None => self.notice = String::from("nothing to copy"),
        }
    }

    fn copy_last(&mut self, with_command: bool) {
        let Some(last) = self.pairs.len().checked_sub(1) else {
            self.notice = String::from("nothing to copy");
            return;
        };
        let mut rows: Vec<String> = Vec::new();
        if with_command {
            rows.extend(self.rows_of_box(last * 2).unwrap_or_default());
        }
        rows.extend(self.rows_of_box(last * 2 + 1).unwrap_or_default());
        let text = rows.join("\n");
        self.notice = self.copy_notice(text.lines().count(), self.job.is_some());
        self.pending_copy = Some(text);
    }

    pub fn toggle_info(&mut self) {
        let index = self.focus / 2;
        if let Some(at) = self.info_open.iter().position(|m| *m == index) {
            self.info_open.remove(at);
        } else {
            self.info_open.push(index);
        }
    }

    fn rows_of_box_c(&self, flat: usize) -> Option<Vec<String>> {
        let mut rows = self.rows_of_box(flat)?;
        if flat % 2 == 1 && self.info_open.contains(&(flat / 2)) {
            rows.extend(self.info_rows(flat / 2));
        }
        Some(rows)
    }

    pub fn info_rows(&self, index: usize) -> Vec<String> {
        let Some(Some(info)) = self.infos.get(index) else {
            return vec![String::from("no info")];
        };
        let count = self
            .pairs
            .get(index)
            .map(|pair| pair.output.rows.len())
            .unwrap_or(0);
        crate::box_stats::info_lines(info, count)
    }

    pub fn toggle_expand(&mut self) {
        if let Some(position) = self.expanded.iter().position(|mark| *mark == self.focus) {
            self.expanded.remove(position);
        } else {
            self.expanded.push(self.focus);
        }
    }

    fn toggle_mark(&mut self) {
        if let Some(position) = self.marked.iter().position(|mark| *mark == self.focus) {
            self.marked.remove(position);
        } else {
            self.marked.push(self.focus);
        }
    }

    /// Close the pair that holds box `flat`.
    pub fn close_box(&mut self, flat: usize) {
        let index = flat / 2;
        if index >= self.pairs.len() {
            return;
        }
        if self.job.is_some() && index + 1 == self.pairs.len() {
            self.notice = String::from("command still running");
            return;
        }
        self.pairs.remove(index);
        if index < self.infos.len() {
            self.infos.remove(index);
        }
        self.marked.clear();
        self.expanded.clear();
        self.info_open.clear();
        let total = self.pairs.len() * 2;
        self.focus = self.focus.min(total.saturating_sub(1));
        crate::bar_view::scroll_box(-1000000);
        self.notice = format!("closed command {}", index + 1);
    }

    /// Mark every box from `first` to `last`, replacing an older drag.
    pub fn mark_range(&mut self, first: usize, last: usize) {
        self.marked.clear();
        let total = self.pairs.len() * 2;
        for flat in first..=last {
            if flat < total {
                self.marked.push(flat);
            }
        }
        self.focus = last.min(total.saturating_sub(1));
    }

    /// The text of one box, for copying.
    pub fn box_text(&self, flat: usize) -> Option<String> {
        self.rows_of_box(flat).map(|rows| rows.join("\n"))
    }

    fn move_in_boxes(&mut self, key: &str) {
        if self.expanded.contains(&self.focus) {
            match key {
                "n" => {
                    crate::bar_view::scroll_box(-1000000);
                    return;
                }
                "s" => {
                    crate::bar_view::scroll_box(1000000);
                    return;
                }
                "t" => {
                    crate::bar_view::scroll_box(-3);
                    return;
                }
                "h" => {
                    crate::bar_view::scroll_box(3);
                    return;
                }
                _ => {}
            }
        }
        let total = self.pairs.len() * 2;
        match key {
            "t" => {
                if self.focus >= 1 {
                    self.focus -= 1;
                }
            }
            "h" => {
                if self.focus + 1 < total {
                    self.focus += 1;
                }
            }
            "n" => self.focus -= self.focus % 2,
            "d" => {
                if total > 0 {
                    self.focus = (self.focus - self.focus % 2 + 1).min(total - 1);
                }
            }
            "s" => self.toggle_mark(),
            "e" => self.toggle_expand(),
            "c" | "D" | "a" => self.copy_boxes(key),
            _ => {}
        }
    }

    fn load_search_rows(&self) -> Vec<HistoryRow> {
        let mut rows: Vec<HistoryRow> = self
            .history
            .iter()
            .rev()
            .map(|line| HistoryRow {
                command: line.clone(),
                exit: None,
                when_ms: None,
                dir: String::new(),
            })
            .collect();
        if self.run_commands {
            rows.extend(load_database_rows(3000));
        }
        unique_commands(rows)
    }

    fn refilter(&mut self) {
        self.search_matches = filter_rows(&self.search_rows, &self.text);
        self.search_index = 0;
    }

    fn open_search(&mut self) {
        self.search_from = self.mode;
        self.search_saved = std::mem::take(&mut self.text);
        self.search_rows = self.load_search_rows();
        self.mode = Mode::Search;
        self.refilter();
    }

    fn close_search(&mut self) {
        self.text = std::mem::take(&mut self.search_saved);
        self.mode = self.search_from;
    }

    fn use_search_choice(&mut self) {
        let chosen = self
            .search_matches
            .get(self.search_index)
            .map(|(row, _)| self.search_rows[*row].command.clone());
        match chosen {
            Some(command) => {
                self.text = command;
                self.search_saved.clear();
                self.mode = Mode::Insert;
            }
            None => self.close_search(),
        }
    }

    fn show_older(&mut self) {
        if self.history.is_empty() {
            return;
        }
        let next = match self.cursor {
            None => self.history.len() - 1,
            Some(0) => 0,
            Some(index) => index - 1,
        };
        self.cursor = Some(next);
        self.text = self.history[next].clone();
    }

    fn show_newer(&mut self) {
        let Some(index) = self.cursor else {
            return;
        };
        if index + 1 < self.history.len() {
            self.cursor = Some(index + 1);
            self.text = self.history[index + 1].clone();
        } else {
            self.cursor = None;
            self.text.clear();
        }
    }

    fn start_job(&mut self, line: &str) -> Vec<String> {
        if let Some(message) = crate::command_runner::try_theme(line) {
            return vec![message];
        }
        if let Some(message) = crate::command_runner::try_cd(line) {
            return vec![message];
        }
        match start_line(line) {
            Ok(job) => {
                self.job = Some(job);
                Vec::new()
            }
            Err(message) => vec![message],
        }
    }

    pub fn run_alt(&mut self, terminal: &mut ratatui::DefaultTerminal) {
        let alt = self
            .job
            .as_ref()
            .map(|j| j.wants_terminal())
            .unwrap_or(false);
        if !alt {
            return;
        }
        let Some(mut job) = self.job.take() else {
            return;
        };
        let _ = crossterm::execute!(std::io::stdout(), crossterm::event::DisableBracketedPaste);
        let early = job.poll();
        if let Some(Some(info)) = self.infos.last_mut() {
            if let Some(stats) = crate::box_stats::read(job.pid()) {
                info.stats = Some(stats);
            }
        }
        if let Some(pair) = self.pairs.last_mut() {
            pair.output.rows.extend(early);
        }
        ratatui::restore();
        let code = crate::command_runner::run_passthrough(&mut job);
        *terminal = ratatui::init();
        let _ = terminal.clear();
        let _ = crossterm::execute!(std::io::stdout(), crossterm::event::EnableBracketedPaste);
        if let Some(Some(info)) = self.infos.last_mut() {
            info.duration = Some(info.started.elapsed());
            info.exit = Some(Some(code));
        }
        if let Some(pair) = self.pairs.last_mut() {
            if code != 0 {
                pair.output.rows.push(format!("exit {}", code));
            }
            if pair.output.rows.is_empty() {
                pair.output.rows.push(String::new());
            }
        }
    }

    pub fn poll_job(&mut self) {
        let Some(job) = self.job.as_mut() else {
            return;
        };
        let pid = job.pid();
        let new_rows = job.poll();
        let finished = job.exit;
        if let Some(Some(info)) = self.infos.last_mut() {
            if let Some(stats) = crate::box_stats::read(pid) {
                info.stats = Some(stats);
            }
        }
        let Some(pair) = self.pairs.last_mut() else {
            return;
        };
        let limit = crate::command_runner::MAX_ROWS;
        for row in new_rows {
            let count = pair.output.rows.len();
            if count == limit {
                pair.output.rows.push(String::from("... output cut"));
            } else if count < limit {
                pair.output.rows.push(row);
            }
        }
        if let Some(code) = finished {
            if let Some(Some(info)) = self.infos.last_mut() {
                info.duration = Some(info.started.elapsed());
                info.exit = Some(code);
            }
            match code {
                Some(0) => {}
                Some(number) => pair.output.rows.push(format!("exit {}", number)),
                None => pair.output.rows.push(String::from("stopped")),
            }
            if pair.output.rows.is_empty() {
                pair.output.rows.push(String::new());
            }
            self.job = None;
        }
    }

    fn stop_job(&mut self) {
        if let Some(job) = self.job.as_mut() {
            job.stop();
        }
    }

    pub fn wait_for_job(&mut self) {
        for _ in 0..500 {
            if self.job.is_none() {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
            self.poll_job();
        }
    }

    pub fn paste(&mut self, text: &str) {
        let cleaned = text.replace("\r\n", "\n").replace("\r", "\n");
        if self.mode == Mode::Ai {
            self.ai.prompt.push_str(cleaned.trim_end_matches('\n'));
            return;
        }
        if self.mode == Mode::Search {
            self.text.push_str(&cleaned.replace("\n", " "));
            self.refilter();
            return;
        }
        self.mode = Mode::Insert;
        self.text.push_str(cleaned.trim_end_matches("\n"));
        self.cursor = None;
        if self.text.chars().count() > 400 || self.text.lines().count() > 6 {
            crate::bar_view::open_full_input();
        }
    }

    fn keep_line(&mut self) {
        if self.job.is_some() {
            return;
        }
        if self.text.is_empty() {
            return;
        }
        let number = self.pairs.len() + 1;
        let line = std::mem::take(&mut self.text);
        let started = std::time::Instant::now();
        let cwd = std::env::current_dir()
            .map(|path| path.display().to_string())
            .unwrap_or_default();
        let output_rows = if self.run_commands {
            self.start_job(&line)
        } else {
            vec![String::from("not run yet")]
        };
        while self.infos.len() < self.pairs.len() {
            self.infos.push(None);
        }
        let running = self.job.is_some();
        let finished_ok = !running && self.run_commands;
        let pid = self.job.as_ref().map(|job| job.pid());
        self.infos.push(Some(crate::pair_screen::PairInfo {
            started,
            duration: if running {
                None
            } else {
                Some(std::time::Duration::ZERO)
            },
            exit: if finished_ok { Some(Some(0)) } else { None },
            cwd,
            by: std::env::var("CONSOLE_ACTOR").unwrap_or_else(|_| String::from("user")),
            pid,
            stats: pid.and_then(crate::box_stats::read),
        }));
        self.pairs.push(CommandPair {
            command: BoxFrame {
                title: format!("command {}", number),
                rows: line.lines().map(String::from).collect(),
            },
            output: BoxFrame {
                title: format!("output {}", number),
                rows: output_rows,
            },
        });
        self.history.push(line);
        self.focus = self.pairs.len() * 2 - 1;
        if self.block_until_job_done {
            self.wait_for_job();
        }
        self.cursor = None;
    }

    pub fn press(&mut self, key: KeyEvent) {
        if key.kind != KeyEventKind::Press {
            return;
        }
        self.notice.clear();
        if self.modal.is_some() {
            self.modal_key(&key);
            return;
        }
        if self.mode == Mode::Ai {
            let handled = self.ai.key(&key);
            if self.ai.take_leave() {
                self.apply_command("ai-leave");
                return;
            }
            if handled {
                return;
            }
            if let Some(name) = crate::ai::key_name(&key)
                && let Some(binding) = crate::keymap::shared().binding_of("ai", &[name])
                && binding.command == "ai-leave"
            {
                self.apply_command("ai-leave");
            }
            return;
        }
        if key.modifiers.contains(KeyModifiers::CONTROL) {
            if let KeyCode::Char(c) = key.code {
                if (c.to_string() == "c" || c.to_string() == "d") && self.job.is_some() {
                    self.stop_job();
                    return;
                }
                if c.to_string() == "c" || c.to_string() == "d" {
                    self.quit = true;
                }
                if c.to_string() == "r" && self.mode != Mode::Search {
                    self.open_search();
                }
            }
            return;
        }

        if self.job.is_some() {
            let mut stop = false;
            let mut bytes: Vec<u8> = Vec::new();
            if let Some(job) = self.job.as_mut() {
                let is_space = matches!(key.code, KeyCode::Char(c) if c == char::from(32u8));
                stop = false;
                job.last_space = is_space && !stop;
                match key.code {
                    KeyCode::Char(c) => bytes = c.to_string().into_bytes(),
                    KeyCode::Enter => bytes.push(10),
                    KeyCode::Backspace => bytes.push(127),
                    KeyCode::Tab => bytes.push(9),
                    KeyCode::Esc => bytes.push(27),
                    _ => {}
                }
            }
            if stop {
                self.stop_job();
            } else if let Some(job) = self.job.as_mut() {
                let _ = &bytes;
            }
            return;
        }
        match self.mode {
            Mode::Visual => {
                if !crate::splash_bar::overlay_open() {
                    match key.code {
                        KeyCode::Down => crate::bar_view::scroll_box(3),
                        KeyCode::Up => crate::bar_view::scroll_box(-3),
                        KeyCode::PageDown => crate::bar_view::scroll_box(12),
                        KeyCode::PageUp => crate::bar_view::scroll_box(-12),
                        _ => {}
                    }
                }
                if crate::splash_bar::overlay_open() {
                    match key.code {
                        KeyCode::Down => crate::splash_bar::scroll(3),
                        KeyCode::Up => crate::splash_bar::scroll(-3),
                        KeyCode::PageDown => crate::splash_bar::scroll(12),
                        KeyCode::PageUp => crate::splash_bar::scroll(-12),
                        _ => {}
                    }
                }
                if let KeyCode::Char(c) = key.code {
                    let name = if key.modifiers.contains(KeyModifiers::ALT) {
                        format!("alt-{}", c)
                    } else {
                        c.to_string()
                    };
                    if self.key.pending.is_empty() && name.starts_with("alt-") {
                        match self.route_chord(&name) {
                            Chord::Continue => return,
                            Chord::Command(command) => {
                                if !self.dispatch_tui_command(&command) {
                                    self.apply_command(&command);
                                }
                                return;
                            }
                            Chord::None => {}
                        }
                    }
                    if !self.key.pending.is_empty() {
                        if name == " "
                            && self.key.pending.len() == 1
                            && self.key.pending[0] == "space"
                        {
                            self.key.pinned = !self.key.pinned;
                            self.key.pending.clear();
                        } else {
                            match self.route_chord(&name) {
                                Chord::Continue => return,
                                Chord::Command(command) => {
                                    if !self.dispatch_tui_command(&command) {
                                        self.apply_command(&command);
                                    }
                                    return;
                                }
                                Chord::None => {}
                            }
                        }
                    }
                    match name.as_str() {
                        "e" => self.toggle_expand(),
                        "u" => {
                            self.dispatch_tui_command("open-tui-settings");
                        }
                        "v" => {
                            self.dispatch_tui_command("open-tui-git-tui");
                        }
                        "r" => {
                            self.dispatch_tui_command("open-tui-ssh-manager");
                        }
                        "p" => {
                            self.dispatch_tui_command("open-tui-rmp");
                        }
                        "t" | "h" | "n" | "d" | "s" | "c" | "D" => {
                            self.move_in_boxes(c.to_string().as_str())
                        }
                        "a" => self.apply_command("ai-mode"),
                        "o" => crate::command_runner::request_fullscreen("opencode"),
                        "i" => {
                            self.menu_open = false;
                            self.mode = Mode::Insert;
                            self.key.layer = String::from("write");
                        }
                        "x" => {
                            self.text.clear();
                            self.cursor = None;
                            self.notice = String::from("input cleared");
                        }
                        "o" => self.toggle_info(),
                        "l" => {
                            let n = self.pairs.len();
                            if n > 1 {
                                self.pairs.drain(0..n - 1);
                            } else {
                                self.pairs.clear();
                            }
                            let m = self.infos.len();
                            if m > 1 {
                                self.infos.drain(0..m - 1);
                            } else {
                                self.infos.clear();
                            }
                            self.marked.clear();
                            self.expanded.clear();
                            self.info_open.clear();
                            self.focus = (self.pairs.len() * 2).saturating_sub(1);
                            crate::bar_view::scroll_box(-1000000);
                            self.notice = String::from("history cleared");
                        }
                        "j" => crate::splash_bar::toggle_git(),
                        "k" => crate::splash_bar::toggle_home(),
                        "b" => crate::bar_view::scroll_any(-8),
                        "g" => {
                            let saved = std::mem::take(&mut self.text);
                            self.text = String::from("git gg");
                            self.keep_line();
                            self.text = saved;
                        }
                        "y" => self.copy_last(false),
                        "Y" => self.copy_last(true),
                        "/" => {
                            self.open_search();
                            self.key.layer = String::from("find");
                        }
                        " " => {
                            self.menu_open = !self.menu_open;
                            self.key.pending.clear();
                            if self.menu_open {
                                self.key.pending.push(String::from("space"));
                            }
                        }
                        "?" => self.open_modal(Modal::new(
                            "keys",
                            &[
                                "u settings · v git · r ssh",
                                "p rmp · SPC menu",
                                "i insert · / find · q quit",
                            ],
                            &["Close"],
                        )),
                        "f" => crate::bar_view::toggle_full_input(),
                        "m" => {
                            self.notice = crate::command_runner::dev_mode_toggle();
                        }
                        "M" => {
                            self.notice = crate::command_runner::dev_build_all();
                        }
                        "z" => crate::command_runner::request_jump(),
                        "Z" => {
                            self.notice = crate::command_runner::add_current_dir();
                        }
                        "w" => {
                            self.notice = crate::command_runner::open_website();
                        }
                        "q" => crate::command_runner::quit_key(&mut self.quit),
                        _ => {}
                    }
                }
            }
            Mode::Search => match key.code {
                KeyCode::Char(c)
                    if c == char::from(32u8) && self.text.ends_with(char::from(32u8)) =>
                {
                    self.text.pop();
                    self.close_search();
                }
                KeyCode::Esc => self.close_search(),
                KeyCode::Enter => self.use_search_choice(),
                KeyCode::Up => {
                    if self.search_index + 1 < self.search_matches.len() {
                        self.search_index += 1;
                    }
                }
                KeyCode::Down => {
                    if self.search_index > 0 {
                        self.search_index -= 1;
                    }
                }
                KeyCode::Backspace => {
                    self.text.pop();
                    self.refilter();
                }
                KeyCode::Char(c) => {
                    self.text.push(c);
                    self.refilter();
                }
                _ => {}
            },
            Mode::Insert => match key.code {
                KeyCode::Char(c)
                    if c == char::from(32u8) && self.text.ends_with(char::from(32u8)) =>
                {
                    self.text.pop();
                    self.mode = Mode::Visual;
                }
                KeyCode::Esc if self.comp_open => self.comp_close(),
                KeyCode::Esc => self.mode = Mode::Visual,
                KeyCode::Enter if self.comp_open => self.comp_apply(),
                KeyCode::Enter => {
                    crate::bar_view::close_full_input();
                    self.keep_line();
                    self.mode = Mode::Visual;
                }
                KeyCode::Up if self.comp_open => self.comp_move(false),
                KeyCode::Up => self.show_older(),
                KeyCode::Down if self.comp_open => self.comp_move(true),
                KeyCode::Down => self.show_newer(),
                KeyCode::Backspace => {
                    self.text.pop();
                    self.cursor = None;
                    if self.comp_open {
                        self.comp_refresh();
                    }
                }
                KeyCode::Tab if self.comp_open => self.comp_move(true),
                KeyCode::Tab => self.complete(),
                KeyCode::BackTab if self.comp_open => self.comp_move(false),
                KeyCode::Char(c) => {
                    self.text.push(c);
                    self.cursor = None;
                    if self.comp_open {
                        self.comp_refresh();
                    }
                }
                _ => {}
            },
            // Handled before the mode dispatch, above.
            Mode::Ai => {}
        }
    }
}

impl InputState {
    /// Tab in insert mode: complete the last word. One match fills it
    /// in; several open the completion box under the input, extended to
    /// their common prefix first.
    fn complete(&mut self) {
        let candidates = crate::completion::candidates(&self.text);
        if candidates.is_empty() {
            self.notice = String::from("no completion");
            return;
        }
        self.comp_index = 0;
        if candidates.len() == 1 {
            self.comp_items = candidates;
            self.comp_apply();
            return;
        }
        let word = crate::completion::token(&self.text).len();
        let common = crate::completion::common_prefix(&candidates);
        if common.len() > word {
            let keep = self.text.len() - word;
            self.text.truncate(keep);
            self.text.push_str(&common);
        }
        self.comp_items = candidates;
        self.comp_open = true;
        self.cursor = None;
    }

    fn comp_close(&mut self) {
        self.comp_open = false;
        self.comp_items.clear();
        self.comp_index = 0;
    }

    fn comp_move(&mut self, next: bool) {
        let len = self.comp_items.len();
        if len == 0 {
            return;
        }
        self.comp_index = if next {
            (self.comp_index + 1) % len
        } else {
            (self.comp_index + len - 1) % len
        };
    }

    fn comp_apply(&mut self) {
        let Some(item) = self.comp_items.get(self.comp_index).cloned() else {
            self.comp_close();
            return;
        };
        let keep = self.text.len() - crate::completion::token(&self.text).len();
        self.text.truncate(keep);
        self.text.push_str(&item);
        if !item.ends_with('/') && !crate::completion::is_dir(&item) {
            self.text.push(' ');
        }
        self.cursor = None;
        self.comp_close();
    }

    /// Typing with the box open re-lists candidates for the new word.
    fn comp_refresh(&mut self) {
        let candidates = crate::completion::candidates(&self.text);
        if candidates.is_empty() {
            self.comp_close();
        } else {
            self.comp_items = candidates;
            self.comp_index = 0;
            self.comp_open = true;
        }
    }
}

impl InputState {
    pub fn flashing(&self) -> bool {
        self.notice.starts_with("copied")
            || self.notice == "nothing to copy"
            || self.notice == RUNNING_NOTICE
    }

    pub fn age_notice(&mut self) {
        if !self.flashing() {
            self.notice_age = 0;
            return;
        }
        self.notice_age += 1;
        if self.notice_age > 20 {
            self.notice.clear();
            self.notice_age = 0;
        }
    }
}

pub const RUNNING_NOTICE: &str = "❗ RUNNING COMMAND ❗";

impl InputState {
    pub fn pair_running(&self, pair: usize) -> bool {
        self.job.is_some() && pair + 1 == self.pairs.len()
    }

    fn copy_running(&self, key: &str) -> bool {
        match key {
            "c" | "D" => self.pair_running(self.focus / 2),
            _ => self.marked.iter().any(|flat| self.pair_running(*flat / 2)),
        }
    }

    fn copy_notice(&self, lines: usize, running: bool) -> String {
        if running {
            String::from(RUNNING_NOTICE)
        } else {
            format!("copied {} lines", lines)
        }
    }
}

impl InputState {
    pub fn is_running(&self) -> bool {
        self.job.is_some()
    }
}

impl InputState {
    pub fn run_state(&self) -> u8 {
        if self.job.is_none() {
            return 0;
        }
        let bad = self.pairs.last().map(|p| {
            p.output
                .rows
                .iter()
                .any(|r| r.starts_with("Error:") || r.starts_with("exit "))
        });
        if bad.unwrap_or(false) {
            2
        } else {
            1
        }
    }
}
