//! One job: the event record — schema only, decides nothing.
//! Narration uses the errors floor and
//! nothing above it.

use std::fmt;

/// The six kinds a run's voice may speak, as a closed set.
///
/// The record itself keeps the kind as text, because a document may carry a
/// kind this build does not know; this enum is the vocabulary narration
/// speaks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum EventKind {
    Open,
    Step,
    Note,
    Warn,
    Skip,
    Decide,
}

impl EventKind {
    /// Every kind, in the order a run usually speaks them.
    pub const ALL: [EventKind; 6] = [
        EventKind::Open,
        EventKind::Step,
        EventKind::Note,
        EventKind::Warn,
        EventKind::Skip,
        EventKind::Decide,
    ];

    /// The word the kind is written as in an event.
    pub fn as_str(self) -> &'static str {
        match self {
            EventKind::Open => "open",
            EventKind::Step => "step",
            EventKind::Note => "note",
            EventKind::Warn => "warn",
            EventKind::Skip => "skip",
            EventKind::Decide => "decide",
        }
    }

    /// The kind a word names, if it names one.
    pub fn from_word(word: &str) -> Option<Self> {
        EventKind::ALL
            .into_iter()
            .find(|kind| kind.as_str() == word)
    }
}

impl fmt::Display for EventKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl From<EventKind> for String {
    fn from(kind: EventKind) -> Self {
        kind.as_str().to_string()
    }
}

/// An event is one thing that happened: its kind, what it was, and the
/// detail a reader may want.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ev {
    pub kind: String,
    pub what: String,
    pub detail: Option<String>,
}

/// The six kinds a run's voice may speak.
/// A seventh kind is not added here: the record carries the schema, the owner
/// decides the vocabulary.
pub const EV_KINDS: [&str; 6] = ["open", "step", "note", "warn", "skip", "decide"];

/// Says whether an event is of one kind, so a caller can pick
/// the events it cares about.
pub fn ev_kind_of(kind: &str) -> bool {
    EV_KINDS.contains(&kind)
}

/// Builds one event. `what` is a short sentence. `detail` is always given
/// explicitly, as `None` when there is nothing more to say.
pub fn make_ev(kind: &str, what: &str, detail: Option<&str>) -> Ev {
    Ev {
        kind: kind.to_string(),
        what: what.to_string(),
        detail: detail.map(str::to_string),
    }
}

/// Renders an event as one terminal line. Rendering text is the
/// printer's job; this only gives it the fields.
pub fn ev_line(e: &Ev) -> String {
    let kind = &e.kind;
    let what = &e.what;
    match &e.detail {
        Some(detail) => format!("{kind}: {what} — {detail}"),
        None => format!("{kind}: {what}"),
    }
}
