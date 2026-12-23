//! Screen grid for the terminal: the cell grid, cursor, scroll region and the
//! ANSI/VT escape-sequence parser that drives them.
//!
//! Translated from `screen-grid.rkt`. `char_columns` is defined in
//! `screen-width.rkt`, a separate module.

use std::collections::VecDeque;

const HISTORY_LIMIT: usize = 2000;

/// One screen cell: the character drawn and the SGR style active when it was.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Cell {
    pub ch: char,
    pub style: String,
}

const BLANK_CELL: Cell = Cell {
    ch: ' ',
    style: String::new(),
};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ParseState {
    Ground,
    Escape,
    Csi,
    Osc,
    OscEscape,
    Charset,
}

pub struct SavedMain {
    pub rows: Vec<Vec<Cell>>,
    pub cursor_row: usize,
    pub cursor_column: usize,
}

/// Sink for escape-sequence replies (cursor-position and device-attributes
/// reports). The default sink discards them; a caller that owns a writer can
/// install one that forwards the bytes to it.
pub type Reply = Box<dyn FnMut(&[u8])>;

fn discard_reply(_: &[u8]) {}

pub struct PaneGrid {
    pub columns: usize,
    pub height: usize,
    pub rows: Vec<Vec<Cell>>,
    pub cursor_row: usize,
    pub cursor_column: usize,
    pub style: String,
    pub shown: bool,
    pub top: usize,
    pub bottom: usize,
    pub pending_wrap: bool,
    pub parse_state: ParseState,
    pub parse_buffer: String,
    pub history: VecDeque<Vec<Cell>>,
    pub alternate: bool,
    pub saved_main: Option<SavedMain>,
    pub saved_cursor: (usize, usize),
    pub reply: Reply,
}

impl PaneGrid {
    /// Install the sink that receives escape-sequence replies.
    pub fn set_reply(&mut self, reply: Reply) {
        self.reply = reply;
    }
}

/// Width of `ch` in terminal columns, as `screen-width.rkt` has it.
///
/// `char-general-category` has no std equivalent, so zero-width marks and
/// format characters are not detected here; the wide ranges are the same.
fn char_columns(ch: char) -> usize {
    let n = ch as u32;
    if n < 32 {
        return 0;
    }
    if n < 127 {
        return 1;
    }
    if n < 160 {
        return 0;
    }
    if matches!(
        n,
        0x1100..=0x115F
            | 0x2E80..=0xA4CF
            | 0xAC00..=0xD7A3
            | 0xF900..=0xFAFF
            | 0xFE30..=0xFE6F
            | 0xFF00..=0xFF60
            | 0xFFE0..=0xFFE6
            | 0x1F300..=0x1F64F
            | 0x1F680..=0x1F6FF
            | 0x1F900..=0x1F9FF
            | 0x20000..=0x3FFFD
    ) {
        2
    } else {
        1
    }
}

fn blank_row(columns: usize) -> Vec<Cell> {
    vec![BLANK_CELL.clone(); columns]
}

fn blank_rows(columns: usize, height: usize) -> Vec<Vec<Cell>> {
    (0..height).map(|_| blank_row(columns)).collect()
}

pub fn make_pane_grid(columns: usize, height: usize) -> PaneGrid {
    PaneGrid {
        columns,
        height,
        rows: blank_rows(columns, height),
        cursor_row: 0,
        cursor_column: 0,
        style: String::new(),
        shown: true,
        top: 0,
        bottom: height.saturating_sub(1),
        pending_wrap: false,
        parse_state: ParseState::Ground,
        parse_buffer: String::new(),
        history: VecDeque::new(),
        alternate: false,
        saved_main: None,
        saved_cursor: (0, 0),
        reply: Box::new(discard_reply),
    }
}

fn clamp(value: usize, low: usize, high: usize) -> usize {
    low.max(high.min(value))
}

fn move_cursor(g: &mut PaneGrid, row: usize, column: usize) {
    g.cursor_row = clamp(row, 0, g.height.saturating_sub(1));
    g.cursor_column = clamp(column, 0, g.columns.saturating_sub(1));
    g.pending_wrap = false;
}

fn remember_row(g: &mut PaneGrid, row: Vec<Cell>) {
    g.history.push_front(row);
    g.history.truncate(HISTORY_LIMIT);
}

fn shift_rows_up(g: &mut PaneGrid, top: usize, bottom: usize, amount: usize, remember: bool) {
    let times = amount.min((bottom + 1).saturating_sub(top));
    for _ in 0..times {
        if remember && top == 0 && !g.alternate {
            let first = g.rows[0].clone();
            remember_row(g, first);
        }
        for r in top..bottom {
            let next = g.rows[r + 1].clone();
            g.rows[r] = next;
        }
        g.rows[bottom] = blank_row(g.columns);
    }
}

