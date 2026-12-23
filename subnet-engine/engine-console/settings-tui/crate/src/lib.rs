//! `console-settings`: pick a theme, edit the console layout settings, manage
//! the profiles identity server, and manage the OpenCode server.
//!
//! The modules behind the settings interface live here so other programs can
//! open the same TUI in process; the `console-settings` binary is a thin front
//! end over them.

pub mod app;
pub mod server;
pub mod settings;
pub mod style;
pub mod ui;

use std::io::{self, IsTerminal};

/// Which tab the settings TUI opens on.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum StartTab {
    /// The theme picker.
    Styles,
    /// The layout settings.
    Settings,
    /// The profiles identity server.
    Profiles,
    /// The OpenCode background server.
    Opencode,
}

impl StartTab {
    fn tab(self) -> app::Tab {
        match self {
            StartTab::Styles => app::Tab::Styles,
            StartTab::Settings => app::Tab::Settings,
            StartTab::Profiles => app::Tab::Profiles,
            StartTab::Opencode => app::Tab::Opencode,
        }
    }
}

/// Runs the settings TUI on `start_tab` until it quits.
pub fn run_tui(start_tab: StartTab) -> io::Result<()> {
    if !io::stdin().is_terminal() {
        return Err(io::Error::other("needs a real terminal"));
    }
    let mut app = app::App::new(start_tab.tab());
    let mut terminal = ratatui::try_init()
        .map_err(|error| io::Error::other(format!("could not start the terminal: {error}")))?;
    let _ = crossterm::execute!(io::stdout(), crossterm::cursor::Hide);
    let result = app.run(&mut terminal);
    let _ = crossterm::execute!(io::stdout(), crossterm::cursor::Show);
    ratatui::restore();
    if app.hide {
        use std::io::Write;
        let mut out = io::stdout();
        let _ = out.write_all(b"\x1b]7704;e\x07");
        let _ = out.flush();
    }
    result
}
