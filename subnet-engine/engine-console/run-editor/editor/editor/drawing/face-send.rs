//! One job: send frames to the face, the Rust program that draws the terminal
//! with ratatui. A frame is the cell grid the drawing already builds, as runs
//! of text that share a style; the face diffs it against the last frame, so
//! nothing here writes cursor moves or decides which cells changed.
//!
//! The face owns the terminal output only: this side keeps raw mode, the
//! alternate screen and the keyboard.

use std::collections::HashMap;
use std::env;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Mutex, OnceLock};
use std::thread;
use std::time::{Duration, Instant};

/// The face subprocess, while it runs.
static PROCESS: Mutex<Option<Child>> = Mutex::new(None);
/// Our end of the frame pipe: a read-write handle on the FIFO.
static TO_FACE: Mutex<Option<File>> = Mutex::new(None);
/// The temporary directory holding the FIFO.
static FRAMES_DIR: Mutex<Option<PathBuf>> = Mutex::new(None);

/// One style string (a chain of SGR sequences) as the parameters a terminal
/// would apply in order: "\e[1m\e[31m" is "1;31". The same few style strings
/// repeat across the whole screen, so each is worked out once.
static STYLE_PARAMS_CACHE: OnceLock<Mutex<HashMap<String, String>>> = OnceLock::new();

fn style_params_cache() -> &'static Mutex<HashMap<String, String>> {
    STYLE_PARAMS_CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

/// A JSON value: what jsexpr->string renders in the drawing.
enum Json {
    Number(usize),
    Bool(bool),
    Text(String),
    Array(Vec<Json>),
    Object(Vec<(&'static str, Json)>),
}

impl Json {
    fn render(&self) -> String {
        match self {
            Json::Number(number) => number.to_string(),
            Json::Bool(shown) => shown.to_string(),
            Json::Text(text) => json_string(text),
            Json::Array(items) => {
                let items: Vec<String> = items.iter().map(Json::render).collect();
                format!("[{}]", items.join(","))
            }
            Json::Object(fields) => {
                let fields: Vec<String> = fields
                    .iter()
                    .map(|(key, value)| format!("{}:{}", json_string(key), value.render()))
                    .collect();
                format!("{{{}}}", fields.join(","))
            }
        }
    }
}

fn json_string(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 2);
    out.push('"');
    for ch in text.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            ch if (ch as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", ch as u32)),
            ch => out.push(ch),
        }
    }
    out.push('"');
    out
}

/// The hot path binary: the program that is running now. The face is built
/// next to it, so only its directory matters here.
fn hot_path_bin() -> PathBuf {
    env::current_exe().unwrap_or_else(|_| PathBuf::from("hot"))
}

/// A pane's cell grid: rows of cells, the cursor, and the style the drawing
/// last selected. Feeding it the drawing's text fills the cells the face lays
/// out by width.
struct PaneGrid {
    columns: usize,
    rows: usize,
    cells: Vec<Vec<(char, String)>>,
    cursor_column: usize,
    cursor_row: usize,
    cursor_shown: bool,
    style: String,
    saved_cursor: (usize, usize),
    pending_wrap: bool,
    pending: String,
}

fn blank_row(columns: usize) -> Vec<(char, String)> {
    vec![(' ', String::new()); columns]
}

fn make_pane_grid(columns: usize, rows: usize) -> PaneGrid {
    PaneGrid {
        columns,
        rows,
        cells: (0..rows).map(|_| blank_row(columns)).collect(),
        cursor_column: 0,
        cursor_row: 0,
        cursor_shown: true,
        style: String::new(),
        saved_cursor: (0, 0),
        pending_wrap: false,
        pending: String::new(),
    }
}

/// Move down one row, scrolling the top row away when the grid is full.
fn line_feed(grid: &mut PaneGrid) {
    if grid.rows == 0 {
        return;
    }
    if grid.cursor_row >= grid.rows {
        grid.cursor_row = grid.rows - 1;
    }
    if grid.cursor_row + 1 < grid.rows {
        grid.cursor_row += 1;
    } else {
        grid.cells.remove(0);
        grid.cells.push(blank_row(grid.columns));
    }
}

