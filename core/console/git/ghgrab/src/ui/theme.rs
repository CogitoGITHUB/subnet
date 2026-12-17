#![allow(non_snake_case)]

use ratatui::style::Color;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

fn dir() -> Option<PathBuf> {
    if let Ok(d) = std::env::var("CONSOLE_STYLE_DIR") {
        let p = PathBuf::from(d);
        if p.is_dir() {
            return Some(p);
        }
    }
    let home = std::env::var("HOME").ok()?;
    let f = Path::new(&home).join(".config/run/style-dir");
    let d = std::fs::read_to_string(f).ok()?;
    let p = PathBuf::from(d.trim());
    if p.is_dir() {
        Some(p)
    } else {
        None
    }
}

fn load() -> Option<HashMap<String, String>> {
    let d = dir()?;
    let name = std::fs::read_to_string(d.join("active")).ok()?;
    let name = name.trim();
    let valid = |c: char| c.is_ascii_alphanumeric() || c == '-' || c == '_';
    if name.is_empty() || !name.chars().all(valid) {
        return None;
    }
    let body = std::fs::read_to_string(d.join(format!("{}.style", name))).ok()?;
    let mut roles = HashMap::new();
    for line in body.lines() {
        if let Some((key, value)) = line.split_once('=') {
            roles.insert(key.trim().to_string(), value.trim().to_string());
        }
    }
    Some(roles)
}

fn map() -> &'static HashMap<String, String> {
    static ROLES: OnceLock<HashMap<String, String>> = OnceLock::new();
    ROLES.get_or_init(|| load().unwrap_or_default())
}

fn parse(value: &str) -> Option<Color> {
    if value == "none" {
        return Some(Color::Reset);
    }
    if let Some(hex) = value.strip_prefix('#') {
        if hex.len() != 6 {
            return None;
        }
        let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
        let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
        let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
        return Some(Color::Rgb(r, g, b));
    }
    match value {
        "black" => Some(Color::Black),
        "red" => Some(Color::Red),
        "green" => Some(Color::Green),
        "yellow" => Some(Color::Yellow),
        "blue" => Some(Color::Blue),
        "magenta" => Some(Color::Magenta),
        "cyan" => Some(Color::Cyan),
        "white" => Some(Color::White),
        "gray" | "grey" => Some(Color::DarkGray),
        _ => None,
    }
}

fn role(name: &str, fallback: Color) -> Color {
    map().get(name).and_then(|v| parse(v)).unwrap_or(fallback)
}

pub fn BG_COLOR() -> Color {
    role("bg", Color::Reset)
}
pub fn FG_COLOR() -> Color {
    role("text", Color::Reset)
}
pub fn ACCENT_COLOR() -> Color {
    role("text", Color::Reset)
}
pub fn WARNING_COLOR() -> Color {
    role("error", Color::Red)
}
pub fn ERROR_COLOR() -> Color {
    role("error", Color::Red)
}
pub fn SUCCESS_COLOR() -> Color {
    role("text", Color::Reset)
}
pub fn FOLDER_COLOR() -> Color {
    role("text", Color::Reset)
}
pub fn _SELECTED_COLOR() -> Color {
    role("text", Color::Reset)
}
pub fn BORDER_COLOR() -> Color {
    role("dim", Color::DarkGray)
}
pub fn HIGHLIGHT_BG() -> Color {
    role("dim", Color::DarkGray)
}
