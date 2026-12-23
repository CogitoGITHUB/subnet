use crate::clipboard_copy::copy_to_clipboard;
use crate::input_state::InputState;
use crate::screen_draw::draw_screen;
use crossterm::event::{
    self, DisableBracketedPaste, EnableBracketedPaste, Event, KeyCode, KeyEvent, KeyModifiers,
};
use crossterm::execute;
use ratatui::Terminal;
use ratatui::backend::TestBackend;
use std::io::stdout;
use std::time::Duration;

fn press_code(state: &mut InputState, code: KeyCode) {
    state.press(KeyEvent::new(code, KeyModifiers::NONE));
}

fn press_text(state: &mut InputState, text: &str) {
    for c in text.chars() {
        press_code(state, KeyCode::Char(c));
    }
}

fn scripted_state() -> InputState {
    let mut state = InputState::new();
    press_text(&mut state, "ttt");
    press_text(&mut state, "i");
    press_text(&mut state, " -a");
    press_code(&mut state, KeyCode::Enter);
    press_code(&mut state, KeyCode::Esc);
    press_text(&mut state, "t");
    press_text(&mut state, "ts");
    state
}

fn print_headless_screen(width: u16, height: u16) {
    let mut terminal = Terminal::new(TestBackend::new(width, height)).expect("test terminal");
    let state = scripted_state();
    terminal
        .draw(|frame| draw_screen(frame, &state))
        .expect("draw");
    let buffer = terminal.backend().buffer();
    for y in 0..height {
        let mut line = String::new();
        for x in 0..width {
            match buffer.cell((x, y)) {
                Some(cell) => line.push_str(cell.symbol()),
                None => line.push_str(" "),
            }
        }
        println!("{}", line.trim_end());
    }
}

fn run_screen() {
    if crate::command_runner::enter_multiplexer() {
        return;
    }
    let mut terminal = ratatui::init();
    // Some terminals never answer the cursor-position query clear() uses;
    // that is not a reason to abort the session.
    let _ = terminal.clear();
    let _ = execute!(
        stdout(),
        EnableBracketedPaste,
        crossterm::event::EnableMouseCapture
    );
    let mut app = crate::app::App::new();
    loop {
        crate::notify::take_notice(&mut app.state.notice, &mut app.state.notice_age);
        terminal.draw(|frame| app.draw(frame)).expect("draw");
        let incoming = if event::poll(Duration::from_millis(50)).unwrap_or(false) {
            event::read().ok()
        } else {
            None
        };
        app.state.poll_job();
        app.state.ai.poll();
        crate::command_runner::report_run_state(app.state.run_state());
        app.state.run_alt(&mut terminal);
        app.state.tick += 1;
        app.state.age_notice();
        match incoming {
            Some(Event::Paste(text)) => app.on_paste(&text),
            Some(Event::Key(key)) => app.on_key(key),
            Some(Event::Mouse(mouse)) => app.on_mouse(mouse),
            Some(Event::Resize(width, height)) => app.on_resize(width, height),
            _ => {}
        }
        if let Some(line) = crate::command_runner::take_fullscreen() {
            let _ = execute!(
                stdout(),
                DisableBracketedPaste,
                crossterm::event::DisableMouseCapture
            );
            ratatui::restore();
            let code = crate::command_runner::run_fullscreen(&line);
            terminal = ratatui::init();
            let _ = execute!(
                stdout(),
                EnableBracketedPaste,
                crossterm::event::EnableMouseCapture
            );
            if let Some(last) = app.state.pairs.last_mut() {
                if code != 0 {
                    last.output.rows.push(format!("exit {}", code));
                }
                if last.output.rows.is_empty() {
                    last.output.rows.push(String::new());
                }
            }
        }
        if crate::command_runner::take_jump() {
            let _ = execute!(
                stdout(),
                DisableBracketedPaste,
                crossterm::event::DisableMouseCapture
            );
            ratatui::restore();
            let _ = crate::command_runner::pick_directory();
            terminal = ratatui::init();
            let _ = execute!(
                stdout(),
                EnableBracketedPaste,
                crossterm::event::EnableMouseCapture
            );
        }
        if crate::command_runner::take_theme_picker() {
            let _ = execute!(
                stdout(),
                DisableBracketedPaste,
                crossterm::event::DisableMouseCapture
            );
            ratatui::restore();
            crate::command_runner::pick_style();
            terminal = ratatui::init();
            let _ = execute!(
                stdout(),
                EnableBracketedPaste,
                crossterm::event::EnableMouseCapture
            );
        }
        if let Some(text) = app.state.pending_copy.take() {
            copy_to_clipboard(&text);
        }
        if app.quit || app.state.quit {
            break;
        }
    }
    let _ = execute!(
        stdout(),
        DisableBracketedPaste,
        crossterm::event::DisableMouseCapture
    );
    ratatui::restore();
}

