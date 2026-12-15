// One job: the keys of selection mode and of cursor mode, as (key, command)
// pairs. The Racket side keeps the same lists
// (tui/multi/multi-keys-shared.rkt) and asks the hot path for them; the two
// keep the same keys. A key can hold a space ("space space"), so the pairs
// travel as "key<TAB>command" lines.

pub const SELECT_KEYS: &[(&str, &str)] = &[
    ("space space", "mode"),
    ("space v", "sel-cancel"),
    ("n", "sel-left"),
    ("s", "sel-right"),
    ("left", "sel-left"),
    ("right", "sel-right"),
    ("up", "sel-up"),
    ("down", "sel-down"),
    ("w", "sel-word"),
    ("b", "sel-word-back"),
    ("h", "sel-block-back"),
    ("t", "sel-block-forward"),
    ("a", "kind-any"),
    ("p", "kind-paragraph"),
    ("e", "kind-section"),
    ("c", "kind-code"),
    ("k", "kind-comment"),
    ("l", "kind-title"),
    ("x", "kind-todo"),
    ("o", "kind-todo-open"),
    ("d", "kind-todo-done"),
    ("y", "copy"),
    ("space y", "copy"),
    ("space d", "cut"),
    ("space p", "paste"),
    ("j", "sel-next-match"),
    ("v", "sel-all-matches"),
    ("r", "sel-drop"),
    ("escape", "sel-cancel"),
];

pub const CURSOR_KEYS: &[(&str, &str)] = &[
    ("t", "cur-next-block"),
    ("h", "cur-prev-block"),
    ("down", "cur-below"),
    ("up", "cur-above"),
    ("left", "move-left"),
    ("right", "move-right"),
    ("j", "cur-next-match"),
    ("v", "cur-all-matches"),
    ("r", "cur-drop"),
    ("z", "cur-clear"),
    ("f", "write-mode"),
    ("s", "select-mode"),
    ("a", "kind-any"),
    ("p", "kind-paragraph"),
    ("e", "kind-section"),
    ("c", "kind-code"),
    ("k", "kind-comment"),
    ("l", "kind-title"),
    ("x", "kind-todo"),
    ("o", "kind-todo-open"),
    ("d", "kind-todo-done"),
    ("escape", "cur-leave"),
];

/// The pairs as lines of "key<TAB>command", the shape the Racket side reads.
pub fn lines_of(keys: &[(&str, &str)]) -> String {
    keys.iter()
        .map(|(key, command)| format!("{}\t{}", key, command))
        .collect::<Vec<_>>()
        .join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_pair_is_one_line_with_two_fields() {
        for text in [lines_of(SELECT_KEYS), lines_of(CURSOR_KEYS)] {
            for line in text.lines() {
                assert_eq!(line.split('\t').count(), 2, "line: {line}");
            }
        }
        assert_eq!(lines_of(SELECT_KEYS).lines().count(), SELECT_KEYS.len());
        assert_eq!(lines_of(CURSOR_KEYS).lines().count(), CURSOR_KEYS.len());
    }

    #[test]
    fn a_key_with_a_space_survives() {
        assert!(SELECT_KEYS.contains(&("space space", "mode")));
        assert_eq!(lines_of(SELECT_KEYS).lines().next(), Some("space space\tmode"));
    }

    #[test]
    fn both_modes_can_cancel_with_escape() {
        assert!(SELECT_KEYS.contains(&("escape", "sel-cancel")));
        assert!(CURSOR_KEYS.contains(&("escape", "cur-leave")));
    }
}
