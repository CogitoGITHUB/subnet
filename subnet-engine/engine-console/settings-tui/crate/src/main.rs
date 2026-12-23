//! `console-settings`: pick a theme and edit the console layout settings.
//!
//! `list`, `preview`, `set` and `check` print their result and exit; with no
//! argument (or `pick`) the style picker opens, `settings` opens the settings
//! tab, `profiles` opens the tab for the profiles identity server, and
//! `opencode` opens the tab that manages the OpenCode server.

use std::path::PathBuf;

use console_settings::{StartTab, run_tui, settings, style};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let command = args.first().map(String::as_str).unwrap_or("pick");
    let argument = || args.get(1).map(String::as_str).unwrap_or("");
    match command {
        "list" => {
            let dir = style::style_dir_or_exit();
            for name in style::theme_names(&dir) {
                println!("{name}");
            }
        }
        "preview" => {
            let dir = style::style_dir_or_exit();
            style::preview(&dir, argument());
        }
        "set" => {
            let dir = style::style_dir_or_exit();
            style::set_active(&dir, argument());
        }
        "check" => {
            let path = require_settings_file();
            let _ = settings::Settings::load(path);
            println!("ok {} keys", settings::ROWS.len());
        }
        "settings" => {
            require_settings_file();
            run_or_exit(StartTab::Settings);
        }
        "profiles" => run_or_exit(StartTab::Profiles),
        "opencode" => run_or_exit(StartTab::Opencode),
        "pick" => run_or_exit(StartTab::Styles),
        other => {
            let dir = style::style_dir_or_exit();
            style::set_active(&dir, other);
        }
    }
}

fn require_settings_file() -> PathBuf {
    let path = settings::settings_path();
    if !path.is_file() {
        eprintln!("run from the console folder, settings file not found");
        std::process::exit(1);
    }
    path
}

fn run_or_exit(tab: StartTab) {
    if let Err(error) = run_tui(tab) {
        eprintln!("{error}");
        std::process::exit(1);
    }
}
