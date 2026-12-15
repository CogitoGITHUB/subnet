// One job: which command asks for which block kind, as (command, kind)
// pairs. The Racket side keeps the registration into the commands hash and
// the kind filter box (tui/blocks/blocks-kind.rkt) and reads this table from
// the hot path; the two keep the same pairs. A kind can hold a space
// ("todo open"), so the pairs travel as "command<TAB>kind" lines.

pub const KIND_COMMANDS: &[(&str, &str)] = &[
    ("kind-any", "any"),
    ("kind-paragraph", "paragraph"),
    ("kind-section", "chapter"),
    ("kind-code", "code"),
    ("kind-comment", "comment"),
    ("kind-title", "title"),
    ("kind-todo", "todo"),
    ("kind-todo-open", "todo open"),
    ("kind-todo-done", "todo done"),
];

/// The pairs as lines of "command<TAB>kind", the shape the Racket side reads.
pub fn kind_commands_text() -> String {
    KIND_COMMANDS
        .iter()
        .map(|(command, kind)| format!("{}\t{}", command, kind))
        .collect::<Vec<_>>()
        .join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_pair_is_one_line_with_two_fields() {
        let text = kind_commands_text();
        assert_eq!(text.lines().count(), KIND_COMMANDS.len());
        for line in text.lines() {
            assert_eq!(line.split('\t').count(), 2, "line: {line}");
        }
    }

    #[test]
    fn the_todo_kinds_keep_their_open_and_done() {
        assert!(KIND_COMMANDS.contains(&("kind-todo", "todo")));
        assert!(KIND_COMMANDS.contains(&("kind-todo-open", "todo open")));
        assert!(KIND_COMMANDS.contains(&("kind-todo-done", "todo done")));
    }

    #[test]
    fn the_section_command_asks_for_a_chapter() {
        assert!(KIND_COMMANDS.contains(&("kind-section", "chapter")));
    }
}
