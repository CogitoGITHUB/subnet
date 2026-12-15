//! Terminal screen painting, translated from `drawing/screen.rkt`.
//!
//! Functions owned by other modules (`style_sgr`, `terminal_size`, `face_on`,
//! `face_send`, `screen_diff`) are only stubbed here; this file translates the
//! drawing logic itself.

use std::sync::Mutex;

fn ansi(code: &str) -> String {
    format!("\x1b[{code}")
}

pub const CLEAR_SCREEN: &str = "\x1b[2J\x1b[H";

const SYNC_BEGIN: &str = "\x1b[?2026h";
const SYNC_END: &str = "\x1b[?2026l";

fn erase_lines(text: &str) -> String {
    format!("\x1b[2K{}", text.replace('\n', "\n\x1b[2K"))
}

pub fn cursor_to(row: usize, column: usize) -> String {
    ansi(&format!("{row};{column}H"))
}

/// Decode as much of `bytes[..n]` as forms valid UTF-8.
fn decode_prefix(bytes: &[u8], n: usize) -> String {
    let mut take = n.min(bytes.len());
    loop {
        if take == 0 {
            return String::new();
        }
        match std::str::from_utf8(&bytes[..take]) {
            Ok(text) => return text.to_string(),
            Err(_) => take -= 1,
        }
    }
}

/// One-based line and zero-based column of a byte `point` in `text`.
pub fn point_line(text: &str, point: usize) -> (usize, usize) {
    let before = decode_prefix(text.as_bytes(), point);

    let mut newlines = 0usize;
    let mut last_start = 0usize;
    for (i, ch) in before.chars().enumerate() {
        if ch == '\n' {
            newlines += 1;
            last_start = i + 1;
        }
    }

    (newlines + 1, before.chars().count() - last_start)
}

fn fit(line: &str, width: usize) -> String {
    let clean = line.replace('\t', "    ");
    let length = clean.chars().count();
    let mut fitted: String = clean.chars().take(width).collect();
    if length < width {
        fitted.push_str(&" ".repeat(width - length));
    }
    fitted
}

fn footer_string(mode_line: &str, width: usize) -> String {
    if mode_line.is_empty() {
        String::new()
    } else if mode_line.contains('\n') {
        let joined = mode_line
            .split('\n')
            .map(|line| fit(line, width))
            .collect::<Vec<_>>()
            .join("\n");
        format!("{}{}{}", style_sgr("text"), joined, ansi("0m"))
    } else {
        format!(
            "{}{}{}{}{}",
            style_sgr("text"),
            ansi("7m"),
            fit(mode_line, width),
            ansi("27m"),
            ansi("39m")
        )
    }
}

/// Keyword options of [`paint_frame`].
///
/// `FrameOptions::new(width)` gives the Racket defaults
/// `#:offset 0 #:left 0 #:full width #:overlay ""`.
#[derive(Clone, Copy)]
pub struct FrameOptions<'a> {
    pub offset: usize,
    pub left: usize,
    pub full: usize,
    pub overlay: &'a str,
}

impl<'a> FrameOptions<'a> {
    pub fn new(width: usize) -> Self {
        Self {
            offset: 0,
            left: 0,
            full: width,
            overlay: "",
        }
    }
}

fn paint_frame(
    text: &str,
    point: usize,
    width: usize,
    height: usize,
    top: usize,
    mode_line: &str,
    cursor: bool,
    preformatted: bool,
    options: FrameOptions<'_>,
) -> String {
    let rows: Vec<&str> = text.split('\n').collect();
    let visible = height.saturating_sub(1).max(1);
    let top_line = top.min(rows.len().max(1)).max(1);
    let (row, column) = point_line(text, point);
    let cursor_row = row.min(top_line + visible - 1).max(top_line);

    let shown: Vec<&str> = (0..visible)
        .map(|i| {
            let number = top_line + i;
            if number <= rows.len() {
                rows[number - 1]
            } else {
                ""
            }
        })
        .collect();

    let pad = " ".repeat(options.left);
    let body = shown
        .iter()
        .map(|line| {
            format!(
                "{}{}{}",
                pad,
                style_sgr("text"),
                if preformatted {
                    line.to_string()
                } else {
                    fit(line, width)
                }
            )
        })
        .collect::<Vec<_>>()
        .join("\n");

    let foot = footer_string(mode_line, options.full);

    let mut erased = "\n".repeat(options.offset);
    erased.push_str(&body);
    if !foot.is_empty() {
        erased.push('\n');
        erased.push_str(&foot);
    }

    let mut frame = String::new();
    frame.push_str(SYNC_BEGIN);
    frame.push_str(&ansi("H"));
    frame.push_str(&erase_lines(&erased));
    frame.push_str(options.overlay);
    if cursor {
        frame.push_str(&ansi("?25h"));
        frame.push_str(&cursor_to(
            options.offset + cursor_row - top_line + 1,
            options.left + column + 1,
        ));
    } else {
        frame.push_str(&ansi("?25l"));
    }
    frame.push_str(SYNC_END);
    frame
}

/// The last frame painted, as a mutable slot shared with the running editor.
#[allow(dead_code)]
static LAST_FRAME: Mutex<Option<String>> = Mutex::new(None);

/// Paint a frame to the terminal.
///
/// The source's keyword arguments are collected in [`FrameOptions`] and
/// forwarded to `paint_frame`.
pub fn paint(
    text: &str,
    point: usize,
    width: usize,
    height: usize,
    top: usize,
    mode_line: &str,
    cursor: bool,
    preformatted: bool,
    options: FrameOptions<'_>,
) -> String {
    let (columns, rows) = terminal_size();
    let frame = paint_frame(
        text,
        point,
        width,
        height,
        top,
        mode_line,
        cursor,
        preformatted,
        options,
    );
    let text = frame.replace('\n', "\r\n");

    if face_on() {
        face_send(&text, columns, rows);
        String::new()
    } else {
        screen_diff(&text, columns, rows)
    }
}

// From `../tui/style/style.rkt`.
fn style_sgr(_style: &str) -> String {
    unimplemented!("style_sgr belongs to the style module")
}

// From `../machine/terminal.rkt`; Racket returns two values, `(columns rows)`.
fn terminal_size() -> (usize, usize) {
    unimplemented!("terminal_size belongs to the terminal module")
}

// From `face-send.rkt`.
fn face_on() -> bool {
    unimplemented!("face_on belongs to the face-send module")
}

fn face_send(_text: &str, _columns: usize, _rows: usize) {
    unimplemented!("face_send belongs to the face-send module")
}

// From `screen-diff.rkt`.
fn screen_diff(_text: &str, _columns: usize, _rows: usize) -> String {
    unimplemented!("screen_diff belongs to the screen-diff module")
}
