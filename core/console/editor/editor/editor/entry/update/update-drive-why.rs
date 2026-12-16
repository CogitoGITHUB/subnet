//! Rust translation of `update-drive-why.rkt`.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

const WRAP_WIDTH: usize = 90;

// ---------------------------------------------------------------------------
// Process-wide configuration and helpers this file uses.
// ---------------------------------------------------------------------------

/// Rust equivalent of the `editor-root` parameter: a process-wide path that
/// can be changed at runtime. When it has not been set it falls back to the
/// `EDITOR_ROOT` environment variable and then to the current directory.
static EDITOR_ROOT: Mutex<Option<PathBuf>> = Mutex::new(None);

fn set_editor_root(root: Option<PathBuf>) {
    if let Ok(mut slot) = EDITOR_ROOT.lock() {
        *slot = root;
    }
}

fn editor_root() -> PathBuf {
    EDITOR_ROOT
        .lock()
        .ok()
        .and_then(|slot| slot.clone())
        .or_else(|| std::env::var_os("EDITOR_ROOT").map(PathBuf::from))
        .unwrap_or_else(|| std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")))
}

/// Return the last complete frame of a raw terminal capture.
///
/// A frame boundary is a hard redraw marker: a form feed or an erase-display
/// sequence. If the capture has none, a cursor-home sequence is used as the
/// boundary. The raw escape sequences inside the frame are kept for
/// `plain_screen`.
fn last_frame(screen: &str) -> String {
    const HARD: [&str; 3] = ["\u{0c}", "\u{1b}[2J", "\u{1b}[3J"];
    let mut start = 0;
    for sep in HARD {
        if let Some(i) = screen.rfind(sep) {
            start = start.max(i + sep.len());
        }
    }
    if start == 0 {
        if let Some(i) = screen.rfind("\u{1b}[H") {
            start = i + "\u{1b}[H".len();
        }
    }
    screen[start..].to_string()
}

/// Turn a raw terminal frame into plain text.
///
/// Escape sequences are removed, carriage returns move the cursor back to the
/// start of the line (so overstrikes replace earlier text), backspaces move it
/// one cell left, tabs advance to the next tab stop, and other control
/// characters are dropped.
fn plain_screen(frame: &str) -> String {
    let stripped = strip_ansi(frame);
    let mut out = String::with_capacity(stripped.len());
    for (i, line) in stripped.split('\n').enumerate() {
        if i > 0 {
            out.push('\n');
        }
        out.push_str(&render_line(line));
    }
    out
}

/// Text that is actually visible in a file dump: escape sequences and
/// non-printing control characters removed, with tabs and line breaks kept.
fn visible(file_text: &str) -> String {
    let stripped = strip_ansi(file_text);
    let mut out = String::with_capacity(stripped.len());
    for ch in stripped.chars() {
        match ch {
            '\r' => {}
            '\n' | '\t' => out.push(ch),
            c if c.is_control() => {}
            c => out.push(c),
        }
    }
    out
}

// ---------------------------------------------------------------------------
// The functions this file provides.
// ---------------------------------------------------------------------------

pub fn wrap_text(l: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut rest = l;
    loop {
        let mut count = 0;
        let mut cut = None;
        for (idx, _) in rest.char_indices() {
            if count == WRAP_WIDTH {
                cut = Some(idx);
                break;
            }
            count += 1;
        }
        match cut {
            Some(idx) => {
                out.push(rest[..idx].to_string());
                rest = &rest[idx..];
            }
            None => {
                out.push(rest.to_string());
                break;
            }
        }
    }
    out
}

pub fn err_where(scr: &str) -> Vec<String> {
    let Some(name) = find_err_name(scr) else {
        return Vec::new();
    };

    let root = editor_root().join("editor");
    let root_str = root.to_string_lossy();
    let rkts = find_rkt_files(&root);
    let quoted = format!("\"{}\"", name);

    let mut hit: Option<(PathBuf, Vec<String>, usize)> = None;
    for p in &rkts {
        let ls = file_to_lines(p);
        if let Some(i) = ls.iter().position(|l| l.contains(&quoted)) {
            hit = Some((p.clone(), ls, i));
            break;
        }
    }

    match hit {
        Some((p, ls, i)) => {
            let p_str = p.to_string_lossy();
            let rel = p_str
                .strip_prefix(root_str.as_ref())
                .unwrap_or(p_str.as_ref());
            let mut out = vec![format!(
                "    error {} comes from {} line {}:",
                name,
                rel,
                i + 1
            )];

            let lo = i.saturating_sub(4);
            let hi = (i + 5).min(ls.len());
            for l in &ls[lo..hi] {
                let t = l.trim();
                let t = if t.chars().count() > 70 {
                    t.chars().take(70).collect::<String>()
                } else {
                    t.to_string()
                };
                out.push(format!("    e {}", t));
            }
            out
        }
        None => vec![format!(
            "    error {} shown on screen, but no source file holds that name",
            name
        )],
    }
}

pub fn diagnose(code_file: &Path, out: &Path, out1: &Path) -> Vec<String> {
    let code = fs::read_to_string(code_file)
        .map(|s| s.trim().to_string())
        .unwrap_or_else(|_| "unknown".to_string());

    let raw = fs::read(out).unwrap_or_default();
    let raw_str = bytes_to_string_utf8(&raw);
    let frame = plain_screen(&last_frame(&raw_str));

    let mut lines: Vec<&str> = frame.split('\n').collect();
    if lines.len() > 10 {
        lines = lines.split_off(lines.len() - 10);
    }

    let mut result = vec![
        format!(
            "    cause: exit code {}{}",
            code,
            if code == "124" {
                " = killed, the editor did not quit after q within 15 s"
            } else {
                ""
            }
        ),
        format!(
            "    mid frame: {}",
            if out1.exists() {
                "saved"
            } else {
                "MISSING, the editor produced nothing in 4 s"
            }
        ),
        "    last frame at the end:".to_string(),
    ];

    for l in lines {
        for w in wrap_text(l) {
            result.push(format!("    > {}", w));
        }
    }
    result
}

pub fn seen_lines(shown: &[String], verdicts: &[(bool, String)], file_text: &str) -> Vec<String> {
    let mut out = vec!["    screen seen:".to_string()];

    for (i, l) in shown.iter().enumerate() {
        for w in wrap_text(&format!("    {} {}", i + 1, l)) {
            out.push(w);
        }
    }

    let has_file_verdict = verdicts
        .iter()
        .any(|(ok, msg)| !*ok && msg.starts_with("file "));

    if has_file_verdict {
        out.push("    file head:".to_string());
        for l in visible(file_text).split('\n').take(6) {
            for w in wrap_text(l) {
                out.push(format!("    f {}", w));
            }
        }
    }

    out
}

// ---------------------------------------------------------------------------
// Small std-only replacements for the Racket library calls used above.
// ---------------------------------------------------------------------------

/// `bytes->string/utf-8` with `#\?` as the replacement character.
fn bytes_to_string_utf8(bytes: &[u8]) -> String {
    let mut out = String::new();
    let mut rest = bytes;
    loop {
        match std::str::from_utf8(rest) {
            Ok(s) => {
                out.push_str(s);
                break;
            }
            Err(e) => {
                let valid = e.valid_up_to();
                out.push_str(std::str::from_utf8(&rest[..valid]).unwrap());
                out.push('?');
                let bad = e.error_len().unwrap_or(rest.len() - valid);
                rest = &rest[valid + bad..];
            }
        }
    }
    out
}

/// Remove ANSI/VT escape sequences (CSI, OSC, DCS and short escapes).
fn strip_ansi(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut chars = input.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '\u{1b}' {
            out.push(c);
            continue;
        }
        match chars.next() {
            // CSI: parameters/intermediates followed by a final byte.
            Some('[') => {
                for n in chars.by_ref() {
                    if ('@'..='~').contains(&n) {
                        break;
                    }
                }
            }
            // OSC: terminated by BEL or ST.
            Some(']') => {
                while let Some(n) = chars.next() {
                    if n == '\u{7}' {
                        break;
                    }
                    if n == '\u{1b}' {
                        if chars.peek() == Some(&'\\') {
                            chars.next();
                        }
                        break;
                    }
                }
            }
            // DCS/SOS/PM/APC strings: terminated by ST.
            Some('P') | Some('X') | Some('^') | Some('_') => {
                while let Some(n) = chars.next() {
                    if n == '\u{1b}' && chars.peek() == Some(&'\\') {
                        chars.next();
                        break;
                    }
                }
            }
            // Character-set designators take one more byte.
            Some('(') | Some(')') | Some('*') | Some('+') | Some('-') | Some('.') | Some('/') => {
                chars.next();
            }
            // Any other escape is a two-byte sequence.
            Some(_) | None => {}
        }
    }
    out
}

