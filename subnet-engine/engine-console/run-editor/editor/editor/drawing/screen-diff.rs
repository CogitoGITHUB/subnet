//! Terminal screen diffing: feed a frame of text into a pane grid and emit only the
//! spans that changed since the previous frame.
//!
//! Ported from `screen-diff.rkt`.

use std::fmt::Write as _;
use std::sync::Mutex;

// The pane grid lives in screen-grid.rkt; its Rust translation is the sibling `screen_grid`
// module this file is compiled alongside.
use crate::screen_grid::{
    make_pane_grid, pane_grid_cursor_column, pane_grid_cursor_row, pane_grid_feed, pane_grid_rows,
    pane_grid_shown, PaneGrid,
};

/// One screen cell as screen-grid.rkt stores it: a character and its SGR style string.
pub type Cell = (char, String);
/// One row of screen cells.
pub type Row = Vec<Cell>;

/// Cursor row, column and visibility reported by the pane grid.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Cursor {
    row: usize,
    column: usize,
    shown: bool,
}

/// The previously drawn frame: its rows, the grid size they were drawn for, and its cursor.
#[derive(Clone)]
struct Front {
    rows: Option<Vec<Row>>,
    size: Option<(usize, usize)>,
    cursor: Option<Cursor>,
}

/// Mutable module-level state, replacing the three boxes of the Racket original.
static FRONT: Mutex<Front> = Mutex::new(Front {
    rows: None,
    size: None,
    cursor: None,
});

pub fn screen_forget() {
    FRONT.lock().unwrap().rows = None;
}

fn cursor_of(grid: &PaneGrid) -> Cursor {
    Cursor {
        row: pane_grid_cursor_row(grid),
        column: pane_grid_cursor_column(grid),
        shown: pane_grid_shown(grid),
    }
}

/// First and last column that differ between the two rows, if any.
fn changed_span(
    new_cells: &[Cell],
    old_cells: &[Cell],
    columns: usize,
) -> Option<(usize, usize)> {
    let from = (0..columns).find(|&c| new_cells[c] != old_cells[c])?;
    let to = (from..columns)
        .rev()
        .find(|&c| new_cells[c] != old_cells[c])
        .expect("the first differing column itself differs");
    Some((from, to))
}

fn write_span(out: &mut String, cells: &[Cell], row: usize, from: usize, to: usize) {
    let start = if from > 0 && cells[from].0 == '\0' {
        from - 1
    } else {
        from
    };
    let _ = write!(out, "\x1b[{};{}H", row + 1, start + 1);
    let mut style: Option<&str> = None;
    for c in start..=to {
        let (ch, cell_style) = &cells[c];
        if *ch == '\0' {
            continue;
        }
        if style != Some(cell_style.as_str()) {
            out.push_str("\x1b[0m");
            out.push_str(cell_style);
        }
        out.push(*ch);
        style = Some(cell_style);
    }
    out.push_str("\x1b[0m");
}

pub fn screen_diff(text: &str, columns: usize, rows: usize) -> String {
    let mut back = make_pane_grid(columns, rows);
    pane_grid_feed(&mut back, text);

    let size = (columns, rows);
    let (fresh, old) = {
        let front = FRONT.lock().unwrap();
        let fresh = front.rows.is_none() || front.size != Some(size);
        let old = if fresh {
            pane_grid_rows(&make_pane_grid(columns, rows)).to_vec()
        } else {
            front
                .rows
                .clone()
                .expect("front rows are set when the frame is not fresh")
        };
        (fresh, old)
    };
    let new = pane_grid_rows(&back).to_vec();

    let mut body = String::new();
    let mut wrote = fresh;
    for r in 0..rows {
        if let Some((from, to)) = changed_span(&new[r], &old[r], columns) {
            wrote = true;
            write_span(&mut body, &new[r], r, from, to);
        }
    }

    let cursor = cursor_of(&back);
    let moved = {
        let mut front = FRONT.lock().unwrap();
        let moved = front.cursor != Some(cursor);
        front.rows = Some(new);
        front.size = Some(size);
        front.cursor = Some(cursor);
        moved
    };

    if !wrote && !moved {
        return String::new();
    }

    let mut out = String::from("\x1b[?2026h\x1b[?25l");
    if fresh {
        out.push_str("\x1b[0m\x1b[2J");
    }
    out.push_str(&body);
    if cursor.shown {
        let _ = write!(
            out,
            "\x1b[{};{}H\x1b[?25h",
            cursor.row + 1,
            cursor.column + 1
        );
    }
    out.push_str("\x1b[?2026l");
    out
}