/// How many cells a character occupies. Zero for controls and combining
/// marks, two for the wide East Asian characters and emoji, one otherwise.
fn char_width(ch: char) -> usize {
    let c = ch as u32;
    if c < 0x20 || (0x7f..0xa0).contains(&c) {
        return 0;
    }
    if (0x0300..=0x036f).contains(&c)
        || (0x1ab0..=0x1aff).contains(&c)
        || (0x1dc0..=0x1dff).contains(&c)
        || (0x20d0..=0x20ff).contains(&c)
        || (0xfe20..=0xfe2f).contains(&c)
        || c == 0x200b
        || c == 0x200c
        || c == 0x200d
        || c == 0xfeff
    {
        return 0;
    }
    if (0x1100..=0x115f).contains(&c)
        || c == 0x2329
        || c == 0x232a
        || (0x2e80..=0x303e).contains(&c)
        || (0x3040..=0xa4cf).contains(&c)
        || (0xac00..=0xd7a3).contains(&c)
        || (0xf900..=0xfaff).contains(&c)
        || (0xfe10..=0xfe19).contains(&c)
        || (0xfe30..=0xfe6f).contains(&c)
        || (0xff00..=0xff60).contains(&c)
        || (0xffe0..=0xffe6).contains(&c)
        || (0x1f300..=0x1f64f).contains(&c)
        || (0x1f900..=0x1f9ff).contains(&c)
        || (0x20000..=0x3fffd).contains(&c)
    {
        return 2;
    }
    1
}

fn put_char(grid: &mut PaneGrid, ch: char) {
    if grid.columns == 0 || grid.rows == 0 {
        return;
    }
    let width = char_width(ch);
    if width == 0 {
        return;
    }
    if grid.pending_wrap {
        grid.cursor_column = 0;
        line_feed(grid);
        grid.pending_wrap = false;
    }
    if width == 2 && grid.cursor_column + 1 >= grid.columns {
        grid.cursor_column = 0;
        line_feed(grid);
    }
    let row = grid.cursor_row.min(grid.rows - 1);
    let column = grid.cursor_column.min(grid.columns - 1);
    grid.cells[row][column] = (ch, grid.style.clone());
    if width == 2 && column + 1 < grid.columns {
        // The right half of a wide character is empty: the face knows it by
        // the character's width, and row runs drop it.
        grid.cells[row][column + 1] = ('\0', grid.style.clone());
    }
    grid.cursor_column += width;
    if grid.cursor_column >= grid.columns {
        // Leave the cursor on the last cell and wrap before the next one, so
        // a row that is exactly as wide as the grid followed by a newline
        // does not skip a row.
        grid.cursor_column = grid.columns - 1;
        grid.pending_wrap = true;
    }
}

fn feed_char(grid: &mut PaneGrid, ch: char) {
    match ch {
        '\n' => {
            line_feed(grid);
            grid.cursor_column = 0;
            grid.pending_wrap = false;
        }
        '\r' => {
            grid.cursor_column = 0;
            grid.pending_wrap = false;
        }
        '\x08' => {
            grid.pending_wrap = false;
            grid.cursor_column = grid.cursor_column.saturating_sub(1);
        }
        '\t' => {
            if grid.columns == 0 {
                return;
            }
            let next = (grid.cursor_column / 8 + 1) * 8;
            grid.cursor_column = next.min(grid.columns - 1);
            grid.pending_wrap = false;
        }
        '\x07' => {}
        ch if (ch as u32) < 0x20 || ch == '\x7f' => {}
        ch => put_char(grid, ch),
    }
}

fn restore_cursor(grid: &mut PaneGrid) {
    let (row, column) = grid.saved_cursor;
    grid.cursor_row = row.min(grid.rows.saturating_sub(1));
    grid.cursor_column = column.min(grid.columns.saturating_sub(1));
    grid.pending_wrap = false;
}

