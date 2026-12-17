//! Native drawing for the session rail.
//!
//! The rail model lives in [`zellij_utils::mux::state`]; this module paints its
//! boxed column with the style engine's colors, one terminal row at a time, so
//! the rail reaches the screen the same way the bar does.

use zellij_utils::data::Style;
use zellij_utils::mux::state::Rail;

use crate::panes::terminal_character::TerminalCharacter;
use crate::ui::mux::row_characters;

/// The rail's column as terminal characters, or nothing when it is hidden.
pub fn rail_lines(
    rail: &Rail,
    rows: usize,
    cols: usize,
    style: &Style,
) -> Vec<Vec<TerminalCharacter>> {
    rail.rows(cols, rows)
        .iter()
        .map(|row| row_characters(row, cols, style))
        .collect()
}
