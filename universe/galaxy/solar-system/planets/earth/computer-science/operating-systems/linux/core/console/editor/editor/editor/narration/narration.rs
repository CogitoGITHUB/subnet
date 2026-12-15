//! A run's voice: open, step, note, warn, skip, decide.

use std::io::{self, Write};
use std::time::SystemTime;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum EventKind {
    Open,
    Step,
    Note,
    Warn,
    Skip,
    Decide,
}

impl EventKind {
    fn as_str(self) -> &'static str {
        match self {
            Self::Open => "ev-open",
            Self::Step => "ev-step",
            Self::Note => "ev-note",
            Self::Warn => "ev-warn",
            Self::Skip => "ev-skip",
            Self::Decide => "ev-decide",
        }
    }
}

/// A narration event: its kind, who it concerns, why, when it happened, and
/// the four trailing fields of the shared event record.
#[derive(Clone, Debug)]
pub struct Event<'a> {
    pub kind: EventKind,
    pub who: &'a str,
    pub why: &'a str,
    pub at: SystemTime,
    /// The four trailing fields of the shared event record. A narration event
    /// leaves all of them unset, the Rust equivalent of the Racket source's
    /// four `#f` values.
    pub extra: [Option<&'a str>; 4],
}

pub fn open_run(who: &str, why: &str) -> io::Result<()> {
    say(EventKind::Open, who, why)
}

pub fn step(who: &str, why: &str) -> io::Result<()> {
    say(EventKind::Step, who, why)
}

pub fn note(who: &str, why: &str) -> io::Result<()> {
    say(EventKind::Note, who, why)
}

pub fn warn(who: &str, why: &str) -> io::Result<()> {
    say(EventKind::Warn, who, why)
}

/// Says what was not done, and why it was not done.
pub fn skip(who: &str, why: &str) -> io::Result<()> {
    say(EventKind::Skip, who, why)
}

pub fn decide(who: &str, why: &str) -> io::Result<()> {
    say(EventKind::Decide, who, why)
}

pub fn say(kind: EventKind, who: &str, why: &str) -> io::Result<()> {
    print_event(&Event {
        kind,
        who,
        why,
        at: utc_now(),
        extra: [None; 4],
    })
}

fn utc_now() -> SystemTime {
    SystemTime::now()
}

/// Writes an event to the process's standard output: the console is the Rust
/// equivalent of the Racket console port that the original printed through.
fn print_event(event: &Event<'_>) -> io::Result<()> {
    let stdout = io::stdout();
    let mut out = stdout.lock();
    writeln!(out, "{} {} {}", event.kind.as_str(), event.who, event.why)
}
