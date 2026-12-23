//! Where the boxed input row sits and what its chrome says.
//!
//! The input is centred in the room the output leaves free: with no output it
//! sits in the middle of the screen, and as boxes grow or scroll it slides
//! down until it is pinned to the bottom. The box keeps its top edge, one text
//! row and a bottom edge, with the keys on the top edge and the counts on the
//! bottom one.

use crate::input_state::{InputState, Mode};
use ratatui::layout::Rect;

/// Top edge, text row, bottom edge.
pub const INPUT_HEIGHT: u16 = 3;

/// The input box under `used` rows of output, centred in what is left.
pub fn input_rect(inner: Rect, used: u16, input_height: u16) -> Rect {
    let height = input_height.min(inner.height);
    let room = inner.height.saturating_sub(height);
    let top = used.min(room);
    let free = room.saturating_sub(top);
    Rect {
        y: inner.y + top + free / 2,
        height,
        ..inner
    }
}

/// The top-edge title for the current mode.
pub fn title(state: &InputState) -> String {
    if state.is_running() {
        return String::from("input · command running · ctrl+c stops it");
    }
    match state.mode {
        Mode::Visual => String::from("input · i insert · / find · f full · SPC menu"),
        Mode::Insert => {
            String::from(
                "input · enter runs · esc visual · tab complete · up down history · ctrl+r find",
            )
        }
        Mode::Search => String::from("find · type to filter · enter uses · esc closes"),
        Mode::Ai => String::from("ai · enter sends · shift-enter newline · esc cancels"),
    }
}

/// The bottom-edge stamp: mode, size and where the cursor is.
pub fn bottom(state: &InputState) -> String {
    let mode = match state.mode {
        Mode::Visual => "visual",
        Mode::Insert => "insert",
        Mode::Search => "search",
        Mode::Ai => "ai",
    };
    let chars = state.text.chars().count();
    let words = state.text.split_whitespace().count();
    let cursor = state
        .cursor
        .map(|at| at.to_string())
        .unwrap_or_else(|| String::from("end"));
    let lines = state.text.lines().count().max(1);
    format!(
        "{} · {} lines · {} chars · {} words · cursor {}",
        mode, lines, chars, words, cursor
    )
}

/// The visible text row and the cursor's column in it.
///
/// A row longer than `width` keeps the cursor visible by cutting its head.
pub fn text_row(text: &str, width: usize, cursor: Option<usize>) -> (String, u16) {
    let row = text.replace('\n', "⏎");
    let letters: Vec<char> = row.chars().collect();
    let count = letters.len();
    let at = cursor.unwrap_or(count).min(count);
    let capacity = width.max(1);
    if count <= capacity {
        return (letters.into_iter().collect(), at as u16);
    }
    let start = if at >= capacity { at + 1 - capacity } else { 0 };
    let end = (start + capacity).min(count);
    let shown: String = letters[start..end].iter().collect();
    (shown, (at - start) as u16)
}