fn shift_rows_down(g: &mut PaneGrid, top: usize, bottom: usize, amount: usize) {
    let times = amount.min((bottom + 1).saturating_sub(top));
    for _ in 0..times {
        for r in (top + 1..=bottom).rev() {
            let previous = g.rows[r - 1].clone();
            g.rows[r] = previous;
        }
        g.rows[top] = blank_row(g.columns);
    }
}

fn scroll_region_up(g: &mut PaneGrid, amount: usize) {
    let (top, bottom) = (g.top, g.bottom);
    shift_rows_up(g, top, bottom, amount, true);
}

fn scroll_region_down(g: &mut PaneGrid, amount: usize) {
    let (top, bottom) = (g.top, g.bottom);
    shift_rows_down(g, top, bottom, amount);
}

fn line_feed(g: &mut PaneGrid) {
    let row = g.cursor_row;
    if row == g.bottom {
        scroll_region_up(g, 1);
    } else if row < g.height.saturating_sub(1) {
        g.cursor_row = row + 1;
    }
}

fn reverse_line_feed(g: &mut PaneGrid) {
    let row = g.cursor_row;
    if row == g.top {
        scroll_region_down(g, 1);
    } else if row > 0 {
        g.cursor_row = row - 1;
    }
}

fn put_char(g: &mut PaneGrid, ch: char) {
    let width = char_columns(ch);
    if width == 0 || width > g.columns {
        return;
    }
    if g.pending_wrap || g.cursor_column + width > g.columns {
        g.pending_wrap = false;
        g.cursor_column = 0;
        line_feed(g);
    }
    let row = g.cursor_row;
    let column = g.cursor_column;
    let style = g.style.clone();
    g.rows[row][column] = Cell {
        ch,
        style: style.clone(),
    };
    if width == 2 {
        g.rows[row][column + 1] = Cell {
            ch: '\0',
            style,
        };
    }
    let next = column + width;
    if next >= g.columns {
        g.cursor_column = g.columns.saturating_sub(1);
        g.pending_wrap = true;
    } else {
        g.cursor_column = next;
    }
}

fn erase_cells(g: &mut PaneGrid, row: usize, from: usize, to: usize) {
    let end = g.columns.min(to);
    for c in from..end {
        g.rows[row][c] = BLANK_CELL.clone();
    }
}

fn erase_display(g: &mut PaneGrid, mode: usize) {
    let row = g.cursor_row;
    let column = g.cursor_column;
    let columns = g.columns;
    let height = g.height;
    match mode {
        0 => {
            erase_cells(g, row, column, columns);
            for r in row + 1..height {
                erase_cells(g, r, 0, columns);
            }
        }
        1 => {
            for r in 0..row {
                erase_cells(g, r, 0, columns);
            }
            erase_cells(g, row, 0, column + 1);
        }
        _ => {
            for r in 0..height {
                erase_cells(g, r, 0, columns);
            }
            if mode == 3 {
                g.history.clear();
            }
        }
    }
}

fn erase_line(g: &mut PaneGrid, mode: usize) {
    let row = g.cursor_row;
    let column = g.cursor_column;
    let columns = g.columns;
    match mode {
        0 => erase_cells(g, row, column, columns),
        1 => erase_cells(g, row, 0, column + 1),
        _ => erase_cells(g, row, 0, columns),
    }
}

fn insert_lines(g: &mut PaneGrid, amount: usize) {
    let row = g.cursor_row;
    if row >= g.top && row <= g.bottom {
        let bottom = g.bottom;
        shift_rows_down(g, row, bottom, amount);
    }
}

fn delete_lines(g: &mut PaneGrid, amount: usize) {
    let row = g.cursor_row;
    if row >= g.top && row <= g.bottom {
        let bottom = g.bottom;
        shift_rows_up(g, row, bottom, amount, false);
    }
}

fn delete_chars(g: &mut PaneGrid, amount: usize) {
    let row = g.cursor_row;
    let column = g.cursor_column;
    let columns = g.columns;
    let n = amount.min(columns - column);
    let line = &mut g.rows[row];
    for c in column..columns - n {
        line[c] = line[c + n].clone();
    }
    for cell in &mut line[columns - n..] {
        *cell = BLANK_CELL.clone();
    }
}

fn insert_chars(g: &mut PaneGrid, amount: usize) {
    let row = g.cursor_row;
    let column = g.cursor_column;
    let columns = g.columns;
    let n = amount.min(columns - column);
    let line = &mut g.rows[row];
    for c in (column..columns - n).rev() {
        line[c + n] = line[c].clone();
    }
    for cell in &mut line[column..column + n] {
        *cell = BLANK_CELL.clone();
    }
}

