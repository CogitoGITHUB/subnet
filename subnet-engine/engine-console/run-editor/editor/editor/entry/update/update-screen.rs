use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

// Shared cell backing `current-trace-file`; unset by default.
pub static CURRENT_TRACE_FILE: Mutex<Option<PathBuf>> = Mutex::new(None);

pub fn current_trace_file() -> Option<PathBuf> {
    CURRENT_TRACE_FILE
        .lock()
        .ok()
        .and_then(|guard| (*guard).clone())
}

pub fn set_current_trace_file(path: Option<PathBuf>) {
    if let Ok(mut guard) = CURRENT_TRACE_FILE.lock() {
        *guard = path;
    }
}

pub fn key_bytes(k: &str) -> &str {
    match k {
        "space" => " ",
        "escape" => "\u{001b}",
        "return" => "\r",
        "tab" => "\t",
        "backspace" => "\u{007f}",
        "up" => "\u{001b}[A",
        "down" => "\u{001b}[B",
        "right" => "\u{001b}[C",
        "left" => "\u{001b}[D",
        _ => k,
    }
}

pub fn line_values(lines: &[String], key: &str) -> Vec<String> {
    let prefix = format!("{key} ");
    lines
        .iter()
        .filter(|line| line.starts_with(&prefix))
        .map(|line| line[prefix.len()..].trim().to_string())
        .collect()
}

pub fn plain_screen(s: &str) -> String {
    let s = s.replace("\u{001b}[7m", "[");
    let s = s.replace("\u{001b}[27m", "]");
    strip_csi(&s).replace('\r', "")
}

fn strip_csi(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = String::with_capacity(s.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == 0x1b && bytes.get(i + 1) == Some(&b'[') {
            let mut j = i + 2;
            while j < bytes.len() && (bytes[j].is_ascii_digit() || matches!(bytes[j], b';' | b'?'))
            {
                j += 1;
            }
            if j < bytes.len() && bytes[j].is_ascii_alphabetic() {
                i = j + 1;
                continue;
            }
        }
        let ch = s[i..].chars().next().expect("valid char boundary");
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

pub fn last_frame(text: &str) -> &str {
    text.split("\u{001b}[?2026h")
        .filter(|part| part.starts_with("\u{001b}[H"))
        .last()
        .unwrap_or(text)
}

pub fn test_lines(path: &Path) -> std::io::Result<Vec<String>> {
    let text = std::fs::read_to_string(path)?;
    Ok(text
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(str::to_owned)
        .collect())
}

pub fn test_level(path: &Path) -> f64 {
    let lines = test_lines(path).unwrap_or_default();
    line_values(&lines, "level")
        .first()
        .and_then(|value| value.parse::<f64>().ok())
        .unwrap_or(2.0)
}

pub fn colour_rx(c: &str) -> &'static str {
    if c == "grey" {
        "\u{001b}[90m"
    } else {
        "\u{001b}[97m"
    }
}

pub fn judge(l: &str, screen: &str, file_text: &str, seconds: f64, rawf: &str) -> (bool, String) {
    if let Some(rest) = l.strip_prefix("expect ") {
        if let Some((target, rest)) = rest.split_once(' ') {
            if target == "screen" || target == "file" {
                if let Some((mode, needle)) = rest.split_once(' ') {
                    if mode == "contains" || mode == "lacks" {
                        let haystack = if target == "screen" {
                            screen
                        } else {
                            file_text
                        };
                        let has = haystack.contains(needle);
                        let ok = if mode == "contains" { has } else { !has };
                        return (ok, after_expect(l));
                    }
                }
            }
        }
    }

    if let Some(colour) = l.strip_prefix("expect colour ") {
        if colour == "grey" || colour == "white" {
            return (rawf.contains(colour_rx(colour)), after_expect(l));
        }
    }

    if let Some(value) = l.strip_prefix("expect seconds-under ") {
        if !value.is_empty()
            && value
                .bytes()
                .all(|byte| byte.is_ascii_digit() || byte == b'.')
        {
            if let Ok(limit) = value.parse::<f64>() {
                return (seconds < limit, after_expect(l));
            }
        }
    }

    (false, format!("unknown line: {l}"))
}

fn after_expect(l: &str) -> String {
    l.get(7..).unwrap_or("").to_string()
}

pub fn visible(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        let code = ch as u32;
        if matches!(code, 0x01..=0x08 | 0x0b..=0x1f) {
            out.push('^');
            out.push(char::from_u32(64 + code).unwrap_or('?'));
        } else {
            out.push(ch);
        }
    }
    out
}

pub fn trace_file() -> PathBuf {
    if let Some(path) = current_trace_file() {
        return path;
    }
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    home.join(".run-trace.log")
}

pub fn trace_size() -> u64 {
    std::fs::metadata(trace_file())
        .map(|metadata| metadata.len())
        .unwrap_or(0)
}

pub fn compact_trace(l: &str) -> String {
    match parse_act_on(l) {
        Some((pending, ms)) => format!("keys {pending} {ms}ms"),
        None => l.to_string(),
    }
}

