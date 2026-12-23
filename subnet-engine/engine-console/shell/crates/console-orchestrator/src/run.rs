//! Durable runs: one job with named steps, each step recorded as it finishes.
//!
//! Why: a run must survive a restart. chidori checkpoints its run and resumes
//! it, and here a run keeps the steps it has done, so after a crash it reads
//! what is finished and continues at the first step that is not.
//! This is N6 of plan.run.
//! Called by: cli.rs, and the supervisor later.

use runfile::data::json::{json_object, JsonValue};

use crate::error::{Error, Result};
use crate::store::Store;

/// The record kind of one run.
pub const RUN: &str = "run";

/// Starts a run of named steps, or rewrites it from the start.
pub fn start(store: &mut dyn Store, name: &str, steps: &[&str]) -> Result<()> {
    store.put(
        RUN,
        name,
        JsonValue::Object(json_object(vec![
            (
                String::from("steps"),
                JsonValue::Array(steps.iter().map(|step| string(step)).collect()),
            ),
            (String::from("done"), JsonValue::Array(Vec::new())),
        ])),
    )
}

/// Marks one step done. Only the next step may finish, so the record never
/// claims a later step while an earlier one is missing.
pub fn finish(store: &mut dyn Store, name: &str, step: &str) -> Result<()> {
    let record = stored(store, name)?;
    let steps = list(record, "steps");
    let mut done = list(record, "done");
    if !steps.iter().any(|known| known == step) {
        return Err(Error::new(
            "orchestrator.unknown-step",
            format!("run {name} has no step {step}"),
        ));
    }
    match next_of(&steps, &done) {
        Some(expected) if expected == step => done.push(step.to_string()),
        _ => {
            return Err(Error::new(
                "orchestrator.out-of-order",
                format!("{step} is not the next step of {name}"),
            ))
        }
    }
    store.put(
        RUN,
        name,
        JsonValue::Object(json_object(vec![
            (
                String::from("steps"),
                JsonValue::Array(steps.iter().map(|step| string(step)).collect()),
            ),
            (
                String::from("done"),
                JsonValue::Array(done.iter().map(|step| string(step)).collect()),
            ),
        ])),
    )
}

/// The step a run continues at, or None when every step is done.
pub fn next_step(store: &dyn Store, name: &str) -> Option<String> {
    let record = store.get(RUN, name)?;
    next_of(&list(record, "steps"), &list(record, "done"))
}

/// Whether a run has finished every step. An unknown run is not complete.
pub fn is_complete(store: &dyn Store, name: &str) -> bool {
    next_step(store, name).is_none() && store.get(RUN, name).is_some()
}

/// How many steps are done out of how many, for a short line.
pub fn progress(store: &dyn Store, name: &str) -> Option<(usize, usize)> {
    let record = store.get(RUN, name)?;
    Some((list(record, "done").len(), list(record, "steps").len()))
}

fn stored<'a>(store: &'a dyn Store, name: &str) -> Result<&'a JsonValue> {
    store.get(RUN, name).ok_or_else(|| {
        Error::new(
            "orchestrator.not-found",
            format!("no run {name}; start it first"),
        )
    })
}

fn next_of(steps: &[String], done: &[String]) -> Option<String> {
    steps
        .iter()
        .find(|step| !done.contains(step))
        .map(|step| step.clone())
}

fn list(record: &JsonValue, name: &str) -> Vec<String> {
    record
        .as_object()
        .and_then(|o| o.get(name))
        .and_then(|v| v.as_array())
        .map(|items| {
            items
                .iter()
                .filter_map(|item| item.as_str().map(|text| text.to_string()))
                .collect()
        })
        .unwrap_or_default()
}

fn string(value: &str) -> JsonValue {
    JsonValue::String(value.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::FileStore;

    fn temp_store() -> FileStore {
        FileStore::open(crate::store::temp_root("run")).unwrap()
    }

    #[test]
    fn steps_finish_in_order_and_then_the_run_is_complete() {
        let mut store = temp_store();
        start(&mut store, "install", &["build", "test", "record"]).unwrap();
        assert_eq!(next_step(&store, "install"), Some(String::from("build")));
        assert!(!is_complete(&store, "install"));
        finish(&mut store, "install", "build").unwrap();
        let out_of_order = finish(&mut store, "install", "record");
        assert_eq!(out_of_order.unwrap_err().code, "orchestrator.out-of-order");
        finish(&mut store, "install", "test").unwrap();
        finish(&mut store, "install", "record").unwrap();
        assert!(is_complete(&store, "install"));
        assert_eq!(progress(&store, "install"), Some((3, 3)));
    }
}
