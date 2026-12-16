//! Colors come only from the console style engine: the active `.style` file in
//! the console style directory (`CONSOLE_STYLE_DIR`, or the path in
//! `~/.config/run/style-dir`). rmp has no theme picker or theme setting of its
//! own; switching the console theme changes rmp's colors too.
//!
//! The engine defines four roles (`text`, `dim`, `error`, `bg`). rmp needs a few
//! more for panels, selection, borders and the spectrum, so a style file may
//! also set `panel`, `selection`, `accent`, `border`, `warning`,
//! `spectrum-low`, `spectrum-mid` and `spectrum-high`; other console programs
//! ignore keys they do not know. Missing keys are derived from the four core
//! roles.
use ratatui::style::Color;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::OnceLock;

fn dir() -> Option<PathBuf> {
    if let Ok(d) = std::env::var("CONSOLE_STYLE_DIR") {
        let p = PathBuf::from(d);
        if p.is_dir() {
            return Some(p);
        }
    }
    let h = std::env::var("HOME").ok()?;
    let f = std::path::Path::new(&h).join(".config/run/style-dir");
    let d = std::fs::read_to_string(f).ok()?;
    let p = PathBuf::from(d.trim());
    if p.is_dir() { Some(p) } else { None }
}

fn load() -> HashMap<String, String> {
    let mut m = HashMap::new();
    let Some(d) = dir() else { return m };
    let Ok(name) = std::fs::read_to_string(d.join("active")) else {
        return m;
    };
    let name = name.trim();
    if name.is_empty()
        || !name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "-_".contains(c))
    {
        return m;
    }
    let Ok(s) = std::fs::read_to_string(d.join(format!("{name}.style"))) else {
        return m;
    };
    for l in s.lines() {
        if let Some((k, v)) = l.split_once('=') {
            m.insert(k.trim().to_string(), v.trim().to_string());
        }
    }
    m
}

fn map() -> &'static HashMap<String, String> {
    static M: OnceLock<HashMap<String, String>> = OnceLock::new();
    M.get_or_init(load)
}

fn parse(v: &str) -> Option<Color> {
    let named = match v {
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
    };
    if let Some((r, g, b)) = named {
        return Some(Color::Rgb(r, g, b));
    }
    if v.len() == 7
        && v.starts_with('#')
        && v[1..].chars().all(|c| c.is_ascii_hexdigit())
    {
        let r = u8::from_str_radix(&v[1..3], 16).ok()?;
        let g = u8::from_str_radix(&v[3..5], 16).ok()?;
        let b = u8::from_str_radix(&v[5..7], 16).ok()?;
        return Some(Color::Rgb(r, g, b));
    }
    None
}

fn get(k: &str) -> Option<Color> {
    map().get(k).and_then(|v| parse(v))
}

fn pick(k: &str, d: (u8, u8, u8)) -> Color {
    get(k).unwrap_or(Color::Rgb(d.0, d.1, d.2))
}

/// The console style as the palette rmp draws with.
pub fn palette() -> Palette {
    let bg = pick("bg", (0, 0, 0));
    let text = pick("text", (255, 255, 255));
    let muted = pick("dim", (110, 110, 110));
    let error = pick("error", (220, 40, 40));
    let accent = get("accent").unwrap_or(text);
    let warning = get("warning").unwrap_or(error);
    Palette {
        spectrum: [
            get("spectrum-low").unwrap_or(accent),
            get("spectrum-mid").unwrap_or(warning),
            get("spectrum-high").unwrap_or(error),
        ],
        bg,
        panel: get("panel").unwrap_or_else(|| blend(bg, text, 0.06)),
        selection: get("selection").unwrap_or_else(|| blend(bg, text, 0.14)),
        text,
        muted,
        accent,
        border: get("border").unwrap_or(muted),
        warning,
        error,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Palette {
    pub spectrum: [Color; 3],
    pub bg: Color,
    pub panel: Color,
    pub selection: Color,
    pub text: Color,
    pub muted: Color,
    pub accent: Color,
    pub border: Color,
    pub warning: Color,
    pub error: Color,
}

impl Default for Palette {
    fn default() -> Self {
        palette()
    }
}

pub(crate) fn channels(color: Color) -> [u8; 3] {
    match color {
        Color::Rgb(r, g, b) => [r, g, b],
        _ => unreachable!("Style colors are RGB"),
    }
}

/// Linear sRGB interpolation between two colors; `t` is clamped to 0..1.
pub(crate) fn blend(a: Color, b: Color, t: f32) -> Color {
    let t = if t.is_nan() { 0.0 } else { t.clamp(0.0, 1.0) };
    let (a, b) = (channels(a), channels(b));
    let mix = |i: usize| (f32::from(a[i]) + (f32::from(b[i]) - f32::from(a[i])) * t).round() as u8;
    Color::Rgb(mix(0), mix(1), mix(2))
}

/// Whether the canvas is lighter than the text, as with a light style.
pub(crate) fn is_light(p: &Palette) -> bool {
    let luma = |color| {
        let [r, g, b] = channels(color).map(f32::from);
        0.2126 * r + 0.7152 * g + 0.0722 * b
    };
    luma(p.bg) > luma(p.text)
}

/// Continuous version of the spectrum height zones: the low role at 0, the
/// middle role at 0.675 (the center of the 55–80 % zone), the high role at 1.
pub(crate) fn spectrum_gradient(p: &Palette, t: f32) -> Color {
    const MIDDLE: f32 = 0.675;
    let t = if t.is_nan() { 0.0 } else { t.clamp(0.0, 1.0) };
    if t <= MIDDLE {
        blend(p.spectrum[0], p.spectrum[1], t / MIDDLE)
    } else {
        blend(p.spectrum[1], p.spectrum[2], (t - MIDDLE) / (1.0 - MIDDLE))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blend_and_gradient_hit_their_stops() {
        let (a, b) = (Color::Rgb(0, 100, 200), Color::Rgb(200, 100, 0));
        assert_eq!(blend(a, b, 0.0), a);
        assert_eq!(blend(a, b, 1.0), b);
        assert_eq!(blend(a, b, -1.0), a);
        assert_eq!(blend(a, b, 2.0), b);
        assert_eq!(blend(a, b, 0.5), Color::Rgb(100, 100, 100));
        let p = palette();
        assert_eq!(spectrum_gradient(&p, 0.0), p.spectrum[0]);
        assert_eq!(spectrum_gradient(&p, 0.675), p.spectrum[1]);
        assert_eq!(spectrum_gradient(&p, 1.0), p.spectrum[2]);
    }

    #[test]
    fn derived_roles_sit_between_canvas_and_text() {
        let p = palette();
        assert_ne!(p.panel, p.bg);
        assert_ne!(p.selection, p.panel);
        assert_eq!(is_light(&p), false);
    }
}
