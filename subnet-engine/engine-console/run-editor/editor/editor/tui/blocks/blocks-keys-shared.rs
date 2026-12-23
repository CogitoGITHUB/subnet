// One job: the keys that move blocks, as (key, command) pairs. The Racket
// side keeps the same list (tui/blocks/blocks-keys-shared.rkt) and asks the
// hot path for it; the two keep the same keys.

pub const MOVE_KEYS: &[(&str, &str)] = &[
    ("h", "block-move-up"),
    ("t", "block-move-down"),
    ("up", "block-move-up"),
    ("down", "block-move-down"),
    ("escape", "visual-mode"),
];

/// The pairs as lines of "key command", the shape the Racket side reads.
pub fn move_keys_text() -> String {
    MOVE_KEYS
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
        let text = move_keys_text();
        assert_eq!(text.lines().count(), MOVE_KEYS.len());
        assert_eq!(text.lines().next(), Some("h block-move-up"));
    }

    #[test]
    fn the_keys_match_the_original_table() {
        assert_eq!(
            MOVE_KEYS,
            &[
                ("h", "block-move-up"),
                ("t", "block-move-down"),
                ("up", "block-move-up"),
                ("down", "block-move-down"),
                ("escape", "visual-mode"),
            ]
        );
    }
}
