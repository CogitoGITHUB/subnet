// One job: the keys of marks and of the jump list, as (key, command) pairs.
// The hot path answers them for the meaning side, which keeps the same list.
// A key can hold a space ("m a"), so the pairs travel as "key<TAB>command"
// lines, the same shape the finder uses.

pub const MARK_KEYS: &[(&str, &str)] = &[
    ("a", "mark-set a"),
    ("b", "mark-set b"),
    ("c", "mark-set c"),
    ("d", "mark-set d"),
    ("e", "mark-set e"),
    ("f", "mark-set f"),
    ("g", "mark-set g"),
    ("h", "mark-set h"),
    ("i", "mark-set i"),
    ("j", "mark-set j"),
    ("k", "mark-set k"),
    ("l", "mark-set l"),
    ("m", "mark-set m"),
    ("n", "mark-set n"),
    ("o", "mark-set o"),
    ("p", "mark-set p"),
    ("q", "mark-set q"),
    ("r", "mark-set r"),
    ("s", "mark-set s"),
    ("t", "mark-set t"),
    ("u", "mark-set u"),
    ("v", "mark-set v"),
    ("w", "mark-set w"),
    ("x", "mark-set x"),
    ("y", "mark-set y"),
    ("z", "mark-set z"),
    ("C-o", "jump-back"),
    ("C-i", "jump-forward"),
    ("return", "jump-picker"),
    ("escape", "visual-mode"),
];

pub const JUMP_KEYS: &[(&str, &str)] = &[
    ("a", "mark-jump a"),
    ("b", "mark-jump b"),
    ("c", "mark-jump c"),
    ("d", "mark-jump d"),
    ("e", "mark-jump e"),
    ("f", "mark-jump f"),
    ("g", "mark-jump g"),
    ("h", "mark-jump h"),
    ("i", "mark-jump i"),
    ("j", "mark-jump j"),
    ("k", "mark-jump k"),
    ("l", "mark-jump l"),
    ("m", "mark-jump m"),
    ("n", "mark-jump n"),
    ("o", "mark-jump o"),
    ("p", "mark-jump p"),
    ("q", "mark-jump q"),
    ("r", "mark-jump r"),
    ("s", "mark-jump s"),
    ("t", "mark-jump t"),
    ("u", "mark-jump u"),
    ("v", "mark-jump v"),
    ("w", "mark-jump w"),
    ("x", "mark-jump x"),
    ("y", "mark-jump y"),
    ("z", "mark-jump z"),
    ("C-o", "jump-back"),
    ("C-i", "jump-forward"),
    ("return", "jump-picker"),
    ("escape", "visual-mode"),
];

/// The pairs as lines of "key<TAB>command", the shape the meaning side reads.
pub fn mark_keys_text() -> String {
    MARK_KEYS
        .iter()
        .map(|(key, command)| format!("{}\t{}", key, command))
        .collect::<Vec<_>>()
        .join("\n")
}

/// The jump keys in the same shape.
pub fn jump_keys_text() -> String {
    JUMP_KEYS
        .iter()
        .map(|(key, command)| format!("{}\t{}", key, command))
        .collect::<Vec<_>>()
        .join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn every_pair_is_one_line_with_two_fields() {
        for text in [mark_keys_text(), jump_keys_text()] {
            for line in text.lines() {
                assert_eq!(line.split('\t').count(), 2, "line: {line}");
            }
        }
    }

    #[test]
    fn every_letter_is_bound_once_in_each_table() {
        for keys in [MARK_KEYS, JUMP_KEYS] {
            let letters: HashSet<&str> = keys
                .iter()
                .map(|(key, _)| *key)
                .filter(|key| key.chars().count() == 1)
                .collect();
            assert_eq!(letters.len(), 26);
        }
    }

    #[test]
    fn the_jump_keys_are_on_both_tables() {
        for keys in [MARK_KEYS, JUMP_KEYS] {
            assert!(keys.contains(&("C-o", "jump-back")));
            assert!(keys.contains(&("C-i", "jump-forward")));
            assert!(keys.contains(&("return", "jump-picker")));
        }
    }

    #[test]
    fn the_mark_commands_name_their_letter() {
        for (key, command) in MARK_KEYS {
            if key.chars().count() == 1 {
                assert_eq!(command.to_string(), format!("mark-set {key}"));
            }
        }
        for (key, command) in JUMP_KEYS {
            if key.chars().count() == 1 {
                assert_eq!(command.to_string(), format!("mark-jump {key}"));
            }
        }
    }
}
