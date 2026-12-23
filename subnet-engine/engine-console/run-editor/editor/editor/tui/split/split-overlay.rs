//! Split-pane overlay drawing, translated from split-overlay.rkt.
//!
//! Like the Racket file, this module re-exports the public API of
//! `split-paint` and uses its fitting/boxing helpers.

// Mirrors (provide split-overlay-draw (all-from-out "split-paint.rkt")).
pub use super::split_paint::*;

/// A split rectangle: `(id, column, row, width, height)`.
///
/// Racket represents these as lists; a tuple is the nearest Rust type.
pub type Rect<'a, Id> = (&'a Id, usize, usize, usize, usize);

/// Cursor-position escape sequence that draws `text` at `row`/`col`.
pub fn split_overlay_cell(row: usize, col: usize, text: &str) -> String {
    format!("\x1b[{row};{col}H{text}")
}

/// Draws every pane rectangle, returning the concatenated terminal output.
pub fn split_overlay_draw<Id, F>(
    rects: &[Rect<'_, Id>],
    focus_id: &Id,
    mut pane_of: F,
    top: usize,
    left: usize,
) -> String
where
    Id: PartialEq,
    F: FnMut(&Id, bool, usize, usize) -> Vec<String>,
{
    let mut out = String::new();

    for &(id, x, y, width, height) in rects {
        let row = top + y + 1;
        let col = left + x + 1;
        let focused = id == focus_id;
        let content = pane_of(
            id,
            focused,
            width.saturating_sub(2).max(1),
            height.saturating_sub(2),
        );

        // Racket's car/cdr pair of the pane content.
        let (first, rest) = content
            .split_first()
            .expect("pane-of returns at least one line");
        let rest_lines: &[String] = if focused { &[] } else { rest };
        let boxed = split_pane_box(
            split_paint_fit_plain,
            first,
            rest_lines,
            width,
            height,
            focused,
        );

        if focused {
            let middle = if boxed.len() > 2 {
                boxed[1].as_str()
            } else {
                ""
            };

            out.push_str(&split_overlay_cell(row, col, &boxed[0]));
            for i in 1..height.saturating_sub(1) {
                // Racket's (substring middle 0 1) and last-character substring,
                // character-based like Racket strings.
                let first_ch = middle
                    .chars()
                    .next()
                    .expect("middle row is non-empty");
                let last_ch = middle
                    .chars()
                    .last()
                    .expect("middle row is non-empty");

                out.push_str(&split_overlay_cell(row + i, col, &first_ch.to_string()));
                out.push_str(&split_overlay_cell(
                    row + i,
                    col + width.saturating_sub(1),
                    &last_ch.to_string(),
                ));
            }
            out.push_str(&split_overlay_cell(
                row + height.saturating_sub(1),
                col,
                boxed
                    .last()
                    .map(String::as_str)
                    .expect("split-pane-box returns at least one line"),
            ));
        } else {
            for (i, line) in boxed.iter().enumerate() {
                out.push_str(&split_overlay_cell(row + i, col, line));
            }
        }
    }

    out
}
