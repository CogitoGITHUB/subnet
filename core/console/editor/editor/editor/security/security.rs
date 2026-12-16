//! One job: what an action does to the user's files, so a caller knows
//! whether it may change something and whether it can be undone.
//!
//! An action is a name such as "list", "send" or "rename". An action on the
//! reading list leaves the files alone; every other action changes them, and
//! only an action on the reversible list can be undone. The lists are the
//! editor's own, kept here exactly as the Racket module had them.

/// Actions that only read: they never change a file.
pub const READING_ACTIONS: &[&str] = &[
    "list", "show", "read", "open", "find", "where", "git", "journal", "help", "routes", "keys",
    "tasks", "agent", "audit", "plugin",
];

/// Actions that change something. The Racket module kept this list for its
/// readers but never asked it: the answers below come from the reading list,
/// as they did there.
#[allow(dead_code)]
pub const CHANGING_ACTIONS: &[&str] = &[
    "send",
    "new",
    "new-directory",
    "rename",
    "delete",
    "move",
    "copy",
    "paste",
    "cut",
    "undo",
    "accept",
    "agent-write",
];

/// The changing actions that can be undone.
pub const REVERSIBLE_ACTIONS: &[&str] = &[
    "new",
    "new-directory",
    "rename",
    "move",
    "copy",
    "paste",
    "undo",
];

fn listed(action: &str, list: &[&str]) -> bool {
    list.contains(&action)
}

/// Whether the action changes a file: it is not one of the reading actions.
pub fn state_changing(action: &str) -> bool {
    !listed(action, READING_ACTIONS)
}

/// Whether the action can be undone.
pub fn reversible(action: &str) -> bool {
    listed(action, REVERSIBLE_ACTIONS)
}

/// Whether a checkpoint should be taken before the action: exactly when it
/// changes something.
pub fn checkpoint_needed(action: &str) -> bool {
    state_changing(action)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_reading_action_changes_nothing() {
        for action in READING_ACTIONS {
            assert!(!state_changing(action), "{} reads only", action);
            assert!(!checkpoint_needed(action), "{} needs no checkpoint", action);
        }
    }

    #[test]
    fn anything_off_the_reading_list_changes_something() {
        for action in ["send", "new", "rename", "delete", "cut", "agent-write"] {
            assert!(state_changing(action), "{} changes", action);
            assert!(checkpoint_needed(action), "{} needs a checkpoint", action);
        }
        // An action nobody listed is a changing one, as it was in Racket.
        assert!(state_changing("no-such-action"));
        assert!(checkpoint_needed(""));
    }

    #[test]
    fn only_the_reversible_actions_can_be_undone() {
        for action in REVERSIBLE_ACTIONS {
            assert!(reversible(action), "{} can be undone", action);
        }
        for action in ["send", "delete", "cut", "accept", "agent-write", "list", "no-such-action"] {
            assert!(!reversible(action), "{} cannot be undone", action);
        }
    }

    #[test]
    fn a_checkpoint_follows_the_change() {
        for action in ["list", "send", "new", "delete", "plugin", "no-such-action"] {
            assert_eq!(checkpoint_needed(action), state_changing(action));
        }
    }

    #[test]
    fn the_lists_keep_their_entries() {
        assert_eq!(READING_ACTIONS.len(), 15);
        assert_eq!(CHANGING_ACTIONS.len(), 12);
        assert_eq!(REVERSIBLE_ACTIONS.len(), 7);
        assert!(READING_ACTIONS.contains(&"git"));
        assert!(CHANGING_ACTIONS.contains(&"agent-write"));
        assert!(REVERSIBLE_ACTIONS.contains(&"undo"));
    }
}
