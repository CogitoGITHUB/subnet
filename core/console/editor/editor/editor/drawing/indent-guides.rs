//! Indent guides for the text area.
//!
//! A guide is the vertical line drawn at an indent boundary, so a reader
//! sees the scope a line sits in without counting spaces. The drawing is
//! ported from Helix's `draw_indent_guides` and `indent_guide_char`
//! (`helix-term/src/ui/document.rs`), with one difference: indentation is
//! measured in display columns, so a tab counts as the columns it takes on
//! screen and a file indented with tabs gets a guide per tab, not per byte.
//!
//! The module is pure computation plus the one bit of state the editor
//! toggles: whether guides are drawn at all. It draws no terminal of its
//! own; `decorate` returns a line of text with the guides and their styles
//! already in it.

use std::sync::atomic::{AtomicBool, Ordering};

/// The guide drawn at an indent boundary.
pub const GUIDE: char = '│';

/// The guide drawn at the boundary of the cursor's scope.
pub const ACTIVE_GUIDE: char = '┃';

/// The SGR that turns a guide's style off again.
pub const RESET: &str = "\u{1b}[0m";

/// How wide a tab is when nothing else says otherwise.
pub const TAB_WIDTH: usize = 4;

/// The indent width assumed when a file gives no hint.
pub const DEFAULT_INDENT_WIDTH: usize = 4;

/// Whether indent guides are drawn. The editor toggles this.
static SHOWN: AtomicBool = AtomicBool::new(true);

/// Whether indent guides are drawn.
pub fn enabled() -> bool {
    SHOWN.load(Ordering::Relaxed)
}

/// Turn indent guides on or off; answers the state they are in now.
pub fn toggle() -> bool {
    let shown = !SHOWN.load(Ordering::Relaxed);
    SHOWN.store(shown, Ordering::Relaxed);
    shown
}

/// The display columns the leading whitespace of `line` takes: a space is
/// one column and a tab moves to the next tab stop.
pub fn indent_columns(line: &str, tab_width: usize) -> usize {
    let tab_width = tab_width.max(1);
    let mut column = 0;
    for ch in line.chars() {
        match ch {
            ' ' => column += 1,
            '\t' => column += tab_width - (column % tab_width),
            _ => break,
        }
    }
    column
}

/// The line of `text` that holds byte `cursor`, without its newline.
fn line_at(text: &str, cursor: usize) -> &str {
    let mut cursor = cursor.min(text.len());
    while cursor > 0 && !text.is_char_boundary(cursor) {
        cursor -= 1;
    }
    let start = text[..cursor].rfind('\n').map(|at| at + 1).unwrap_or(0);
    let rest = &text[start..];
    let end = rest.find('\n').map(|at| start + at).unwrap_or(text.len());
    &text[start..end]
}

/// The indent level of the cursor's line, in indent units. This is the
/// scope the active guide marks.
pub fn active_level(text: &str, cursor: usize, indent_width: usize, tab_width: usize) -> usize {
    let width = indent_width.max(1);
    indent_columns(line_at(text, cursor), tab_width) / width
}

/// The greatest common measure of two numbers, zero when either is zero.
fn gcd(a: usize, b: usize) -> usize {
    let (mut a, mut b) = (a, b);
    while b != 0 {
        let next = a % b;
        a = b;
        b = next;
    }
    a
}

/// The indent width of a file: one tab width when it indents with tabs,
/// else the common measure of its space indents, else four.
pub fn indent_width(text: &str) -> usize {
    let mut measure = 0usize;
    for line in text.lines().take(2048) {
        let spaces = line.chars().take_while(|ch| *ch == ' ').count();
        if line.as_bytes().get(spaces) == Some(&b'\t') {
            return TAB_WIDTH;
        }
        if spaces > 0 {
            measure = gcd(measure, spaces);
        }
    }
    match measure {
        2..=8 => measure,
        _ => DEFAULT_INDENT_WIDTH,
    }
}

/// One guide of a line: the display column it sits at, its indent level and
/// whether it is the guide of the cursor's scope.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Guide {
    pub column: usize,
    pub level: usize,
    pub active: bool,
}

