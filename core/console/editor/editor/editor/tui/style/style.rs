//! One job: the style roles of the terminal, turned into SGR.
//!
//! A role is a name such as "text", "dim", "error" or "bg". Its value comes
//! from the active style file, else from the defaults below. A value is a
//! colour name ("red", "white", ...), a hex colour ("#6e6e6e"), or "none".
//! From a value this module makes the escape a terminal reads: the color
//! names become the 30..37/90..97 numbers (plus ten for a background), a hex
//! colour becomes a 38;2 or 48;2 triple, and "none" becomes nothing.
//!
//! The style file is read again only when it changed, checked at most every
//! 150 ms, so drawing a frame asks for a role and gets it from memory.
#![allow(dead_code)]

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

/// The SGR that turns every style off again.
pub const RESET: &str = "\x1b[0m";

/// What a role is when the style file says nothing about it.
fn default_of(role: &str) -> Option<&'static str> {
    match role {
        "text" => Some("white"),
        "dim" => Some("#6e6e6e"),
        "error" => Some("red"),
        "bg" => Some("none"),
        _ => None,
    }
}

/// The colour name as the terminal's foreground number.
fn name_number(value: &str) -> Option<u8> {
    match value {
        "black" => Some(30),
        "red" => Some(31),
        "green" => Some(32),
        "yellow" => Some(33),
        "blue" => Some(34),
        "magenta" => Some(35),
        "cyan" => Some(36),
        "white" => Some(97),
        "gray" => Some(90),
        _ => None,
    }
}

/// The colour name as red, green and blue.
fn name_rgb(value: &str) -> Option<(u8, u8, u8)> {
    match value {
        "black" => Some((0, 0, 0)),
        "red" => Some((220, 40, 40)),
        "green" => Some((40, 200, 40)),
        "yellow" => Some((220, 200, 40)),
        "blue" => Some((60, 100, 230)),
        "magenta" => Some((200, 60, 200)),
        "cyan" => Some((40, 200, 200)),
        "white" => Some((255, 255, 255)),
        "gray" => Some((110, 110, 110)),
        _ => None,
    }
}

/// #RRGGBB, the only hex shape a style value may have.
fn hex_rgb(value: &str) -> Option<(u8, u8, u8)> {
    let bytes = value.as_bytes();
    if bytes.len() != 7 || bytes[0] != b'#' {
        return None;
    }
    if !bytes[1..].iter().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let number = |at: usize| u8::from_str_radix(&value[at..at + 2], 16).ok();
    Some((number(1)?, number(3)?, number(5)?))
}

/// A colour value as red, green and blue: a hex colour or a colour name.
fn rgb_of(value: &str) -> Option<(u8, u8, u8)> {
    hex_rgb(value).or_else(|| name_rgb(value))
}

/// The SGR parameters of a value, or None when the value is no colour at all.
fn code(value: &str, background: bool) -> Option<String> {
    if value == "none" {
        return Some(String::new());
    }
    if let Some((r, g, b)) = hex_rgb(value) {
        return Some(format!(
            "\x1b[{};2;{};{};{}m",
            if background { 48 } else { 38 },
            r,
            g,
            b
        ));
    }
    if let Some(n) = name_number(value) {
        return Some(format!("\x1b[{}m", if background { n + 10 } else { n }));
    }
    None
}

/// One "key = value" line of a style file; other lines are ignored.
fn parse_line(line: &str) -> Option<(String, String)> {
    let rest = line.trim_start();
    let key_end = rest
        .find(|c: char| !(c.is_ascii_lowercase() || c == '-'))
        .unwrap_or(rest.len());
    if key_end == 0 {
        return None;
    }
    let key = &rest[..key_end];
    let rest = rest[key_end..].trim_start();
    let rest = rest.strip_prefix('=')?;
    let rest = rest.trim_start();
    let value_end = rest.find(char::is_whitespace).unwrap_or(rest.len());
    if value_end == 0 {
        return None;
    }
    let value = &rest[..value_end];
    if !rest[value_end..].trim().is_empty() {
        return None;
    }
    Some((key.to_string(), value.to_string()))
}

fn style_dir() -> Option<PathBuf> {
    if let Ok(named) = std::env::var("CONSOLE_STYLE_DIR") {
        let path = PathBuf::from(named);
        if path.is_dir() {
            return Some(path);
        }
    }
    let home = std::env::var("HOME").ok()?;
    let file = Path::new(&home)
        .join(".config")
        .join("run")
        .join("style-dir");
    let text = std::fs::read_to_string(file).ok()?;
    let path = PathBuf::from(text.trim());
    if path.is_dir() {
        Some(path)
    } else {
        None
    }
}

