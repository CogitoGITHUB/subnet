// One job: the keys of the finder, as (key, command) pairs. The Racket side
// keeps the same list (tui/tabs/finder-keys-shared.rkt) and asks the hot path
// for it; the two keep the same keys. A key can hold a space ("f t"), so the
// pairs travel as "key<TAB>command" lines.

pub const FIND_KEYS: &[(&str, &str)] = &[
    ("f t", "find-file-text"),
    ("f b", "find-file-blocks"),
    ("f d", "find-file-todos"),
    ("p t", "find-project-text"),
    ("p b", "find-project-blocks"),
    ("p d", "find-project-todos"),
    ("p n", "find-project-files"),
    ("w t", "find-workspace-text"),
    ("w b", "find-workspace-blocks"),
    ("w d", "find-workspace-todos"),
    ("w n", "find-workspace-files"),
    ("escape", "visual-mode"),
];

/// The pairs as lines of "key<TAB>command", the shape the Racket side reads.
pub fn find_keys_text() -> String {
    FIND_KEYS
        .iter()
        .map(|(key, command)| format!("{}\t{}", key, command))
        .collect::<Vec<_>>()
        .join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_pair_is_one_line_with_two_fields() {
        let text = find_keys_text();
        assert_eq!(text.lines().count(), FIND_KEYS.len());
        for line in text.lines() {
            assert_eq!(line.split('\t').count(), 2, "line: {line}");
        }
    }

    #[test]
    fn the_three_scopes_are_file_project_workspace() {
        for (key, command) in FIND_KEYS {
            let scope = command.split('-').nth(1);
            let expected = match key.split(' ').next() {
                Some("f") => Some("file"),
                Some("p") => Some("project"),
                Some("w") => Some("workspace"),
                _ => None,
            };
            if let Some(expected) = expected {
                assert_eq!(scope, Some(expected), "key: {key}");
            }
        }
    }
}