fn print_app_screen(width: u16, height: u16) {
    let mut terminal = Terminal::new(TestBackend::new(width, height)).expect("test terminal");
    let mut app = crate::app::App::new();
    app.state = scripted_state();
    app.state.menu_open = true;
    app.state.key.pending = vec![String::from("space")];
    terminal.draw(|frame| app.draw(frame)).expect("draw");
    let buffer = terminal.backend().buffer();
    for y in 0..height {
        let mut line = String::new();
        for x in 0..width {
            match buffer.cell((x, y)) {
                Some(cell) => line.push_str(cell.symbol()),
                None => line.push_str(" "),
            }
        }
        println!("{}", line.trim_end());
    }
}

fn print_ai_screen(width: u16, height: u16) {
    let mut terminal = Terminal::new(TestBackend::new(width, height)).expect("test terminal");
    let mut app = crate::app::App::new();
    app.state.mode = crate::input_state::Mode::Ai;
    app.state.key.layer = String::from("ai");
    app.state.ai = crate::ai::demo_state();
    terminal.draw(|frame| app.draw(frame)).expect("draw");
    let buffer = terminal.backend().buffer();
    for y in 0..height {
        let mut line = String::new();
        for x in 0..width {
            match buffer.cell((x, y)) {
                Some(cell) => line.push_str(cell.symbol()),
                None => line.push_str(" "),
            }
        }
        println!("{}", line.trim_end());
    }
}

fn print_run_screen(line: &str, width: u16, height: u16) {
    let mut terminal = Terminal::new(TestBackend::new(width, height)).expect("test terminal");
    let mut state = InputState::new_running();
    press_text(&mut state, "i");
    press_text(&mut state, line);
    state.block_until_job_done = true;
    press_code(&mut state, KeyCode::Enter);
    terminal
        .draw(|frame| draw_screen(frame, &state))
        .expect("draw");
    let buffer = terminal.backend().buffer();
    for y in 0..height {
        let mut text = String::new();
        for x in 0..width {
            match buffer.cell((x, y)) {
                Some(cell) => text.push_str(cell.symbol()),
                None => text.push_str(" "),
            }
        }
        println!("{}", text.trim_end());
    }
}

fn print_search_screen(query: &str, running: bool, width: u16, height: u16) {
    let mut terminal = Terminal::new(TestBackend::new(width, height)).expect("test terminal");
    let mut state = if running {
        InputState::new_running()
    } else {
        InputState::new()
    };
    press_text(&mut state, "/");
    press_text(&mut state, query);
    terminal
        .draw(|frame| draw_screen(frame, &state))
        .expect("draw");
    let buffer = terminal.backend().buffer();
    for y in 0..height {
        let mut text = String::new();
        for x in 0..width {
            match buffer.cell((x, y)) {
                Some(cell) => text.push_str(cell.symbol()),
                None => text.push_str(" "),
            }
        }
        println!("{}", text.trim_end());
    }
}

fn print_colors_screen(width: u16, height: u16) {
    let mut terminal = Terminal::new(TestBackend::new(width, height)).expect("test terminal");
    let mut state = InputState::new();
    press_text(&mut state, "t");
    terminal
        .draw(|frame| draw_screen(frame, &state))
        .expect("draw");
    let buffer = terminal.backend().buffer();
    for y in 0..height {
        if let Some(cell) = buffer.cell((2, y)) {
            let style = cell.style();
            println!(
                "row {:>2} fg {:?} bold {} char {}",
                y,
                style.fg,
                style.add_modifier.contains(ratatui::style::Modifier::BOLD),
                cell.symbol()
            );
        }
    }
}

struct SinkWriter(std::rc::Rc<std::cell::RefCell<Vec<u8>>>);

