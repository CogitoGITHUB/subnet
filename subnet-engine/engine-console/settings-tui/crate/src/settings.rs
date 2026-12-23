//! The rows shown in the settings tab and how they are read from and written
//! to the layout settings file.

use std::collections::{HashMap, HashSet};
use std::env;
use std::fs;
use std::io::{self, Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::path::PathBuf;
use std::sync::mpsc::Sender;
use std::time::{Duration, SystemTime};

use crate::style::home;

/// One editable setting.
pub struct Row {
    pub key: &'static str,
    pub label: &'static str,
    pub min: Option<f64>,
    pub max: Option<f64>,
    pub step: f64,
    pub default: &'static str,
    pub description: &'static str,
}

pub const ROWS: [Row; 20] = [
    Row {
        key: "width",
        label: "card width",
        min: Some(120.0),
        max: Some(480.0),
        step: 8.0,
        default: "240",
        description: "width of a card",
    },
    Row {
        key: "height",
        label: "card height",
        min: Some(40.0),
        max: Some(240.0),
        step: 4.0,
        default: "76",
        description: "height of a card",
    },
    Row {
        key: "curve",
        label: "arrow curve",
        min: Some(0.05),
        max: Some(1.0),
        step: 0.05,
        default: "0.5",
        description: "where arrows bend",
    },
    Row {
        key: "gap",
        label: "gap",
        min: Some(4.0),
        max: Some(100.0),
        step: 2.0,
        default: "24",
        description: "space between boxes",
    },
    Row {
        key: "stepx",
        label: "step x",
        min: Some(120.0),
        max: Some(600.0),
        step: 8.0,
        default: "264",
        description: "column distance",
    },
    Row {
        key: "stepy",
        label: "step y",
        min: Some(40.0),
        max: Some(300.0),
        step: 4.0,
        default: "100",
        description: "row distance",
    },
    Row {
        key: "margin",
        label: "margin",
        min: Some(10.0),
        max: Some(600.0),
        step: 10.0,
        default: "200",
        description: "free space around",
    },
    Row {
        key: "pad",
        label: "box pad",
        min: Some(4.0),
        max: Some(60.0),
        step: 2.0,
        default: "16",
        description: "space inside a box",
    },
    Row {
        key: "head",
        label: "box head",
        min: Some(20.0),
        max: Some(140.0),
        step: 2.0,
        default: "56",
        description: "height of a box title",
    },
    Row {
        key: "padv",
        label: "text pad v",
        min: Some(1.0),
        max: Some(40.0),
        step: 1.0,
        default: "10",
        description: "card padding top",
    },
    Row {
        key: "padh",
        label: "text pad h",
        min: Some(1.0),
        max: Some(40.0),
        step: 1.0,
        default: "12",
        description: "card padding side",
    },
    Row {
        key: "titlesize",
        label: "title size",
        min: Some(8.0),
        max: Some(40.0),
        step: 1.0,
        default: "15",
        description: "card title font",
    },
    Row {
        key: "descsize",
        label: "desc size",
        min: Some(8.0),
        max: Some(30.0),
        step: 1.0,
        default: "12",
        description: "description font",
    },
    Row {
        key: "labelsize",
        label: "label size",
        min: Some(8.0),
        max: Some(30.0),
        step: 1.0,
        default: "13",
        description: "box label font",
    },
    Row {
        key: "zoomcut",
        label: "zoom cut",
        min: Some(10.0),
        max: Some(100.0),
        step: 5.0,
        default: "50",
        description: "cards hide below %",
    },
    Row {
        key: "zoomband",
        label: "fade band",
        min: Some(10.0),
        max: Some(90.0),
        step: 5.0,
        default: "30",
        description: "fade width, % of cut",
    },
    Row {
        key: "zoomease",
        label: "ease",
        min: Some(4.0),
        max: Some(60.0),
        step: 2.0,
        default: "16",
        description: "zoom speed, low slow",
    },
    Row {
        key: "zoomwheel",
        label: "wheel",
        min: Some(1.0),
        max: Some(30.0),
        step: 1.0,
        default: "6",
        description: "wheel zoom speed",
    },
    Row {
        key: "scope",
        label: "scope",
        min: None,
        max: None,
        step: 0.0,
        default: "demo/",
        description: "folder shown, or all",
    },
    Row {
        key: "notify",
        label: "notify",
        min: Some(0.0),
        max: Some(1.0),
        step: 1.0,
        default: "1",
        description: "alert when a long command ends",
    },
];

/// The groups of rows, in the order they are shown.
pub const GROUPS: [(&str, &[&str]); 7] = [
    ("cards", &["width", "height"]),
    ("zoom", &["zoomcut", "zoomband", "zoomease", "zoomwheel"]),
    ("arrows", &["curve"]),
    (
        "spacing",
        &["gap", "stepx", "stepy", "margin", "pad", "head"],
    ),
    (
        "text",
        &["padv", "padh", "titlesize", "descsize", "labelsize"],
    ),
    ("scope", &["scope"]),
    ("shell", &["notify"]),
];

/// Values that live in `~/.config/run/shell-settings` instead of the layout.
const SHELL_KEYS: [&str; 1] = ["notify"];

pub fn row(key: &str) -> Option<&'static Row> {
    ROWS.iter().find(|row| row.key == key)
}

