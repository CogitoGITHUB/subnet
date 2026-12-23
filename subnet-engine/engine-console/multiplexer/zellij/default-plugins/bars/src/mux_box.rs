//! Box drawing for the multiplexer-style chrome.
//!
//! These helpers mirror the multiplexer's `tui/float/box-shared.rkt`: every
//! piece of chrome is a row of a box, built from a corner, a label and a run of
//! horizontal rules. Lengths are counted in characters, the same way Racket's
//! `string-length` counts them.

/// The style role a chrome row plays, so the drawing side can paint it with
/// the theme's own colors instead of guessing from the characters.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RowRole {
    #[default]
    Text,
    Dim,
    Error,
    Border,
    Selected,
}

/// One row of chrome: its characters and the role they are painted with.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Row {
    pub text: String,
    pub role: RowRole,
}

impl Row {
    pub fn text(text: impl Into<String>) -> Row {
        Row {
            text: text.into(),
            role: RowRole::Text,
        }
    }
    pub fn dim(text: impl Into<String>) -> Row {
        Row {
            text: text.into(),
            role: RowRole::Dim,
        }
    }
    pub fn error(text: impl Into<String>) -> Row {
        Row {
            text: text.into(),
            role: RowRole::Error,
        }
    }
    pub fn border(text: impl Into<String>) -> Row {
        Row {
            text: text.into(),
            role: RowRole::Border,
        }
    }
    pub fn selected(text: impl Into<String>) -> Row {
        Row {
            text: text.into(),
            role: RowRole::Selected,
        }
    }
    pub fn with_role(mut self, role: RowRole) -> Row {
        self.role = role;
        self
    }
    /// The characters of `rows`, for callers that only want the text.
    pub fn texts(rows: &[Row]) -> Vec<String> {
        rows.iter().map(|row| row.text.clone()).collect()
    }
    /// The joined text of `rows`, for callers that only want the text.
    pub fn joined(rows: &[Row], separator: &str) -> String {
        Row::texts(rows).join(separator)
    }
}

pub fn char_len(s: &str) -> usize {
    s.chars().count()
}

pub fn truncate(s: &str, n: usize) -> String {
    s.chars().take(n).collect()
}

pub fn box_pad(s: &str, n: usize) -> String {
    let mut out = truncate(s, n);
    let len = char_len(&out);
    if len < n {
        out.push_str(&" ".repeat(n - len));
    }
    out
}

/// A border row with a label in a branch on the left and one on the right.
///
/// `right0` may hold a middle label and a right label separated by `\u{1}`,
/// like the multiplexer's edge line.
pub fn edge_line(l: &str, r: &str, left: &str, right0: &str, width: usize) -> String {
    let parts: Vec<&str> = right0.split('\u{1}').collect();
    let mid = if parts.len() > 1 { parts[0] } else { "" };
    let right = parts.last().copied().unwrap_or("");
    let head = if left.is_empty() {
        format!("{}─", l)
    } else {
        format!("{}─┤ {} ├", l, left)
    };
    let tail0 = if right.is_empty() {
        String::new()
    } else {
        format!("┤ {} ├─", right)
    };
    let tail = if char_len(&head) + char_len(&tail0) + 2 < width {
        tail0
    } else {
        String::new()
    };
    let h = if char_len(&head) + 1 > width {
        truncate(&head, width.saturating_sub(1))
    } else {
        head
    };
    let fill = width.saturating_sub(char_len(&h) + char_len(&tail) + 1);
    let midbox = if mid.is_empty() {
        String::new()
    } else {
        format!("┤ {} ├", mid)
    };
    let ml = char_len(&midbox);
    let start = std::cmp::max(
        1,
        std::cmp::min(
            fill.saturating_sub(ml + 1),
            (width.saturating_sub(ml) / 2).saturating_sub(char_len(&h)),
        ),
    );
    if midbox.is_empty() || fill < ml + 2 {
        format!("{}{}{}{}", h, "─".repeat(fill), tail, r)
    } else {
        format!(
            "{}{}{}{}{}{}",
            h,
            "─".repeat(start),
            midbox,
            "─".repeat(fill - start - ml),
            tail,
            r
        )
    }
}

pub fn rule_line(l: &str, r: &str, width: usize) -> String {
    format!("{}{}{}", l, "─".repeat(width.saturating_sub(2)), r)
}

/// A content row: `│ … │`, clipped to the box's inner width.
pub fn body_line(text: &str, width: usize) -> String {
    let inner = width.saturating_sub(4).max(1);
    let text = truncate(text, inner);
    format!("│ {} │", box_pad(&text, inner))
}

/// Turn a top edge into the matching branch edge.
pub fn join_edge(line: &str) -> String {
    let mut chars: Vec<char> = line.chars().collect();
    if chars.len() >= 2 {
        let last = chars.len() - 1;
        chars[0] = '├';
        chars[last] = '┤';
    }
    chars.into_iter().collect()
}

/// `╭─ title ────╮`, the multiplexer's menu box head.
pub fn titled_top(title: &str, width: usize) -> String {
    let head = format!("╭─ {} ", title);
    let fill = width.saturating_sub(char_len(&head) + 1);
    format!("{}{}╮", head, "─".repeat(fill))
}

pub fn box_bottom(width: usize) -> String {
    format!("╰{}╯", "─".repeat(width.saturating_sub(2)))
}

pub fn boxed(title: &str, lines: &[String], width: usize) -> Vec<String> {
    let inner = width.saturating_sub(4).max(1);
    let mut out = vec![titled_top(title, width)];
    out.extend(
        lines
            .iter()
            .map(|line| format!("│ {} │", box_pad(line, inner))),
    );
    out.push(box_bottom(width));
    out
}

