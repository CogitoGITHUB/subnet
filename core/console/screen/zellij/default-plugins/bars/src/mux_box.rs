//! Box drawing for the multiplexer-style chrome.
//!
//! These helpers mirror the multiplexer's `tui/float/box-shared.rkt`: every
//! piece of chrome is a row of a box, built from a corner, a label and a run of
//! horizontal rules. Lengths are counted in characters, the same way Racket's
//! `string-length` counts them.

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
}
