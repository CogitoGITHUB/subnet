// One job: the keys of the undo view, as (key, command) pairs. The Racket
// side keeps the same list (tui/undo/undo-keys-shared.rkt) and asks the hot
// path for it; the two keep the same keys.

pub const UNDO_KEYS: &[(&str, &str)] = &[
    ("h", "undo-back"),
    ("t", "undo-forward"),
    ("n", "undo-up"),
    ("s", "undo-down"),
    ("a", "undo-branch-back"),
    ("w", "undo-branch-forward"),
    ("e", "undo-tip"),
    ("m", "undo-mark"),
    ("u", "undo-unmark"),
    ("d", "undo-diff"),
    ("l", "undo-live"),
    ("k", "undo-keep"),
    ("return", "undo-keep"),
    ("y", "copy"),
    ("up", "move-up"),
    ("down", "move-down"),
    ("left", "move-left"),
    ("right", "move-right"),
    ("escape", "undo-cancel"),
];

/// The pairs as lines of "key command", the shape the Racket side reads.
pub fn undo_keys_text() -> String {
    UNDO_KEYS
        .iter()
        .map(|(key, command)| format!("{} {}", key, command))
        .collect::<Vec<_>>()
        .join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_pair_is_one_line() {
        let text = undo_keys_text();
        assert_eq!(text.lines().count(), UNDO_KEYS.len());
        assert_eq!(text.lines().next(), Some("h undo-back"));
    }

    #[test]
    fn the_keys_keep_the_two_spellings_of_keep() {
        assert!(UNDO_KEYS.contains(&("k", "undo-keep")));
        assert!(UNDO_KEYS.contains(&("return", "undo-keep")));
        assert!(UNDO_KEYS.contains(&("escape", "undo-cancel")));
    }
}
