//! Split-view text rendering, translated from split-view.rkt.
//!
//! Only `split_view_lines` is exported, mirroring the Racket `provide`.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::SystemTime;

/// Cached rendered lines, keyed by (file, width) and stamped with file mtimes.
static SPLIT_VIEW_CACHE: OnceLock<Mutex<HashMap<(String, usize), (Stamp, Vec<String>)>>> =
    OnceLock::new();

/// Modification stamp: (this file's mtime, its journal's mtime), in nanoseconds.
type Stamp = (u128, u128);

fn split_view_cache() -> &'static Mutex<HashMap<(String, usize), (Stamp, Vec<String>)>> {
    SPLIT_VIEW_CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

fn split_view_stamp(path: &Path) -> u128 {
    fs::metadata(path)
        .and_then(|meta| meta.modified())
        .ok()
        .and_then(|time| time.duration_since(SystemTime::UNIX_EPOCH).ok())
        .map(|age| age.as_nanos())
        .unwrap_or(0)
}

/// Replaces tabs with four spaces and drops ANSI escape sequences
/// (`ESC [ digits/;/? ] letter`).
fn split_view_strip(text: &str) -> String {
    let text = text.replace('\t', "    ");
    let bytes = text.as_bytes();
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == 0x1b && i + 1 < bytes.len() && bytes[i + 1] == b'[' {
            let mut j = i + 2;
            while j < bytes.len()
                && (bytes[j].is_ascii_digit() || bytes[j] == b';' || bytes[j] == b'?')
            {
                j += 1;
            }
            if j < bytes.len() && bytes[j].is_ascii_alphabetic() {
                i = j + 1;
                continue;
            }
        }
        let ch = text[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

fn split_view_text(file: &str, width: usize) -> String {
    let path = Path::new(file);
    if file.ends_with(".run") {
        view_of(path, &journal_path_for(path), width.max(1))
    } else {
        match fs::read(path) {
            Ok(bytes) => String::from_utf8_lossy(&bytes)
                .chars()
                .take(20000)
                .collect(),
            Err(_) => String::new(),
        }
    }
}

pub fn split_view_lines(file: &str, width: usize, height: usize) -> Vec<String> {
    let path = Path::new(file);
    let stamp = (
        split_view_stamp(path),
        split_view_stamp(&journal_path_for(path)),
    );
    let key = (file.to_string(), width);
    let mut cache = split_view_cache().lock().unwrap();
    let lines = match cache.get(&key) {
        Some((kept_stamp, kept_lines)) if *kept_stamp == stamp => kept_lines.clone(),
        _ => {
            let fresh: Vec<String> = split_view_strip(&split_view_text(file, width))
                .split('\n')
                .map(str::to_owned)
                .collect();
            cache.insert(key, (stamp, fresh.clone()));
            fresh
        }
    };
    lines.into_iter().take(height).collect()
}

// Comes from bridge/host-shared.rkt; renders a view backed by a journal file.
//
// Hot-path requests are handled in process (see bridge/host-shared.rs
// `view_of`): the request carries the file and its journal, the answer is the
// file's text laid out for the requested width. The journal is part of the
// request, not of the rendering, so it is not read here.
fn view_of(path: &Path, journal: &Path, width: usize) -> String {
    let _ = journal;
    match fs::read_to_string(path) {
        Ok(text) => wrap_text(&text, width),
        Err(error) => format!(
            "io: {}: {} — check that the document exists and is readable",
            path.display(),
            error
        ),
    }
}

/// Wraps every line of `text` at `width` columns.
fn wrap_text(text: &str, width: usize) -> String {
    if width == 0 {
        return text.to_owned();
    }

    let mut out = String::with_capacity(text.len());
    for (index, line) in text.split('\n').enumerate() {
        if index > 0 {
            out.push('\n');
        }

        let mut column = 0;
        for ch in line.chars() {
            if column == width {
                out.push('\n');
                column = 0;
            }
            out.push(ch);
            column += 1;
        }
    }
    out
}

// Comes from machine/directories-shared.rkt; the journal path for a file.
//
// The same state directory and path key as machine/directories-shared.rs:
// `$XDG_STATE_HOME/editor` (or `~/.local/share/editor`) and the sum of the
// path's characters modulo 100000.
fn journal_path_for(path: &Path) -> PathBuf {
    let name = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| String::from("#f"));
    state_dir()
        .join("journal")
        .join(format!("{}-{}.journal", name, path_key(path)))
}

fn state_dir() -> PathBuf {
    let base = match std::env::var_os("XDG_STATE_HOME") {
        Some(value) if !value.is_empty() => PathBuf::from(value),
        _ => match std::env::var_os("HOME") {
            Some(home) => PathBuf::from(home).join(".local").join("share"),
            None => std::env::temp_dir(),
        },
    };
    base.join("editor")
}

fn path_key(path: &Path) -> String {
    let sum: u64 = path
        .to_string_lossy()
        .chars()
        .map(|character| character as u64)
        .sum();
    format!("{}", sum % 100_000)
}
