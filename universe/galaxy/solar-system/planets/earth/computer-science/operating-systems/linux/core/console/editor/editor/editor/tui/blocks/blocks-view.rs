// One job: where the focused block sits in the window. The Racket side keeps
// the session and the overlay strings (tui/blocks/blocks-view.rkt) and asks
// the hot path for the padding and the top line; the two keep the same
// numbers.

/// The text with blank lines in front so the range is centred, and the
/// shifted byte count and top line. Returns (text, at, top).
pub fn focus_pad(
    from_range: i64,
    to_range: i64,
    height: i64,
    text: &str,
    at: i64,
    top: i64,
) -> (String, i64, i64) {
    let visible = (height - 1).max(1);
    let from = from_range + 1;
    let h = (to_range - from_range) + 1;
    let want = (visible - h) / 2;
    if h >= visible {
        return (text.to_string(), at, top);
    }
    let pad = (want - (from - 1)).max(0);
    (
        format!("{}{}", "\n".repeat(pad as usize), text),
        at + pad,
        (from - want).max(1),
    )
}

/// The first line to show so the range is centred, or the given top when the
/// range already fills the window.
pub fn focus_top(from_range: i64, to_range: i64, height: i64, top: i64) -> i64 {
    let visible = (height - 1).max(1);
    let from = from_range + 1;
    let to = to_range + 1;
    if to - from >= visible {
        top
    } else {
        ((from + to) / 2 - visible / 2).max(1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_range_that_fills_the_window_is_left_alone() {
        assert_eq!(focus_pad(0, 40, 10, "x", 3, 7), ("x".to_string(), 3, 7));
        assert_eq!(focus_top(0, 40, 10, 7), 7);
    }

    #[test]
    fn a_short_range_at_the_top_gets_padded_to_the_middle() {
        // visible 9, h 3, want 3, from 1: pad 3
        assert_eq!(focus_pad(0, 2, 10, "x", 0, 1), ("\n\n\nx".to_string(), 3, 1));
    }

    #[test]
    fn a_short_range_lower_down_is_centred() {
        // visible 9, h = 3, want 3, from 6: pad 0, top 3
        assert_eq!(focus_pad(5, 7, 10, "x", 2, 6), ("x".to_string(), 2, 3));
        // visible 9, h = 3, want 3, from 2: pad 2, top 1
        assert_eq!(focus_pad(1, 3, 10, "x", 1, 2), ("\n\nx".to_string(), 3, 1));
    }

    #[test]
    fn the_top_centres_a_short_range() {
        // from 6, to 8, visible 9: middle 7 - 4 = 3
        assert_eq!(focus_top(5, 7, 10, 6), 3);
        // never below 1
        assert_eq!(focus_top(0, 1, 10, 0), 1);
    }
}