fn parse_act_on(l: &str) -> Option<(&str, &str)> {
    let bytes = l.as_bytes();
    let mut i = 0;
    while i < bytes.len() && (bytes[i].is_ascii_digit() || bytes[i] == b'.') {
        i += 1;
    }
    if i == 0 {
        return None;
    }

    let rest = l.get(i..)?.strip_prefix(" act-on ")?;
    let j = rest
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(rest.len());
    if j == 0 {
        return None;
    }
    let ms = &rest[..j];

    let rest = &rest[j..];
    let bytes = rest.as_bytes();
    let mut k = 0;
    while k < bytes.len() && (bytes[k].is_ascii_digit() || bytes[k] == b'.') {
        k += 1;
    }

    let pending = rest[k..]
        .strip_prefix(" ms pending ")?
        .strip_suffix(" go-on")?;
    Some((pending, ms))
}

pub fn trace_since(start: u64) -> Vec<String> {
    let read = (|| -> std::io::Result<Vec<u8>> {
        let mut file = File::open(trace_file())?;
        file.seek(SeekFrom::Start(start))?;
        let mut buffer = Vec::new();
        file.take(100_000).read_to_end(&mut buffer)?;
        Ok(buffer)
    })();

    match read {
        Ok(bytes) if bytes.is_empty() => {
            vec!["    key trace of this run: empty".to_string()]
        }
        Ok(bytes) => {
            let text = utf8_lossy_question(&bytes);
            let lines: Vec<&str> = text.split('\n').map(str::trim).collect();
            let tail = if lines.len() > 10 {
                &lines[lines.len() - 10..]
            } else {
                &lines[..]
            };

            let mut out = vec!["    key trace of this run, last 10 lines:".to_string()];
            out.extend(
                tail.iter()
                    .map(|line| format!("    t {}", compact_trace(line))),
            );
            out
        }
        Err(_) => Vec::new(),
    }
}

pub fn key_modes(dir: &Path, names: &[&str]) -> Vec<String> {
    names
        .iter()
        .copied()
        .enumerate()
        .map(|(i, name)| {
            let file = dir.join(format!("s{i}.bin"));
            let raw = std::fs::read(&file).unwrap_or_default();
            let text = utf8_lossy_question(&raw);
            let scr = plain_screen(last_frame(&text));

            let mode = mode_line(&scr).unwrap_or_else(|| "no mode line".to_string());
            let undo = undo_suffix(&scr);
            let frames = count_occurrences(&raw, b"\x1b[?2026l");

            let lines: Vec<&str> = scr.split('\n').collect();
            let tail: &[&str] =
                if let Some(position) = lines.iter().position(|line| mode_line(line).is_some()) {
                    &lines[position..]
                } else {
                    &[]
                };
            let tail = if tail.is_empty() { tail } else { &tail[1..] };
            let tail = tail
                .iter()
                .take(2)
                .map(|line| line.trim())
                .collect::<Vec<_>>()
                .join(" / ");
            let tail = truncate_chars(&tail, 70);

            format!("    after {name} (frames {frames}): {mode}{undo} | {tail}")
        })
        .collect()
}

fn mode_line(text: &str) -> Option<String> {
    let chars: Vec<char> = text.chars().collect();
    for i in 0..chars.len() {
        if chars[i] != '╭' && chars[i] != '├' {
            continue;
        }

        let mut j = i + 1;
        if chars.get(j) != Some(&'─') {
            continue;
        }
        j += 1;
        if chars.get(j) == Some(&'┤') {
            j += 1;
        }
        if chars.get(j) != Some(&' ') {
            continue;
        }
        j += 1;

        let start = j;
        while matches!(chars.get(j), Some(c) if c.is_ascii_lowercase()) {
            j += 1;
        }
        if j == start {
            continue;
        }

        let mut end = j;
        if chars.get(j) == Some(&' ')
            && matches!(chars.get(j + 1), Some(c) if c.is_ascii_lowercase())
        {
            let mut k = j + 1;
            while matches!(chars.get(k), Some(c) if c.is_ascii_lowercase()) {
                k += 1;
            }
            end = k;
            j = k;
        }

        if chars.get(j) == Some(&' ') && chars.get(j + 1) == Some(&'[') {
            return Some(chars[start..end].iter().collect());
        }
    }
    None
}

fn undo_suffix(scr: &str) -> String {
    match undo_match(scr) {
        Some(undo) => format!(" [{undo}]"),
        None => String::new(),
    }
}

fn undo_match(scr: &str) -> Option<String> {
    let mut search_from = 0;
    while let Some(relative) = scr[search_from..].find("undo:") {
        let start = search_from + relative + "undo:".len();
        let mut out = String::new();
        for ch in scr[start..].chars() {
            if out.chars().count() >= 60 || matches!(ch, '│' | '╮' | '╯') {
                break;
            }
            out.push(ch);
        }
        if out.chars().count() >= 3 {
            return Some(out);
        }
        search_from = start;
    }
    None
}

fn count_occurrences(haystack: &[u8], needle: &[u8]) -> usize {
    if needle.is_empty() {
        return 0;
    }

    let mut count = 0;
    let mut i = 0;
    while i + needle.len() <= haystack.len() {
        if &haystack[i..i + needle.len()] == needle {
            count += 1;
            i += needle.len();
        } else {
            i += 1;
        }
    }
    count
}

fn truncate_chars(s: &str, max: usize) -> String {
    s.chars().take(max).collect()
}

fn utf8_lossy_question(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).replace('\u{fffd}', "?")
}
