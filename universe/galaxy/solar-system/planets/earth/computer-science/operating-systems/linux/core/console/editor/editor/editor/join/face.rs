//! One job: the face of the editor, the only writer of the terminal.
//!
//! The meaning side composes a frame as a grid of cells and sends it here as
//! one JSON line on stdin, in one of two shapes:
//!
//!   {"w":80,"h":24,"cx":10,"cy":4,"shown":true,
//!    "rows":[[[ "text", "1;38;2;255;0;0" ], ...], ...]}
//!
//!   {"w":80,"h":24,"text":"<raw frame text>"}
//!
//! The first is a list of runs: a run is its text and the SGR parameters that
//! style it, in order (the same numbers a terminal would read between ESC [
//! and m). The second is the terminal text itself, the same string a terminal
//! would receive; it is parsed here by a small ANSI emulator, a port of
//! drawing/screen-grid.rkt, into cells of a character and its style. Either
//! way this program turns the frame into ratatui cells and lets ratatui diff
//! them against the previous frame, so nothing here writes cursor moves or
//! decides which cells changed.
//!
//! The meaning side still owns the terminal modes (raw mode, the alternate
//! screen): this program only draws and places the cursor.

use std::io::{self, BufRead};

use ratatui::backend::{Backend, CrosstermBackend};
use ratatui::layout::Position;
use ratatui::style::{Color, Modifier, Style};
use ratatui::Terminal;
use serde_json::Value;

/// One run of a row: its text and the SGR parameters that style it.
struct Run {
    text: String,
    params: String,
}

/// One frame: the grid size, the cursor, and either runs or the raw text.
struct Frame {
    w: u16,
    h: u16,
    cx: u16,
    cy: u16,
    shown: bool,
    content: Content,
}

/// What a frame carries: rows of runs, or text for the grid parser.
enum Content {
    Runs(Vec<Vec<Run>>),
    Grid(PaneGrid),
}

fn number(v: &Value, key: &str) -> u16 {
    v.get(key).and_then(|n| n.as_u64()).unwrap_or(0) as u16
}

fn parse_frame(v: &Value) -> Option<Frame> {
    let w = number(v, "w");
    let h = number(v, "h");
    if let Some(text) = v.get("text").and_then(|t| t.as_str()) {
        let mut grid = PaneGrid::new(w as usize, h as usize);
        grid.feed(text);
        return Some(Frame {
            w,
            h,
            cx: grid.cursor_column as u16,
            cy: grid.cursor_row as u16,
            shown: grid.shown,
            content: Content::Grid(grid),
        });
    }
    let rows = v.get("rows")?.as_array()?;
    let mut out: Vec<Vec<Run>> = Vec::with_capacity(rows.len());
    for row in rows {
        let mut runs: Vec<Run> = Vec::new();
        for run in row.as_array()? {
            let parts = run.as_array()?;
            let text = parts.first()?.as_str()?.to_string();
            let params = parts
                .get(1)
                .and_then(|p| p.as_str())
                .unwrap_or("")
                .to_string();
            runs.push(Run { text, params });
        }
        out.push(runs);
    }
    Some(Frame {
        w,
        h,
        cx: number(v, "cx"),
        cy: number(v, "cy"),
        shown: v.get("shown").and_then(|b| b.as_bool()).unwrap_or(false),
        content: Content::Runs(out),
    })
}

// ---------------------------------------------------------------------------
// The screen grid: a port of drawing/screen-grid.rkt.
//
// It keeps a grid of cells (a character and the SGR style it carries), a
// cursor row and column, the shown flag, a scroll region and the alternate
// screen, and feeds frame text into it one character at a time.
// ---------------------------------------------------------------------------

/// One cell of the grid. The right half of a wide character is `'\0'`.
#[derive(Clone, Copy)]
struct Cell {
    ch: char,
    style: Style,
}

fn blank_cell() -> Cell {
    Cell {
        ch: ' ',
        style: Style::default(),
    }
}

fn blank_row(columns: usize) -> Vec<Cell> {
    vec![blank_cell(); columns]
}

fn blank_rows(columns: usize, height: usize) -> Vec<Vec<Cell>> {
    (0..height).map(|_| blank_row(columns)).collect()
}

/// The columns a character takes, from drawing/screen-width.rkt. The mark and
/// format categories are approximated: Rust's standard library has no general
/// category, and the crate has no Unicode tables of its own.
fn char_columns(ch: char) -> usize {
    let n = ch as u32;
    if n < 32 {
        0
    } else if n < 127 {
        1
    } else if n < 160 {
        0
    } else if is_zero_width_mark(ch) {
        0
    } else if (0x1100..=0x115F).contains(&n)
        || (0x2E80..=0xA4CF).contains(&n)
        || (0xAC00..=0xD7A3).contains(&n)
        || (0xF900..=0xFAFF).contains(&n)
        || (0xFE30..=0xFE6F).contains(&n)
        || (0xFF00..=0xFF60).contains(&n)
        || (0xFFE0..=0xFFE6).contains(&n)
        || (0x1F300..=0x1F64F).contains(&n)
        || (0x1F680..=0x1F6FF).contains(&n)
        || (0x1F900..=0x1F9FF).contains(&n)
        || (0x20000..=0x3FFFD).contains(&n)
    {
        2
    } else {
        1
    }
}

