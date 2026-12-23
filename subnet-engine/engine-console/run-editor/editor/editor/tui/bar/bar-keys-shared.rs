// One job: the keys of the bar and of its level mode, as (key, command)
// pairs. The Racket side keeps the same lists (tui/bar/bar-keys-shared.rkt)
// and asks the hot path for them; the two keep the same keys.

pub const BAR_KEYS: &[(&str, &str)] = &[
    ("p", "bar-place-next"),
    ("b", "bar-bottom"),
    ("u", "bar-top"),
    ("l", "bar-left"),
    ("r", "bar-right"),
    ("s", "bar-sides"),
    ("d", "bar-style"),
    ("x", "bar-hide"),
    ("left", "bar-left"),
    ("right", "bar-right"),
    ("up", "bar-top"),
    ("down", "bar-bottom"),
    ("v", "bar-level-mode"),
    ("escape", "visual-mode"),
];

pub const BAR_LEVEL_KEYS: &[(&str, &str)] = &[
    ("h", "bar-less"),
    ("t", "bar-more"),
    ("left", "bar-less"),
    ("right", "bar-more"),
    ("escape", "bar-mode"),
];

/// The pairs as lines of "key command", the shape the Racket side reads.
pub fn lines_of(keys: &[(&str, &str)]) -> String {
    keys.iter()
        .map(|(key, command)| format!("{} {}", key, command))
        .collect::<Vec<_>>()
        .join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_pair_is_one_line() {
        assert_eq!(lines_of(BAR_KEYS).lines().count(), BAR_KEYS.len());
        assert_eq!(lines_of(BAR_LEVEL_KEYS).lines().count(), BAR_LEVEL_KEYS.len());
        assert_eq!(lines_of(BAR_KEYS).lines().next(), Some("p bar-place-next"));
    }

    #[test]
    fn the_level_mode_is_not_the_bar_mode() {
        assert!(BAR_LEVEL_KEYS.contains(&("h", "bar-less")));
        assert!(BAR_LEVEL_KEYS.contains(&("t", "bar-more")));
        assert!(BAR_KEYS.contains(&("v", "bar-level-mode")));
        assert!(BAR_LEVEL_KEYS.contains(&("escape", "bar-mode")));
    }
}