fn apply_sgr(g: &mut PaneGrid, ps: &[Option<usize>]) {
    fn sequence_of(params: &[Option<usize>]) -> String {
        let joined = params
            .iter()
            .map(|p| match p {
                Some(n) => n.to_string(),
                None => String::new(),
            })
            .collect::<Vec<_>>()
            .join(";");
        format!("\x1b[{}m", joined)
    }
    let first_param = ps.first().copied().flatten().unwrap_or(0);
    let later = ps.get(1..).unwrap_or(&[]);
    if first_param == 0 {
        g.style = if later.is_empty() {
            String::new()
        } else {
            sequence_of(later)
        };
    } else {
        let joined = format!("{}{}", g.style, sequence_of(ps));
        g.style = if joined.chars().count() > 240 {
            sequence_of(ps)
        } else {
            joined
        };
    }
}

fn save_cursor(g: &mut PaneGrid) {
    g.saved_cursor = (g.cursor_row, g.cursor_column);
}

fn restore_cursor(g: &mut PaneGrid) {
    let (row, column) = g.saved_cursor;
    move_cursor(g, row, column);
}

fn fit_rows(rows: &[Vec<Cell>], columns: usize, height: usize) -> Vec<Vec<Cell>> {
    let mut fresh = blank_rows(columns, height);
    for r in 0..height.min(rows.len()) {
        let old = &rows[r];
        for c in 0..columns.min(old.len()) {
            fresh[r][c] = old[c].clone();
        }
    }
    fresh
}

fn enter_alternate(g: &mut PaneGrid) {
    if !g.alternate {
        g.saved_main = Some(SavedMain {
            rows: std::mem::take(&mut g.rows),
            cursor_row: g.cursor_row,
            cursor_column: g.cursor_column,
        });
        g.rows = blank_rows(g.columns, g.height);
        g.alternate = true;
    }
}

fn leave_alternate(g: &mut PaneGrid) {
    if !g.alternate {
        return;
    }
    let Some(saved) = g.saved_main.as_ref() else {
        return;
    };
    let rows = fit_rows(&saved.rows, g.columns, g.height);
    let (row, column) = (saved.cursor_row, saved.cursor_column);
    g.rows = rows;
    g.alternate = false;
    move_cursor(g, row, column);
}

fn reset_grid(g: &mut PaneGrid) {
    g.rows = blank_rows(g.columns, g.height);
    g.alternate = false;
    g.style.clear();
    g.top = 0;
    g.bottom = g.height.saturating_sub(1);
    g.shown = true;
    move_cursor(g, 0, 0);
}

fn set_scroll_region(g: &mut PaneGrid, top: usize, bottom: usize) {
    if top < bottom && bottom < g.height {
        g.top = top;
        g.bottom = bottom;
    }
    move_cursor(g, 0, 0);
}

fn apply_private_modes(g: &mut PaneGrid, ps: &[Option<usize>], on: bool) {
    for mode in ps {
        match mode {
            Some(25) => g.shown = on,
            Some(47) | Some(1047) | Some(1049) => {
                if on {
                    enter_alternate(g);
                } else {
                    leave_alternate(g);
                }
            }
            _ => {}
        }
    }
}

// CSI parameters are parsed as unsigned numbers: a malformed or negative
// parameter becomes `None` and falls back to 0, as Racket's `#f` does.
fn csi_final(g: &mut PaneGrid, buffer: &str, final_char: char) {
    let lead = buffer.chars().next().unwrap_or('\0');
    let private = lead == '?';
    let ignored = matches!(lead, '>' | '<' | '=') || buffer.contains(' ');
    let body = if private { &buffer[1..] } else { buffer };
    let ps: Vec<Option<usize>> = body.split(';').map(|p| p.parse().ok()).collect();
    let raw = |index: usize| -> usize { ps.get(index).copied().flatten().unwrap_or(0) };
    let amount = |index: usize| -> usize { raw(index).max(1) };
    let row = g.cursor_row;
    let column = g.cursor_column;

    if ignored {
        return;
    }
    if private {
        if matches!(final_char, 'h' | 'l') {
            apply_private_modes(g, &ps, final_char == 'h');
        }
        return;
    }
    match final_char {
        'A' => move_cursor(g, row.saturating_sub(amount(0)), column),
        'B' | 'e' => move_cursor(g, row.saturating_add(amount(0)), column),
        'C' | 'a' => move_cursor(g, row, column.saturating_add(amount(0))),
        'D' => move_cursor(g, row, column.saturating_sub(amount(0))),
        'E' => move_cursor(g, row.saturating_add(amount(0)), 0),
        'F' => move_cursor(g, row.saturating_sub(amount(0)), 0),
        'G' => move_cursor(g, row, amount(0).saturating_sub(1)),
        'H' | 'f' => move_cursor(g, amount(0).saturating_sub(1), amount(1).saturating_sub(1)),
        'd' => move_cursor(g, amount(0).saturating_sub(1), column),
        'J' => erase_display(g, raw(0)),
        'K' => erase_line(g, raw(0)),
        'L' => insert_lines(g, amount(0)),
        'M' => delete_lines(g, amount(0)),
        'P' => delete_chars(g, amount(0)),
        '@' => insert_chars(g, amount(0)),
        'X' => erase_cells(g, row, column, column.saturating_add(amount(0))),
        'S' => scroll_region_up(g, amount(0)),
        'T' => scroll_region_down(g, amount(0)),
        'm' => apply_sgr(g, &ps),
        'r' => {
            let bottom = if raw(1) > 0 { raw(1) } else { g.height };
            set_scroll_region(g, amount(0).saturating_sub(1), bottom.saturating_sub(1));
        }
        's' => save_cursor(g),
        'u' => restore_cursor(g),
        'n' => {
            if raw(0) == 6 {
                let response = format!("\x1b[{};{}R", row + 1, column + 1);
                (g.reply)(response.as_bytes());
            }
        }
        'c' => (g.reply)(b"\x1b[?1;2c"),
        _ => {}
    }
}

