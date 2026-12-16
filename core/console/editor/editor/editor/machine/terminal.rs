//! Terminal helpers: saving/restoring the tty settings and querying the
//! terminal's window size, using `/usr/bin/stty`.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// Path of the `stty` executable.
pub const STTY: &str = "/usr/bin/stty";

/// How long a computed terminal size stays valid, in milliseconds.
pub const WINDOW_CACHE_MS: u128 = 2000;

const APP_NAME: &str = "editor";

/// The directory holding this program's persistent state.
pub fn state_dir() -> PathBuf {
    if let Some(dir) = std::env::var_os("XDG_STATE_HOME") {
        PathBuf::from(dir).join(APP_NAME)
    } else if let Some(home) = std::env::var_os("HOME") {
        PathBuf::from(home)
            .join(".local")
            .join("state")
            .join(APP_NAME)
    } else {
        PathBuf::from("/tmp").join(APP_NAME)
    }
}

/// Creates `path` and any missing parents.
pub fn ensure_dir(path: &Path) -> io::Result<()> {
    fs::create_dir_all(path)
}

/// File where the saved tty settings are kept.
pub fn settings_file() -> PathBuf {
    state_dir().join("terminal-settings")
}

fn stty_capture(args: &[&str]) -> String {
    match Command::new(STTY).args(args).output() {
        Ok(output) => String::from_utf8_lossy(&output.stdout).into_owned(),
        Err(_) => String::new(),
    }
}

fn stty_run(args: &[&str]) -> bool {
    Command::new(STTY)
        .args(args)
        .status()
        .map(|status| status.success())
        .unwrap_or(false)
}

/// The tty settings stored on disk, if any.
pub fn saved_settings() -> Option<String> {
    let path = settings_file();
    if path.exists() {
        fs::read_to_string(path)
            .ok()
            .map(|text| text.trim().to_string())
    } else {
        None
    }
}

/// The tty settings currently in effect, as `stty -g` reports them.
pub fn current_settings() -> String {
    stty_capture(&["-g"]).trim().to_string()
}

/// Saves the current tty settings and returns the saved value.
pub fn save_settings() -> Option<String> {
    let _ = ensure_dir(&state_dir());
    let value = current_settings();
    let _ = fs::write(settings_file(), value);
    saved_settings()
}

/// Restores the saved tty settings (if any) and removes the saved file.
pub fn restore_settings() -> Option<String> {
    let settings = saved_settings();
    if let Some(ref value) = settings {
        stty_run(&[value.as_str()]);
        let _ = fs::remove_file(settings_file());
    }
    settings
}

/// Puts the terminal into raw mode, saving the previous settings first.
pub fn raw_mode() -> Option<String> {
    let settings = save_settings();
    stty_run(&["-icanon", "-echo", "min", "1", "time", "0"]);
    settings
}

type Size = (u16, u16);

static WINDOW_CACHE: Mutex<Option<(Size, Instant)>> = Mutex::new(None);

/// The terminal's size as `(columns, rows)`, cached for [`WINDOW_CACHE_MS`].
pub fn terminal_size() -> Size {
    if let Ok(cache) = WINDOW_CACHE.lock() {
        if let Some((size, at)) = *cache {
            if at.elapsed() < Duration::from_millis(WINDOW_CACHE_MS as u64) {
                return size;
            }
        }
    }

    let size = ask_stty_for_size();
    if let Ok(mut cache) = WINDOW_CACHE.lock() {
        *cache = Some((size, Instant::now()));
    }
    size
}

fn ask_stty_for_size() -> Size {
    const FALLBACK: Size = (80, 24);

    let out = stty_capture(&["size"]);
    let parts: Vec<&str> = out.trim().split_whitespace().collect();
    if parts.len() != 2 {
        return FALLBACK;
    }

    let (Ok(rows), Ok(columns)) = (parts[0].parse::<f64>(), parts[1].parse::<f64>()) else {
        return FALLBACK;
    };
    if columns <= 0.0 || rows <= 0.0 {
        return FALLBACK;
    }
    (columns as u16, rows as u16)
}

/// Drops the cached terminal size.
pub fn size_forget() {
    if let Ok(mut cache) = WINDOW_CACHE.lock() {
        *cache = None;
    }
}