/// The guides a line draws: one at every indent boundary before its first
/// non-whitespace character, the innermost marked active when it is the
/// cursor's scope.
pub fn guides(
    line: &str,
    indent_width: usize,
    tab_width: usize,
    active_level: usize,
) -> Vec<Guide> {
    let width = indent_width.max(1);
    let levels = indent_columns(line, tab_width) / width;
    let active = active_level.saturating_sub(1);
    (0..levels)
        .map(|level| Guide {
            column: level * width,
            level,
            active: active_level > 0 && level == active,
        })
        .collect()
}

/// Draw `line` cut to `width` columns with its indent guides.
///
/// With guides off this is the plain cut line, the way the editor drew it
/// before. With them on, a tab becomes the spaces it stands for, a guide
/// replaces the whitespace under it, and the active guide is drawn with
/// `active_sgr` instead of `normal_sgr`.
pub fn decorate(
    line: &str,
    width: usize,
    active_level: usize,
    indent_width: usize,
    tab_width: usize,
    normal_sgr: &str,
    active_sgr: &str,
) -> String {
    if !enabled() {
        return line.chars().take(width).collect();
    }

    let tab_width = tab_width.max(1);
    let mut cells: Vec<char> = Vec::with_capacity(line.len());
    for ch in line.chars() {
        if ch == '\t' {
            let steps = tab_width - (cells.len() % tab_width);
            cells.extend(std::iter::repeat_n(' ', steps));
        } else {
            cells.push(ch);
        }
    }

    let drawn = guides(line, indent_width, tab_width, active_level);
    let mut out = String::with_capacity(cells.len() + drawn.len() * 8);
    for (column, ch) in cells.iter().enumerate().take(width) {
        match drawn.iter().find(|guide| guide.column == column) {
            Some(guide) if *ch == ' ' => {
                let sgr = if guide.active { active_sgr } else { normal_sgr };
                out.push_str(sgr);
                out.push(if guide.active { ACTIVE_GUIDE } else { GUIDE });
                if !sgr.is_empty() {
                    out.push_str(RESET);
                }
            }
            _ => out.push(*ch),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_space_is_a_column_and_a_tab_moves_to_its_stop() {
        assert_eq!(indent_columns("    text", 4), 4);
        assert_eq!(indent_columns("\ttext", 4), 4);
        assert_eq!(indent_columns("  \ttext", 4), 4);
        assert_eq!(indent_columns("\t\ttext", 4), 8);
        assert_eq!(indent_columns("text", 4), 0);
    }

    #[test]
    fn guides_stand_at_every_boundary_before_the_text() {
        let drawn = guides("        text", 4, 4, 0);
        assert_eq!(
            drawn.iter().map(|g| g.column).collect::<Vec<_>>(),
            vec![0, 4]
        );
        assert!(drawn.iter().all(|g| !g.active));
    }

    #[test]
    fn the_innermost_guide_of_the_cursor_scope_is_active() {
        let drawn = guides("        text", 4, 4, 2);
        assert_eq!(
            drawn
                .iter()
                .filter(|g| g.active)
                .map(|g| g.column)
                .collect::<Vec<_>>(),
            vec![4]
        );
        assert_eq!(active_level("a\n        b", 4, 4, 4), 2);
    }

    #[test]
    fn an_unindented_line_has_no_guides() {
        assert!(guides("text", 4, 4, 3).is_empty());
    }

    #[test]
    fn tab_indentation_gets_one_guide_per_tab() {
        let drawn = guides("\t\ttext", 4, 4, 0);
        assert_eq!(
            drawn.iter().map(|g| g.column).collect::<Vec<_>>(),
            vec![0, 4]
        );
    }

    #[test]
    fn the_indent_width_is_read_from_the_file() {
        assert_eq!(indent_width("  a\n    b\n  c"), 2);
        assert_eq!(indent_width("    a\n        b"), 4);
        assert_eq!(indent_width("a\nb"), DEFAULT_INDENT_WIDTH);
        assert_eq!(indent_width("\ta\n\t\tb"), TAB_WIDTH);
    }

    #[test]
    fn a_tab_becomes_its_spaces_and_a_guide_takes_the_first() {
        let out = decorate("\ttext", 8, 0, 4, 4, "", "");
        assert_eq!(out, "│   text");
    }
}
