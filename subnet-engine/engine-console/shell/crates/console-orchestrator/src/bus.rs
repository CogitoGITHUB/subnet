//! The bus: agents register under a handle, send each other messages, and
//! read their own inbox.
//!
//! Why: several agents on one phone need one place to find each other and one
//! queue per agent, instead of each harness inventing its own. This is N1 of
//! plan.run, taken from hcom. Spawning and killing a process comes with the
//! sessions milestone, because that is where a process gets its place.
//! Called by: cli.rs.

use runfile::data::json::{json_object, JsonNumber, JsonValue};

use crate::error::{Error, Result};
use crate::store::Store;

/// The record kind of a registered agent.
pub const AGENT: &str = "agent";
/// The record kind of one message.
pub const MESSAGE: &str = "message";

/// An agent on the bus.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Member {
    pub handle: String,
    pub kind: String,
    pub session: String,
}

impl Member {
    /// This member as JSON, fields in a fixed order.
    pub fn json(&self) -> JsonValue {
        JsonValue::Object(json_object(vec![
            (String::from("kind"), string(&self.kind)),
            (String::from("handle"), string(&self.handle)),
            (String::from("session"), string(&self.session)),
        ]))
    }
}

/// Registers an agent, replacing the record of one with the same handle.
pub fn register(store: &mut dyn Store, member: &Member) -> Result<()> {
    store.put(AGENT, &member.handle, member.json())
}

/// Every registered agent, by handle, in handle order.
pub fn members(store: &dyn Store) -> Vec<(String, JsonValue)> {
    store
        .all(AGENT)
        .into_iter()
        .map(|(handle, value)| (handle.to_string(), value.clone()))
        .collect()
}

/// Sends one message from an agent to another and gives back its key.
pub fn send(store: &mut dyn Store, from: &str, to: &str, text: &str) -> Result<String> {
    if !store.all(AGENT).iter().any(|(handle, _)| *handle == to) {
        return Err(Error::new(
            "orchestrator.unknown-agent",
            format!("no agent named {to}; register it first"),
        ));
    }
    let at = store.all(MESSAGE).len() + 1;
    let key = format!("{from}:{at}");
    let value = JsonValue::Object(json_object(vec![
        (String::from("from"), string(from)),
        (String::from("to"), string(to)),
        (String::from("text"), string(text)),
        (
            String::from("at"),
            JsonValue::Number(JsonNumber::Integer(at as i128)),
        ),
    ]));
    store.put(MESSAGE, &key, value)?;
    Ok(key)
}

/// The messages sent to one agent, oldest first.
pub fn inbox(store: &dyn Store, handle: &str) -> Vec<(String, JsonValue)> {
    let mut out: Vec<(String, JsonValue)> = store
        .all(MESSAGE)
        .into_iter()
        .filter(|(_, message)| field(message, "to") == Some(handle))
        .map(|(key, message)| (key.to_string(), message.clone()))
        .collect();
    out.sort_by_key(|(_, message)| match message.as_object().and_then(|o| o.get("at")) {
        Some(JsonValue::Number(JsonNumber::Integer(at))) => *at,
        _ => 0,
    });
    out
}

fn field<'a>(value: &'a JsonValue, name: &str) -> Option<&'a str> {
    value.as_object().and_then(|o| o.get(name)).and_then(|v| v.as_str())
}

fn string(value: &str) -> JsonValue {
    JsonValue::String(value.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::FileStore;

    fn temp_store() -> FileStore {
        FileStore::open(crate::store::temp_root("bus")).unwrap()
    }

    #[test]
    fn a_message_reaches_only_its_agent_in_order() {
        let mut store = temp_store();
        for handle in ["w1", "w2"] {
            register(
                &mut store,
                &Member {
                    handle: String::from(handle),
                    kind: String::from("worker"),
                    session: String::from("main"),
                },
            )
            .unwrap();
        }
        send(&mut store, "w1", "w2", "first").unwrap();
        send(&mut store, "w1", "w2", "second").unwrap();
        let messages = inbox(&store, "w2");
        assert_eq!(messages.len(), 2);
        let texts: Vec<&str> = messages
            .iter()
            .map(|(_, message)| field(message, "text").unwrap())
            .collect();
        assert_eq!(texts, ["first", "second"]);
        assert!(inbox(&store, "w1").is_empty());
    }

    #[test]
    fn sending_to_a_stranger_is_named() {
        let mut store = temp_store();
        let error = send(&mut store, "w1", "nobody", "hello").unwrap_err();
        assert_eq!(error.code, "orchestrator.unknown-agent");
    }
}
