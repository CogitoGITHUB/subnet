//! Port of `key-notes.rkt`.

use std::io::Write;

/// `(key-note-none names label)` — warns that no key is bound for an action.
pub fn key_note_none(names: &[&str], label: &str) {
    notify("warn", &format!("no key: {} in {}", names.join(" "), label));
}

/// Mirror of `notify!` from `../notify/notify.rkt`.
///
/// Racket's `notify!` posts a message to the editor's notification UI through
/// a runtime port. The nearest std-only equivalent is a writer: the message is
/// emitted on stderr, tagged with its level, where the UI (or a log) can pick
/// it up without disturbing the terminal drawing on stdout.
fn notify(level: &str, message: &str) {
    let mut stderr = std::io::stderr().lock();
    let _ = writeln!(stderr, "[{level}] {message}");
}
