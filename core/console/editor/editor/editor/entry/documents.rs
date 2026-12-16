//! One job: the envelope a command answers with.
//!
//! A document keeps what kind of answer it is, whether it worked, the data it
//! carries, the refusal that says why not, and the events it made. The JSON
//! line is that document as one object: program, version, kind, ok, data,
//! refusal and events, with an absent part written as the empty list, exactly
//! as the Racket side's (or ... '()) did.
//!
//! The Racket side keeps the same record in entry/documents.rkt: every caller
//! matches on the struct and its accessors there, so the struct stays; this
//! side keeps the record the hot path writes on the wire.

use serde_json::{json, Map, Value};

/// The exit code of a command that answered.
pub const EXIT_OK: i32 = 0;

/// The exit code of a command that refused the request.
pub const EXIT_REFUSAL: i32 = 2;

/// The exit code of a command that could not run.
pub const EXIT_CANNOT_RUN: i32 = 3;

/// The name every envelope gives as the program that answered.
pub const PROGRAM_NAME: &str = "editor";

/// The version of the envelope, so a reader can tell the shapes apart.
pub const ENVELOPE_VERSION: &str = "1";

/// A refusal names the rule that refused and says what happened.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Refusal {
    pub rule: String,
    pub message: String,
}

impl Refusal {
    /// A whole refusal at once, each part as text.
    pub fn new(rule: impl Into<String>, message: impl Into<String>) -> Self {
        Refusal {
            rule: rule.into(),
            message: message.into(),
        }
    }

    /// The refusal as the object the envelope carries.
    pub fn json(&self) -> Value {
        json!({ "rule": &self.rule, "message": &self.message })
    }
}

/// One answer a command gives: its kind, whether it worked, what it found,
/// the refusal if it did not, and the events it made.
#[derive(Debug, Clone, PartialEq)]
pub struct Document {
    pub kind: String,
    pub ok: bool,
    pub data: Option<Value>,
    pub refusal: Option<Refusal>,
    pub events: Vec<Value>,
}

impl Document {
    /// A whole document at once: an absent data, refusal or event list is
    /// none, and the envelope writes it as the empty list.
    pub fn new(
        kind: impl Into<String>,
        ok: bool,
        data: Option<Value>,
        refusal: Option<Refusal>,
        events: Vec<Value>,
    ) -> Self {
        Document {
            kind: kind.into(),
            ok,
            data,
            refusal,
            events,
        }
    }

    /// A document that was refused: not ok, no data, the refusal naming the
    /// rule and saying what happened.
    pub fn refused(
        kind: impl Into<String>,
        rule: impl Into<String>,
        message: impl Into<String>,
    ) -> Self {
        Document {
            kind: kind.into(),
            ok: false,
            data: None,
            refusal: Some(Refusal::new(rule, message)),
            events: Vec::new(),
        }
    }

    pub fn kind(&self) -> &str {
        &self.kind
    }

    pub fn ok(&self) -> bool {
        self.ok
    }

    pub fn data(&self) -> Option<&Value> {
        self.data.as_ref()
    }

    pub fn refusal(&self) -> Option<&Refusal> {
        self.refusal.as_ref()
    }

    pub fn events(&self) -> &[Value] {
        &self.events
    }

    /// The document as the object the line carries: the program and envelope
    /// version, then the document's own parts, an absent one as the empty
    /// list.
    pub fn json(&self) -> Value {
        let mut envelope = Map::new();
        envelope.insert("program".to_string(), json!(PROGRAM_NAME));
        envelope.insert("version".to_string(), json!(ENVELOPE_VERSION));
        envelope.insert("kind".to_string(), json!(&self.kind));
        envelope.insert("ok".to_string(), json!(self.ok));
        envelope.insert(
            "data".to_string(),
            self.data.clone().unwrap_or_else(|| json!([])),
        );
        envelope.insert(
            "refusal".to_string(),
            match &self.refusal {
                Some(refusal) => refusal.json(),
                None => json!([]),
            },
        );
        envelope.insert("events".to_string(), json!(&self.events));
        Value::Object(envelope)
    }

    /// The document as one JSON line, without a newline at its end.
    pub fn line(&self) -> String {
        self.json().to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_constants_are_the_envelope() {
        assert_eq!(EXIT_OK, 0);
        assert_eq!(EXIT_REFUSAL, 2);
        assert_eq!(EXIT_CANNOT_RUN, 3);
        assert_eq!(PROGRAM_NAME, "editor");
        assert_eq!(ENVELOPE_VERSION, "1");
    }

    #[test]
    fn a_refusal_names_the_rule_and_has_no_data() {
        let doc = Document::refused("tool", "gate", "it needs the token");
        assert_eq!(doc.kind(), "tool");
        assert!(!doc.ok());
        assert_eq!(doc.data(), None);
        assert_eq!(
            doc.refusal(),
            Some(&Refusal {
                rule: "gate".to_string(),
                message: "it needs the token".to_string(),
            })
        );
        assert!(doc.events().is_empty());
    }

    #[test]
    fn the_json_carries_every_part() {
        let doc = Document::new(
            "tool",
            true,
            Some(json!({"text": "hi"})),
            None,
            vec![json!({"name": "wrote"})],
        );
        let envelope = doc.json();
        assert_eq!(envelope["program"], json!("editor"));
        assert_eq!(envelope["version"], json!("1"));
        assert_eq!(envelope["kind"], json!("tool"));
        assert_eq!(envelope["ok"], json!(true));
        assert_eq!(envelope["data"], json!({"text": "hi"}));
        assert_eq!(envelope["refusal"], json!([]));
        assert_eq!(envelope["events"], json!([{"name": "wrote"}]));
    }

    #[test]
    fn an_absent_part_is_the_empty_list() {
        let doc = Document::new("quiet", false, None, None, Vec::new());
        let envelope = doc.json();
        assert_eq!(envelope["ok"], json!(false));
        assert_eq!(envelope["data"], json!([]));
        assert_eq!(envelope["refusal"], json!([]));
        assert_eq!(envelope["events"], json!([]));
    }

    #[test]
    fn a_refusal_writes_its_rule_and_message() {
        let envelope = Document::refused("tool", "declaration", "they disagree").json();
        assert_eq!(envelope["ok"], json!(false));
        assert_eq!(envelope["refusal"]["rule"], json!("declaration"));
        assert_eq!(envelope["refusal"]["message"], json!("they disagree"));
    }

    #[test]
    fn the_line_is_the_json_without_a_newline() {
        let doc = Document::new("tool", true, Some(json!([1, 2])), None, Vec::new());
        let line = doc.line();
        assert!(!line.contains('\n'));
        let read: Value = serde_json::from_str(&line).expect("the line is JSON");
        assert_eq!(read, doc.json());
    }
}