/// Every row key, group by group.
pub fn order() -> Vec<&'static str> {
    GROUPS
        .iter()
        .flat_map(|(_, keys)| keys.iter().copied())
        .collect()
}

/// The result of typing a value.
pub enum Commit {
    Done,
    NotANumber,
    Empty,
}

/// The loaded settings, with their file locations.
pub struct Settings {
    pub path: PathBuf,
    shell_path: PathBuf,
    values: HashMap<String, String>,
    mtime: Option<SystemTime>,
}

impl Settings {
    pub fn load(path: PathBuf) -> Self {
        let mut settings = Self {
            path,
            shell_path: shell_path(),
            values: HashMap::new(),
            mtime: None,
        };
        settings.reset();
        settings.read_all();
        settings.mtime = settings.stamp();
        settings
    }

    pub fn value(&self, key: &str) -> &str {
        self.values.get(key).map(String::as_str).unwrap_or("")
    }

    pub fn num(&self, key: &str) -> f64 {
        self.values
            .get(key)
            .and_then(|value| value.parse::<f64>().ok())
            .unwrap_or(0.0)
    }

    fn reset(&mut self) {
        self.values.clear();
        for row in &ROWS {
            self.values
                .insert(row.key.to_string(), row.default.to_string());
        }
    }

    fn read_all(&mut self) {
        if let Ok(text) = fs::read_to_string(&self.shell_path) {
            self.read_lines(&text, true);
        }
        if let Ok(text) = fs::read_to_string(&self.path) {
            self.read_lines(&text, false);
        }
    }

    fn read_lines(&mut self, text: &str, shell: bool) {
        for line in text.lines() {
            let Some((key, value)) = parse_line(line) else {
                continue;
            };
            if !self.values.contains_key(&key) {
                continue;
            }
            if shell && !SHELL_KEYS.contains(&key.as_str()) {
                continue;
            }
            self.values.insert(key, value);
        }
    }

    fn stamp(&self) -> Option<SystemTime> {
        fs::metadata(&self.path)
            .and_then(|meta| meta.modified())
            .ok()
    }

    /// Reads the files again when the layout changed on disk.
    pub fn reload_if_changed(&mut self) -> bool {
        let stamp = self.stamp();
        if stamp == self.mtime {
            return false;
        }
        self.mtime = stamp;
        self.reset();
        self.read_all();
        true
    }

    /// Steps a numeric row by `direction` steps, clamped to its range; a
    /// non-numeric row toggles between its default and `all`.
    pub fn bump(&mut self, key: &str, direction: f64) {
        let Some(row) = row(key) else {
            return;
        };
        if let (Some(min), Some(max)) = (row.min, row.max) {
            let value = (self.num(key) + direction * row.step).clamp(min, max);
            self.values.insert(key.to_string(), fmt(value));
        } else {
            let next = if self.value(key) == "all" {
                row.default
            } else {
                "all"
            };
            self.values.insert(key.to_string(), next.to_string());
        }
    }

    /// Stores a typed value.
    pub fn commit(&mut self, key: &str, buf: &str) -> Commit {
        let Some(row) = row(key) else {
            return Commit::Done;
        };
        if let (Some(min), Some(max)) = (row.min, row.max) {
            return match buf.parse::<f64>() {
                Ok(number) if number.is_finite() => {
                    self.values
                        .insert(key.to_string(), fmt(number.clamp(min, max)));
                    Commit::Done
                }
                _ => Commit::NotANumber,
            };
        }
        if buf.is_empty() {
            Commit::Empty
        } else {
            self.values.insert(key.to_string(), buf.to_string());
            Commit::Done
        }
    }