fn csi_char(g: &mut PaneGrid, ch: char) {
    if (' '..='?').contains(&ch) {
        g.parse_buffer.push(ch);
    } else if ('@'..='~').contains(&ch) {
        g.parse_state = ParseState::Ground;
        let buffer = g.parse_buffer.clone();
        csi_final(g, &buffer, ch);
    } else {
        g.parse_state = ParseState::Ground;
    }
}

fn escape_char(g: &mut PaneGrid, ch: char) {
    g.parse_state = ParseState::Ground;
    match ch {
        '[' => {
            g.parse_state = ParseState::Csi;
            g.parse_buffer.clear();
        }
        ']' | 'P' | '_' | '^' | 'X' => g.parse_state = ParseState::Osc,
        '(' | ')' | '*' | '+' => g.parse_state = ParseState::Charset,
        '7' => save_cursor(g),
        '8' => restore_cursor(g),
        'M' => reverse_line_feed(g),
        'D' => line_feed(g),
        'E' => {
            g.cursor_column = 0;
            line_feed(g);
        }
        'c' => reset_grid(g),
        _ => {}
    }
}

fn osc_char(g: &mut PaneGrid, ch: char) {
    match ch {
        '\u{7}' => g.parse_state = ParseState::Ground,
        '\u{1B}' => g.parse_state = ParseState::OscEscape,
        _ => {}
    }
}

fn ground_char(g: &mut PaneGrid, ch: char) {
    let row = g.cursor_row;
    let column = g.cursor_column;
    match ch {
        '\u{1B}' => g.parse_state = ParseState::Escape,
        '\r' => {
            g.pending_wrap = false;
            g.cursor_column = 0;
        }
        '\n' | '\u{B}' | '\u{C}' => {
            g.pending_wrap = false;
            line_feed(g);
        }
        '\u{8}' => move_cursor(g, row, column.saturating_sub(1)),
        '\t' => move_cursor(g, row, column + (8 - column % 8)),
        c if c < ' ' => {}
        c => put_char(g, c),
    }
}

fn feed_char(g: &mut PaneGrid, ch: char) {
    match g.parse_state {
        ParseState::Ground => ground_char(g, ch),
        ParseState::Escape => escape_char(g, ch),
        ParseState::Csi => csi_char(g, ch),
        ParseState::Osc => osc_char(g, ch),
        ParseState::OscEscape => {
            g.parse_state = if ch == '\\' {
                ParseState::Ground
            } else {
                ParseState::Osc
            };
        }
        ParseState::Charset => g.parse_state = ParseState::Ground,
    }
}

pub fn pane_grid_feed(g: &mut PaneGrid, text: &str) {
    for ch in text.chars() {
        feed_char(g, ch);
    }
}

pub fn pane_grid_resize(g: &mut PaneGrid, columns: usize, height: usize) {
    let overflow = (g.cursor_row + 1).saturating_sub(height);
    let drop_rows = overflow > 0 && !g.alternate;
    let mut rows = std::mem::take(&mut g.rows);
    if drop_rows {
        for row in rows.drain(..overflow) {
            remember_row(g, row);
        }
    }
    if g.alternate {
        if let Some(saved) = g.saved_main.as_mut() {
            let fitted = fit_rows(&saved.rows, columns, height);
            saved.rows = fitted;
        }
    }
    g.rows = fit_rows(&rows, columns, height);
    g.columns = columns;
    g.height = height;
    g.top = 0;
    g.bottom = height.saturating_sub(1);
    let row = g
        .cursor_row
        .saturating_sub(if drop_rows { overflow } else { 0 });
    let column = g.cursor_column;
    move_cursor(g, row, column);
}