/// A content row that keeps the line's role: `│ … │`, clipped to the box.
pub fn body_row(line: Row, width: usize) -> Row {
    let inner = width.saturating_sub(4).max(1);
    Row {
        text: format!("│ {} │", box_pad(&line.text, inner)),
        role: line.role,
    }
}

/// A closed box around every line, as tall as the lines need.
pub fn box_rows(title: &str, lines: &[Row], width: usize) -> Vec<Row> {
    layout_box(title, lines, width, lines.len() + 2)
}

/// One box of exactly `rows` rows around `lines`.
///
/// With room for a full box the title sits in the top border, the lines fill
/// the body and the bottom edge closes it. A two-row bar is two content rows
/// (a box open at top and bottom but closed on both sides), and a one-row bar
/// is a single content row carrying the title and every line, so the bar is
/// always closed horizontally whatever height the layout gives it.
pub fn layout_box(title: &str, lines: &[Row], width: usize, rows: usize) -> Vec<Row> {
    let rows = rows.max(1);
    if rows == 1 {
        let mut text = title.to_owned();
        for line in lines {
            if !text.is_empty() {
                text.push_str("  ");
            }
            text.push_str(&line.text);
        }
        let role = lines
            .iter()
            .map(|line| line.role)
            .find(|role| *role != RowRole::Text)
            .unwrap_or(RowRole::Text);
        return vec![body_row(Row { text, role }, width)];
    }
    if rows == 2 {
        let mut out: Vec<Row> = lines.iter().take(2).cloned().collect();
        while out.len() < 2 {
            out.push(Row::default());
        }
        return out.into_iter().map(|line| body_row(line, width)).collect();
    }
    let mut out = vec![Row::border(titled_top(title, width))];
    let capacity = rows - 2;
    for line in lines.iter().take(capacity) {
        out.push(body_row(line.clone(), width));
    }
    while out.len() < rows - 1 {
        out.push(body_row(Row::default(), width));
    }
    out.push(Row::border(box_bottom(width)));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_body_row_is_exactly_as_wide_as_its_box() {
        let row = body_line("hello", 12);
        assert_eq!(row, "│ hello    │");
        assert_eq!(char_len(&row), 12);
    }

    #[test]
    fn long_text_is_clipped_to_the_inner_width() {
        assert_eq!(body_line("abcdefghij", 8), "│ abcd │");
    }

    #[test]
    fn a_rule_row_fills_the_width() {
        assert_eq!(rule_line("╰", "╯", 6), "╰────╯");
        assert_eq!(char_len(&rule_line("╭", "╮", 9)), 9);
    }

    #[test]
    fn an_edge_row_keeps_its_labels_when_they_fit() {
        let line = edge_line("╭", "╮", "name", "", 20);
        assert!(line.starts_with("╭─┤ name ├"));
        assert!(line.ends_with("╮"));
        assert_eq!(char_len(&line), 20);
    }

    #[test]
    fn an_edge_row_drops_the_right_label_when_room_runs_out() {
        let line = edge_line("╭", "╮", "a-very-long-title", "stamp", 8);
        assert_eq!(char_len(&line), 8);
    }

    #[test]
    fn joining_an_edge_keeps_its_middle() {
        assert_eq!(join_edge("╭───╮"), "├───┤");
    }

    #[test]
    fn a_titled_box_head_names_the_box() {
        assert_eq!(titled_top("keys", 12), "╭─ keys ───╮");
    }

    #[test]
    fn a_box_of_three_rows_carries_its_title_and_closes() {
        let rows = layout_box("mode", &[Row::text("NORMAL")], 12, 3);
        assert_eq!(rows.len(), 3);
        assert_eq!(rows[0].text, "╭─ mode ───╮");
        assert_eq!(rows[0].role, RowRole::Border);
        assert_eq!(rows[1].text, "│ NORMAL   │");
        assert_eq!(rows[1].role, RowRole::Text);
        assert_eq!(rows[2].text, "╰──────────╯");
        assert_eq!(rows[2].role, RowRole::Border);
    }

    #[test]
    fn a_short_box_pads_its_body_and_truncates_extra_lines() {
        let rows = layout_box(
            "keys",
            &[Row::text("one"), Row::text("two"), Row::text("three")],
            12,
            4,
        );
        assert_eq!(rows.len(), 4);
        assert_eq!(rows[1].text, "│ one      │");
        assert_eq!(rows[2].text, "│ two      │");
        assert_eq!(rows[3].text, "╰──────────╯");
    }

    #[test]
    fn a_one_row_bar_is_a_closed_content_row() {
        let rows = layout_box("mode", &[Row::dim("NORMAL"), Row::text("12:34")], 30, 1);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].role, RowRole::Dim);
        assert!(rows[0].text.starts_with('│'));
        assert!(rows[0].text.ends_with('│'));
        assert_eq!(char_len(&rows[0].text), 30);
        assert!(rows[0].text.contains("mode  NORMAL  12:34"));
    }

    #[test]
    fn a_two_row_bar_has_no_partial_edges() {
        let rows = layout_box("mode", &[Row::text("NORMAL")], 12, 2);
        assert_eq!(rows.len(), 2);
        assert!(rows.iter().all(|row| row.text.starts_with('│')));
        assert!(rows.iter().all(|row| row.text.ends_with('│')));
    }

    #[test]
    fn a_body_row_keeps_the_role_of_its_line() {
        let row = body_row(Row::error("unsaved"), 12);
        assert_eq!(row.text, "│ unsaved  │");
        assert_eq!(row.role, RowRole::Error);
    }
}