    /// Writes the layout file and the shell settings, leaving every other
    /// line of the layout as it was.
    pub fn save(&self) -> io::Result<()> {
        let known: Vec<&str> = ROWS
            .iter()
            .filter(|row| !SHELL_KEYS.contains(&row.key))
            .map(|row| row.key)
            .collect();
        let text = fs::read_to_string(&self.path)?;
        let mut seen: HashSet<String> = HashSet::new();
        let mut lines: Vec<String> = Vec::new();
        for line in text.lines() {
            if let Some((key, _)) = parse_line(line) {
                if known.contains(&key.as_str()) {
                    seen.insert(key.clone());
                    lines.push(format!("{key}: {}", self.value(&key)));
                    continue;
                }
            }
            if line == "settings end" {
                for key in &known {
                    if !seen.contains(*key) {
                        lines.push(format!("{key}: {}", self.value(key)));
                    }
                }
            }
            lines.push(line.to_string());
        }
        let mut content = lines.join("\n");
        content.push('\n');
        fs::write(&self.path, content)?;
        self.save_shell()
    }

    fn save_shell(&self) -> io::Result<()> {
        if let Some(parent) = self.shell_path.parent() {
            fs::create_dir_all(parent)?;
        }
        let mut content = String::new();
        for key in SHELL_KEYS {
            content.push_str(key);
            content.push_str(": ");
            content.push_str(self.value(key));
            content.push('\n');
        }
        fs::write(&self.shell_path, content)
    }
}

/// Splits a `key: value` line.
fn parse_line(line: &str) -> Option<(String, String)> {
    let (key, rest) = line.split_once(':')?;
    if key.is_empty() || !key.chars().all(|c| c.is_ascii_lowercase()) {
        return None;
    }
    Some((key.to_string(), rest.trim().to_string()))
}

/// Formats a number the way the settings file stores it: at most two
/// decimals, whole numbers without a decimal point.
pub fn fmt(value: f64) -> String {
    let rounded = (value * 100.0).round_ties_even() / 100.0;
    if rounded.fract() == 0.0 {
        format!("{}", rounded as i64)
    } else {
        format!("{rounded}")
    }
}

/// A `▓░` bar of `width` cells for `value` between `min` and `max`.
pub fn bar(value: f64, min: f64, max: f64, width: usize) -> String {
    let fraction = ((value - min) / (max - min)).clamp(0.0, 1.0);
    let filled = (fraction * width as f64).round_ties_even() as usize;
    let mut bar = "▓".repeat(filled.min(width));
    bar.push_str(&"░".repeat(width.saturating_sub(filled)));
    bar
}

pub fn settings_path() -> PathBuf {
    console_root()
        .join("runfile")
        .join("layouts")
        .join("layout-settings.run")
}

/// `CONSOLE_ROOT`, else the content of `~/.local/state/console/root`, else the
/// current directory.
pub fn console_root() -> PathBuf {
    if let Some(root) = env::var_os("CONSOLE_ROOT") {
        if !root.is_empty() {
            return PathBuf::from(root);
        }
    }
    if let Some(home) = home() {
        let file = home
            .join(".local")
            .join("state")
            .join("console")
            .join("root");
        if let Ok(text) = fs::read_to_string(file) {
            let root = text.trim();
            if !root.is_empty() {
                return PathBuf::from(root);
            }
        }
    }
    env::current_dir().unwrap_or_else(|_| PathBuf::from("."))
}

fn shell_path() -> PathBuf {
    home()
        .unwrap_or_else(|| PathBuf::from("."))
        .join(".config")
        .join("run")
        .join("shell-settings")
}

/// Asks the running console to reload, in the background, and reports on
/// `done` whether it answered.
pub fn spawn_reload(done: Sender<bool>) {
    std::thread::spawn(move || {
        let _ = done.send(post_reload());
    });
}

fn post_reload() -> bool {
    let Ok(addr) = "127.0.0.1:8080".parse::<SocketAddr>() else {
        return false;
    };
    let Ok(mut stream) = TcpStream::connect_timeout(&addr, Duration::from_millis(300)) else {
        return false;
    };
    let _ = stream.set_read_timeout(Some(Duration::from_millis(700)));
    let request = concat!(
        "POST /cmd HTTP/1.1\r\n",
        "Host: 127.0.0.1:8080\r\n",
        "Content-Type: text/plain\r\n",
        "Content-Length: 6\r\n",
        "Connection: close\r\n",
        "\r\n",
        "reload"
    );
    if stream.write_all(request.as_bytes()).is_err() {
        return false;
    }
    let mut answer = [0u8; 64];
    matches!(stream.read(&mut answer), Ok(read) if read > 0)
}
