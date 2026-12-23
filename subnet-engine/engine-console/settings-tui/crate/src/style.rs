//! Theme files: listing them, reading their roles, and the colours the
//! interface draws itself with.

use std::env;
use std::fs;
use std::path::{Path, PathBuf};

use ratatui::style::Color;

/// The roles a `.style` file can set.
pub const ROLES: [&str; 4] = ["text", "dim", "error", "bg"];

/// The colours the TUI uses, taken from the active theme.
#[derive(Clone, Copy)]
pub struct ThemeColors {
    pub text: Color,
    pub dim: Color,
    pub error: Color,
    pub bg: Color,
}

impl Default for ThemeColors {
    fn default() -> Self {
        Self {
            text: Color::Rgb(255, 255, 255),
            dim: Color::Rgb(110, 110, 110),
            error: Color::Rgb(220, 40, 40),
            bg: Color::Reset,
        }
    }
}

pub fn home() -> Option<PathBuf> {
    env::var_os("HOME")
        .map(PathBuf::from)
        .filter(|path| !path.as_os_str().is_empty())
}

/// `CONSOLE_STYLE_DIR` when it is a directory, else the directory named in
/// `~/.config/run/style-dir`.
pub fn style_dir() -> Option<PathBuf> {
    if let Some(dir) = env::var_os("CONSOLE_STYLE_DIR") {
        let path = PathBuf::from(dir);
        if path.is_dir() {
            return Some(path);
        }
    }
    let file = home()?.join(".config").join("run").join("style-dir");
    let text = fs::read_to_string(file).ok()?;
    let path = PathBuf::from(text.trim_end_matches('\n'));
    path.is_dir().then_some(path)
}

pub fn style_dir_or_exit() -> PathBuf {
    match style_dir() {
        Some(dir) => dir,
        None => {
            eprintln!("no theme dir");
            std::process::exit(1);
        }
    }
}

/// The names of the themes in `dir`, sorted like a shell glob.
pub fn theme_names(dir: &Path) -> Vec<String> {
    let mut names = Vec::new();
    if let Ok(entries) = fs::read_dir(dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().and_then(|ext| ext.to_str()) != Some("style") {
                continue;
            }
            let hidden = path
                .file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.starts_with('.'));
            if hidden {
                continue;
            }
            if let Some(stem) = path.file_stem().and_then(|stem| stem.to_str()) {
                names.push(stem.to_string());
            }
        }
    }
    names.sort();
    names
}

/// The theme named in `active`, trimmed.
pub fn active_theme(dir: &Path) -> Option<String> {
    let text = fs::read_to_string(dir.join("active")).ok()?;
    let name = text.trim();
    (!name.is_empty()).then(|| name.to_string())
}

/// The theme named in `active` with every whitespace character removed, the
/// way `run-style preview` compares it.
fn active_squashed(dir: &Path) -> String {
    fs::read_to_string(dir.join("active"))
        .map(|text| text.chars().filter(|c| !c.is_whitespace()).collect())
        .unwrap_or_default()
}

/// The first value of `role` in a `.style` file: a line starting with the
/// role, then `=`.
pub fn value_of(file: &Path, role: &str) -> Option<String> {
    let text = fs::read_to_string(file).ok()?;
    for line in text.lines() {
        let Some(rest) = line.strip_prefix(role) else {
            continue;
        };
        let Some(rest) = rest.trim_start().strip_prefix('=') else {
            continue;
        };
        return Some(rest.trim().to_string());
    }
    None
}

/// The rgb of a colour value: `#rrggbb` or one of the named colours.
pub fn rgb_of(value: &str) -> Option<(u8, u8, u8)> {
    if let Some(hex) = value.strip_prefix('#') {
        if hex.len() != 6 || !hex.chars().all(|c| c.is_ascii_hexdigit()) {
            return None;
        }
        let red = u8::from_str_radix(&hex[0..2], 16).ok()?;
        let green = u8::from_str_radix(&hex[2..4], 16).ok()?;
        let blue = u8::from_str_radix(&hex[4..6], 16).ok()?;
        return Some((red, green, blue));
    }
    match value {
        "black" => Some((0, 0, 0)),
        "red" => Some((220, 40, 40)),
        "green" => Some((40, 200, 40)),
        "yellow" => Some((220, 200, 40)),
        "blue" => Some((60, 100, 230)),
        "magenta" => Some((200, 60, 200)),
        "cyan" => Some((40, 200, 200)),
        "white" => Some((255, 255, 255)),
        "gray" | "grey" => Some((110, 110, 110)),
        _ => None,
    }
}

fn color_of(value: &str) -> Option<Color> {
    if value == "none" {
        return Some(Color::Reset);
    }
    rgb_of(value).map(|(red, green, blue)| Color::Rgb(red, green, blue))
}

/// The active theme's colours, or sensible defaults when there is none.
pub fn load_theme(dir: Option<&Path>) -> ThemeColors {
    let mut colors = ThemeColors::default();
    let Some(dir) = dir else {
        return colors;
    };
    let Some(active) = active_theme(dir) else {
        return colors;
    };
    let file = dir.join(format!("{active}.style"));
    for role in ROLES {
        let Some(value) = value_of(&file, role) else {
            continue;
        };
        let Some(color) = color_of(&value) else {
            continue;
        };
        match role {
            "text" => colors.text = color,
            "dim" => colors.dim = color,
            "error" => colors.error = color,
            "bg" => colors.bg = color,
            _ => {}
        }
    }
    colors
}

/// Prints a theme the way `run-style preview` does.
pub fn preview(dir: &Path, name: &str) {
    let file = dir.join(format!("{name}.style"));
    if !file.is_file() {
        println!("no such theme");
        return;
    }
    let mark = if active_squashed(dir) == name {
        "  (active)"
    } else {
        ""
    };
    println!("{name}{mark}\n");
    for role in ROLES {
        let value = value_of(&file, role).unwrap_or_default();
        println!("{role}");
        if value.is_empty() || value == "none" {
            println!("  none (terminal default)\n");
            continue;
        }
        match rgb_of(&value) {
            None => println!("  bad value: {value}\n"),
            Some((red, green, blue)) => {
                println!("  \x1b[48;2;{red};{green};{blue}m            \x1b[0m");
                println!("  {value}");
                println!("  rgb({red}, {green}, {blue})");
                if role != "bg" {
                    println!("  \x1b[38;2;{red};{green};{blue}mThe quick brown fox\x1b[0m");
                }
                println!();
            }
        }
    }
}

/// Tells the launcher/OpenCode side about a theme picked here, so picking a
/// theme in the picker recolours everything at once. Best-effort: picking
/// must not fail where the sync script is absent (other machines).
pub fn notify_theme_sync(name: &str) {
    let mode = if name.contains("light") { "light" } else { "dark" };
    let _ = std::process::Command::new("/usr/local/bin/omalauncher-theme-sync")
        .args(["from", mode, "console"])
        .spawn();
}

/// Makes `name` the active theme, the way `run-style set` does.
pub fn set_active(dir: &Path, name: &str) {
    if !dir.join(format!("{name}.style")).is_file() {
        eprintln!("no theme: {name}");
        std::process::exit(1);
    }
    match fs::write(dir.join("active"), format!("{name}\n")) {
        Ok(()) => notify_theme_sync(name),
        Err(error) => eprintln!("{error}"),
    }
    println!("active: {name}");
}