/// Combining marks, enclosing marks and format characters: the common ranges
/// of the `mn`, `me` and `cf` categories, which take no column.
fn is_zero_width_mark(ch: char) -> bool {
    matches!(
        ch as u32,
        0x0300..=0x036F
            | 0x0483..=0x0489
            | 0x0591..=0x05BD
            | 0x05BF
            | 0x05C1..=0x05C2
            | 0x05C4..=0x05C5
            | 0x05C7
            | 0x0610..=0x061A
            | 0x064B..=0x065F
            | 0x0670
            | 0x06D6..=0x06DC
            | 0x06DF..=0x06E4
            | 0x06E7..=0x06E8
            | 0x06EA..=0x06ED
            | 0x0730..=0x074A
            | 0x07A6..=0x07B0
            | 0x0816..=0x082D
            | 0x0859..=0x085B
            | 0x08D3..=0x0902
            | 0x093A
            | 0x093C
            | 0x0941..=0x0948
            | 0x094D
            | 0x0951..=0x0957
            | 0x0962..=0x0963
            | 0x0981
            | 0x09BC
            | 0x09C1..=0x09C4
            | 0x09CD
            | 0x09E2..=0x09E3
            | 0x0A01..=0x0A02
            | 0x0A3C
            | 0x0A41..=0x0A42
            | 0x0A47..=0x0A48
            | 0x0A4B..=0x0A4D
            | 0x0A51
            | 0x0A70..=0x0A71
            | 0x0A75
            | 0x0A81..=0x0A82
            | 0x0ABC
            | 0x0AC1..=0x0AC5
            | 0x0AC7..=0x0AC8
            | 0x0ACD
            | 0x0AE2..=0x0AE3
            | 0x0B01
            | 0x0B3C
            | 0x0B3F
            | 0x0B41..=0x0B44
            | 0x0B4D
            | 0x0B56
            | 0x0B62..=0x0B63
            | 0x0B82
            | 0x0BC0
            | 0x0BCD
            | 0x0C00
            | 0x0C04
            | 0x0C3E..=0x0C40
            | 0x0C46..=0x0C48
            | 0x0C4A..=0x0C4D
            | 0x0C55..=0x0C56
            | 0x0C62..=0x0C63
            | 0x0C81
            | 0x0CBC
            | 0x0CBF
            | 0x0CC6
            | 0x0CCC..=0x0CCD
            | 0x0CE2..=0x0CE3
            | 0x0D00..=0x0D01
            | 0x0D3B..=0x0D3C
            | 0x0D41..=0x0D44
            | 0x0D4D
            | 0x0D62..=0x0D63
            | 0x0DCA
            | 0x0DD2..=0x0DD4
            | 0x0DD6
            | 0x0E31
            | 0x0E34..=0x0E3A
            | 0x0E47..=0x0E4E
            | 0x0EB1
            | 0x0EB4..=0x0EBC
            | 0x0EC8..=0x0ECD
            | 0x0F18..=0x0F19
            | 0x0F35
            | 0x0F37
            | 0x0F39
            | 0x0F71..=0x0F7E
            | 0x0F80..=0x0F84
            | 0x0F86..=0x0F87
            | 0x0F8D..=0x0F97
            | 0x0F99..=0x0FBC
            | 0x0FC6
            | 0x102D..=0x1030
            | 0x1032..=0x1037
            | 0x1039..=0x103A
            | 0x103D..=0x103E
            | 0x1058..=0x1059
            | 0x105E..=0x1060
            | 0x1071..=0x1074
            | 0x1082
            | 0x1085..=0x1086
            | 0x108D
            | 0x109D
            | 0x135D..=0x135F
            | 0x1712..=0x1714
            | 0x1732..=0x1734
            | 0x1752..=0x1753
            | 0x1772..=0x1773
            | 0x17B4..=0x17B5
            | 0x17B7..=0x17BD
            | 0x17C6
            | 0x17C9..=0x17D3
            | 0x17DD
            | 0x180B..=0x180D
            | 0x1885..=0x1886
            | 0x18A9
            | 0x1920..=0x1922
            | 0x1927..=0x1928
            | 0x1932
            | 0x1939..=0x193B
            | 0x1A17..=0x1A18
            | 0x1A1B
            | 0x1A56
            | 0x1A58..=0x1A5E
            | 0x1A60
            | 0x1A62
            | 0x1A65..=0x1A6C
            | 0x1A73..=0x1A7C
            | 0x1A7F
            | 0x1AB0..=0x1ABE
            | 0x1B00..=0x1B03
            | 0x1B34
            | 0x1B36..=0x1B3A
            | 0x1B3C
            | 0x1B42
            | 0x1B6B..=0x1B73
            | 0x1B80..=0x1B81
            | 0x1BA2..=0x1BA5
            | 0x1BA8..=0x1BA9
            | 0x1BAB..=0x1BAD
            | 0x1BE6
            | 0x1BE8..=0x1BE9
            | 0x1BED
            | 0x1BEF..=0x1BF1
            | 0x1C2C..=0x1C33
            | 0x1C36..=0x1C37
            | 0x1CD0..=0x1CD2
            | 0x1CD4..=0x1CE0
            | 0x1CE2..=0x1CE8
            | 0x1CED
            | 0x1CF4
            | 0x1CF8..=0x1CF9
            | 0x1DC0..=0x1DFF
            | 0x200B..=0x200F
            | 0x2028..=0x202E
            | 0x2060..=0x2064
            | 0x2066..=0x206F
            | 0x20D0..=0x20F0
            | 0x2CEF..=0x2CF1
            | 0x2D7F
            | 0x2DE0..=0x2DFF
            | 0x302A..=0x302D
            | 0x3099..=0x309A
            | 0xA66F..=0xA672
            | 0xA674..=0xA67D
            | 0xA69E..=0xA69F
            | 0xA6F0..=0xA6F1
            | 0xA802
            | 0xA806
            | 0xA80B
            | 0xA825..=0xA826
            | 0xA8C4..=0xA8C5
            | 0xA8E0..=0xA8F1
            | 0xA926..=0xA92D
            | 0xA947..=0xA951
            | 0xA980..=0xA982
            | 0xA9B3
            | 0xA9B6..=0xA9B9
            | 0xA9BC
            | 0xA9E5
            | 0xAA29..=0xAA2E
            | 0xAA31..=0xAA32
            | 0xAA35..=0xAA36
            | 0xAA43
            | 0xAA4C
            | 0xAA7C
            | 0xAAB0
            | 0xAAB2..=0xAAB4
            | 0xAAB7..=0xAAB8
            | 0xAABE..=0xAABF
            | 0xAAC1
            | 0xAAEC..=0xAAED
            | 0xAAF6
            | 0xABE5
            | 0xABE8
            | 0xABED
            | 0xFB1E
            | 0xFE00..=0xFE0F
            | 0xFE20..=0xFE2F
            | 0xFEFF
            | 0x101FD
            | 0x102E0
            | 0x10376..=0x1037A
            | 0x10A01..=0x10A03
            | 0x10A05..=0x10A06
            | 0x10A0C..=0x10A0F
            | 0x10A38..=0x10A3A
            | 0x10A3F
            | 0x10AE5..=0x10AE6
            | 0x11001
            | 0x11038..=0x11046
            | 0x1107F..=0x11081
            | 0x110B3..=0x110B6
            | 0x110B9..=0x110BA
            | 0x11100..=0x11102
            | 0x11127..=0x1112B
            | 0x1112D..=0x11134
            | 0x11173
            | 0x11180..=0x11181
            | 0x111B6..=0x111BE
            | 0x111CA..=0x111CC
            | 0x1122F..=0x11231
            | 0x11234
            | 0x11236..=0x11237
            | 0x1123E
            | 0x112DF
            | 0x112E3..=0x112EA
            | 0x11300..=0x11301
            | 0x1133C
            | 0x11340
            | 0x11366..=0x1136C
            | 0x11370..=0x11374
            | 0x11438..=0x1143F
            | 0x11442..=0x11444
            | 0x11446
            | 0x114B3..=0x114B8
            | 0x114BA
            | 0x114BF..=0x114C0
            | 0x114C2..=0x114C3
            | 0x115B2..=0x115B5
            | 0x115BC..=0x115BD
            | 0x115BF..=0x115C0
            | 0x115DC..=0x115DD
            | 0x11633..=0x1163A
            | 0x1163D
            | 0x1163F..=0x11640
            | 0x116AB
            | 0x116AD
            | 0x116B0..=0x116B5
            | 0x116B7
            | 0x1171D..=0x1171F
            | 0x11722..=0x11725
            | 0x11727..=0x1172B
            | 0x11C30..=0x11C36
            | 0x11C38..=0x11C3D
            | 0x11C3F
            | 0x11C92..=0x11CA7
            | 0x11CAA..=0x11CB0
            | 0x11CB2..=0x11CB3
            | 0x11CB5..=0x11CB6
            | 0x16AF0..=0x16AF4
            | 0x16B30..=0x16B36
            | 0x16F8F..=0x16F92
            | 0x1BC9D..=0x1BC9E
            | 0x1D167..=0x1D169
            | 0x1D17B..=0x1D182
            | 0x1D185..=0x1D18B
            | 0x1D1AA..=0x1D1AD
            | 0x1D242..=0x1D244
            | 0x1DA00..=0x1DA36
            | 0x1DA3B..=0x1DA6C
            | 0x1DA75
            | 0x1DA84
            | 0x1DA9B..=0x1DA9F
            | 0x1DAA1..=0x1DAAF
            | 0x1E000..=0x1E006
            | 0x1E008..=0x1E018
            | 0x1E01B..=0x1E021
            | 0x1E023..=0x1E024
            | 0x1E026..=0x1E02A
            | 0x1E8D0..=0x1E8D6
            | 0x1E944..=0x1E94A
            | 0xE0100..=0xE01EF
    )
}

