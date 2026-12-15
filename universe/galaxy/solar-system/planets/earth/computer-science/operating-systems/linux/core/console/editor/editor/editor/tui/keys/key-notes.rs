//! Port of `key-notes.rkt`.

/// `(key-note-none names label)` — warns that no key is bound for an action.
pub fn key_note_none(names: &[&str], label: &str) {
    notify("warn", &format!("no key: {} in {}", names.join(" "), label));
}

/// Mirror of `notify!` from `../notify/notify.rkt`.
// stays in Racket: notify! drives the editor's notification UI (runtime port/thread state)
fn notify(level: &str, message: &str) {
    let _ = (level, message);
}