fn reset_grid(grid: &mut PaneGrid) {
    for row in &mut grid.cells {
        for cell in row {
            *cell = (' ', String::new());
        }
    }
    grid.cursor_row = 0;
    grid.cursor_column = 0;
    grid.cursor_shown = true;
    grid.style.clear();
    grid.saved_cursor = (0, 0);
    grid.pending_wrap = false;
    grid.pending.clear();
}

fn erase_line(grid: &mut PaneGrid, mode: usize) {
    if grid.rows == 0 || grid.columns == 0 {
        return;
    }
    let row = grid.cursor_row.min(grid.rows - 1);
    let column = grid.cursor_column.min(grid.columns - 1);
    let (start, end) = match mode {
        1 => (0, column + 1),
        2 => (0, grid.columns),
        _ => (column, grid.columns),
    };
    for c in start..end {
        grid.cells[row][c] = (' ', grid.style.clone());
    }
}

fn erase_display(grid: &mut PaneGrid, mode: usize) {
    if grid.rows == 0 || grid.columns == 0 {
        return;
    }
    let row = grid.cursor_row.min(grid.rows - 1);
    let column = grid.cursor_column.min(grid.columns - 1);
    match mode {
        1 => {
            for r in 0..row {
                grid.cells[r] = blank_row(grid.columns);
            }
            for c in 0..=column {
                grid.cells[row][c] = (' ', grid.style.clone());
            }
        }
        2 | 3 => {
            for r in 0..grid.rows {
                grid.cells[r] = blank_row(grid.columns);
            }
        }
        _ => {
            for c in column..grid.columns {
                grid.cells[row][c] = (' ', grid.style.clone());
            }
            for r in row + 1..grid.rows {
                grid.cells[r] = blank_row(grid.columns);
            }
        }
    }
}

/// Remember an SGR sequence in the style chain. A sequence containing a
/// reset starts the chain over, so the chain does not grow forever.
fn apply_sgr(grid: &mut PaneGrid, params: &str) {
    let parts: Vec<&str> = params.split(';').collect();
    let reset = parts.iter().any(|part| part.is_empty() || *part == "0");
    if reset {
        grid.style.clear();
    }
    let has_more = parts.iter().any(|part| !part.is_empty() && *part != "0");
    if has_more || !reset {
        grid.style.push_str("\x1b[");
        grid.style.push_str(params);
        grid.style.push('m');
    }
}

fn apply_csi(grid: &mut PaneGrid, private: Option<char>, params: &str, final_byte: char) {
    let numbers: Vec<usize> = params
        .split(';')
        .filter(|part| !part.is_empty())
        .map(|part| part.parse::<usize>().unwrap_or(0))
        .collect();
    let arg = |index: usize, default: usize| match numbers.get(index) {
        Some(value) if *value != 0 => *value,
        _ => default,
    };

    match final_byte {
        'm' => {
            apply_sgr(grid, params);
            return;
        }
        'h' | 'l' if private == Some('?') => {
            for number in &numbers {
                if *number == 25 {
                    grid.cursor_shown = final_byte == 'h';
                }
            }
            return;
        }
        _ => {}
    }

    if grid.columns == 0 || grid.rows == 0 {
        return;
    }
    let max_row = grid.rows - 1;
    let max_column = grid.columns - 1;
    match final_byte {
        'A' => {
            grid.cursor_row = grid.cursor_row.saturating_sub(arg(0, 1));
            grid.pending_wrap = false;
        }
        'B' | 'e' => {
            grid.cursor_row = (grid.cursor_row + arg(0, 1)).min(max_row);
            grid.pending_wrap = false;
        }
        'C' | 'a' => {
            grid.cursor_column = (grid.cursor_column + arg(0, 1)).min(max_column);
            grid.pending_wrap = false;
        }
        'D' => {
            grid.cursor_column = grid.cursor_column.saturating_sub(arg(0, 1));
            grid.pending_wrap = false;
        }
        'E' => {
            grid.cursor_row = (grid.cursor_row + arg(0, 1)).min(max_row);
            grid.cursor_column = 0;
            grid.pending_wrap = false;
        }
        'F' => {
            grid.cursor_row = grid.cursor_row.saturating_sub(arg(0, 1));
            grid.cursor_column = 0;
            grid.pending_wrap = false;
        }
        'G' | '`' => {
            grid.cursor_column = arg(0, 1).saturating_sub(1).min(max_column);
            grid.pending_wrap = false;
        }
        'd' => {
            grid.cursor_row = arg(0, 1).saturating_sub(1).min(max_row);
            grid.pending_wrap = false;
        }
        'H' | 'f' => {
            grid.cursor_row = arg(0, 1).saturating_sub(1).min(max_row);
            grid.cursor_column = arg(1, 1).saturating_sub(1).min(max_column);
            grid.pending_wrap = false;
        }
        'J' => erase_display(grid, arg(0, 0)),
        'K' => erase_line(grid, arg(0, 0)),
        's' => grid.saved_cursor = (grid.cursor_row, grid.cursor_column),
        'u' => restore_cursor(grid),
        _ => {}
    }
}

