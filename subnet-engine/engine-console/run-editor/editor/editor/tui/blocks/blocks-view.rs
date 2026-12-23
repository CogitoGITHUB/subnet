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

/// For each line, whether it is lit: inside the target range or inside any
/// of the multi ranges (each a (from . to)).
pub fn lit_flags(from_range: i64, to_range: i64, multi: &[(i64, i64)], count: usize) -> Vec<bool> {
    (0..count as i64)
        .map(|i| {
            (from_range <= i && i <= to_range)
                || multi.iter().any(|(from, to)| *from <= i && i <= *to)
        })
        .collect()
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

use crate::blockview_rows::BlockRow;

/// The automatic pins of a page: each pin block with the word found near it,
/// the "both" ones first. The manual pins are left out, and a pin whose mode
/// is read or write only counts when it is the current mode.
pub fn auto_pins(raw: &str, blocks: &[BlockRow], manual: &[i64], now: &str) -> Vec<(i64, String)> {
    let lines: Vec<&str> = raw.split('\n').collect();
    let words = |b: &BlockRow| -> Vec<String> {
        let n = b.line.max(0) as usize;
        let limit = lines.len().min(n + 3);
        for i in n..limit {
            let ws: Vec<&str> = lines[i].split_whitespace().collect();
            if !ws.is_empty() && (ws[0] == "top" || ws[0] == "bottom") {
                return ws.iter().map(|w| w.to_string()).collect();
            }
        }
        vec!["top".to_string()]
    };
    let mode_of = |ws: &[String]| -> &str {
        match ws.get(1).map(|s| s.as_str()) {
            Some("read") => "read",
            Some("write") => "write",
            _ => "both",
        }
    };
    let mut mine: Vec<(i64, String, &str)> = Vec::new();
    for b in blocks {
        if b.name != "pin" || manual.contains(&b.start) {
            continue;
        }
        let ws = words(b);
        let mode = mode_of(&ws);
        if mode == "both" || mode == now {
            mine.push((b.start, ws[0].clone(), mode));
        }
    }
    let make = |e: &(i64, String, &str)| (e.0, e.1.clone());
    let mut out: Vec<(i64, String)> = mine
        .iter()
        .filter(|e| e.2 == "both")
        .map(make)
        .collect();
    out.extend(mine.iter().filter(|e| e.2 != "both").map(make));
    out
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

    #[test]
    fn a_line_is_lit_in_the_range_or_in_a_multi_range() {
        let flags = lit_flags(2, 3, &[(5, 5)], 7);
        assert_eq!(flags, vec![false, false, true, true, false, true, false]);
    }

    #[test]
    fn no_multi_ranges_still_lights_the_range() {
        assert_eq!(lit_flags(0, 0, &[], 2), vec![true, false]);
    }

    fn pin_rows(text: &str) -> Vec<BlockRow> {
        crate::blockview_rows::parse_blocks(text)
    }

    #[test]
    fn a_pin_takes_the_word_near_its_line() {
        let raw = "title\ntop read\nmore";
        let b = pin_rows("pin\t0\t0\t0\t0\t1");
        assert_eq!(auto_pins(raw, &b, &[], "read"), vec![(0, "top".to_string())]);
    }

    #[test]
    fn a_pin_with_a_mode_counts_only_in_that_mode() {
        let raw = "x\ntop write";
        let b = pin_rows("pin\t0\t0\t0\t0\t1");
        assert_eq!(auto_pins(raw, &b, &[], "read"), vec![]);
        assert_eq!(auto_pins(raw, &b, &[], "write"), vec![(0, "top".to_string())]);
    }

    #[test]
    fn a_manual_pin_is_left_out() {
        let raw = "top";
        let b = pin_rows("pin\t0\t7\t0\t0\t0");
        assert_eq!(auto_pins(raw, &b, &[7], "read"), vec![]);
    }

    #[test]
    fn the_both_pins_come_first() {
        let raw = "top\ntop read";
        let b = pin_rows("pin\t0\t1\t0\t0\t1\npin\t0\t2\t0\t0\t0");
        assert_eq!(
            auto_pins(raw, &b, &[], "read"),
            vec![(2, "top".to_string()), (1, "top".to_string())]
        );
    }
}