/// Where the parser is in the ANSI stream.
#[derive(Clone, Copy, PartialEq, Eq)]
enum ParseState {
    Ground,
    Escape,
    Csi,
    Osc,
    OscEscape,
    Charset,
}

/// A grid of cells, a cursor, and the state a terminal keeps while reading
/// its text.
struct PaneGrid {
    columns: usize,
    height: usize,
    rows: Vec<Vec<Cell>>,
    cursor_row: usize,
    cursor_column: usize,
    style: Style,
    /// The length of the SGR text `style` stands for, for the 240-char cap.
    style_len: usize,
    shown: bool,
    top: usize,
    bottom: usize,
    pending_wrap: bool,
    parse_state: ParseState,
    parse_buffer: String,
    alternate: bool,
    saved_main: Option<(Vec<Vec<Cell>>, usize, usize)>,
    saved_cursor: (usize, usize),
}

impl PaneGrid {
    fn new(columns: usize, height: usize) -> Self {
        let columns = columns.max(1);
        let height = height.max(1);
        PaneGrid {
            columns,
            height,
            rows: blank_rows(columns, height),
            cursor_row: 0,
            cursor_column: 0,
            style: Style::default(),
            style_len: 0,
            shown: true,
            top: 0,
            bottom: height - 1,
            pending_wrap: false,
            parse_state: ParseState::Ground,
            parse_buffer: String::new(),
            alternate: false,
            saved_main: None,
            saved_cursor: (0, 0),
        }
    }