/// Eat one escape sequence at `start`, apply it and return its length, or
/// return None when the text ends in the middle of it.
fn feed_escape(grid: &mut PaneGrid, chars: &[char], start: usize) -> Option<usize> {
    let next = *chars.get(start + 1)?;
    match next {
        '[' => {
            let mut j = start + 2;
            let mut params = String::new();
            let mut private = None;
            while j < chars.len() {
                let c = chars[j];
                if c.is_ascii_digit() || c == ';' || c == ':' {
                    params.push(c);
                    j += 1;
                } else if matches!(c, '?' | '<' | '>' | '=')
                    && params.is_empty()
                    && private.is_none()
                {
                    private = Some(c);
                    j += 1;
                } else if ('\u{20}'..='\u{2f}').contains(&c) {
                    j += 1;
                } else if ('\u{40}'..='\u{7e}').contains(&c) {
                    apply_csi(grid, private, &params, c);
                    return Some(j + 1 - start);
                } else {
                    return Some((j - start).max(1));
                }
            }
            None
        }
        ']' => {
            let mut j = start + 2;
            while j < chars.len() {
                if chars[j] == '\x07' {
                    return Some(j + 1 - start);
                }
                if chars[j] == '\x1b' && chars.get(j + 1) == Some(&'\\') {
                    return Some(j + 2 - start);
                }
                j += 1;
            }
            None
        }
        'P' | 'X' | '^' | '_' => {
            let mut j = start + 2;
            while j < chars.len() {
                if chars[j] == '\x1b' && chars.get(j + 1) == Some(&'\\') {
                    return Some(j + 2 - start);
                }
                j += 1;
            }
            None
        }
        '(' | ')' | '*' | '+' | '-' | '.' | '/' | '#' | '%' => {
            if chars.get(start + 2).is_some() {
                Some(3)
            } else {
                None
            }
        }
        '7' => {
            grid.saved_cursor = (grid.cursor_row, grid.cursor_column);
            Some(2)
        }
        '8' => {
            restore_cursor(grid);
            Some(2)
        }
        'c' => {
            reset_grid(grid);
            Some(2)
        }
        _ => Some(2),
    }
}

fn pane_grid_feed(grid: &mut PaneGrid, text: &str) {
    let input = if grid.pending.is_empty() {
        text.to_string()
    } else {
        let mut input = std::mem::take(&mut grid.pending);
        input.push_str(text);
        input
    };
    let chars: Vec<char> = input.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '\x1b' {
            match feed_escape(grid, &chars, i) {
                Some(consumed) => i += consumed,
                None => {
                    grid.pending = chars[i..].iter().collect();
                    return;
                }
            }
        } else {
            feed_char(grid, chars[i]);
            i += 1;
        }
    }
}

fn pane_grid_cursor_column(grid: &PaneGrid) -> usize {
    grid.cursor_column.min(grid.columns.saturating_sub(1))
}