/// Draw one terminal line, honouring carriage return, backspace and tabs.
fn render_line(line: &str) -> String {
    let mut cells: Vec<char> = Vec::new();
    let mut cursor = 0usize;
    for ch in line.chars() {
        match ch {
            '\r' => cursor = 0,
            '\u{8}' => cursor = cursor.saturating_sub(1),
            '\t' => {
                let width = 8 - (cursor % 8);
                for _ in 0..width {
                    if cursor < cells.len() {
                        cells[cursor] = ' ';
                    } else {
                        cells.push(' ');
                    }
                    cursor += 1;
                }
            }
            c if c.is_control() => {}
            c => {
                if cursor < cells.len() {
                    cells[cursor] = c;
                } else {
                    cells.push(c);
                }
                cursor += 1;
            }
        }
    }
    cells.into_iter().collect()
}

/// First match of `#px"err-[a-z]+(-[a-z]+)*"`, if any.
fn find_err_name(scr: &str) -> Option<&str> {
    let bytes = scr.as_bytes();
    let mut i = 0;
    while i + 4 <= bytes.len() {
        if &bytes[i..i + 4] == b"err-" {
            let mut j = i + 4;
            let letters_start = j;
            while j < bytes.len() && bytes[j].is_ascii_lowercase() {
                j += 1;
            }
            if j > letters_start {
                loop {
                    if j + 1 < bytes.len() && bytes[j] == b'-' && bytes[j + 1].is_ascii_lowercase()
                    {
                        j += 1;
                        while j < bytes.len() && bytes[j].is_ascii_lowercase() {
                            j += 1;
                        }
                    } else {
                        break;
                    }
                }
                return scr.get(i..j);
            }
        }
        i += 1;
    }
    None
}

/// Recursive equivalent of `find-files` for the `#rx"[.]rkt$"` predicate.
fn find_rkt_files(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        let Ok(entries) = fs::read_dir(&d) else {
            continue;
        };
        for entry in entries.flatten() {
            let p = entry.path();
            if p.is_dir() {
                stack.push(p);
            } else if p.to_string_lossy().ends_with(".rkt") {
                out.push(p);
            }
        }
    }
    out
}

/// `file->lines`, returning an empty list when the file cannot be read.
fn file_to_lines(p: &Path) -> Vec<String> {
    fs::read_to_string(p)
        .map(|s| s.lines().map(str::to_string).collect())
        .unwrap_or_default()
}
