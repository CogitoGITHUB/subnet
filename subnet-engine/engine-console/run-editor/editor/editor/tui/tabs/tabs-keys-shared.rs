// One job: the keys of the tabs and of their level mode, as (key, command)
// pairs. The Racket side keeps the same lists
// (tui/tabs/tabs-keys-shared.rkt) and asks the hot path for them; the two
// keep the same keys.

pub const TAB_KEYS: &[(&str, &str)] = &[
    ("h", "tab-prev"),
    ("t", "tab-next"),
    ("left", "tab-prev"),
    ("right", "tab-next"),
    ("o", "tab-open"),
    ("m", "tab-move-mode"),
    ("r", "tab-rename"),
    ("d", "tab-close"),
    ("s", "tab-next"),
    ("H", "tab-move-left"),
    ("T", "tab-move-right"),
    ("c", "tab-close"),
    ("p", "tab-place-next"),
    ("u", "tab-top"),
    ("b", "tab-bottom"),
    ("j", "tab-join"),
    ("x", "tab-hide"),
    ("v", "tab-level-mode"),
    ("escape", "visual-mode"),
];

pub const TAB_LEVEL_KEYS: &[(&str, &str)] = &[
    ("h", "tab-less"),
    ("t", "tab-more"),
    ("left", "tab-less"),
    ("right", "tab-more"),
    ("escape", "tab-mode"),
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
        assert_eq!(lines_of(TAB_KEYS).lines().count(), TAB_KEYS.len());
        assert_eq!(lines_of(TAB_LEVEL_KEYS).lines().count(), TAB_LEVEL_KEYS.len());
        assert_eq!(lines_of(TAB_KEYS).lines().next(), Some("h tab-prev"));
    }

    #[test]
    fn the_case_of_the_key_matters() {
        assert!(TAB_KEYS.contains(&("H", "tab-move-left")));
        assert!(TAB_KEYS.contains(&("T", "tab-move-right")));
        assert!(TAB_KEYS.contains(&("h", "tab-prev")));
        assert!(TAB_KEYS.contains(&("t", "tab-next")));
    }

    #[test]
    fn the_level_mode_has_its_own_escape() {
        assert!(TAB_KEYS.contains(&("v", "tab-level-mode")));
        assert!(TAB_LEVEL_KEYS.contains(&("escape", "tab-mode")));
        assert!(TAB_KEYS.contains(&("escape", "visual-mode")));
    }
}