fn pane_grid_cursor_row(grid: &PaneGrid) -> usize {
    grid.cursor_row.min(grid.rows.saturating_sub(1))
}

fn pane_grid_shown(grid: &PaneGrid) -> Json {
    Json::Bool(grid.cursor_shown)
}

fn pane_grid_rows(grid: &PaneGrid) -> Vec<Vec<(char, String)>> {
    grid.cells.clone()
}

fn face_bin() -> PathBuf {
    // The face sits next to the hot path: the same build writes both.
    match hot_path_bin().parent() {
        Some(dir) => dir.join("face"),
        None => PathBuf::from("face"),
    }
}

pub fn face_on() -> bool {
    match env::var("CONSOLE_FACE") {
        Ok(want) => !matches!(want.as_str(), "" | "0" | "no" | "off") && face_bin().exists(),
        Err(_) => false,
    }
}

pub fn face_start() {
    if PROCESS.lock().unwrap().is_some() {
        return;
    }
    let bin = face_bin();
    if !bin.exists() {
        return;
    }
    let dir = make_temporary_directory("editor-face-");
    let path = dir.join("frames");
    let mkfifo = Path::new("/usr/bin/mkfifo");
    let made = mkfifo.exists()
        && Command::new(mkfifo)
            .arg(&path)
            .status()
            .map(|status| status.success())
            .unwrap_or(false);
    if !made {
        let _ = fs::remove_dir_all(&dir);
        return;
    }
    // Opened read-write so neither side blocks on the open; closing this
    // handle closes both ends, so the face reads end of file and exits.
    let to_child = match OpenOptions::new().read(true).write(true).open(&path) {
        Ok(file) => file,
        Err(_) => {
            let _ = fs::remove_dir_all(&dir);
            return;
        }
    };
    match Command::new(&bin)
        .arg(&path)
        // The face reads frames from the FIFO, never the keyboard, and its
        // drawing (and any error) belongs on the terminal we inherited.
        .stdin(Stdio::null())
        .stdout(Stdio::inherit())
        .stderr(Stdio::inherit())
        .spawn()
    {
        Ok(proc) => {
            *FRAMES_DIR.lock().unwrap() = Some(dir);
            *PROCESS.lock().unwrap() = Some(proc);
            *TO_FACE.lock().unwrap() = Some(to_child);
        }
        Err(_) => {
            let _ = fs::remove_dir_all(&dir);
        }
    }
}

/// Whether the face process is running and can take frames.
pub fn running() -> bool {
    let Ok(mut process) = PROCESS.lock() else {
        return false;
    };
    let exited = match process.as_mut() {
        Some(child) => !matches!(child.try_wait(), Ok(None)),
        None => false,
    };
    if exited {
        // try-wait reaped the child, so there is nothing left to wait for.
        *process = None;
    }
    process.is_some()
}

pub fn face_stop() {
    if let Some(mut port) = TO_FACE.lock().unwrap().take() {
        let _ = port.flush();
        // Dropping the handle closes both ends of the FIFO.
    }
    if let Some(mut process) = PROCESS.lock().unwrap().take() {
        let deadline = Instant::now() + Duration::from_millis(500);
        loop {
            match process.try_wait() {
                Ok(Some(_)) => break,
                Ok(None) => {
                    if Instant::now() >= deadline {
                        let _ = process.kill();
                        let _ = process.wait();
                        break;
                    }
                    thread::sleep(Duration::from_millis(10));
                }
                Err(_) => break,
            }
        }
    }
    if let Some(dir) = FRAMES_DIR.lock().unwrap().take() {
        let _ = fs::remove_dir_all(dir);
    }
}

pub fn face_reset() {
    let mut guard = TO_FACE.lock().unwrap();
    if let Some(port) = guard.as_mut() {
        let _ = writeln!(port, "{{\"reset\":true}}");
        let _ = port.flush();
    }
}

fn style_params(style: &str) -> String {
    if let Some(hit) = style_params_cache().lock().unwrap().get(style) {
        return hit.clone();
    }
    let params = sgr_params(style);
    style_params_cache()
        .lock()
        .unwrap()
        .insert(style.to_string(), params.clone());
    params
}

