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
            Ok(bytes) => String::from_utf8_lossy(&bytes).chars().take(20000).collect(),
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
fn view_of(_path: &Path, _journal: &Path, _width: usize) -> String {
    todo!("provided by the host bridge (host-shared.rkt)")
}

// Comes from machine/directories-shared.rkt; the journal path for a file.
fn journal_path_for(_path: &Path) -> PathBuf {
    todo!("provided by directories-shared.rkt")
}
