//! Rust translation of `update-evidence.rkt`.
//!
//! Functions that live in the other update modules (`update-table.rkt` and
//! `update-screen.rkt`) are only declared as stubs at the bottom of this file:
//! this translation covers one file.

use std::fs;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// The last evidence report, kept across calls: a mutable cell shared by the
/// whole program, holding a list of report lines.
pub static LAST_EVIDENCE: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// Count non-overlapping occurrences of the literal byte pattern `pat` in `raw`.
///
/// Racket: `(length (regexp-match* (byte-regexp (regexp-quote pat)) raw))`.
pub fn count_bytes(pat: &[u8], raw: &[u8]) -> usize {
    if pat.is_empty() {
        return 0;
    }
    let mut count = 0;
    let mut i = 0;
    while i + pat.len() <= raw.len() {
        if &raw[i..i + pat.len()] == pat {
            count += 1;
            i += pat.len();
        } else {
            i += 1;
        }
    }
    count
}

/// The tail of this run's trace, as report lines.
pub fn trace_tail(start: u64, n: usize) -> Vec<String> {
    match read_trace(start) {
        Err(_) => vec!["    trace of this run: unreadable".to_string()],
        Ok(bs) => {
            let ls: Vec<String> = if bs.is_empty() {
                Vec::new()
            } else {
                split_literal(&bytes_to_string(&bs, '?'), "\n")
            };
            let mut rows = vec![format!(
                "    trace of this run, last {} of {} lines (go-on #f ends a session):",
                n,
                ls.len()
            )];
            for l in last_n(&ls, n) {
                rows.push(match parse_trace_line(l) {
                    Some((ms, pending, go_on)) => {
                        format!("    t keys {} {}ms go-on {}", pending, ms, go_on)
                    }
                    None => l.clone(),
                });
            }
            rows
        }
    }
}

/// Open the trace file, jump to `start` and read up to 100000 bytes from there.
fn read_trace(start: u64) -> std::io::Result<Vec<u8>> {
    let mut file = fs::File::open(trace_file())?;
    file.seek(SeekFrom::Start(start))?;
    let mut buf = vec![0u8; 100_000];
    let read = file.read(&mut buf)?;
    buf.truncate(read);
    Ok(buf)
}

/// Does the screen after key `i` contain `txt`?
pub fn key_frame_has(dir: &Path, i: usize, txt: &str) -> bool {
    let raw = fs::read(dir.join(format!("s{}.bin", i))).unwrap_or_default();
    let frame = last_frame(&bytes_to_string(&raw, '?'));
    plain_screen(&frame).contains(txt)
}

/// One line per key: the first lines of the screen it produced.
pub fn key_heads(dir: &Path, names: &[String]) -> Vec<String> {
    names
        .iter()
        .enumerate()
        .map(|(i, n)| {
            let raw = fs::read(dir.join(format!("s{}.bin", i))).unwrap_or_default();
            let scr = plain_screen(&last_frame(&bytes_to_string(&raw, '?')));
            let ls: Vec<String> = split_literal(&scr, "\n")
                .into_iter()
                .map(|l| box_chars_to_space(&l).trim().to_string())
                .filter(|l| has_three_letters(l))
                .collect();
            let heads: Vec<String> = first_n(&ls, 3)
                .iter()
                .map(|l| take_chars(l.as_str(), 28))
                .collect();
            format!("    screen after {} {}: {}", i, n, heads.join(" / "))
        })
        .collect()
}

