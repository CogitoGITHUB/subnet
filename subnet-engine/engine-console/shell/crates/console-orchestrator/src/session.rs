//! Sessions: named places an agent runs in, kept as records.
//!
//! Why: an agent is a handle plus the place it runs, and that place outlives
//! one message - hcom spawns, forks and kills agents inside terminals, and a
//! restart must not lose the map. The records come first; starting the real
//! terminal comes when the supervisor does. This is N4 of plan.run.
//! Called by: bus.rs, cli.rs.

use runfile::data::json::{json_object, JsonValue};

use crate::error::Result;
use crate::store::Store;

/// The record kind of one session.
pub const SESSION: &str = "session";

/// Opens a named session in a folder; opening one that is open is harmless.
pub fn open(store: &mut dyn Store, name: &str, folder: &str) -> Result<()> {
    store.put(
        SESSION,
        name,
        JsonValue::Object(json_object(vec![
            (String::from("name"), string(name)),
            (String::from("folder"), string(folder)),
        ])),
    )
}

/// The folder of one session, or None when it was never opened.
pub fn folder<'a>(store: &'a dyn Store, name: &str) -> Option<&'a str> {
    store.get(SESSION, name).and_then(|s| field(s, "folder"))
}

/// Every open session, sorted by name.
pub fn names(store: &dyn Store) -> Vec<String> {
    let mut out: Vec<String> = store
        .all(SESSION)
        .into_iter()
        .map(|(name, _)| name.to_string())
        .collect();
    out.sort();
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
        FileStore::open(crate::store::temp_root("session")).unwrap()
    }

    #[test]
    fn sessions_are_named_and_listed() {
        let mut store = temp_store();
        open(&mut store, "main", "/root/subnet").unwrap();
        open(&mut store, "web", "/root/.config").unwrap();
        assert_eq!(names(&store), ["main", "web"]);
        assert_eq!(folder(&store, "main"), Some("/root/subnet"));
        assert_eq!(folder(&store, "none"), None);
    }
}
