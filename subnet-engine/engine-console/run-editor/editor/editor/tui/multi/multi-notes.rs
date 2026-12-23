// One job: the text of the multi-cursor notes. The Racket side keeps the
// notify! calls (tui/multi/multi-notes.rkt) and asks the hot path for the
// message; the two keep the same words.

pub fn note(action: &str, n: i64) -> String {
    match action {
        "no-line" => "no line there".to_string(),
        "cursors" => format!("cursors: {n}"),
        "no-block" => "no block there".to_string(),
        "no-word" => "no word here".to_string(),
        "no-more-matches" => "no more matches".to_string(),
        "only-main" => "only the main cursor is left".to_string(),
        "cleared" => "cursors cleared".to_string(),
        "cursor-help" => {
            "cursor: t h blocks, arrows lines, j match, v all, r drop, z clear, f write, s select"
                .to_string()
        }
        "select-help" => {
            "select: n s w b arrows text, h t blocks, a p e c k l x o d pick, j v matches, r drop"
                .to_string()
        }
        _ => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_cursor_count_is_in_the_note() {
        assert_eq!(note("cursors", 3), "cursors: 3");
    }

    #[test]
    fn the_help_lists_both_modes() {
        assert!(note("cursor-help", 0).starts_with("cursor: t h blocks"));
        assert!(note("select-help", 0).starts_with("select: n s w b"));
    }

    #[test]
    fn an_unknown_action_says_nothing() {
        assert_eq!(note("unknown", 0), "");
    }
}