/// The evidence report for one run.
pub fn evidence_lines(
    dir: &Path,
    out: &Path,
    lines: &[Vec<String>],
    verdicts: &[(bool, String)],
    _screen: &str,
    trace_start: u64,
) -> Vec<String> {
    let raw = fs::read(out).unwrap_or_default();
    let text = bytes_to_string(&raw, '?');
    let code = match fs::read_to_string(dir.join("code.txt")) {
        Ok(s) => s.trim().to_string(),
        Err(_) => "unknown".to_string(),
    };
    let starts = count_bytes(b"\x1b[?1049h", &raw);
    let ends = count_bytes(b"\x1b[?1049l", &raw);
    let parts: Vec<String> = text
        .split("\x1b[?2026h")
        .skip(1)
        .map(str::to_string)
        .collect();
    let odd: Vec<&String> = parts
        .iter()
        .filter(|p| !p.starts_with("\x1b[H"))
        .collect();
    let last_odd = parts
        .last()
        .map_or(false, |p| !p.starts_with("\x1b[H"));
    let names: Vec<String> = line_values(lines, "keys")
        .join(" ")
        .split_whitespace()
        .map(str::to_string)
        .collect();
    let everything = plain_screen(&text);
    let no_fail = verdicts.iter().all(|v| v.0);
    const CONTAINS: &str = "screen contains ";
    let missing: Vec<String> = verdicts
        .iter()
        .filter(|v| !v.0 && v.1.starts_with(CONTAINS))
        .map(|v| v.1.strip_prefix(CONTAINS).unwrap_or("").to_string())
        .collect();
    let lacks_failed = verdicts
        .iter()
        .any(|v| !v.0 && v.1.starts_with("screen lacks "));
    let key_rows: Vec<String> = key_modes(dir, &names)
        .iter()
        .map(|l| format!("    {}", l.split(" | ").next().unwrap_or("").trim()))
        .collect();
    let numbered: Vec<(usize, &String)> = parts
        .iter()
        .enumerate()
        .map(|(i, p)| (i + 1, p))
        .collect();
    let frame_rows: Vec<String> = last_n(&numbered, 8)
        .iter()
        .map(|(i, p)| {
            let t = plain_screen(p.as_str());
            let mode = frame_mode(&t).unwrap_or_else(|| "none".to_string());
            format!(
                "    frame {} starts {} len {} mode {}",
                i,
                visible(&take_chars(p.as_str(), 6)),
                t.chars().count(),
                mode
            )
        })
        .collect();
    let missing_lines: Vec<String> = missing
        .iter()
        .map(|t| {
            let after: Vec<String> = names
                .iter()
                .enumerate()
                .filter(|(i, _)| key_frame_has(dir, *i, t))
                .map(|(i, n)| format!("{} {}", i, n))
                .collect();
            format!(
                "    expected text {:?}: seen after keys [{}]; anywhere in the output: {}",
                t,
                after.join(", "),
                if everything.contains(t.as_str()) {
                    "yes"
                } else {
                    "NO, never drawn"
                }
            )
        })
        .collect();
    let next = if code != "0" {
        format!(
            "    NEXT: the run ended with {}, not 0: read the cause line, then the trace and the last frames above",
            code
        )
    } else if last_odd {
        "    NEXT: the final frame does not start with ESC[H, so last-frame skips it and the report shows an older screen: fix last-frame in update.rkt".to_string()
    } else if missing
        .iter()
        .any(|t| !everything.contains(t.as_str()))
    {
        "    NEXT: an expected text was never drawn in this run: read the key bindings, the mode rows and the trace above".to_string()
    } else if !missing.is_empty() {
        "    NEXT: the expected text was drawn after some key but is gone at the end: a later key or session replaced it, see the seen after keys lists".to_string()
    } else if lacks_failed {
        "    NEXT: a text that must be gone is still on the last frame: the key that should remove it did nothing, see the mode rows and the trace".to_string()
    } else if no_fail {
        format!(
            "    NEXT: nothing failed to draw; sessions started {}, ended {}. If the keys should open another page and only one session started, no page opened: read the go-on values in the trace",
            starts, ends
        )
    } else {
        "    NEXT: read the failed lines above against the screen seen".to_string()
    };

    let mut result = vec![
        format!(
            "    evidence: sessions started {}, ended {}, frames drawn {}, frames without ESC[H start {}, exit {}",
            starts,
            ends,
            parts.len(),
            odd.len(),
            code
        ),
        "    frames per key and the mode after it:".to_string(),
    ];
    result.extend(key_rows);
    result.extend(key_heads(dir, &names));
    result.push("    last frames of the whole run:".to_string());
    result.extend(frame_rows);
    result.extend(missing_lines);
    result.extend(trace_tail(trace_start, 20));
    result.push(next);
    result
}

// ---------------------------------------------------------------------------
// Small helpers (Racket's racket/list, racket/string and regexps, std only)
// ---------------------------------------------------------------------------

fn last_n<T>(v: &[T], n: usize) -> &[T] {
    &v[v.len().saturating_sub(n)..]
}

fn first_n<T>(v: &[T], n: usize) -> &[T] {
    &v[..v.len().min(n)]
}

/// Racket `string-split` with a literal separator: empty pieces are dropped.
fn split_literal(s: &str, sep: &str) -> Vec<String> {
    s.split(sep)
        .filter(|p| !p.is_empty())
        .map(str::to_string)
        .collect()
}

/// Racket `bytes->string/utf-8` with an explicit replacement character.
fn bytes_to_string(bytes: &[u8], replacement: char) -> String {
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
                out.push(replacement);
                match e.error_len() {
                    Some(len) => rest = &rest[valid + len..],
                    None => break,
                }
            }
        }
    }
    out
}

