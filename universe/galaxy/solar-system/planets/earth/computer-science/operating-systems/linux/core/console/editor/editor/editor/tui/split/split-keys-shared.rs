// One job: the keys of split mode, as (key, command) pairs. The Racket side
// keeps the same list (tui/split/split-keys-shared.rkt) and asks the hot path
// for it; the two keep the same keys.

pub const SPLIT_KEYS: &[(&str, &str)] = &[
    ("n", "pane-focus-left"),
    ("s", "pane-focus-right"),
    ("h", "pane-focus-up"),
    ("t", "pane-focus-down"),
    ("left", "pane-swap-left"),
    ("right", "pane-swap-right"),
    ("up", "pane-swap-up"),
    ("down", "pane-swap-down"),
    ("r", "pane-split-right"),
    ("d", "pane-split-down"),
    ("c", "pane-close"),
    ("g", "pane-grow-width"),
    ("l", "pane-shrink-width"),
    ("k", "pane-grow-height"),
    ("j", "pane-shrink-height"),
    ("f", "pane-flip"),
    ("u", "pane-turn"),
    ("e", "pane-equalise"),
    ("1", "float-todo"),
    ("2", "float-journal"),
    ("3", "float-notes"),
    ("0", "float-back"),
    ("z", "float-size"),
    ("m", "float-grow"),
    ("b", "float-shrink"),
    ("escape", "visual-mode"),
];

/// The pairs as lines of "key command", the shape the Racket side reads.
pub fn split_keys_text() -> String {
    SPLIT_KEYS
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
        let text = split_keys_text();
        assert_eq!(text.lines().count(), SPLIT_KEYS.len());
        assert_eq!(text.lines().next(), Some("n pane-focus-left"));
    }

    #[test]
    fn focus_and_swap_share_the_arrows() {
        assert!(SPLIT_KEYS.contains(&("left", "pane-swap-left")));
        assert!(SPLIT_KEYS.contains(&("right", "pane-swap-right")));
        assert!(SPLIT_KEYS.contains(&("up", "pane-swap-up")));
        assert!(SPLIT_KEYS.contains(&("down", "pane-swap-down")));
    }

    #[test]
    fn the_number_keys_open_the_floats() {
        assert!(SPLIT_KEYS.contains(&("1", "float-todo")));
        assert!(SPLIT_KEYS.contains(&("2", "float-journal")));
        assert!(SPLIT_KEYS.contains(&("3", "float-notes")));
        assert!(SPLIT_KEYS.contains(&("0", "float-back")));
    }
}