impl std::io::Write for SinkWriter {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.0.borrow_mut().extend_from_slice(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

fn print_bytes_screen() {
    let store = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let backend = ratatui::backend::CrosstermBackend::new(SinkWriter(store.clone()));
    let area = ratatui::layout::Rect::new(0, 0, 60, 24);
    let options = ratatui::TerminalOptions {
        viewport: ratatui::Viewport::Fixed(area),
    };
    let mut terminal = Terminal::with_options(backend, options).expect("terminal");
    let mut state = InputState::new();
    press_text(&mut state, "t");
    terminal
        .draw(|frame| draw_screen(frame, &state))
        .expect("draw");
    let bytes = store.borrow().clone();
    let text = String::from_utf8_lossy(&bytes).to_string();
    println!("NO_COLOR set: {}", std::env::var_os("NO_COLOR").is_some());
    println!("total bytes: {}", bytes.len());
    println!(
        "grey 110 codes: {}",
        text.matches("38;2;110;110;110").count()
    );
    println!(
        "white 255 codes: {}",
        text.matches("38;2;255;255;255").count()
    );
    println!("bold codes: {}", text.matches("[1m").count());
    println!("any 38; codes: {}", text.matches("38;").count());
    let shown: String = text.replace("\u{1b}", "ESC").chars().take(260).collect();
    println!("start: {}", shown);
}

fn git_text(args: &[&str]) -> Option<String> {
    let out = std::process::Command::new("git").args(args).output().ok()?;
    if !out.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if text.is_empty() { None } else { Some(text) }
}

fn home_splash() -> Vec<String> {
    let home = std::env::var("HOME").unwrap_or_default();
    let user = std::env::var("USER").unwrap_or_default();
    let host = std::env::var("HOSTNAME").unwrap_or_default();
    vec![
        String::from("console"),
        String::from("the prompt is the screen"),
        format!("{}@{}", user, host),
        home,
        String::from("i insert   / search   ? keys   q quit"),
    ]
}

fn project_splash() -> Vec<String> {
    let mut lines = vec![String::from("console project")];
    if let Some(branch) = git_text(&["rev-parse", "--abbrev-ref", "HEAD"]) {
        let changes = git_text(&["status", "--porcelain"])
            .map(|text| text.lines().count())
            .unwrap_or(0);
        lines.push(format!("{}  {} changed", branch, changes));
    }
    if let Some(head) = git_text(&["log", "-1", "--pretty=%h %s"]) {
        lines.push(head);
    }
    if let Ok(path) = std::env::current_dir() {
        lines.push(path.display().to_string());
    }
    lines
}

fn print_splash(which: &str, width: usize) {
    let lines = if which == "project" {
        project_splash()
    } else {
        home_splash()
    };
    for line in lines {
        println!("{}", crate::bar_model::cut(&line, width.max(1)));
    }
}

pub fn run(argv: Vec<std::ffi::OsString>) {
    let args: Vec<String> = argv
        .iter()
        .map(|s| s.to_string_lossy().into_owned())
        .collect();
    unsafe {
        std::env::remove_var("NO_COLOR");
    }
    let mode = args.get(1).cloned();
    if mode.as_deref() == Some("dump") {
        print_headless_screen(60, 24);
    } else if mode.as_deref() == Some("app") {
        print_app_screen(60, 24);
    } else if mode.as_deref() == Some("search") {
        let query = args.get(2).cloned().unwrap_or_default();
        print_search_screen(&query, false, 60, 16);
    } else if mode.as_deref() == Some("searchdb") {
        let query = args.get(2).cloned().unwrap_or_default();
        print_search_screen(&query, true, 60, 16);
    } else if mode.as_deref() == Some("dumpbytes") {
        print_bytes_screen();
    } else if mode.as_deref() == Some("dumpcolors") {
        print_colors_screen(60, 24);
    } else if mode.as_deref() == Some("splash") {
        let which = args.get(3).cloned().unwrap_or_else(|| String::from("home"));
        let width = args.get(4).and_then(|text| text.parse().ok()).unwrap_or(76);
        print_splash(&which, width);
    } else if mode.as_deref() == Some("ai") {
        print_ai_screen(60, 24);
    } else if mode.as_deref() == Some("run") {
        let line = args.get(2).cloned().unwrap_or_default();
        print_run_screen(&line, 60, 12);
    } else {
        run_screen();
    }
}
