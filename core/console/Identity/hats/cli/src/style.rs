//! Colours come only from the console style engine: the active `.style` file
//! in the console style directory (`CONSOLE_STYLE_DIR`, or the path in
//! `~/.config/run/style-dir`).
//!
//! The engine defines four roles: `text`, `dim`, `error` and `bg`. profiles
//! uses those and nothing else; switching the console theme changes profiles'
//! colours too, and there is no theme setting of its own here.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::OnceLock;

type Rgb = (u8, u8, u8);

fn dir() -> Option<PathBuf> {
    if let Ok(d) = std::env::var("CONSOLE_STYLE_DIR") {
        let p = PathBuf::from(d);
        if p.is_dir() {
            return Some(p);
        }
    }
    let home = std::env::var("HOME").ok()?;
    let file = std::path::Path::new(&home).join(".config/run/style-dir");
    let d = std::fs::read_to_string(file).ok()?;
    let p = PathBuf::from(d.trim());
    if p.is_dir() { Some(p) } else { None }
}

fn load() -> HashMap<String, String> {
    let mut map = HashMap::new();
    let Some(dir) = dir() else { return map };
    let Ok(name) = std::fs::read_to_string(dir.join("active")) else {
        return map;
    };
    let name = name.trim();
    let valid = |c: char| c.is_ascii_alphanumeric() || c == '-' || c == '_';
    if name.is_empty() || !name.chars().all(valid) {
        return map;
    }
    let Ok(text) = std::fs::read_to_string(dir.join(format!("{name}.style"))) else {
        return map;
    };
    for line in text.lines() {
        if let Some((key, value)) = line.split_once('=') {
            map.insert(key.trim().to_string(), value.trim().to_string());
        }
    }
    map
}

fn map() -> &'static HashMap<String, String> {
    static MAP: OnceLock<HashMap<String, String>> = OnceLock::new();
    MAP.get_or_init(load)
}

fn parse(value: &str) -> Option<Rgb> {
    let named = match value {
        "black" => Some((0, 0, 0)),
        "red" => Some((220, 40, 40)),
        "white" => Some((255, 255, 255)),
        "gray" | "grey" => Some((110, 110, 110)),
        _ => None,
    };
    if named.is_some() {
        return named;
    }
    let hex = value.strip_prefix('#')?;
    if hex.len() != 6 {
        return None;
    }
    let channel = |i: usize| u8::from_str_radix(&hex[i..i + 2], 16).ok();
    Some((channel(0)?, channel(2)?, channel(4)?))
}

fn pick(role: &str, default: Rgb) -> Rgb {
    map().get(role).and_then(|v| parse(v)).unwrap_or(default)
}

fn paint(role: &str, default: Rgb, s: &str) -> String {
    let (r, g, b) = pick(role, default);
    format!("\x1b[38;2;{r};{g};{b}m{s}\x1b[0m")
}

/// The `text` role: ordinary output.
pub fn text(s: &str) -> String {
    paint("text", (255, 255, 255), s)
}

/// The `dim` role: secondary detail.
pub fn dim(s: &str) -> String {
    paint("dim", (110, 110, 110), s)
}

/// The `error` role: warnings and failures.
pub fn error(s: &str) -> String {
    paint("error", (220, 40, 40), s)
}

/// The `bg` role, as a background-coloured span.
pub fn bg(s: &str) -> String {
    let (r, g, b) = pick("bg", (0, 0, 0));
    format!("\x1b[48;2;{r};{g};{b}m{s}\x1b[0m")
}

/// Bold text in the `text` role.
pub fn heading(s: &str) -> String {
    let (r, g, b) = pick("text", (255, 255, 255));
    format!("\x1b[1m\x1b[38;2;{r};{g};{b}m{s}\x1b[0m")
}
