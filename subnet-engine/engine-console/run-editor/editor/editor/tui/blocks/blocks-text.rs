//! Text-block overlays and text-editing commands for the block view.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

use crate::bridge::document_shared::*;
use crate::bridge::host_shared::*;
use crate::commands::commands_shared::multi_clear;
use crate::machine::terminal::*;
use crate::tui::blocks::blockview::{
    blockview_content, blockview_follow, blockview_kids, blockview_plain, blockview_prefix,
    blockview_ranges, blockview_target, Follow,
};
use crate::tui::blocks::blocks_edit::blockview_command_edit;
use crate::tui::blocks::blocks_kind::*;
use crate::tui::float::pins::*;

/// Result of a command handler: whether it succeeded and the message to show.
pub type CommandResult = (bool, String);

/// A command handler, keyed in the command table by name.
pub type Command = Arc<dyn Fn(&mut Session, &[String]) -> CommandResult + Send + Sync>;

static EDIT_START: Mutex<Option<usize>> = Mutex::new(None);
static EDIT_MODE: Mutex<Option<String>> = Mutex::new(None);
static EDIT_LO: Mutex<Option<usize>> = Mutex::new(None);
static READ_MODE: Mutex<bool> = Mutex::new(false);
static COMMANDS: OnceLock<Mutex<HashMap<String, Command>>> = OnceLock::new();

fn commands() -> &'static Mutex<HashMap<String, Command>> {
    COMMANDS.get_or_init(|| Mutex::new(HashMap::new()))
}

fn string_length(s: &str) -> usize {
    s.chars().count()
}

fn substring(s: &str, start: usize, end: usize) -> String {
    s.chars()
        .skip(start)
        .take(end.saturating_sub(start))
        .collect()
}

fn decode_utf8_lossy(bytes: &[u8], replacement: char) -> String {
    let mut out = String::new();
    let mut rest = bytes;
    loop {
        match std::str::from_utf8(rest) {
            Ok(s) => {
                out.push_str(s);
                break;
            }
            Err(err) => {
                let valid = err.valid_up_to();
                out.push_str(std::str::from_utf8(&rest[..valid]).unwrap());
                match err.error_len() {
                    Some(len) => {
                        out.push(replacement);
                        rest = &rest[valid + len..];
                    }
                    None => {
                        for _ in &rest[valid..] {
                            out.push(replacement);
                        }
                        break;
                    }
                }
            }
        }
    }
    out
}

pub fn blockview_pad(s: &str, n: usize) -> String {
    let len = string_length(s);
    if len < n {
        let mut out = String::from(s);
        out.extend(std::iter::repeat(' ').take(n - len));
        out
    } else {
        String::from(s)
    }
}

pub fn blockview_chunks(line: &str, cw: usize) -> Vec<(usize, usize)> {
    let chars: Vec<char> = line.chars().collect();
    let len = chars.len();
    if cw == 0 {
        return vec![(0, len)];
    }
    let mut i = 0;
    let mut out = Vec::new();
    loop {
        if len - i <= cw {
            out.push((i, len));
            return out;
        }
        let hi = i + cw - 1;
        let lo = i + 1;
        let mut cut = None;
        if hi >= lo {
            let mut j = hi;
            loop {
                if chars[j] == ' ' {
                    cut = Some(j + 1);
                    break;
                }
                if j == lo {
                    break;
                }
                j -= 1;
            }
        }
        let cut = cut.unwrap_or(i + cw);
        out.push((i, cut));
        i = cut;
    }
}

