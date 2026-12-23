use serde::{
    de::{Error, Visitor},
    Deserialize, Deserializer, Serialize, Serializer,
};
use std::{
    collections::{BTreeMap, HashMap},
    fmt, fs,
    path::PathBuf,
};

use crate::data::{
    BorderStyle, BorderStyleOverride, MultiplayerColors, PaletteColor, StyleDeclaration, Styling,
};

#[derive(Debug, Default, Clone, Copy, PartialEq, Deserialize, Serialize)]
pub struct UiConfig {
    pub pane_frames: FrameConfig,
}

impl UiConfig {
    pub fn merge(&self, other: UiConfig) -> Self {
        let mut merged = self.clone();
        merged.pane_frames = merged.pane_frames.merge(other.pane_frames);
        merged
    }
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Deserialize, Serialize)]
pub struct FrameConfig {
    pub rounded_corners: bool,
    pub hide_session_name: bool,
    #[serde(default)]
    pub border_style: BorderStyleOverride,
    #[serde(default)]
    pub floating_border_style: BorderStyleOverride,
}

impl FrameConfig {
    pub fn merge(&self, other: FrameConfig) -> Self {
        let mut merged = self.clone();
        merged.rounded_corners = other.rounded_corners;
        merged.hide_session_name = other.hide_session_name;
        merged.border_style = merged.border_style.merge(&other.border_style);
        merged.floating_border_style = merged
            .floating_border_style
            .merge(&other.floating_border_style);
        merged
    }
    pub fn resolved_border_style(&self) -> BorderStyle {
        if self.border_style.is_empty() && !self.rounded_corners {
            BorderStyle::console()
        } else {
            self.border_style
                .apply_to(BorderStyle::with_rounded_corners(self.rounded_corners))
        }
    }
    pub fn resolved_floating_border_style(&self) -> BorderStyle {
        self.floating_border_style
            .apply_to(self.resolved_border_style())
    }
}

#[derive(Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Themes(HashMap<String, Theme>);

impl fmt::Debug for Themes {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        let mut stable_sorted = BTreeMap::new();
        for (theme_name, theme) in self.0.iter() {
            stable_sorted.insert(theme_name, theme);
        }
        write!(f, "{:#?}", stable_sorted)
    }
}

impl Themes {
    pub fn from_data(theme_data: HashMap<String, Theme>) -> Self {
        Themes(theme_data)
    }
    pub fn insert(&mut self, theme_name: String, theme: Theme) {
        self.0.insert(theme_name, theme);
    }
    pub fn merge(&self, mut other: Themes) -> Self {
        let mut merged = self.clone();
        for (name, theme) in other.0.drain() {
            merged.0.insert(name, theme);
        }
        merged
    }
    pub fn get_theme(&self, theme_name: &str) -> Option<&Theme> {
        self.0.get(theme_name)
    }
    pub fn inner(&self) -> &HashMap<String, Theme> {
        &self.0
    }
    pub fn remove(&mut self, theme_name: &str) -> Option<Theme> {
        self.0.remove(theme_name)
    }
    pub fn retain(&mut self, keep: impl FnMut(&String, &mut Theme) -> bool) {
        self.0.retain(keep);
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Deserialize, Serialize)]
pub struct Theme {
    pub sourced_from_external_file: bool,
    #[serde(flatten)]
    pub palette: Styling,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub terminal_colors: Option<TerminalColors>,
}

pub const TERMINAL_COLOR_NAMES: [&str; 16] = [
    "black",
    "red",
    "green",
    "yellow",
    "blue",
    "magenta",
    "cyan",
    "white",
    "bright_black",
    "bright_red",
    "bright_green",
    "bright_yellow",
    "bright_blue",
    "bright_magenta",
    "bright_cyan",
    "bright_white",
];

#[derive(Debug, Default, Clone, Copy, PartialEq, Deserialize, Serialize)]
pub struct TerminalColors([Option<PaletteColor>; 16]);

impl TerminalColors {
    pub fn get(&self, slot: usize) -> Option<PaletteColor> {
        self.0.get(slot).copied().flatten()
    }
    pub fn set(&mut self, slot: usize, color: PaletteColor) {
        self.0[slot] = Some(color);
    }
    pub fn iter(&self) -> impl Iterator<Item = Option<PaletteColor>> + '_ {
        self.0.iter().copied()
    }
    pub fn declared(&self) -> usize {
        self.0.iter().filter(|color| color.is_some()).count()
    }
}

/// Where the shared style engine lives: `$CONSOLE_STYLE_DIR`, else the
/// directory named in `~/.config/run/style-dir` (the same lookup the
/// shell screen makes, so one edit recolors every program).
fn style_engine_dir() -> Option<PathBuf> {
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
    let p = PathBuf::from(fs::read_to_string(f).ok()?.trim().to_string());
    p.is_dir().then_some(p)
}

fn parse_hex(value: &str) -> Option<PaletteColor> {
    let hex = value.strip_prefix('#')?;
    if hex.len() != 6 {
        return None;
    }
    let r = u8::from_str_radix(hex.get(0..2)?, 16).ok()?;
    let g = u8::from_str_radix(hex.get(2..4)?, 16).ok()?;
    let b = u8::from_str_radix(hex.get(4..6)?, 16).ok()?;
    Some(PaletteColor::Rgb((r, g, b)))
}