/// The parameters of every SGR sequence in `style`, in order, as a terminal
/// would apply them: the capture of each `ESC [ params m` joined by `;`.
fn sgr_params(style: &str) -> String {
    let bytes = style.as_bytes();
    let mut params: Vec<&str> = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == 0x1b && bytes.get(i + 1) == Some(&b'[') {
            let start = i + 2;
            let mut end = start;
            while end < bytes.len() && (bytes[end].is_ascii_digit() || bytes[end] == b';') {
                end += 1;
            }
            if bytes.get(end) == Some(&b'm') {
                if let Some(param) = style.get(start..end) {
                    params.push(param);
                }
                i = end + 1;
                continue;
            }
        }
        i += 1;
    }
    params.join(";")
}

/// One row of cells as runs of `[text params]`, dropping the empty right half
/// of a wide character: the face lays the text out by its width. A run's text
/// is collected as characters and made a string once, not appended per cell.
fn row_runs(cells: &[(char, String)]) -> Vec<(String, String)> {
    fn flush(runs: &mut Vec<(String, String)>, chars: &mut Vec<char>, style: &Option<String>) {
        if !chars.is_empty() {
            let text: String = chars.iter().copied().collect();
            runs.push((text, style_params(style.as_deref().unwrap_or(""))));
            chars.clear();
        }
    }

    let mut runs = Vec::new();
    let mut chars = Vec::new();
    let mut style: Option<String> = None;
    for (ch, cell_style) in cells {
        if *ch == '\0' {
            continue;
        }
        if let Some(current) = &style {
            if current != cell_style {
                flush(&mut runs, &mut chars, &style);
            }
        }
        style = Some(cell_style.clone());
        chars.push(*ch);
    }
    flush(&mut runs, &mut chars, &style);
    runs
}

/// When set (and not 0), send the raw frame text and let the face parse it;
/// otherwise send the grid as runs.
fn face_text() -> bool {
    match env::var("CONSOLE_FACE_TEXT") {
        Ok(want) => !matches!(want.as_str(), "" | "0"),
        Err(_) => false,
    }
}

pub fn face_send(text: &str, columns: usize, rows: usize) {
    face_start();

    let frame = if face_text() {
        Json::Object(vec![
            ("w", Json::Number(columns)),
            ("h", Json::Number(rows)),
            ("text", Json::Text(text.to_string())),
        ])
    } else {
        let mut grid = make_pane_grid(columns, rows);
        pane_grid_feed(&mut grid, text);
        let rows_json: Vec<Json> = pane_grid_rows(&grid)
            .iter()
            .map(|row| {
                Json::Array(
                    row_runs(row)
                        .into_iter()
                        .map(|(run, params)| Json::Array(vec![Json::Text(run), Json::Text(params)]))
                        .collect(),
                )
            })
            .collect();
        Json::Object(vec![
            ("w", Json::Number(columns)),
            ("h", Json::Number(rows)),
            ("cx", Json::Number(pane_grid_cursor_column(&grid))),
            ("cy", Json::Number(pane_grid_cursor_row(&grid))),
            ("shown", pane_grid_shown(&grid)),
            ("rows", Json::Array(rows_json)),
        ])
    };

    let mut guard = TO_FACE.lock().unwrap();
    if let Some(port) = guard.as_mut() {
        let _ = writeln!(port, "{}", frame.render());
        let _ = port.flush();
    }
}

/// Try names under the system temporary directory until one is free.
fn make_temporary_directory(prefix: &str) -> PathBuf {
    let base = env::temp_dir();
    let pid = std::process::id();
    let mut n = 0u32;
    loop {
        let candidate = base.join(format!("{prefix}{pid}-{n}"));
        match fs::create_dir(&candidate) {
            Ok(()) => return candidate,
            Err(err) if err.kind() == io::ErrorKind::AlreadyExists => n += 1,
            Err(err) => panic!("cannot create {}: {err}", candidate.display()),
        }
    }
}
