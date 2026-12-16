// One job: the ONE printer to the terminal.
// Nothing else writes to the terminal.

use std::io::{self, Write};

use crate::narration::events::{ev_line, Ev};

/// Anything that can render itself as one narration line.
/// It is the Rust stand-in for the event accessor `ev-line`.
pub trait EvLine {
    fn ev_line(&self) -> String;
}

impl EvLine for Ev {
    fn ev_line(&self) -> String {
        ev_line(self)
    }
}

impl EvLine for str {
    fn ev_line(&self) -> String {
        self.to_string()
    }
}

impl EvLine for String {
    fn ev_line(&self) -> String {
        self.clone()
    }
}

/// print-ev writes one event as one line, then flushes, so a run that is
/// cancelled still shows what it said last.
pub fn print_ev<E: EvLine + ?Sized>(e: &E) {
    print_line(&e.ev_line());
}

/// print-line writes one already-formed line. Kept for stages that have a
/// line to show and no event to wrap it in.
pub fn print_line(line: &str) {
    let stdout = io::stdout();
    let mut out = stdout.lock();
    let _ = writeln!(out, "{line}");
    let _ = out.flush();
}

/// print-nothing is a named no-op: a stage that would otherwise print an empty
/// result says so instead of staying silent.
pub fn print_nothing(what: &str) {
    print_line(&format!("NOTHING-TO-CHECK {what}"));
}