    fn feed(&mut self, text: &str) {
        for ch in text.chars() {
            self.feed_char(ch);
        }
    }

    fn feed_char(&mut self, ch: char) {
        match self.parse_state {
            ParseState::Ground => self.ground_char(ch),
            ParseState::Escape => self.escape_char(ch),
            ParseState::Csi => self.csi_char(ch),
            ParseState::Osc => self.osc_char(ch),
            ParseState::OscEscape => {
                self.parse_state = if ch == '\\' {
                    ParseState::Ground
                } else {
                    ParseState::Osc
                };
            }
            ParseState::Charset => self.parse_state = ParseState::Ground,
        }
    }

    fn move_cursor(&mut self, row: i64, column: i64) {
        self.cursor_row = row.clamp(0, self.height as i64 - 1) as usize;
        self.cursor_column = column.clamp(0, self.columns as i64 - 1) as usize;
        self.pending_wrap = false;
    }

    fn line_feed(&mut self) {
        let row = self.cursor_row;
        if row == self.bottom {
            self.scroll_region_up(1);
        } else if row + 1 < self.height {
            self.cursor_row = row + 1;
        }
    }

    fn reverse_line_feed(&mut self) {
        let row = self.cursor_row;
        if row == self.top {
            self.scroll_region_down(1);
        } else if row > 0 {
            self.cursor_row = row - 1;
        }
    }

    fn put_char(&mut self, ch: char) {
        let width = char_columns(ch);
        if width == 0 || width > self.columns {
            return;
        }
        if self.pending_wrap || self.cursor_column + width > self.columns {
            self.pending_wrap = false;
            self.cursor_column = 0;
            self.line_feed();
        }
        let row = self.cursor_row;
        let column = self.cursor_column;
        self.rows[row][column] = Cell {
            ch,
            style: self.style,
        };
        if width == 2 {
            self.rows[row][column + 1] = Cell {
                ch: '\0',
                style: self.style,
            };
        }
        let next = column + width;
        if next >= self.columns {
            self.cursor_column = self.columns - 1;
            self.pending_wrap = true;
        } else {
            self.cursor_column = next;
        }
    }

    fn erase_cells(&mut self, row: usize, from: i64, to: i64) {
        let start = from.max(0) as usize;
        let end = to.min(self.columns as i64).max(0) as usize;
        for c in start..end {
            self.rows[row][c] = blank_cell();
        }
    }

    fn erase_display(&mut self, mode: i64) {
        let row = self.cursor_row;
        let column = self.cursor_column as i64;
        let columns = self.columns as i64;
        let height = self.height;
        match mode {
            0 => {
                self.erase_cells(row, column, columns);
                for r in row + 1..height {
                    self.erase_cells(r, 0, columns);
                }
            }
            1 => {
                for r in 0..row {
                    self.erase_cells(r, 0, columns);
                }
                self.erase_cells(row, 0, column + 1);
            }
            _ => {
                for r in 0..height {
                    self.erase_cells(r, 0, columns);
                }
            }
        }
    }

    fn erase_line(&mut self, mode: i64) {
        let row = self.cursor_row;
        let column = self.cursor_column as i64;
        let columns = self.columns as i64;
        match mode {
            0 => self.erase_cells(row, column, columns),
            1 => self.erase_cells(row, 0, column + 1),
            _ => self.erase_cells(row, 0, columns),
        }
    }

    fn shift_rows_up(&mut self, top: usize, bottom: usize, amount: usize) {
        let times = amount.min(bottom - top + 1);
        for _ in 0..times {
            self.rows.remove(top);
            self.rows.insert(bottom, blank_row(self.columns));
        }
    }

    fn shift_rows_down(&mut self, top: usize, bottom: usize, amount: usize) {
        let times = amount.min(bottom - top + 1);
        for _ in 0..times {
            self.rows.remove(bottom);
            self.rows.insert(top, blank_row(self.columns));
        }
    }

    fn scroll_region_up(&mut self, amount: usize) {
        self.shift_rows_up(self.top, self.bottom, amount);
    }

    fn scroll_region_down(&mut self, amount: usize) {
        self.shift_rows_down(self.top, self.bottom, amount);
    }

    fn insert_lines(&mut self, amount: usize) {
        let row = self.cursor_row;
        if row >= self.top && row <= self.bottom {
            self.shift_rows_down(row, self.bottom, amount);
        }
    }

    fn delete_lines(&mut self, amount: usize) {
        let row = self.cursor_row;
        if row >= self.top && row <= self.bottom {
            self.shift_rows_up(row, self.bottom, amount);
        }
    }

    fn delete_chars(&mut self, amount: usize) {
        let row = self.cursor_row;
        let column = self.cursor_column;
        let columns = self.columns;
        let n = amount.min(columns - column);
        for c in column..columns - n {
            self.rows[row][c] = self.rows[row][c + n];
        }
        for c in columns - n..columns {
            self.rows[row][c] = blank_cell();
        }
    }

    fn insert_chars(&mut self, amount: usize) {
        let row = self.cursor_row;
        let column = self.cursor_column;
        let columns = self.columns;
        let n = amount.min(columns - column);
        for c in (column + n..columns).rev() {
            self.rows[row][c] = self.rows[row][c - n];
        }
        for c in column..column + n {
            self.rows[row][c] = blank_cell();
        }
    }

    fn save_cursor(&mut self) {
        self.saved_cursor = (self.cursor_row, self.cursor_column);
    }

    fn restore_cursor(&mut self) {
        let (row, column) = self.saved_cursor;
        self.move_cursor(row as i64, column as i64);
    }

