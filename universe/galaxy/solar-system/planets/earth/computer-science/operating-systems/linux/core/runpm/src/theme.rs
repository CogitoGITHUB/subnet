use ratatui::style::Color;
use std::fs;
use std::path::PathBuf;
use std::sync::Mutex;

#[derive(Clone, Copy)]
struct Roles {
    text: Color,
    dim: Color,
    error: Color,
}

static STATE: Mutex<Option<Roles>> = Mutex::new(None);

fn style_dir() -> Option<PathBuf> {
    if let Ok(d) = std::env::var("CONSOLE_STYLE_DIR") {
        let p = PathBuf::from(d);
        if p.is_dir() {
            return Some(p);
        }
    }
    let home = std::env::var("HOME").ok()?;
    let f = PathBuf::from(home).join(".config/run/style-dir");
    let p = PathBuf::from(fs::read_to_string(f).ok()?.trim());
    if p.is_dir() { Some(p) } else { None }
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
    match v {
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

fn load() -> Roles {
    let mut r = Roles {
        text: Color::Reset,
        dim: Color::Reset,
        error: Color::Reset,
    };
    let body = style_dir().and_then(|d| {
        let name = fs::read_to_string(d.join("active")).ok()?;
        let name = name.trim().to_string();
        let ok = !name.is_empty()
            && name
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_');
        if !ok {
            return None;
        }
        fs::read_to_string(d.join(format!("{name}.style"))).ok()
    });
    if let Some(text) = body {
        for l in text.lines() {
            if let Some((k, v)) = l.split_once('=') {
                if let Some(c) = parse(v.trim()) {
                    match k.trim() {
                        "text" => r.text = c,
                        "dim" => r.dim = c,
                        "error" => r.error = c,
                        _ => {}
                    }
                }
            }
        }
    }
    r
}

fn get() -> Roles {
    let mut g = STATE.lock().unwrap();
    *g.get_or_insert_with(load)
}

pub fn text() -> Color {
    get().text
}

pub fn dim() -> Color {
    get().dim
}

pub fn error() -> Color {
    get().error
}

pub fn reload() {
    *STATE.lock().unwrap() = None;
}
