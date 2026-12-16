// One job: the keys of the pin overlay, as (key, command) pairs. The Racket
// side keeps the same list (tui/float/pins-keys-shared.rkt) and asks the hot
// path for it; the two keep the same keys.

pub const PIN_KEYS: &[(&str, &str)] = &[
    ("a", "pin-add"),
    ("d", "pin-delete"),
    ("h", "pin-prev"),
    ("t", "pin-next"),
    ("u", "pin-top"),
    ("b", "pin-bottom"),
    ("n", "pin-earlier"),
    ("s", "pin-later"),
    ("x", "pin-hide"),
    ("left", "pin-prev"),
    ("up", "pin-prev"),
    ("right", "pin-next"),
    ("down", "pin-next"),
    ("f", "pin-keep"),
    ("escape", "visual-mode"),
];

/// The pairs as lines of "key command", the shape the Racket side reads.
pub fn pin_keys_text() -> String {
    PIN_KEYS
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
        let text = pin_keys_text();
        assert_eq!(text.lines().count(), PIN_KEYS.len());
        assert_eq!(text.lines().next(), Some("a pin-add"));
    }

    #[test]
    fn the_arrows_keep_their_meaning() {
        assert!(PIN_KEYS.contains(&("left", "pin-prev")));
        assert!(PIN_KEYS.contains(&("up", "pin-prev")));
        assert!(PIN_KEYS.contains(&("right", "pin-next")));
        assert!(PIN_KEYS.contains(&("down", "pin-next")));
        assert!(PIN_KEYS.contains(&("escape", "visual-mode")));
    }
}
