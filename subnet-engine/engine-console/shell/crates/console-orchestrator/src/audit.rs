//! The audit log: one entry per action worth remembering, in a chain.
//!
//! Why: when several agents act, someone must be able to read afterwards what
//! happened and check that nothing was removed from the middle. Each entry
//! names the entry before it, so a gap is visible - adk-rust signs its audit
//! log for the same reason; this chain is the part that needs no keys yet.
//! This is N3 of plan.run.
//! Called by: cli.rs, and the supervisor later.

use runfile::data::json::{json_object, JsonValue};

use crate::error::Result;
use crate::store::Store;

/// The record kind of one audit entry.
pub const AUDIT: &str = "audit";

/// Adds one entry to the end of the log and gives back its key.
pub fn append(store: &mut dyn Store, kind: &str, agent: &str, detail: &str) -> Result<String> {
    let all = entries(store);
    let prev = all.last().map(|(key, _)| key.clone());
    let key = (all.len() + 1).to_string();
    store.put(
        AUDIT,
        &key,
        JsonValue::Object(json_object(vec![
            (String::from("kind"), string(kind)),
            (String::from("agent"), string(agent)),
            (String::from("detail"), string(detail)),
            (
                String::from("prev"),
                match &prev {
                    Some(prev) => string(prev),
                    None => JsonValue::Null,
                },
            ),
        ])),
    )?;
    Ok(key)
}

/// Every entry, oldest first.
pub fn entries(store: &dyn Store) -> Vec<(String, JsonValue)> {
    let mut out: Vec<(String, JsonValue)> = store
        .all(AUDIT)
        .into_iter()
        .map(|(key, value)| (key.to_string(), value.clone()))
        .collect();
    out.sort_by_key(|(key, _)| key.parse::<usize>().unwrap_or(0));
    out
}

/// Whether the chain has no gap: each entry names the one before it, and the
/// first names none. A removed or reordered entry breaks it.
pub fn intact(store: &dyn Store) -> bool {
    let all = entries(store);
    all.iter().enumerate().all(|(at, (_, entry))| {
        let prev = field(entry, "prev");
        if at == 0 {
            prev.is_none()
        } else {
            prev == Some(all[at - 1].0.as_str())
        }
    })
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
        FileStore::open(crate::store::temp_root("audit")).unwrap()
    }

    #[test]
    fn entries_chain_and_read_intact() {
        let mut store = temp_store();
        assert!(intact(&store));
        append(&mut store, "approval", "w1", "asked to remove build").unwrap();
        append(&mut store, "decision", "person", "allowed 1").unwrap();
        let all = entries(&store);
        assert_eq!(all.len(), 2);
        assert_eq!(field(&all[1].1, "prev"), Some(all[0].0.as_str()));
        assert!(intact(&store));
    }
}