pub fn blockview_text_overlay(
    session: &Session,
    raw: &str,
    width: usize,
    height: usize,
    got: &Page,
) -> Option<(String, usize, Follow)> {
    let start = *EDIT_START.lock().unwrap();
    let blocks = page_blocks(got);
    let b = blocks.iter().find(|x| Some(block_start(x)) == start);
    let lines: Vec<String> = drawn_view(session, raw, width)
        .split('\n')
        .map(|l| l.to_string())
        .collect();
    let range = match (b, start) {
        (Some(_), Some(s)) => blockview_ranges(got, &lines).get(&s).copied(),
        _ => None,
    };
    let span = match (b, range) {
        (Some(block), Some(_)) => blockview_content(raw, block),
        _ => None,
    };
    let (lo, hi) = match span {
        Some(span) => span,
        None => {
            *EDIT_START.lock().unwrap() = None;
            return None;
        }
    };
    let b = b.unwrap();

    let bs = raw.as_bytes();
    let edge = format!("{}│ ", blockview_prefix(block_depth(b)));
    let plain: Vec<String> = lines.iter().map(|l| blockview_plain(l)).collect();
    let bottom_prefix = format!("{}╰", blockview_prefix(block_depth(b)));
    let bottom = ((range.0 + 1)..=range.1)
        .find(|&i| {
            plain
                .get(i)
                .map_or(false, |p| p.starts_with(&bottom_prefix))
        })
        .unwrap_or(range.1);

    let before = lines[..=range.0].to_vec();
    let after = lines[bottom..].to_vec();
    let first_plain_len = string_length(&blockview_plain(&lines[range.0]));
    let wb = 12.max(first_plain_len.saturating_sub(4 * block_depth(b)));
    let tail = " │".repeat(block_depth(b));
    let cw = 8.max(wb.saturating_sub(4));

    let point = the_point(session);
    let rel = (point as isize - lo as isize)
        .min((hi - lo) as isize)
        .max(0) as usize;

    let mut text_lines: Vec<String> = decode_utf8_lossy(&bs[lo..hi], '?')
        .split('\n')
        .map(|l| l.to_string())
        .collect();
    if text_lines.is_empty() {
        text_lines.push(String::new());
    }

    let newline_count = bs[lo..lo + rel].iter().filter(|&&c| c == 10).count();
    let k = (text_lines.len() - 1).min(newline_count);

    let mut i = lo + rel;
    while i > lo && bs[i - 1] != 10 {
        i -= 1;
    }
    let line_start = i.max(lo);

    let col = string_length(&decode_utf8_lossy(&bs[line_start..lo + rel], '?'));

    let parts: Vec<Vec<(usize, usize)>> = text_lines
        .iter()
        .map(|l| blockview_chunks(l, cw))
        .collect();

    let mut shown: Vec<String> = Vec::new();
    for (l, ps) in text_lines.iter().zip(parts.iter()) {
        for p in ps {
            shown.push(format!(
                "{}{} │{}",
                edge,
                blockview_pad(&substring(l, p.0, p.1), cw),
                tail
            ));
        }
    }

    let mine = &parts[k];
    let last = mine.len().saturating_sub(1);
    let ci = mine
        .iter()
        .enumerate()
        .find(|(n, p)| col < p.1 || *n == last)
        .map(|(n, _)| n)
        .unwrap_or(0);

    let before_count: usize = parts.iter().take(k).map(|ps| ps.len()).sum();
    let idx = before_count + ci;
    let cp = mine[ci];
    let cur = &text_lines[k];

    let head_bytes: usize = before.iter().map(|l| 1 + l.len()).sum();
    let pre_bytes: usize = shown.iter().take(idx).map(|x| 1 + x.len()).sum();
    let cur_len = string_length(cur);
    let at_end = cp.0.max(col.min(cur_len));
    let at_bytes = edge.len() + substring(cur, cp.0, at_end).len();
    let row = before.len() + 1 + idx;

    let mut all = before;
    all.extend(shown);
    all.extend(after);

    Some((
        all.join("\n"),
        head_bytes + pre_bytes + at_bytes,
        blockview_follow(row, row, height.saturating_sub(1).max(1)),
    ))
}

fn blockview_command_text(session: &mut Session, words: &[String]) -> CommandResult {
    let got = if blockview_run(session) {
        page_of(session_file(session), session_journal(session))
    } else {
        None
    };
    let raw = session_text(session).to_string();
    let target = match got.as_ref() {
        Some(page) => {
            let lines: Vec<String> = drawn_view(session, &raw, blockview_width())
                .split('\n')
                .map(|l| l.to_string())
                .collect();
            blockview_target(
                &page_blocks(page),
                the_point(session),
                &blockview_ranges(page, &lines),
            )
        }
        None => None,
    };
    let span = match (&got, &target) {
        (Some(page), Some(t)) if blockview_kids(&page_blocks(page), t).is_empty() => {
            blockview_content(&raw, t)
        }
        _ => None,
    };

    match (span, target) {
        (Some((lo, _)), Some(target)) => {
            set_layer(session, "write");
            *EDIT_START.lock().unwrap() = Some(block_start(&target));
            *EDIT_MODE.lock().unwrap() = Some(String::from("text"));
            *EDIT_LO.lock().unwrap() = Some(lo);
            move_to(session, lo);
            (
                true,
                format!(
                    "editing the text of the {} block: escape draws the page again",
                    block_name(&target)
                ),
            )
        }
        _ => blockview_command_edit(session, words),
    }
}

pub fn register_commands() {
    let mut cmds = commands().lock().unwrap();

    let block_text: Command = Arc::new(|session: &mut Session, words: &[String]| {
        multi_clear();
        let read = *READ_MODE.lock().unwrap();
        if read {
            *READ_MODE.lock().unwrap() = false;
            (true, String::from("writing mode: all details shown"))
        } else {
            blockview_command_text(session, words)
        }
    });
    cmds.insert(String::from("block-text"), block_text);

    let read_mode: Command = Arc::new(|_session: &mut Session, _words: &[String]| {
        multi_clear();
        let mut read = READ_MODE.lock().unwrap();
        *read = !*read;
        let message = if *read {
            "reading mode"
        } else {
            "writing mode: all details shown"
        };
        (true, String::from(message))
    });
    cmds.insert(String::from("read-mode"), read_mode);

    let orig_menu = cmds.get("menu-or-visual").cloned();

    let menu_or_visual: Command = Arc::new(move |session: &mut Session, words: &[String]| {
        let read = *READ_MODE.lock().unwrap();
        let file = session_file(session).to_string_lossy().into_owned();
        if orig_menu.is_some()
            && file.ends_with(".run")
            && !read
            && the_layer(session) == "visual"
        {
            *READ_MODE.lock().unwrap() = true;
            (true, String::from("reading mode"))
        } else {
            orig_menu
                .as_ref()
                .expect("menu-or-visual command")(
                session, words,
            )
        }
    });
    cmds.insert(String::from("menu-or-visual"), menu_or_visual);
}
