#![allow(dead_code)]
use ratatui::style::Color;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

#[derive(Clone, PartialEq)]
pub struct Theme {
    pub bg: Color,
    pub accent: Color,
    pub secondary: Color,
    pub surface: Color,
    pub text: Color,
    pub dim: Color,
    pub green: Color,
    pub yellow: Color,
    pub red: Color,
}

const fn rgb(r: u8, g: u8, b: u8) -> Color {
    Color::Rgb(r, g, b)
}

pub fn blend(a: Color, b: Color, t: f32) -> Color {
    let t = t.clamp(0.0, 1.0);
    match (a, b) {
        (Color::Rgb(ar, ag, ab), Color::Rgb(br, bg, bb)) => {
            let mix = |x: u8, y: u8| {
                let d = y as f32 - x as f32;
                (x as f32 + d * t).round() as u8
            };
            Color::Rgb(mix(ar, br), mix(ag, bg), mix(ab, bb))
        }
        _ if t < 0.5 => a,
        _ => b,
    }
}

fn style_dir() -> Option<PathBuf> {
    if let Ok(d) = std::env::var("CONSOLE_STYLE_DIR") {
        let p = PathBuf::from(d);
        if p.is_dir() {
            return Some(p);
        }
    }
    let h = std::env::var("HOME").ok()?;
    let f = Path::new(&h).join(".config/run/style-dir");
    let d = std::fs::read_to_string(f).ok()?;
    let p = PathBuf::from(d.trim());
    if p.is_dir() {
        Some(p)
    } else {
        None
    }
}

fn roles() -> HashMap<String, String> {
    let mut m = HashMap::new();
    let Some(d) = style_dir() else { return m };
    let Ok(n) = std::fs::read_to_string(d.join("active")) else {
        return m;
    };
    let n = n.trim();
    let ok = |c: char| c.is_ascii_alphanumeric() || "-_".contains(c);
    if n.is_empty() || !n.chars().all(ok) {
        return m;
    }
    let file = d.join(format!("{n}.style"));
    let Ok(s) = std::fs::read_to_string(file) else {
        return m;
    };
    for l in s.lines() {
        if let Some((k, v)) = l.split_once("=") {
            m.insert(k.trim().to_string(), v.trim().to_string());
        }
    }
    m
}

fn parse(v: &str) -> Option<Color> {
    if let Some(h) = v.strip_prefix("#") {
        let ok = h.len() == 6 && h.chars().all(|c| c.is_ascii_hexdigit());
        if !ok {
            return None;
        }
        let r = u8::from_str_radix(&h[0..2], 16).ok()?;
        let g = u8::from_str_radix(&h[2..4], 16).ok()?;
        let b = u8::from_str_radix(&h[4..6], 16).ok()?;
        return Some(rgb(r, g, b));
    }
    match v {
        "black" => Some(rgb(0, 0, 0)),
        "red" => Some(rgb(220, 40, 40)),
        "green" => Some(rgb(40, 200, 40)),
        "yellow" => Some(rgb(220, 200, 40)),
        "blue" => Some(rgb(60, 100, 230)),
        "magenta" => Some(rgb(200, 60, 200)),
        "cyan" => Some(rgb(40, 200, 200)),
        "white" => Some(rgb(255, 255, 255)),
        "gray" | "grey" | "bright-black" => Some(rgb(110, 110, 110)),
        _ => None,
    }
}

fn pick(m: &HashMap<String, String>, role: &str, fallback: Color) -> Color {
    m.get(role).and_then(|v| parse(v)).unwrap_or(fallback)
}

impl Theme {
    pub fn from_engine() -> Self {
        use std::time::{Duration, Instant};
        static C: std::sync::Mutex<Option<(Instant, Theme)>> =
            std::sync::Mutex::new(None);
        let mut g = C.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((t, th)) = g.as_ref() {
            if t.elapsed() < Duration::from_millis(500) {
                return th.clone();
            }
        }
        let th = Self::load();
        *g = Some((Instant::now(), th.clone()));
        th
    }

    fn load() -> Self {
        let m = roles();
        let bg = pick(&m, "bg", rgb(0, 0, 0));
        let text = pick(&m, "text", rgb(255, 255, 255));
        let dim = pick(&m, "dim", rgb(110, 110, 110));
        let red = pick(&m, "error", rgb(220, 40, 40));
        Self {
            bg,
            accent: text,
            secondary: blend(text, dim, 0.5),
            surface: blend(bg, dim, 0.35),
            text,
            dim,
            green: text,
            yellow: blend(text, red, 0.5),
            red,
        }
    }

    pub fn dimmed(&self) -> Self {
        const FG: f32 = 0.45;
        const QUIET: f32 = 0.25;
        let d = |c: Color, t: f32| blend(c, self.bg, t);
        Self {
            bg: self.bg,
            accent: d(self.accent, FG),
            secondary: d(self.secondary, FG),
            surface: d(self.surface, QUIET),
            text: d(self.text, FG),
            dim: d(self.dim, QUIET),
            green: d(self.green, FG),
            yellow: d(self.yellow, FG),
            red: d(self.red, FG),
        }
    }

    pub fn border(&self) -> Color {
        let lum = |c: Color| match c {
            Color::Rgb(r, g, b) => (r as i32 * 3 + g as i32 * 6 + b as i32) / 10,
            _ => 0,
        };
        if (lum(self.surface) - lum(self.bg)).abs() < 22 {
            blend(self.surface, self.dim, 0.45)
        } else {
            self.surface
        }
    }

    pub fn is_light(&self) -> bool {
        let Color::Rgb(r, g, b) = self.bg else {
            return false;
        };
        (r as u16 + g as u16 + b as u16) / 3 > 128
    }

    pub fn usage_ramp(&self, t: f64) -> Color {
        let t = t.clamp(0.0, 1.0) as f32;
        if t < 0.5 {
            blend(self.accent, self.yellow, t * 2.0)
        } else {
            blend(self.yellow, self.red, (t - 0.5) * 2.0)
        }
    }

    pub fn usage(&self, pct: f64) -> Color {
        self.usage_ramp(pct / 100.0)
    }

    pub fn temp(&self, c: f64) -> Color {
        let crit = *crate::monitors::cpu::TEMP_CRIT;
        if c >= crit - 5.0 {
            self.red
        } else if c >= crit - 15.0 {
            self.yellow
        } else {
            self.accent
        }
    }
}