/// The theme built from the style engine's active style: its four roles
/// (text, dim, error, bg) mapped onto every zellij styling slot. Returns
/// None when the engine files are unreadable.
pub fn style_engine_theme() -> Option<Theme> {
    let dir = style_engine_dir()?;
    let active = fs::read_to_string(dir.join("active")).ok()?;
    let body = fs::read_to_string(dir.join(format!("{}.style", active.trim()))).ok()?;
    let mut roles: HashMap<&str, PaletteColor> = HashMap::new();
    for line in body.lines() {
        if let Some((key, value)) = line.split_once('=') {
            if let Some(color) = parse_hex(value.trim()) {
                roles.insert(key.trim(), color);
            }
        }
    }
    let text = roles
        .get("text")
        .copied()
        .unwrap_or(PaletteColor::Rgb((208, 208, 208)));
    let dim = roles.get("dim").copied().unwrap_or(PaletteColor::Rgb((128, 128, 128)));
    let error = roles
        .get("error")
        .copied()
        .unwrap_or(PaletteColor::Rgb((255, 95, 95)));
    let bg = roles.get("bg").copied().unwrap_or(PaletteColor::Rgb((0, 0, 0)));
    let decl = |base: PaletteColor,
                background: PaletteColor,
                e0: PaletteColor,
                e1: PaletteColor,
                e2: PaletteColor,
                e3: PaletteColor|
     -> StyleDeclaration {
        StyleDeclaration {
            base,
            background,
            emphasis_0: e0,
            emphasis_1: e1,
            emphasis_2: e2,
            emphasis_3: e3,
        }
    };
    let plain = decl(text, bg, dim, error, text, dim);
    let inverse = decl(bg, text, dim, error, bg, text);
    let players = [text, dim, error, text, dim, error, text, dim, error, text];
    Some(Theme {
        sourced_from_external_file: true,
        palette: Styling {
            text_unselected: plain,
            text_selected: inverse,
            ribbon_unselected: decl(dim, bg, dim, error, dim, dim),
            ribbon_selected: plain,
            ribbon_hover: None,
            table_title: plain,
            table_cell_unselected: plain,
            table_cell_selected: inverse,
            list_unselected: plain,
            list_selected: inverse,
            frame_unselected: Some(decl(dim, bg, dim, error, dim, dim)),
            frame_selected: plain,
            frame_highlight: decl(text, bg, error, text, text, text),
            exit_code_success: plain,
            exit_code_error: decl(error, bg, error, error, error, error),
            multiplayer_user_colors: MultiplayerColors {
                player_1: players[0],
                player_2: players[1],
                player_3: players[2],
                player_4: players[3],
                player_5: players[4],
                player_6: players[5],
                player_7: players[6],
                player_8: players[7],
                player_9: players[8],
                player_10: players[9],
            },
        },
        terminal_colors: Some(TerminalColors([
            Some(bg),
            Some(error),
            Some(text),
            Some(dim),
            Some(text),
            Some(text),
            Some(dim),
            Some(text),
            Some(dim),
            Some(error),
            Some(text),
            Some(text),
            Some(text),
            Some(text),
            Some(text),
            Some(text),
        ])),
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct HexColor(u8, u8, u8);

impl From<HexColor> for (u8, u8, u8) {
    fn from(e: HexColor) -> (u8, u8, u8) {
        let HexColor(r, g, b) = e;
        (r, g, b)
    }
}

pub struct HexColorVisitor();

impl<'de> Visitor<'de> for HexColorVisitor {
    type Value = HexColor;

    fn expecting(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
        write!(formatter, "a hex color in the format #RGB or #RRGGBB")
    }

    fn visit_str<E>(self, s: &str) -> Result<Self::Value, E>
    where
        E: Error,
    {
        if let Some(stripped) = s.strip_prefix('#') {
            return self.visit_str(stripped);
        }

        if s.len() == 3 {
            Ok(HexColor(
                u8::from_str_radix(&s[0..1], 16).map_err(E::custom)? * 0x11,
                u8::from_str_radix(&s[1..2], 16).map_err(E::custom)? * 0x11,
                u8::from_str_radix(&s[2..3], 16).map_err(E::custom)? * 0x11,
            ))
        } else if s.len() == 6 {
            Ok(HexColor(
                u8::from_str_radix(&s[0..2], 16).map_err(E::custom)?,
                u8::from_str_radix(&s[2..4], 16).map_err(E::custom)?,
                u8::from_str_radix(&s[4..6], 16).map_err(E::custom)?,
            ))
        } else {
            Err(Error::custom(
                "Hex color must be of form \"#RGB\" or \"#RRGGBB\"",
            ))
        }
    }
}

impl<'de> Deserialize<'de> for HexColor {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        deserializer.deserialize_str(HexColorVisitor())
    }
}
impl Serialize for HexColor {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        serializer.serialize_str(format!("{:02X}{:02X}{:02X}", self.0, self.1, self.2).as_str())
    }
}

#[cfg(test)]
#[path = "./unit/theme_test.rs"]
mod theme_test;