/// `^[0-9.]+ act-on ([0-9]+)[0-9.]* ms pending (.*) go-on (.*)$`
/// Returns `(ms, pending, go_on)`.
fn parse_trace_line(line: &str) -> Option<(String, String, String)> {
    let mut end = 0;
    for (i, c) in line.char_indices() {
        if c.is_ascii_digit() || c == '.' {
            end = i + 1;
        } else {
            break;
        }
    }
    if end == 0 {
        return None;
    }
    let rest = line[end..].strip_prefix(" act-on ")?;

    let mut end = 0;
    for (i, c) in rest.char_indices() {
        if c.is_ascii_digit() {
            end = i + 1;
        } else {
            break;
        }
    }
    if end == 0 {
        return None;
    }
    let ms = rest[..end].to_string();
    let rest = &rest[end..];

    let mut skip = 0;
    for (i, c) in rest.char_indices() {
        if c.is_ascii_digit() || c == '.' {
            skip = i + 1;
        } else {
            break;
        }
    }
    let rest = rest[skip..].strip_prefix(" ms pending ")?;

    let at = rest.rfind(" go-on ")?;
    Some((
        ms,
        rest[..at].to_string(),
        rest[at + " go-on ".len()..].to_string(),
    ))
}

/// Replace each run of box-drawing characters with one space.
fn box_chars_to_space(s: &str) -> String {
    const BOX: &[char] = &[
        '│', '╭', '╮', '╰', '╯', '├', '┤', '┬', '┴', '┼', '─', '●',
    ];
    let mut out = String::new();
    let mut in_run = false;
    for c in s.chars() {
        if BOX.contains(&c) {
            if !in_run {
                out.push(' ');
                in_run = true;
            }
        } else {
            out.push(c);
            in_run = false;
        }
    }
    out
}

/// `[A-Za-z]{3}`
fn has_three_letters(s: &str) -> bool {
    s.as_bytes()
        .windows(3)
        .any(|w| w.iter().all(|b| b.is_ascii_alphabetic()))
}

/// Racket `(substring s 0 n)` when `n` is shorter than the string.
fn take_chars(s: &str, n: usize) -> String {
    s.chars().take(n).collect()
}

/// `[╭├]─┤? ([a-z]+( [a-z]+)?) \[`
fn frame_mode(t: &str) -> Option<String> {
    let chars: Vec<char> = t.chars().collect();
    for i in 0..chars.len() {
        if !(chars[i] == '╭' || chars[i] == '├') || chars.get(i + 1) != Some(&'─') {
            continue;
        }
        let mut j = i + 2;
        if chars.get(j) == Some(&'┤') {
            j += 1;
        }
        if chars.get(j) != Some(&' ') {
            continue;
        }
        j += 1;
        let word_start = j;
        while j < chars.len() && chars[j].is_ascii_lowercase() {
            j += 1;
        }
        if j == word_start {
            continue;
        }
        let word_end = j;
        // Long form: group 1 is two words.
        if chars.get(j) == Some(&' ') {
            let mut k = j + 1;
            let second_start = k;
            while k < chars.len() && chars[k].is_ascii_lowercase() {
                k += 1;
            }
            if k > second_start && chars.get(k) == Some(&' ') && chars.get(k + 1) == Some(&'[') {
                return Some(chars[word_start..k].iter().collect());
            }
        }
        // Short form: group 1 is one word.
        if chars.get(word_end) == Some(&' ') && chars.get(word_end + 1) == Some(&'[') {
            return Some(chars[word_start..word_end].iter().collect());
        }
    }
    None
}

// ---------------------------------------------------------------------------
// From update-table.rkt / update-screen.rkt: not part of this file.
// ---------------------------------------------------------------------------

fn last_frame(screen: &str) -> String {
    let _ = screen;
    unimplemented!("defined in update-screen.rkt")
}

fn plain_screen(screen: &str) -> String {
    let _ = screen;
    unimplemented!("defined in update-screen.rkt")
}

fn visible(s: &str) -> String {
    let _ = s;
    unimplemented!("defined in update-screen.rkt")
}

// The row type of the update table is defined in update-table.rkt;
// &[Vec<String>] is only the nearest Rust shape.
fn line_values(lines: &[Vec<String>], key: &str) -> Vec<String> {
    let _ = (lines, key);
    unimplemented!("defined in update-table.rkt")
}

fn key_modes(dir: &Path, names: &[String]) -> Vec<String> {
    let _ = (dir, names);
    unimplemented!("defined in update-table.rkt")
}

fn trace_file() -> PathBuf {
    unimplemented!("defined in update-table.rkt or update-screen.rkt")
}
