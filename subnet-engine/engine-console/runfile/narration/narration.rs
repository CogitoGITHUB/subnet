//! One job: a run's voice -- open, step, note, warn, skip, decide.
//! This file only makes events and hands them to the printer; it never
//! decides what a run should say next.

use crate::events::{make_ev, EventKind};
use crate::print_console::print_ev;

// say_open names the run and what it was asked to do.
pub fn say_open(what: &str, detail: &str) {
    print_ev(&make_ev(EventKind::Open.as_str(), what, Some(detail)));
}

// say_step names the stage and what it is doing right now.
pub fn say_step(what: &str, detail: &str) {
    print_ev(&make_ev(EventKind::Step.as_str(), what, Some(detail)));
}

// say_note carries an ordinary fact, with no judgement in it.
pub fn say_note(what: &str, detail: &str) {
    print_ev(&make_ev(EventKind::Note.as_str(), what, Some(detail)));
}

// say_warn says something is off but the run continues.
pub fn say_warn(what: &str, detail: &str) {
    print_ev(&make_ev(EventKind::Warn.as_str(), what, Some(detail)));
}

// say_skip says work was not done and names why, so a skip never looks like
// a pass. Nothing in the package may skip work without saying so here.
pub fn say_skip(what: &str, why: &str) {
    print_ev(&make_ev(EventKind::Skip.as_str(), what, Some(why)));
}

// say_decide names a choice that was made, and the reason for it.
pub fn say_decide(what: &str, why: &str) {
    print_ev(&make_ev(EventKind::Decide.as_str(), what, Some(why)));
}
