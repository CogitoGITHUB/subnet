// One job: the string layout of the bar rows. The Racket side gathers the
// names and draws with them (tui/bar/bar-rows-shared.rkt); this side cuts a
// line to the width, wraps names into rows and centres a label in an edge.
// The two keep the same strings, counted in characters, not bytes.

/// The joined names, cut to the room with an ellipsis when too long.
pub fn keys_line(all: &str, width: i64) -> String {
    let room = width.max(1) as usize;
    if all.chars().count() > room {
        let keep = room.saturating_sub(1);
        let mut cut: String = all.chars().take(keep).collect();
        cut.push('…');
        cut
    } else {
        all.to_string()
    }
}

/// The names, packed into rows of at most the width, two spaces apart.
pub fn key_rows(names: &[&str], width: i64) -> Vec<String> {
    let width = width.max(0) as usize;
    let mut rows: Vec<String> = Vec::new();
    let mut row = String::new();
    for name in names {
        if row.is_empty() {
            row = (*name).to_string();
        } else if row.chars().count() + 2 + name.chars().count() > width {
            rows.push(std::mem::take(&mut row));
            row = (*name).to_string();
        } else {
            row.push_str("  ");
            row.push_str(name);
        }
    }
    if !row.is_empty() {
        rows.push(row);
    }
    rows
}

/// An edge with a centred label: left ──┤ text ├── right.
pub fn center_edge(left: &str, right: &str, text: &str, width: i64) -> String {
    let room = (width - 2 - text.chars().count() as i64 - 4).max(0) as usize;
    let half = room / 2;
    format!(
        "{left}{}┤ {text} ├{}{right}",
        "─".repeat(half),
        "─".repeat(room - half)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_short_line_is_kept_as_it_is() {
        assert_eq!(keys_line("a b", 10), "a b");
    }

    #[test]
    fn a_long_line_is_cut_to_the_room_with_an_ellipsis() {
        assert_eq!(keys_line("abcdef", 4), "abc…");
        assert_eq!(keys_line("abcdef", 1), "…");
        assert_eq!(keys_line("abcdef", 0), "…");
    }

    #[test]
    fn the_names_wrap_into_rows() {
        assert_eq!(key_rows(&["aaa", "bbb", "ccc"], 8), vec!["aaa  bbb", "ccc"]);
        assert_eq!(key_rows(&["aaa", "bbb", "ccc"], 20), vec!["aaa  bbb  ccc"]);
        assert_eq!(key_rows(&[], 8), Vec::<String>::new());
    }

    #[test]
    fn the_label_is_centred_in_the_edge() {
        assert_eq!(center_edge("╭", "╮", "hi", 12), "╭──┤ hi ├──╮");
        assert_eq!(center_edge("╭", "╮", "hi", 5), "╭┤ hi ├╮");
    }
}