    fn enter_alternate(&mut self) {
        if !self.alternate {
            let blank = blank_rows(self.columns, self.height);
            let main = std::mem::replace(&mut self.rows, blank);
            self.saved_main = Some((main, self.cursor_row, self.cursor_column));
            self.alternate = true;
        }
    }

    fn leave_alternate(&mut self) {
        if self.alternate {
            if let Some((saved, row, column)) = self.saved_main.take() {
                self.rows = fit_rows(&saved, self.columns, self.height);
                self.alternate = false;
                self.move_cursor(row as i64, column as i64);
            }
        }
    }

    fn reset_grid(&mut self) {
        self.rows = blank_rows(self.columns, self.height);
        self.alternate = false;
        self.style = Style::default();
        self.style_len = 0;
        self.top = 0;
        self.bottom = self.height - 1;
        self.shown = true;
        self.move_cursor(0, 0);
    }

    fn set_scroll_region(&mut self, top: i64, bottom: i64) {
        if top >= 0 && top < bottom && bottom < self.height as i64 {
            self.top = top as usize;
            self.bottom = bottom as usize;
        }
        self.move_cursor(0, 0);
    }

    fn apply_private_modes(&mut self, ps: &[Option<i64>], on: bool) {
        for mode in ps {
            match mode.unwrap_or(0) {
                25 => self.shown = on,
                47 | 1047 | 1049 => {
                    if on {
                        self.enter_alternate();
                    } else {
                        self.leave_alternate();
                    }
                }
                _ => {}
            }
        }
    }

    fn apply_sgr(&mut self, ps: &[Option<i64>]) {
        let first_param = ps.first().and_then(|p| *p).unwrap_or(0);
        if first_param == 0 {
            self.style = Style::default();
            self.style_len = 0;
            let later = if ps.is_empty() { &[][..] } else { &ps[1..] };
            if !later.is_empty() {
                apply_sgr_numbers(&mut self.style, later);
                self.style_len = sgr_sequence_len(later);
            }
        } else {
            let sequence = sgr_sequence_len(ps);
            if self.style_len + sequence > 240 {
                self.style = Style::default();
                self.style_len = 0;
            }
            apply_sgr_numbers(&mut self.style, ps);
            self.style_len += sequence;
        }
    }

    fn csi_final(&mut self, buffer: &str, final_char: char) {
        let lead = buffer.chars().next().unwrap_or('\0');
        let private = lead == '?';
        let ignored = matches!(lead, '>' | '<' | '=') || buffer.contains(' ');
        let body = if private { &buffer[1..] } else { buffer };
        let ps: Vec<Option<i64>> = body.split(';').map(|p| p.parse::<i64>().ok()).collect();
        let raw = |index: usize| ps.get(index).and_then(|p| *p).unwrap_or(0);
        let amount = |index: usize| raw(index).max(1);
        let row = self.cursor_row as i64;
        let column = self.cursor_column as i64;
        if ignored {
            return;
        }
        if private {
            if final_char == 'h' || final_char == 'l' {
                self.apply_private_modes(&ps, final_char == 'h');
            }
            return;
        }
        match final_char {
            'A' => self.move_cursor(row - amount(0), column),
            'B' | 'e' => self.move_cursor(row + amount(0), column),
            'C' | 'a' => self.move_cursor(row, column + amount(0)),
            'D' => self.move_cursor(row, column - amount(0)),
            'E' => self.move_cursor(row + amount(0), 0),
            'F' => self.move_cursor(row - amount(0), 0),
            'G' => self.move_cursor(row, amount(0) - 1),
            'H' | 'f' => self.move_cursor(amount(0) - 1, amount(1) - 1),
            'd' => self.move_cursor(amount(0) - 1, column),
            'J' => self.erase_display(raw(0)),
            'K' => self.erase_line(raw(0)),
            'L' => self.insert_lines(amount(0) as usize),
            'M' => self.delete_lines(amount(0) as usize),
            'P' => self.delete_chars(amount(0) as usize),
            '@' => self.insert_chars(amount(0) as usize),
            'X' => self.erase_cells(row as usize, column, column + amount(0)),
            'S' => self.scroll_region_up(amount(0) as usize),
            'T' => self.scroll_region_down(amount(0) as usize),
            'm' => self.apply_sgr(&ps),
            'r' => {
                let bottom = if raw(1) > 0 {
                    raw(1)
                } else {
                    self.height as i64
                };
                self.set_scroll_region(amount(0) - 1, bottom - 1);
            }
            's' => self.save_cursor(),
            'u' => self.restore_cursor(),
            _ => {}
        }
    }

    fn csi_char(&mut self, ch: char) {
        if (' '..='?').contains(&ch) {
            self.parse_buffer.push(ch);
        } else if ('@'..='~').contains(&ch) {
            self.parse_state = ParseState::Ground;
            let buffer = std::mem::take(&mut self.parse_buffer);
            self.csi_final(&buffer, ch);
        } else {
            self.parse_state = ParseState::Ground;
        }
    }

    fn escape_char(&mut self, ch: char) {
        self.parse_state = ParseState::Ground;
        match ch {
            '[' => {
                self.parse_state = ParseState::Csi;
                self.parse_buffer.clear();
            }
            ']' | 'P' | '_' | '^' | 'X' => self.parse_state = ParseState::Osc,
            '(' | ')' | '*' | '+' => self.parse_state = ParseState::Charset,
            '7' => self.save_cursor(),
            '8' => self.restore_cursor(),
            'M' => self.reverse_line_feed(),
            'D' => self.line_feed(),
            'E' => {
                self.cursor_column = 0;
                self.line_feed();
            }
            'c' => self.reset_grid(),
            _ => {}
        }
    }