/// The style file the "active" file names, if the name is a plain one.
fn style_path_in(directory: &Path) -> Option<PathBuf> {
    let name = std::fs::read_to_string(directory.join("active")).ok()?;
    let name = name.trim();
    if name.is_empty() {
        return None;
    }
    if !name
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
    {
        return None;
    }
    Some(directory.join(format!("{}.style", name)))
}

fn style_path() -> Option<PathBuf> {
    style_path_in(&style_dir()?)
}

/// What tells one version of the style file from another: its path, its
/// modification time in seconds, and its size.
fn stamp_of(path: &Path) -> Option<(PathBuf, u64, u64)> {
    let meta = std::fs::metadata(path).ok()?;
    if !meta.is_file() {
        return None;
    }
    let modified = meta
        .modified()
        .ok()?
        .duration_since(UNIX_EPOCH)
        .ok()?
        .as_secs();
    Some((path.to_path_buf(), modified, meta.len()))
}

/// The stamp as one text, so a reader in another process can compare it.
fn stamp_text(stamp: &Option<(PathBuf, u64, u64)>) -> String {
    match stamp {
        Some((path, modified, size)) => {
            format!("{}|{}|{}", path.display(), modified, size)
        }
        None => String::new(),
    }
}

/// The style of one process: the values of the active file, and what they
/// were read from.
struct Styles {
    values: HashMap<String, String>,
    stamp: Option<(PathBuf, u64, u64)>,
    checked: Option<Instant>,
    version: u64,
}

impl Styles {
    fn new() -> Self {
        Styles {
            values: HashMap::new(),
            stamp: None,
            checked: None,
            version: 0,
        }
    }

    /// Read the style file again if it is not the one already read. The
    /// version counts every read, so a reader can tell that the values
    /// changed even when they came out the same.
    fn refresh_from(&mut self, path: Option<PathBuf>) -> bool {
        let stamp = path.as_deref().and_then(stamp_of);
        if stamp == self.stamp {
            return false;
        }
        self.stamp = stamp;
        self.values.clear();
        if let Some((path, _, _)) = &self.stamp {
            if let Ok(text) = std::fs::read_to_string(path) {
                for line in text.lines() {
                    if let Some((key, value)) = parse_line(line) {
                        self.values.insert(key, value);
                    }
                }
            }
        }
        self.version += 1;
        true
    }

    fn refresh(&mut self) -> bool {
        self.refresh_from(style_path())
    }

    /// The check is skipped while the last one is younger than 150 ms.
    fn maybe_refresh(&mut self) {
        let now = Instant::now();
        let due = match self.checked {
            None => true,
            Some(last) => now.duration_since(last).as_secs_f64() * 1000.0 > 150.0,
        };
        if due {
            self.checked = Some(now);
            self.refresh();
        }
    }

    fn value_of(&mut self, role: &str) -> String {
        self.maybe_refresh();
        match self.values.get(role) {
            Some(value) => value.clone(),
            None => default_of(role).unwrap_or("none").to_string(),
        }
    }

    fn sgr(&mut self, role: &str) -> String {
        let background = role == "bg";
        let value = self.value_of(role);
        code(&value, background)
            .or_else(|| code(default_of(role).unwrap_or("none"), background))
            .unwrap_or_default()
    }

    fn rgb(&mut self, role: &str) -> Option<(u8, u8, u8)> {
        let value = self.value_of(role);
        rgb_of(&value).or_else(|| rgb_of(default_of(role).unwrap_or("none")))
    }

    fn stamp(&mut self) -> u64 {
        self.maybe_refresh();
        self.version
    }

    fn file_text(&self) -> String {
        stamp_text(&self.stamp)
    }

    fn refresh_now(&mut self) -> (u64, bool) {
        let changed = self.refresh();
        (self.version, changed)
    }
}

fn shared() -> &'static Mutex<Styles> {
    static STYLES: OnceLock<Mutex<Styles>> = OnceLock::new();
    STYLES.get_or_init(|| Mutex::new(Styles::new()))
}

fn with<R>(ask: impl FnOnce(&mut Styles) -> R) -> R {
    ask(&mut shared().lock().unwrap_or_else(|poison| poison.into_inner()))
}

/// The SGR sequence of a role, "" when the role has no style.
pub fn sgr(role: &str) -> String {
    with(|styles| styles.sgr(role))
}

/// The red, green and blue of a role, if it has a colour.
pub fn rgb(role: &str) -> Option<(u8, u8, u8)> {
    with(|styles| styles.rgb(role))
}

/// The version of the style values; reading the file again moves it.
pub fn stamp() -> u64 {
    with(|styles| styles.stamp())
}

/// The file stamp of the last read: "" when no style file was found.
/// A reader compares it to tell a restarted process from a changed file.
pub fn file_stamp() -> String {
    with(|styles| styles.file_text())
}

