//! The four elements the orchestrator moves around: an agent, a task, a
//! session and the state of one element.
//!
//! Why: these are runfile's own elements - its orchestration modules read
//! exactly these names - so this package speaks that shape instead of
//! inventing a second one. Each one writes JSON with a fixed key order.
//! Called by: cli.rs, store.rs, policy.rs.

use runfile::data::json::{json_object, JsonValue};

/// An agent: one program that can do work, with a handle and a kind.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Agent {
    pub name: String,
    pub handle: Option<String>,
    pub kind: Option<String>,
    pub session: Option<String>,
}

/// A task: one unit of work, ordered after the tasks it depends on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Task {
    pub name: String,
    pub agent: Option<String>,
    pub depends_on: Vec<String>,
}

/// A session: a named terminal place with a layout and a starting folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Session {
    pub name: String,
    pub layout: Option<String>,
    pub folder: Option<String>,
    pub stay: bool,
}

/// What the orchestrator last wrote about one element.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct State {
    pub of: String,
    pub element: String,
    pub status: String,
    pub note: Option<String>,
}

impl Agent {
    /// This agent as JSON, `kind` first and the fields in a fixed order.
    pub fn json(&self) -> JsonValue {
        object(
            "agent",
            vec![
                ("name", text(&self.name)),
                ("handle", maybe(&self.handle)),
                ("kind", maybe(&self.kind)),
                ("session", maybe(&self.session)),
            ],
        )
    }
}

impl Task {
    /// This task as JSON, its dependencies as a list of names.
    pub fn json(&self) -> JsonValue {
        object(
            "task",
            vec![
                ("name", text(&self.name)),
                ("agent", maybe(&self.agent)),
                ("depends-on", names(&self.depends_on)),
            ],
        )
    }
}

impl Session {
    /// This session as JSON, with the folder it starts in and whether it stays.
    pub fn json(&self) -> JsonValue {
        object(
            "session",
            vec![
                ("name", text(&self.name)),
                ("layout", maybe(&self.layout)),
                ("folder", maybe(&self.folder)),
                ("stay", JsonValue::Bool(self.stay)),
            ],
        )
    }
}

impl State {
    /// This state as JSON: which element it is about, and where it stands.
    pub fn json(&self) -> JsonValue {
        object(
            "state",
            vec![
                ("of", text(&self.of)),
                ("element", text(&self.element)),
                ("status", text(&self.status)),
                ("note", maybe(&self.note)),
            ],
        )
    }
}

fn text(value: &str) -> JsonValue {
    JsonValue::String(value.to_string())
}

fn maybe(value: &Option<String>) -> JsonValue {
    match value {
        Some(value) => text(value),
        None => JsonValue::Null,
    }
}

fn names(values: &[String]) -> JsonValue {
    JsonValue::Array(values.iter().map(|value| text(value)).collect())
}

/// One element as a JSON object: the kind, then the fields in the order given.
fn object(kind: &str, fields: Vec<(&str, JsonValue)>) -> JsonValue {
    let mut entries: Vec<(String, JsonValue)> = vec![(String::from("kind"), text(kind))];
    for (name, value) in fields {
        entries.push((name.to_string(), value));
    }
    JsonValue::Object(json_object(entries))
}

#[cfg(test)]
mod tests {
    use super::*;
    use runfile::data::json::json_to_text;

    #[test]
    fn an_agent_writes_kind_first_then_a_fixed_order() {
        let agent = Agent {
            name: String::from("worker"),
            handle: Some(String::from("w1")),
            kind: None,
            session: Some(String::from("main")),
        };
        let written = json_to_text(&agent.json());
        let kind = written.find("\"kind\"").unwrap();
        let name = written.find("\"name\"").unwrap();
        let session = written.find("\"session\"").unwrap();
        assert!(kind < name && name < session);
        assert!(written.contains("\"kind\": null"));
    }
}