    fn osc_char(&mut self, ch: char) {
        if ch == '\u{7}' {
            self.parse_state = ParseState::Ground;
        } else if ch == '\u{1b}' {
            self.parse_state = ParseState::OscEscape;
        }
    }

    fn ground_char(&mut self, ch: char) {
        let row = self.cursor_row as i64;
        let column = self.cursor_column as i64;
        match ch {
            '\u{1b}' => self.parse_state = ParseState::Escape,
            '\r' => {
                self.pending_wrap = false;
                self.cursor_column = 0;
            }
            '\n' | '\u{b}' | '\u{c}' => {
                self.pending_wrap = false;
                self.line_feed();
            }
            '\u{8}' => self.move_cursor(row, column - 1),
            '\t' => {
                let next = column + (8 - column % 8);
                self.move_cursor(row, next);
            }
            c if c < ' ' => {}
            c => self.put_char(c),
        }
    }
}

fn fit_rows(rows: &[Vec<Cell>], columns: usize, height: usize) -> Vec<Vec<Cell>> {
    let mut fresh = blank_rows(columns, height);
    for r in 0..height.min(rows.len()) {
        for c in 0..columns.min(rows[r].len()) {
            fresh[r][c] = rows[r][c];
        }
    }
    fresh
}

/// The length of the SGR text `ps` stands for: ESC [ joined m.
fn sgr_sequence_len(ps: &[Option<i64>]) -> usize {
    let joined: usize = ps
        .iter()
        .enumerate()
        .map(|(i, p)| {
            let digits = p.map(|n| n.to_string().len()).unwrap_or(0);
            digits + if i > 0 { 1 } else { 0 }
        })
        .sum();
    3 + joined
}

/// Apply SGR parameters in order to a style, the way a terminal would.
fn apply_sgr_numbers(style: &mut Style, params: &[Option<i64>]) {
    let nums: Vec<i64> = params.iter().map(|p| p.unwrap_or(0)).collect();
    let mut i = 0;
    while i < nums.len() {
        let n = nums[i];
        match n {
            0 => *style = Style::default(),
            1 => style.add_modifier.insert(Modifier::BOLD),
            2 => style.add_modifier.insert(Modifier::DIM),
            3 => style.add_modifier.insert(Modifier::ITALIC),
            4 => style.add_modifier.insert(Modifier::UNDERLINED),
            5 => style.add_modifier.insert(Modifier::SLOW_BLINK),
            7 => style.add_modifier.insert(Modifier::REVERSED),
            8 => style.add_modifier.insert(Modifier::HIDDEN),
            9 => style.add_modifier.insert(Modifier::CROSSED_OUT),
            22 => style.add_modifier.remove(Modifier::BOLD | Modifier::DIM),
            23 => style.add_modifier.remove(Modifier::ITALIC),
            24 => style.add_modifier.remove(Modifier::UNDERLINED),
            25 => style.add_modifier.remove(Modifier::SLOW_BLINK),
            27 => style.add_modifier.remove(Modifier::REVERSED),
            28 => style.add_modifier.remove(Modifier::HIDDEN),
            29 => style.add_modifier.remove(Modifier::CROSSED_OUT),
            30..=37 => style.fg = Some(ansi_colour((n - 30) as u8, false)),
            39 => style.fg = None,
            40..=47 => style.bg = Some(ansi_colour((n - 40) as u8, false)),
            49 => style.bg = None,
            90..=97 => style.fg = Some(ansi_colour((n - 90) as u8, true)),
            100..=107 => style.bg = Some(ansi_colour((n - 100) as u8, true)),
            38 | 48 => {
                let foreground = n == 38;
                let kind = nums.get(i + 1).copied();
                if kind == Some(2) && i + 4 < nums.len() {
                    let c = Color::Rgb(
                        nums[i + 2] as u8,
                        nums[i + 3] as u8,
                        nums[i + 4] as u8,
                    );
                    if foreground {
                        style.fg = Some(c)
                    } else {
                        style.bg = Some(c)
                    }
                    i += 4;
                } else if kind == Some(5) && i + 2 < nums.len() {
                    let c = Color::Indexed(nums[i + 2] as u8);
                    if foreground {
                        style.fg = Some(c)
                    } else {
                        style.bg = Some(c)
                    }
                    i += 2;
                }
            }
            _ => {}
        }
        i += 1;
    }
}

/// One ANSI colour number (30..=37, 90..=97 and their background) as a colour.
fn ansi_colour(n: u8, bright: bool) -> Color {
    match (n, bright) {
        (0, false) => Color::Black,
        (1, false) => Color::Red,
        (2, false) => Color::Green,
        (3, false) => Color::Yellow,
        (4, false) => Color::Blue,
        (5, false) => Color::Magenta,
        (6, false) => Color::Cyan,
        (7, false) => Color::Gray,
        (0, true) => Color::DarkGray,
        (1, true) => Color::LightRed,
        (2, true) => Color::LightGreen,
        (3, true) => Color::LightYellow,
        (4, true) => Color::LightBlue,
        (5, true) => Color::LightMagenta,
        (6, true) => Color::LightCyan,
        (7, true) => Color::White,
        _ => Color::Reset,
    }
}

/// Apply SGR parameters in order, the way a terminal would.
fn parse_sgr(params: &str) -> Style {
    let params: Vec<Option<i64>> = params.split(';').map(|p| p.parse().ok()).collect();
    let mut style = Style::default();
    apply_sgr_numbers(&mut style, &params);
    style
}