/// Read the style file now; answers the version and whether it moved.
pub fn refresh_now() -> (u64, bool) {
    with(|styles| styles.refresh_now())
}

/// Text as its bytes in two hex digits each, so an escape can cross the
/// wire as plain text.
pub fn hex(text: &str) -> String {
    let mut out = String::with_capacity(text.len() * 2);
    for byte in text.bytes() {
        out.push_str(&format!("{:02x}", byte));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The environment is process wide, so the tests that set it take
    /// turns instead of running beside each other.
    static ENV_LOCK: Mutex<()> = Mutex::new(());

    fn sample_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("style-test-{}-{}", std::process::id(), name));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn write_style(dir: &Path, name: &str, text: &str) -> PathBuf {
        std::fs::write(dir.join("active"), name).unwrap();
        let path = dir.join(format!("{}.style", name));
        std::fs::write(&path, text).unwrap();
        path
    }

    #[test]
    fn the_defaults_make_the_usual_escapes() {
        let _held = ENV_LOCK.lock().unwrap_or_else(|poison| poison.into_inner());
        assert_eq!(RESET, "\x1b[0m");
        let mut styles = Styles::new();
        assert_eq!(styles.sgr("text"), "\x1b[97m");
        assert_eq!(styles.sgr("dim"), "\x1b[38;2;110;110;110m");
        assert_eq!(styles.sgr("error"), "\x1b[31m");
        assert_eq!(styles.sgr("bg"), "");
        assert_eq!(styles.sgr("no-such-role"), "");
        assert_eq!(styles.rgb("text"), Some((255, 255, 255)));
        assert_eq!(styles.rgb("dim"), Some((110, 110, 110)));
        assert_eq!(styles.rgb("error"), Some((220, 40, 40)));
        assert_eq!(styles.rgb("bg"), None);
        assert_eq!(styles.rgb("no-such-role"), None);
    }

    #[test]
    fn a_style_file_overrides_the_defaults() {
        let dir = sample_dir("overrides");
        let path = write_style(
            &dir,
            "mine",
            "text = #ff0000\nbg = blue\nerror = none\ndim = white\n",
        );
        let mut styles = Styles::new();
        assert!(styles.refresh_from(Some(path)));
        styles.checked = Some(Instant::now());
        assert_eq!(styles.sgr("text"), "\x1b[38;2;255;0;0m");
        assert_eq!(styles.sgr("bg"), "\x1b[44m");
        assert_eq!(styles.sgr("error"), "");
        assert_eq!(styles.sgr("dim"), "\x1b[97m");
        assert_eq!(styles.rgb("text"), Some((255, 0, 0)));
        assert_eq!(styles.rgb("bg"), Some((60, 100, 230)));
        // "none" has no colour of its own, so the default of the role shows.
        assert_eq!(styles.rgb("error"), Some((220, 40, 40)));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_bad_value_falls_back_to_the_default() {
        let dir = sample_dir("bad-value");
        let path = write_style(&dir, "odd", "text = purple\ndim = #12345\n");
        let mut styles = Styles::new();
        styles.refresh_from(Some(path));
        styles.checked = Some(Instant::now());
        assert_eq!(styles.sgr("text"), "\x1b[97m");
        assert_eq!(styles.sgr("dim"), "\x1b[38;2;110;110;110m");
        assert_eq!(styles.rgb("text"), Some((255, 255, 255)));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn reading_again_moves_the_version_only_when_the_file_changed() {
        let dir = sample_dir("version");
        let path = write_style(&dir, "count", "text = red\n");
        let mut styles = Styles::new();
        assert_eq!(styles.version, 0);
        assert!(styles.refresh_from(Some(path.clone())));
        assert_eq!(styles.version, 1);
        assert!(!styles.refresh_from(Some(path.clone())));
        assert_eq!(styles.version, 1);
        std::fs::write(&path, "text = green\n").unwrap();
        assert!(styles.refresh_from(Some(path)));
        assert_eq!(styles.version, 2);
        assert!(styles.file_text().contains("count.style|"));
        styles.checked = Some(Instant::now());
        assert_eq!(styles.sgr("text"), "\x1b[32m");
        // A file that is gone is a change too: the values go back to the defaults.
        std::fs::remove_file(dir.join("count.style")).unwrap();
        assert!(styles.refresh_from(Some(dir.join("count.style"))));
        assert_eq!(styles.version, 3);
        assert_eq!(styles.file_text(), "");
        styles.checked = Some(Instant::now());
        assert_eq!(styles.sgr("text"), "\x1b[97m");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_check_waits_150_ms() {
        let _held = ENV_LOCK.lock().unwrap_or_else(|poison| poison.into_inner());
        let dir = sample_dir("checked");
        let path = write_style(&dir, "lag", "text = red\n");
        let old = std::env::var("CONSOLE_STYLE_DIR").ok();
        std::env::set_var("CONSOLE_STYLE_DIR", &dir);
        let mut styles = Styles::new();
        // The first ask reads the file.
        assert_eq!(styles.value_of("text"), "red");
        assert_eq!(styles.version, 1);
        // Younger than 150 ms: the file is not read, the old value stays.
        std::fs::write(&path, "text = green\n").unwrap();
        assert_eq!(styles.value_of("text"), "red");
        assert_eq!(styles.version, 1);
        // Older than 150 ms: the file is read and the value changes.
        styles.checked = Some(Instant::now() - std::time::Duration::from_millis(151));
        assert_eq!(styles.value_of("text"), "green");
        assert_eq!(styles.version, 2);
        match old {
            Some(value) => std::env::set_var("CONSOLE_STYLE_DIR", value),
            None => std::env::remove_var("CONSOLE_STYLE_DIR"),
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_active_file_names_the_style() {
        let dir = sample_dir("active");
        assert_eq!(style_path_in(&dir), None);
        std::fs::write(dir.join("active"), "  plain-name_2 \n").unwrap();
        assert_eq!(style_path_in(&dir), Some(dir.join("plain-name_2.style")));
        std::fs::write(dir.join("active"), "../escape\n").unwrap();
        assert_eq!(style_path_in(&dir), None);
        std::fs::write(dir.join("active"), "\n").unwrap();
        assert_eq!(style_path_in(&dir), None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_line_is_a_key_and_a_value() {
        assert_eq!(
            parse_line("text = white"),
            Some(("text".to_string(), "white".to_string()))
        );
        assert_eq!(
            parse_line("  my-role\t=\t#00ff00  "),
            Some(("my-role".to_string(), "#00ff00".to_string()))
        );
        assert_eq!(parse_line("# a comment"), None);
        assert_eq!(parse_line("text=two words"), None);
        assert_eq!(parse_line("Text = white"), None);
        assert_eq!(parse_line("text ="), None);
        assert_eq!(parse_line("= white"), None);
    }

    #[test]
    fn every_value_becomes_its_escape() {
        assert_eq!(code("none", false), Some(String::new()));
        assert_eq!(code("red", false), Some("\x1b[31m".to_string()));
        assert_eq!(code("red", true), Some("\x1b[41m".to_string()));
        assert_eq!(code("white", false), Some("\x1b[97m".to_string()));
        assert_eq!(code("white", true), Some("\x1b[107m".to_string()));
        assert_eq!(
            code("#0a141e", false),
            Some("\x1b[38;2;10;20;30m".to_string())
        );
        assert_eq!(
            code("#0a141e", true),
            Some("\x1b[48;2;10;20;30m".to_string())
        );
        assert_eq!(code("#GGGGGG", false), None);
        assert_eq!(code("purple", false), None);
    }

    #[test]
    fn text_crosses_the_wire_as_hex() {
        assert_eq!(hex(""), "");
        assert_eq!(hex("\x1b[31m"), "1b5b33316d");
        assert_eq!(hex("ok"), "6f6b");
    }

    #[test]
    fn the_public_answers_read_the_shared_style() {
        let _held = ENV_LOCK.lock().unwrap_or_else(|poison| poison.into_inner());
        let dir = sample_dir("shared");
        write_style(&dir, "shared", "text = cyan\n");
        let old = std::env::var("CONSOLE_STYLE_DIR").ok();
        std::env::set_var("CONSOLE_STYLE_DIR", &dir);
        {
            let mut styles = shared().lock().unwrap();
            *styles = Styles::new();
        }
        assert_eq!(sgr("text"), "\x1b[36m");
        assert_eq!(rgb("text"), Some((40, 200, 200)));
        let before = stamp();
        assert_eq!(stamp(), before);
        let before_file = file_stamp();
        assert!(before_file.contains("shared.style|"));
        let (after, changed) = refresh_now();
        assert_eq!((after, changed), (before, false));
        std::fs::write(dir.join("shared.style"), "text = yellow\n").unwrap();
        let (moved, changed) = refresh_now();
        assert!(changed);
        assert_eq!(moved, before + 1);
        assert_ne!(file_stamp(), before_file);
        assert_eq!(sgr("text"), "\x1b[33m");
        match old {
            Some(value) => std::env::set_var("CONSOLE_STYLE_DIR", value),
            None => std::env::remove_var("CONSOLE_STYLE_DIR"),
        }
        {
            let mut styles = shared().lock().unwrap();
            *styles = Styles::new();
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}
