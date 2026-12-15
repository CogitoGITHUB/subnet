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

/// The part of a narration event this module fills in.
// stays in Racket: Event is a Racket struct; its four trailing fields are defined by events-shared.rkt.
#[derive(Clone, Debug)]
pub struct Event<'a> {
    pub kind: EventKind,
    pub who: &'a str,
    pub why: &'a str,
    pub at: SystemTime,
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
    })
}

fn utc_now() -> SystemTime {
    SystemTime::now()
}

// stays in Racket: print-event writes through a Racket console port; StdoutLock is the nearest Rust type.
fn print_event(event: &Event<'_>) -> io::Result<()> {
    let stdout = io::stdout();
    let mut out = stdout.lock();
    writeln!(out, "{} {} {}", event.kind.as_str(), event.who, event.why)
}