/// Draw one frame into the buffer of a terminal, then let ratatui write the
/// cells that changed and place the cursor.
fn draw_frame<B: Backend>(terminal: &mut Terminal<B>, frame: &Frame) -> Result<(), B::Error> {
    terminal.draw(|f| {
        let area = f.area();
        match &frame.content {
            Content::Runs(rows) => {
                let width = area.width.min(frame.w.max(1));
                let buf = f.buffer_mut();
                for (y, runs) in rows.iter().enumerate() {
                    if y as u16 >= area.height || y as u16 >= frame.h.max(1) {
                        break;
                    }
                    let mut x = 0u16;
                    for run in runs {
                        if x >= width {
                            break;
                        }
                        let style = parse_sgr(&run.params);
                        let room = (width - x) as usize;
                        let (next, _) = buf.set_stringn(x, y as u16, &run.text, room, style);
                        x = next;
                    }
                }
            }
            Content::Grid(grid) => {
                let width = area.width.min(grid.columns as u16);
                let height = area.height.min(grid.height as u16);
                let buf = f.buffer_mut();
                for y in 0..height as usize {
                    for x in 0..width as usize {
                        let cell = grid.rows[y][x];
                        if cell.ch == '\0' {
                            continue;
                        }
                        let mut bytes = [0u8; 4];
                        let symbol = cell.ch.encode_utf8(&mut bytes);
                        let target = &mut buf[(x as u16, y as u16)];
                        target.set_symbol(symbol);
                        target.set_style(cell.style);
                        let wide = char_columns(cell.ch) as u16;
                        for nx in (x as u16 + 1)..(x as u16 + wide).min(area.width) {
                            buf[(nx, y as u16)].reset();
                        }
                    }
                }
            }
        }
        if frame.shown {
            f.set_cursor_position(Position::new(frame.cx, frame.cy));
        }
    })?;
    Ok(())
}

/// One line from the meaning side: a frame to draw, or a reset after
/// something else wrote the screen (a picker, a shell command).
fn main() -> io::Result<()> {
    let backend = CrosstermBackend::new(io::stdout());
    let mut terminal = Terminal::new(backend)?;
    let input: Box<dyn BufRead + Send> = match std::env::args().nth(1) {
        Some(path) => Box::new(io::BufReader::new(std::fs::File::open(path)?)),
        None => Box::new(io::BufReader::new(io::stdin())),
    };
    // Read ahead on a thread and draw only the latest message: when keys come
    // in a burst, the screen catches up instead of replaying every frame.
    let (send, receive) = std::sync::mpsc::channel::<Msg>();
    std::thread::spawn(move || {
        for line in input.lines().map_while(Result::ok) {
            if line.trim().is_empty() {
                continue;
            }
            let Ok(v) = serde_json::from_str::<Value>(&line) else {
                continue;
            };
            let msg = if v.get("reset").and_then(|b| b.as_bool()).unwrap_or(false) {
                Msg::Reset
            } else if let Some(frame) = parse_frame(&v) {
                Msg::Frame(frame)
            } else {
                continue;
            };
            if send.send(msg).is_err() {
                break;
            }
        }
    });
    while let Ok(first) = receive.recv() {
        let mut latest = first;
        while let Ok(next) = receive.try_recv() {
            latest = next;
        }
        match latest {
            Msg::Frame(frame) => draw_frame(&mut terminal, &frame)?,
            Msg::Reset => terminal.clear()?,
        }
    }
    terminal.show_cursor()?;
    Ok(())
}

/// One message from the meaning side.
enum Msg {
    Frame(Frame),
    Reset,
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::backend::TestBackend;

    fn draw(line: &str, w: u16, h: u16) -> Terminal<TestBackend> {
        let frame = parse_frame(&serde_json::from_str(line).unwrap()).expect("the frame parses");
        let mut terminal = Terminal::new(TestBackend::new(w, h)).unwrap();
        draw_frame(&mut terminal, &frame).unwrap();
        terminal
    }

    /// Draw a text frame at the given size.
    fn draw_text(text: &str, w: u16, h: u16) -> Terminal<TestBackend> {
        let line = serde_json::json!({ "w": w, "h": h, "text": text }).to_string();
        draw(&line, w, h)
    }

    /// Parse a text frame without drawing it, to see the cursor and grid.
    fn grid(text: &str, w: usize, h: usize) -> PaneGrid {
        let mut grid = PaneGrid::new(w, h);
        grid.feed(text);
        grid
    }

    #[test]
    fn a_frame_becomes_cells_with_their_styles() {
        let terminal = draw(
            r#"{"w":10,"h":2,"cx":3,"cy":1,"shown":true,"rows":[[["hi","1;31"],["!",""]],[]]}"#,
            10,
            2,
        );
        let buffer = terminal.backend().buffer();
        assert_eq!(buffer[(0, 0)].symbol(), "h");
        assert_eq!(buffer[(0, 0)].style().fg, Some(Color::Red));
        assert_eq!(buffer[(0, 0)].style().add_modifier, Modifier::BOLD);
        assert_eq!(buffer[(2, 0)].symbol(), "!");
        // A cell keeps the terminal default as Reset, not as no colour.
        assert_eq!(buffer[(2, 0)].style().fg, Some(Color::Reset));
    }

    #[test]
    fn a_reset_clears_the_style_before_it() {
        let style = parse_sgr("1;38;2;220;40;40;0;32");
        assert_eq!(style.add_modifier, Modifier::empty());
        assert_eq!(style.fg, Some(Color::Green));
    }

