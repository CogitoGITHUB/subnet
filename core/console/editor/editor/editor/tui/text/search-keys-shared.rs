// One job: the keys of in-buffer search, as (key, command) pairs. The search
// layer is entered with "/" or "?" from the visual layer; inside it the
// pattern is typed into the search line and these keys act on the matches.
// A key can hold a space ("space space"), so the pairs travel as
// "key<TAB>command" lines.
//
// The commands are the search op's actions (tui/text/search-ops.rs): "/" and
// "?" start a forward or backward search, "n" and "N" repeat it, and "*"
// takes the word under the point or the selection.

pub const SEARCH_KEYS: &[(&str, &str)] = &[
    ("/", "search-forward"),
    ("?", "search-backward"),
    ("n", "search-next"),
    ("N", "search-prev"),
    ("*", "search-word"),
    ("escape", "visual-mode"),
];

/// The pairs as lines of "key<TAB>command", the shape the hot path reads.
pub fn search_keys_text() -> String {
    SEARCH_KEYS
        .iter()
        .map(|(key, command)| format!("{key}\t{command}"))
        .collect::<Vec<_>>()
        .join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_pair_is_one_line_with_two_fields() {
        let text = search_keys_text();
        assert_eq!(text.lines().count(), SEARCH_KEYS.len());
        for line in text.lines() {
            assert_eq!(line.split('\t').count(), 2, "line: {line}");
        }
    }

    #[test]
    fn next_and_previous_are_both_reachable() {
        assert!(SEARCH_KEYS.contains(&("n", "search-next")));
        assert!(SEARCH_KEYS.contains(&("N", "search-prev")));
    }
}
