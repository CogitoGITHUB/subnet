//! The style engine's colour roles.
//!
//! Read exactly like console-screen's theme module: the style directory comes
//! from `CONSOLE_STYLE_DIR` or `~/.config/run/style-dir`, `active` names the
//! style and `<name>.style` holds `role = colour` lines.
//!
//! This is a small local copy on purpose: the zellij workspace must not link
//! the whole console TUI stack just to read four colours, and the file format
//! is the contract, not the crate.

use std::fs;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{Duration, Instant};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Color {
    Rgb(u8, u8, u8),
    /// An ANSI SGR colour code, eg. 31 for red, 90 for grey.
    Ansi(u8),
    Reset,
}

#[derive(Clone, Copy)]
pub struct Roles {
    pub text: Color,
    pub dim: Color,
    pub error: Color,
    pub bg: Color,
}

impl Default for Roles {
    fn default() -> Self {
        Roles {
            text: Color::Ansi(37),
            dim: Color::Ansi(90),
            error: Color::Ansi(31),
            bg: Color::Reset,
        }
    }
}

static CACHE: Mutex<Option<(Instant, Roles)>> = Mutex::new(None);

fn theme_dir() -> Option<PathBuf> {
    if let Ok(d) = std::env::var("CONSOLE_STYLE_DIR") {
        let p = PathBuf::from(d);
        if p.is_dir() {
            return Some(p);
        }
    }
    let home = std::env::var("HOME").ok()?;
    let f = PathBuf::from(home)
        .join(".config")
        .join("run")
        .join("style-dir");
    let d = fs::read_to_string(f).ok()?;
    let p = PathBuf::from(d.trim());
    if p.is_dir() {
        Some(p)
    } else {
        None
    }
}

fn parse(v: &str) -> Option<Color> {
    if v == "none" {
        return Some(Color::Reset);
    }
    if v.len() == 7 && v.starts_with('#') {
        let r = u8::from_str_radix(v.get(1..3)?, 16).ok()?;
        let g = u8::from_str_radix(v.get(3..5)?, 16).ok()?;
        let b = u8::from_str_radix(v.get(5..7)?, 16).ok()?;
        return Some(Color::Rgb(r, g, b));
    }
    let code = match v {
        "black" => 30,
        "red" => 31,
        "green" => 32,
        "yellow" => 33,
        "blue" => 34,
        "magenta" => 35,
        "cyan" => 36,
        "white" => 37,
        "gray" | "grey" => 90,
        _ => return None,
    };
    Some(Color::Ansi(code))
}

fn load() -> Roles {
    let mut roles = Roles::default();
    let body = theme_dir().and_then(|d| {
        let name = fs::read_to_string(d.join("active")).ok()?;
        let name = name.trim().to_string();
        let ok = !name.is_empty()
            && name
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_');
        if !ok {
            return None;
        }
        fs::read_to_string(d.join(format!("{}.style", name))).ok()
    });
    if let Some(body) = body {
        for line in body.lines() {
            if let Some((key, value)) = line.split_once('=') {
                if let Some(color) = parse(value.trim()) {
                    match key.trim() {
                        "text" => roles.text = color,
                        "dim" => roles.dim = color,
                        "error" => roles.error = color,
                        "bg" => roles.bg = color,
                        _ => {},
                    }
                }
            }
        }
    }
    roles
}

/// The current roles, reloaded at most every 500ms so a live style change shows up.
pub fn roles() -> Roles {
    let mut cache = CACHE.lock().unwrap();
    let stale = match &*cache {
        Some((at, _)) => at.elapsed() > Duration::from_millis(500),
        None => true,
    };
    if stale {
        *cache = Some((Instant::now(), load()));
    }
    cache.as_ref().unwrap().1
}

/// Wrap `text` in the SGR for `color`.
pub fn paint(color: Color, text: &str) -> String {
    match color {
        Color::Rgb(r, g, b) => format!("\x1b[38;2;{};{};{}m{}\x1b[0m", r, g, b, text),
        Color::Ansi(code) => format!("\x1b[{}m{}\x1b[0m", code, text),
        Color::Reset => text.to_string(),
    }
}