    #[test]
    fn an_indexed_and_a_rgb_colour() {
        assert_eq!(parse_sgr("48;5;12").bg, Some(Color::Indexed(12)));
        assert_eq!(parse_sgr("38;2;1;2;3").fg, Some(Color::Rgb(1, 2, 3)));
    }

    #[test]
    fn a_wide_char_takes_two_cells() {
        let terminal = draw(
            r#"{"w":6,"h":1,"cx":0,"cy":0,"shown":false,"rows":[[["日x",""]]]}"#,
            6,
            1,
        );
        let buffer = terminal.backend().buffer();
        assert_eq!(buffer[(0, 0)].symbol(), "日");
        assert_eq!(buffer[(2, 0)].symbol(), "x");
    }

    #[test]
    fn a_reset_forgets_the_cells_before_it() {
        let mut terminal = Terminal::new(TestBackend::new(6, 1)).unwrap();
        let frame = parse_frame(
            &serde_json::from_str(
                r#"{"w":6,"h":1,"cx":0,"cy":0,"shown":false,"rows":[[["abc",""]]]}"#,
            )
            .unwrap(),
        )
        .unwrap();
        draw_frame(&mut terminal, &frame).unwrap();
        assert_eq!(terminal.backend().buffer()[(0, 0)].symbol(), "a");
        terminal.clear().unwrap();
        assert_eq!(terminal.backend().buffer()[(0, 0)].symbol(), " ");
    }

    #[test]
    fn plain_lines_fill_the_grid() {
        let terminal = draw_text("ab\r\ncd", 5, 3);
        let buffer = terminal.backend().buffer();
        assert_eq!(buffer[(0, 0)].symbol(), "a");
        assert_eq!(buffer[(1, 0)].symbol(), "b");
        assert_eq!(buffer[(0, 1)].symbol(), "c");
        assert_eq!(buffer[(1, 1)].symbol(), "d");
        let g = grid("ab\r\ncd", 5, 3);
        assert_eq!((g.cursor_row, g.cursor_column), (1, 2));
    }

    #[test]
    fn a_carriage_return_starts_the_line_over() {
        let g = grid("ab\rX", 5, 2);
        assert_eq!(g.rows[0][0].ch, 'X');
        assert_eq!(g.rows[0][1].ch, 'b');
        assert_eq!((g.cursor_row, g.cursor_column), (0, 1));
    }

    #[test]
    fn csi_h_and_f_move_the_cursor() {
        let g = grid("\x1b[3;4HX", 10, 5);
        assert_eq!(g.rows[2][3].ch, 'X');
        assert_eq!((g.cursor_row, g.cursor_column), (2, 4));
        let g = grid("\x1b[2;5fY", 10, 5);
        assert_eq!(g.rows[1][4].ch, 'Y');
        assert_eq!((g.cursor_row, g.cursor_column), (1, 5));
    }

    #[test]
    fn an_sgr_chain_resets_then_colours() {
        let g = grid("\x1b[1;31mA\x1b[0;32mB", 4, 1);
        let a = g.rows[0][0];
        assert_eq!(a.ch, 'A');
        assert_eq!(a.style.fg, Some(Color::Red));
        assert_eq!(a.style.add_modifier, Modifier::BOLD);
        let b = g.rows[0][1];
        assert_eq!(b.ch, 'B');
        assert_eq!(b.style.fg, Some(Color::Green));
        assert_eq!(b.style.add_modifier, Modifier::empty());
    }

    #[test]
    fn erase_line_and_display() {
        // EL 0 from column 1 leaves the first cell only.
        let terminal = draw_text("abc\x1b[2G\x1b[K", 6, 1);
        let buffer = terminal.backend().buffer();
        assert_eq!(buffer[(0, 0)].symbol(), "a");
        assert_eq!(buffer[(1, 0)].symbol(), " ");
        // ED 0 from (1, 1) clears the rest of this row and the next.
        let terminal = draw_text("abc\r\ndef\x1b[1;2H\x1b[J", 6, 2);
        let buffer = terminal.backend().buffer();
        assert_eq!(buffer[(0, 0)].symbol(), "a");
        assert_eq!(buffer[(1, 0)].symbol(), " ");
        assert_eq!(buffer[(0, 1)].symbol(), " ");
        // ED 2 clears everything.
        let terminal = draw_text("abc\x1b[2J", 6, 1);
        assert_eq!(terminal.backend().buffer()[(0, 0)].symbol(), " ");
    }

    #[test]
    fn a_wide_char_in_text_takes_two_cells() {
        let terminal = draw_text("日x", 6, 1);
        let buffer = terminal.backend().buffer();
        assert_eq!(buffer[(0, 0)].symbol(), "日");
        assert_eq!(buffer[(1, 0)].symbol(), " ");
        assert_eq!(buffer[(2, 0)].symbol(), "x");
        let g = grid("日x", 6, 1);
        assert_eq!(g.rows[0][0].ch, '日');
        assert_eq!(g.rows[0][1].ch, '\0');
        assert_eq!(g.rows[0][2].ch, 'x');
    }

    #[test]
    fn cursor_visibility_follows_private_modes() {
        assert!(!grid("\x1b[?25l", 4, 1).shown);
        assert!(grid("\x1b[?25h", 4, 1).shown);
        assert!(grid("", 4, 1).shown);
    }

    #[test]
    fn a_text_frame_reports_its_cursor_and_shown_state() {
        let line = r#"{"w":10,"h":4,"text":"hi\r\n\u001b[?25l"}"#;
        let frame = parse_frame(&serde_json::from_str(line).unwrap()).unwrap();
        assert_eq!((frame.cx, frame.cy), (0, 1));
        assert!(!frame.shown);
    }
}
