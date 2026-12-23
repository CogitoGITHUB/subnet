//! JSON-RPC 2.0 envelopes over newline-delimited stdio.
//!
//! ACP is JSON-RPC 2.0, one JSON object per line in each direction. This
//! module is the one place that knows the envelope shape: requests and
//! notifications go out, responses, requests and notifications come in.
//! Payloads stay [`serde_json::Value`] here; [`crate::acp`] gives them meaning.

use serde_json::{Value, json};

/// The id of a request this client sent.
///
/// ACP agents use integer ids. A peer that answers with a string id is not
/// understood, and its answer is dropped rather than guessed at.
pub type RequestId = u64;

/// A JSON-RPC error object.
#[derive(Debug, Clone, PartialEq)]
pub struct RpcError {
    /// The numeric error code (`-32601` is method-not-found).
    pub code: i64,
    /// The short message.
    pub message: String,
    /// Optional structured detail an agent may attach.
    pub data: Option<Value>,
}

impl RpcError {
    /// Build an error from its code and message.
    pub fn new(code: i64, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
            data: None,
        }
    }

    /// The error for a method this client does not implement.
    pub fn method_not_found(method: &str) -> Self {
        Self::new(-32601, format!("{method} is not supported by this client"))
    }

    /// Read an error object out of a response.
    pub fn from_json(value: &Value) -> Self {
        Self {
            code: value.get("code").and_then(Value::as_i64).unwrap_or(-32603),
            message: value
                .get("message")
                .and_then(Value::as_str)
                .unwrap_or("unknown error")
                .to_string(),
            data: value.get("data").cloned(),
        }
    }
}

/// One message read from the agent.
#[derive(Debug, Clone)]
pub enum Inbound {
    /// The answer to a request this client sent.
    Response {
        id: RequestId,
        result: Result<Value, RpcError>,
    },
    /// A request from the agent that the client must answer.
    Request {
        id: RequestId,
        method: String,
        params: Value,
    },
    /// A notification: no answer is expected.
    Notification { method: String, params: Value },
}

/// Read one line as a JSON-RPC message, or `None` when it is not one.
pub fn parse_line(line: &str) -> Option<Inbound> {
    let value: Value = serde_json::from_str(line).ok()?;
    parse_value(&value)
}

/// Read one JSON value as a JSON-RPC message.
pub fn parse_value(value: &Value) -> Option<Inbound> {
    let object = value.as_object()?;
    let method = object.get("method").and_then(Value::as_str);
    let id = object.get("id").and_then(Value::as_u64);

    match (method, id) {
        (Some(method), Some(id)) => Some(Inbound::Request {
            id,
            method: method.to_string(),
            params: object.get("params").cloned().unwrap_or(Value::Null),
        }),
        (Some(method), None) => Some(Inbound::Notification {
            method: method.to_string(),
            params: object.get("params").cloned().unwrap_or(Value::Null),
        }),
        (None, Some(id)) => {
            let result = match object.get("error") {
                Some(error) => Err(RpcError::from_json(error)),
                None => Ok(object.get("result").cloned().unwrap_or(Value::Null)),
            };
            Some(Inbound::Response { id, result })
        }
        (None, None) => None,
    }
}

/// Build a request line (without the newline).
pub fn request(id: RequestId, method: &str, params: Value) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params })
}

/// Build a notification line (without the newline).
pub fn notification(method: &str, params: Value) -> Value {
    json!({ "jsonrpc": "2.0", "method": method, "params": params })
}

/// Build a successful response.
pub fn response_ok(id: RequestId, result: Value) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "result": result })
}

/// Build an error response.
pub fn response_error(id: RequestId, error: &RpcError) -> Value {
    let mut body = json!({
        "jsonrpc": "2.0",
        "id": id,
        "error": { "code": error.code, "message": error.message },
    });
    if let Some(data) = &error.data {
        body["error"]["data"] = data.clone();
    }
    body
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_response_with_a_result_is_read() {
        let line = r#"{"jsonrpc":"2.0","id":4,"result":{"sessionId":"s1"}}"#;
        match parse_line(line) {
            Some(Inbound::Response { id, result }) => {
                assert_eq!(id, 4);
                assert_eq!(result.ok().and_then(|v| v["sessionId"].as_str().map(str::to_string)), Some("s1".to_string()));
            }
            other => panic!("expected a response, got {other:?}"),
        }
    }

    #[test]
    fn a_response_with_an_error_is_read() {
        let line = r#"{"jsonrpc":"2.0","id":2,"error":{"code":-32603,"message":"Internal service failure"}}"#;
        match parse_line(line) {
            Some(Inbound::Response { id, result }) => {
                assert_eq!(id, 2);
                let error = result.expect_err("an error response must not be ok");
                assert_eq!(error.code, -32603);
            }
            other => panic!("expected a response, got {other:?}"),
        }
    }

    #[test]
    fn an_agent_request_keeps_its_id_and_method() {
        let line = r#"{"jsonrpc":"2.0","id":7,"method":"fs/read_text_file","params":{"path":"a.txt"}}"#;
        match parse_line(line) {
            Some(Inbound::Request { id, method, params }) => {
                assert_eq!(id, 7);
                assert_eq!(method, "fs/read_text_file");
                assert_eq!(params["path"], "a.txt");
            }
            other => panic!("expected a request, got {other:?}"),
        }
    }

    #[test]
    fn a_notification_has_no_id() {
        let line = r#"{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"s1"}}"#;
        match parse_line(line) {
            Some(Inbound::Notification { method, params }) => {
                assert_eq!(method, "session/update");
                assert_eq!(params["sessionId"], "s1");
            }
            other => panic!("expected a notification, got {other:?}"),
        }
    }

    #[test]
    fn an_envelope_built_here_reads_back() {
        let sent = request(9, "initialize", json!({"protocolVersion": 1}));
        match parse_value(&sent) {
            Some(Inbound::Request { id, method, params }) => {
                assert_eq!(id, 9);
                assert_eq!(method, "initialize");
                assert_eq!(params["protocolVersion"], 1);
            }
            other => panic!("expected a request, got {other:?}"),
        }
    }

    #[test]
    fn junk_is_not_a_message() {
        assert!(parse_line("not json").is_none());
        assert!(parse_line(r#"{"hello":"world"}"#).is_none());
    }
}
