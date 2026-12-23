//! Loops: a round of work repeated until it says it is done or the cap stops it.
//!
//! Why: an agent that works unattended runs again and again until the work is
//! finished - ralph-orchestrator loops until LOOP_COMPLETE or a cap - and a
//! loop that outlives the process must be a record, not a variable.
//! This is N5 of plan.run.
//! Called by: cli.rs, and the supervisor later.

use runfile::data::json::{json_object, JsonValue};

use crate::error::{Error, Result};
use crate::store::Store;

/// The record kind of one loop.
pub const LOOP: &str = "loop";

/// Starts a loop with a round cap; starting it again resets it.
pub fn start(store: &mut dyn Store, name: &str, cap: usize) -> Result<()> {
    put(store, name, 0, cap, None)
}

/// Asks for the next round: true means run one, false means stop.
///
/// The cap stops it and is written as the reason, so a loop never runs
/// forever by accident.
pub fn next(store: &mut dyn Store, name: &str) -> Result<bool> {
    let record = record(store, name)?;
    if done(&record) {
        return Ok(false);
    }
    let round = number(&record, "round").unwrap_or(0);
    let cap = number(&record, "cap").unwrap_or(0);
    if round >= cap {
        finish(store, name, "cap")?;
        return Ok(false);
    }
    put(store, name, round + 1, cap, None)?;
    Ok(true)
}

/// Says the loop is done, with the reason it stopped.
pub fn finish(store: &mut dyn Store, name: &str, reason: &str) -> Result<()> {
    // Copy what is needed first: the record borrows the store, and putting
    // the loop back needs it mutably.
    let (round, cap) = {
        let record = record(store, name)?;
        (
            number(&record, "round").unwrap_or(0),
            number(&record, "cap").unwrap_or(0),
        )
    };
    put(store, name, round, cap, Some(reason))
}

/// Whether the loop is done; an unknown loop counts as done, so nothing runs
/// because a name was mistyped.
pub fn is_done(store: &dyn Store, name: &str) -> bool {
    match store.get(LOOP, name) {
        Some(record) => done(record),
        None => true,
    }
}

/// The reason it stopped, or None while it runs.
pub fn reason<'a>(store: &'a dyn Store, name: &str) -> Option<&'a str> {
    store.get(LOOP, name).and_then(|record| field(record, "reason"))
}

fn record<'a>(store: &'a dyn Store, name: &str) -> Result<&'a JsonValue> {
    store.get(LOOP, name).ok_or_else(|| {
        Error::new(
            "orchestrator.not-found",
            format!("no loop {name}; start it first"),
        )
    })
}

fn done(record: &JsonValue) -> bool {
    field(record, "reason").is_some()
}

fn put(
    store: &mut dyn Store,
    name: &str,
    round: usize,
    cap: usize,
    reason: Option<&str>,
) -> Result<()> {
    store.put(
        LOOP,
        name,
        JsonValue::Object(json_object(vec![
            (String::from("name"), string(name)),
            (String::from("round"), number_value(round)),
            (String::from("cap"), number_value(cap)),
            (
                String::from("reason"),
                match reason {
                    Some(reason) => string(reason),
                    None => JsonValue::Null,
                },
            ),
        ])),
    )
}

fn field<'a>(value: &'a JsonValue, name: &str) -> Option<&'a str> {
    value
        .as_object()
        .and_then(|o| o.get(name))
        .and_then(|v| v.as_str())
}

fn number(value: &JsonValue, name: &str) -> Option<usize> {
    match value.as_object().and_then(|o| o.get(name)) {
        Some(JsonValue::Number(runfile::data::json::JsonNumber::Integer(n))) => {
            Some((*n).max(0) as usize)
        }
        _ => None,
    }
}

fn string(value: &str) -> JsonValue {
    JsonValue::String(value.to_string())
}

fn number_value(value: usize) -> JsonValue {
    JsonValue::Number(runfile::data::json::JsonNumber::Integer(value as i128))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::FileStore;

    fn temp_store() -> FileStore {
        FileStore::open(crate::store::temp_root("loop")).unwrap()
    }

    #[test]
    fn the_cap_stops_the_loop_and_says_so() {
        let mut store = temp_store();
        start(&mut store, "fix", 2).unwrap();
        assert!(next(&mut store, "fix").unwrap());
        assert!(next(&mut store, "fix").unwrap());
        assert!(!next(&mut store, "fix").unwrap());
        assert!(is_done(&store, "fix"));
        assert_eq!(reason(&store, "fix"), Some("cap"));
    }

    #[test]
    fn finishing_early_stops_the_next_round() {
        let mut store = temp_store();
        start(&mut store, "fix", 5).unwrap();
        assert!(next(&mut store, "fix").unwrap());
        finish(&mut store, "fix", "complete").unwrap();
        assert!(!next(&mut store, "fix").unwrap());
        assert_eq!(reason(&store, "fix"), Some("complete"));
    }

    #[test]
    fn an_unknown_loop_is_done_and_next_refuses() {
        let mut store = temp_store();
        assert!(is_done(&store, "nope"));
        assert_eq!(next(&mut store, "nope").unwrap_err().code, "orchestrator.not-found");
    }
}
