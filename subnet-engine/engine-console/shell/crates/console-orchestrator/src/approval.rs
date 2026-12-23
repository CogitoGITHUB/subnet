//! The approval queue: an action an agent wants to take waits until a person
//! says yes or no.
//!
//! Why: with several agents acting at once, the dangerous actions are the ones
//! that must stop and ask, and an answer must survive a restart - adk-rust
//! holds approvals across runs for the same reason. The request and the
//! decision are separate records, so the history is never rewritten.
//! This is N3 of plan.run.
//! Called by: cli.rs, and the supervisor later.

use runfile::data::json::{json_object, JsonValue};

use crate::error::{Error, Result};
use crate::store::Store;

/// The record kind of one approval request.
pub const APPROVAL: &str = "approval";

/// The record kind of one decision about a request.
pub const DECISION: &str = "decision";

/// Asks for one action and gives back its key; nothing runs until it is decided.
pub fn request(store: &mut dyn Store, agent: &str, action: &str, reason: &str) -> Result<String> {
    let key = (store.all(APPROVAL).len() + 1).to_string();
    store.put(
        APPROVAL,
        &key,
        JsonValue::Object(json_object(vec![
            (String::from("agent"), string(agent)),
            (String::from("action"), string(action)),
            (String::from("reason"), string(reason)),
        ])),
    )?;
    Ok(key)
}

/// Answers one request: allowed or not, and by whom.
///
/// A request is decided once; deciding it again is refused, so an old "no"
/// cannot be turned into a "yes" without a new request.
pub fn decide(store: &mut dyn Store, key: &str, allow: bool, by: &str) -> Result<()> {
    match state(&*store, key) {
        None => {
            return Err(Error::new(
                "orchestrator.not-found",
                format!("no approval {key}"),
            ))
        }
        Some("pending") => {}
        Some(_) => {
            return Err(Error::new(
                "orchestrator.already-decided",
                format!("approval {key} was already decided"),
            ))
        }
    }
    store.put(
        DECISION,
        key,
        JsonValue::Object(json_object(vec![
            (
                String::from("state"),
                string(if allow { "allowed" } else { "denied" }),
            ),
            (String::from("by"), string(by)),
        ])),
    )
}

/// What one request says now: pending, allowed or denied; None if unknown.
pub fn state<'a>(store: &'a dyn Store, key: &str) -> Option<&'a str> {
    store.get(APPROVAL, key)?;
    Some(match store.get(DECISION, key).and_then(|d| field(d, "state")) {
        Some(state) => state,
        None => "pending",
    })
}

/// The requests nobody has answered yet, oldest first.
pub fn pending(store: &dyn Store) -> Vec<String> {
    keys(store)
        .into_iter()
        .filter(|key| state(store, key) == Some("pending"))
        .collect()
}

/// Whether one request was allowed.
pub fn is_allowed(store: &dyn Store, key: &str) -> bool {
    state(store, key) == Some("allowed")
}

/// Every request key, in the order they were made.
fn keys(store: &dyn Store) -> Vec<String> {
    let mut out: Vec<String> = store
        .all(APPROVAL)
        .into_iter()
        .map(|(key, _)| key.to_string())
        .collect();
    out.sort_by_key(|key| key.parse::<usize>().unwrap_or(0));
    out
}

fn field<'a>(value: &'a JsonValue, name: &str) -> Option<&'a str> {
    value
        .as_object()
        .and_then(|o| o.get(name))
        .and_then(|v| v.as_str())
}

fn string(value: &str) -> JsonValue {
    JsonValue::String(value.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::FileStore;

    fn temp_store() -> FileStore {
        FileStore::open(crate::store::temp_root("approval")).unwrap()
    }

    #[test]
    fn a_request_waits_until_it_is_answered_once() {
        let mut store = temp_store();
        let key = request(&mut store, "w1", "rm -rf build", "stale output").unwrap();
        assert_eq!(pending(&store), vec![key.clone()]);
        assert_eq!(state(&store, &key), Some("pending"));
        decide(&mut store, &key, true, "person").unwrap();
        assert!(is_allowed(&store, &key));
        assert!(pending(&store).is_empty());
        let again = decide(&mut store, &key, false, "person");
        assert_eq!(again.unwrap_err().code, "orchestrator.already-decided");
    }

    #[test]
    fn an_unknown_request_is_not_found() {
        let mut store = temp_store();
        let error = decide(&mut store, "9", true, "person").unwrap_err();
        assert_eq!(error.code, "orchestrator.not-found");
    }
}
