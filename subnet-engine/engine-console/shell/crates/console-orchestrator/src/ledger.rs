//! The ledger: an append-only record of what happened to each message.
//!
//! Why: a group of agents needs one history that survives a restart, and it
//! must never lose a fact by editing an earlier one. So every fact is a new
//! record: a message was sent, was delivered, was read, was replied to.
//! Delivery, reading and replying stay separate, because an agent that was
//! handed a message has not read it yet. This is N2 of plan.run, taken from
//! cccc.
//! Called by: cli.rs, and the supervisor later.

use runfile::data::json::{json_object, JsonNumber, JsonValue};

use crate::bus;
use crate::error::Result;
use crate::store::Store;

/// The record kind of one ledger event.
pub const EVENT: &str = "event";

/// What one ledger event says happened.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EventKind {
    Sent,
    Delivered,
    Read,
    Replied,
}

impl EventKind {
    /// The word written in the record.
    pub fn name(self) -> &'static str {
        match self {
            EventKind::Sent => "sent",
            EventKind::Delivered => "delivered",
            EventKind::Read => "read",
            EventKind::Replied => "replied",
        }
    }
}

/// One fact to record: what happened, to which message, and by whom.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Event {
    pub kind: EventKind,
    pub message: String,
    pub by: String,
    pub text: Option<String>,
}

impl Event {
    /// This event as JSON, fields in a fixed order.
    pub fn json(&self, at: usize) -> JsonValue {
        JsonValue::Object(json_object(vec![
            (String::from("kind"), string(self.kind.name())),
            (
                String::from("at"),
                JsonValue::Number(JsonNumber::Integer(at as i128)),
            ),
            (String::from("message"), string(&self.message)),
            (String::from("by"), string(&self.by)),
            (
                String::from("text"),
                match &self.text {
                    Some(text) => string(text),
                    None => JsonValue::Null,
                },
            ),
        ]))
    }
}

/// Adds one event at the end of the ledger and gives back its key.
///
/// Nothing is ever overwritten: the key is the next number, so two events
/// never share one and the order is the order they were recorded in.
pub fn append(store: &mut dyn Store, event: &Event) -> Result<String> {
    let at = store.all(EVENT).len() + 1;
    let key = at.to_string();
    store.put(EVENT, &key, event.json(at))?;
    Ok(key)
}

/// Every event, oldest first.
pub fn events(store: &dyn Store) -> Vec<(String, JsonValue)> {
    let mut out: Vec<(String, JsonValue)> = store
        .all(EVENT)
        .into_iter()
        .map(|(key, value)| (key.to_string(), value.clone()))
        .collect();
    out.sort_by_key(|(key, _)| key.parse::<usize>().unwrap_or(0));
    out
}

/// Whether one fact about one message was recorded.
pub fn happened(store: &dyn Store, kind: EventKind, message: &str) -> bool {
    store.all(EVENT).iter().any(|(_, event)| {
        field(event, "kind") == Some(kind.name()) && field(event, "message") == Some(message)
    })
}

/// Records that an agent was handed a message.
pub fn delivered(store: &mut dyn Store, message: &str, by: &str) -> Result<String> {
    append(
        store,
        &Event {
            kind: EventKind::Delivered,
            message: message.to_string(),
            by: by.to_string(),
            text: None,
        },
    )
}

/// Records that an agent read a message.
pub fn read(store: &mut dyn Store, message: &str, by: &str) -> Result<String> {
    append(
        store,
        &Event {
            kind: EventKind::Read,
            message: message.to_string(),
            by: by.to_string(),
            text: None,
        },
    )
}

/// Records a reply to a message; the text is the reply itself.
pub fn reply(store: &mut dyn Store, message: &str, by: &str, text: &str) -> Result<String> {
    append(
        store,
        &Event {
            kind: EventKind::Replied,
            message: message.to_string(),
            by: by.to_string(),
            text: Some(text.to_string()),
        },
    )
}

/// The waiting-for-you queue: messages sent to one agent that nobody has read
/// yet, oldest first. This is what the inbox shows as still waiting.
pub fn waiting(store: &dyn Store, handle: &str) -> Vec<String> {
    bus::inbox(store, handle)
        .into_iter()
        .filter(|(key, _)| !happened(store, EventKind::Read, key))
        .map(|(key, _)| key)
        .collect()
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
    use crate::bus::Member;
    use crate::store::FileStore;

    fn temp_store() -> FileStore {
        FileStore::open(crate::store::temp_root("ledger")).unwrap()
    }

    #[test]
    fn facts_append_in_order_and_never_replace() {
        let mut store = temp_store();
        bus::register(
            &mut store,
            &Member {
                handle: String::from("w2"),
                kind: String::from("worker"),
                session: String::from("main"),
            },
        )
        .unwrap();
        let key = bus::send(&mut store, "w1", "w2", "hello").unwrap();
        delivered(&mut store, &key, "w2").unwrap();
        read(&mut store, &key, "w2").unwrap();
        reply(&mut store, &key, "w2", "hi back").unwrap();
        let all = events(&store);
        let kinds: Vec<&str> = all
            .iter()
            .map(|(_, event)| field(event, "kind").unwrap())
            .collect();
        assert_eq!(kinds, ["delivered", "read", "replied"]);
        assert!(happened(&store, EventKind::Read, &key));
    }

    #[test]
    fn the_waiting_queue_drains_when_read() {
        let mut store = temp_store();
        bus::register(
            &mut store,
            &Member {
                handle: String::from("w2"),
                kind: String::from("worker"),
                session: String::from("main"),
            },
        )
        .unwrap();
        let key = bus::send(&mut store, "w1", "w2", "hello").unwrap();
        assert_eq!(waiting(&store, "w2"), vec![key.clone()]);
        read(&mut store, &key, "w2").unwrap();
        assert!(waiting(&store, "w2").is_empty());
    }
}
