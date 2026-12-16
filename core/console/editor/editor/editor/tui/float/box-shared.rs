//! One job: shape the text of the floating boxes the editor draws.
//!
//! A box line is made of a left corner, a right corner and the text between
//! them: a padded body line, a rule, or the top edge that names what the box
//! holds. A width counts characters, not bytes, because the corners and the
//! text a box draws are Unicode and Racket's string-length counts characters.

/// The number of characters in the text: Racket's string-length.
fn char_len(text: &str) -> usize {
    text.chars().count()
}

/// The first `n` characters of the text, the whole text when it is shorter:
/// Racket's (substring text 0 n) for an n within the text.
fn take_chars(text: &str, n: usize) -> &str {
    match text.char_indices().nth(n) {
        Some((at, _)) => &text[..at],
        None => text,
    }
}

/// The text and spaces up to `n` characters: a longer text is kept whole.
pub fn box_pad(text: &str, n: usize) -> String {
    let mut out = String::from(text);
    out.push_str(&" ".repeat(n.saturating_sub(char_len(text))));
    out
}

/// The top edge of a box: the corners and the two names, filled with ─.
/// The right name is dropped when the width cannot hold it, and the left
/// one is cut when even the head alone is too long.
pub fn edge_line(l: &str, r: &str, left: &str, right: &str, width: usize) -> String {
    let head = format!("{}─┤ {} ├", l, left);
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
    let head = if char_len(&head) + 1 > width {
        take_chars(&head, width.saturating_sub(1)).to_string()
    } else {
        head
    };
    let fill = width.saturating_sub(char_len(&head) + char_len(&tail) + 1);
    format!("{}{}{}{}", head, "─".repeat(fill), tail, r)
}

/// A rule between two parts of a box: the ends and ─ across the width.
pub fn rule_line(l: &str, r: &str, width: usize) -> String {
    format!("{}{}{}", l, "─".repeat(width.saturating_sub(2)), r)
}

/// One line of a box's body: the text cut and padded to the inside width,
/// which is the width less the two corners and their spaces, at least one.
pub fn body_line(text: &str, width: usize) -> String {
    let inner = width.saturating_sub(4).max(1);
    let kept = if char_len(text) > inner {
        take_chars(text, inner)
    } else {
        text
    };
    format!("│ {} │", box_pad(kept, inner))
}

/// A box line continued into a neighbour: its ends become ├ and ┤. A line
/// shorter than two characters has no ends to join, and is refused: Racket's
/// substring would raise on it.
pub fn join_edge(line: &str) -> Option<String> {
    let len = char_len(line);
    if len < 2 {
        return None;
    }
    let middle: String = line.chars().skip(1).take(len - 2).collect();
    Some(format!("├{}┤", middle))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn padding_counts_characters_not_bytes() {
        assert_eq!(box_pad("ab", 5), "ab   ");
        assert_eq!(box_pad("abcdef", 3), "abcdef");
        assert_eq!(box_pad("", 2), "  ");
        assert_eq!(box_pad("é", 3), "é  ");
        assert_eq!(box_pad("é", 1), "é");
    }

    #[test]
    fn a_rule_is_the_ends_and_the_width_between_them() {
        assert_eq!(rule_line("+", "+", 10), "+────────+");
        assert_eq!(rule_line("+", "+", 2), "++");
        assert_eq!(rule_line("+", "+", 1), "++");
        assert_eq!(rule_line("+", "+", 0), "++");
        assert_eq!(rule_line("a", "b", 4), "a──b");
    }

    #[test]
    fn a_body_is_cut_and_padded_inside_the_corners() {
        assert_eq!(body_line("hello", 10), "│ hello  │");
        assert_eq!(body_line("hello world", 10), "│ hello  │");
        assert_eq!(body_line("", 4), "│   │");
        assert_eq!(body_line("abc", 4), "│ a │");
        assert_eq!(body_line("héllo wörld", 8), "│ héll │");
    }

    #[test]
    fn a_joined_edge_keeps_the_middle() {
        assert_eq!(join_edge("│abc│"), Some("├abc┤".to_string()));
        assert_eq!(join_edge("xy"), Some("├┤".to_string()));
        assert_eq!(join_edge("│é│"), Some("├é┤".to_string()));
        assert_eq!(join_edge("x"), None);
        assert_eq!(join_edge(""), None);
    }

    #[test]
    fn an_edge_drops_the_right_name_when_the_width_is_small() {
        assert_eq!(
            edge_line("┌", "┐", "left", "right", 30),
            "┌─┤ left ├─────────┤ right ├─┐"
        );
        assert_eq!(
            edge_line("┌", "┐", "left", "right", 23),
            "┌─┤ left ├──┤ right ├─┐"
        );
        assert_eq!(
            edge_line("┌", "┐", "left", "right", 22),
            "┌─┤ left ├───────────┐"
        );
        assert_eq!(
            edge_line("┌", "┐", "left", "right", 21),
            "┌─┤ left ├──────────┐"
        );
        assert_eq!(edge_line("┌", "┐", "left", "right", 12), "┌─┤ left ├─┐");
        assert_eq!(edge_line("┌", "┐", "left", "right", 11), "┌─┤ left ├┐");
        assert_eq!(edge_line("┌", "┐", "left", "right", 10), "┌─┤ left ┐");
        assert_eq!(edge_line("┌", "┐", "left", "right", 9), "┌─┤ left┐");
        assert_eq!(edge_line("┌", "┐", "left", "right", 5), "┌─┤ ┐");
        assert_eq!(edge_line("┌", "┐", "left", "right", 2), "┌┐");
        assert_eq!(edge_line("┌", "┐", "left", "right", 1), "┐");
        assert_eq!(edge_line("┌", "┐", "left", "right", 0), "┐");
    }

    #[test]
    fn an_edge_without_a_right_name_is_all_fill() {
        assert_eq!(edge_line("┌", "┐", "left", "", 20), "┌─┤ left ├─────────┐");
        assert_eq!(edge_line("┌", "┐", "left", "", 11), "┌─┤ left ├┐");
        assert_eq!(edge_line("┌", "┐", "left", "", 9), "┌─┤ left┐");
    }

    #[test]
    fn an_edge_counts_the_characters_of_names_too() {
        assert_eq!(edge_line("é", "ü", "å", "ß", 12), "é─┤ å ├────ü");
    }
}
