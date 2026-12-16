//! One job: wait-for / wait-done; why is never blank.
//!
//! Every blocking call in the package announces itself here before it blocks
//! and again when it is through.

use std::fmt;

/// The kind of event the wait door narrates.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum EvKind {
    Note,
}

impl fmt::Display for EvKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Note => f.write_str("note"),
        }
    }
}

/// A narrated event: what happened, and why.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Ev {
    kind: EvKind,
    what: String,
    why: String,
}

fn make_ev(kind: EvKind, what: impl Into<String>, why: impl Into<String>) -> Ev {
    Ev {
        kind,
        what: what.into(),
        why: why.into(),
    }
}

fn print_ev(ev: &Ev) {
    println!("{}: {} ({})", ev.kind, ev.what, ev.why);
}

fn raise_err(who: &str, file: &str, message: impl Into<String>) -> ! {
    panic!("{who} error in {file}: {}", message.into())
}

/// why-blank? is the whole point of this file: a wait without a reason is a
/// silence, and a silence is the failure this door exists to prevent.
fn why_blank(why: &str) -> bool {
    why.chars().all(char::is_whitespace)
}

/// wait-for says what is about to block and why. why must not be blank; a
/// blank why is a programming error, not a run condition.
pub fn wait_for(what: &str, why: &str) {
    if why_blank(why) {
        raise_err(
            "wait-door",
            file!(),
            format!("wait-for was given a blank why for {what}"),
        );
    }
    print_ev(&make_ev(EvKind::Note, format!("waiting: {what}"), why));
}

/// wait-done says the wait is over, naming how long it took in words and
/// never in numbers the reader must trust.
pub fn wait_done(what: &str, how: &str) {
    print_ev(&make_ev(EvKind::Note, format!("done waiting: {what}"), how));
}

/// with-wait is the shape every blocking call uses: say why, do the work, say
/// it is done. It does not swallow errors; they pass through untouched.
#[must_use]
pub fn with_wait<T, F>(what: &str, why: &str, thunk: F) -> T
where
    F: FnOnce() -> T,
{
    wait_for(what, why);
    let result = thunk();
    wait_done(what, "released");
    result
}
