//! The kill switch: one file that stops every agent at once.
//!
//! Why: when many agents run unattended, the fastest safe reaction to
//! something wrong is one switch meaning "stop", and it must work even when
//! the store is busy or broken - so it is a plain file in the state root,
//! checked before any action is allowed (adk-rust's kill switch is the same
//! idea). This is N3 of plan.run.
//! Called by: cli.rs, and the supervisor later.

use std::path::Path;

/// The file whose presence stops everything.
pub const KILL: &str = "kill";

/// Sets the switch with a reason; the reason is what a reader sees later.
pub fn set(root: &Path, reason: &str) -> std::io::Result<()> {
    std::fs::create_dir_all(root)?;
    std::fs::write(root.join(KILL), format!("{reason}\n"))
}

/// Clears the switch. Clearing one that is not set is not an error.
pub fn clear(root: &Path) -> std::io::Result<()> {
    match std::fs::remove_file(root.join(KILL)) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e),
    }
}

/// The reason the switch was set, or None when it is off.
pub fn is_set(root: &Path) -> Option<String> {
    std::fs::read_to_string(root.join(KILL))
        .ok()
        .map(|text| text.trim().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_switch_sets_reads_and_clears() {
        let root = std::env::temp_dir().join(format!(
            "console-orchestrator-kill-{}",
            std::process::id()
        ));
        clear(&root).ok();
        assert_eq!(is_set(&root), None);
        set(&root, "stop everything").unwrap();
        assert_eq!(is_set(&root), Some(String::from("stop everything")));
        clear(&root).unwrap();
        assert_eq!(is_set(&root), None);
        clear(&root).unwrap();
    }
}
