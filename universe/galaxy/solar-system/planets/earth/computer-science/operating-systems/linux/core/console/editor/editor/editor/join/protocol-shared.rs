//! One job: one line of the wire between the meaning side and the hot path.
//!
//! A request is an object with an `op` and its `args`; a response is an
//! object with `ok` and its `data`. The Racket side keeps the structs callers
//! match on and the ports they read and write; this side owns the text that
//! goes on the wire.
//!
//! `read-response` keeps Racket's leniency: `ok` is true only for the JSON
//! boolean `true`, and a missing `data` is `false`. `read-request` refuses a
//! line that is not an object with an `op`, and defaults `args` to `{}`.

use serde_json::{Map, Value};

/// A request: the operation asked for and its arguments.
#[derive(Debug, Clone, PartialEq)]
pub struct Request {
    pub op: Value,
    pub args: Value,
}

/// A response: whether the operation answered, and what it said.
#[derive(Debug, Clone, PartialEq)]
pub struct Response {
    pub ok: bool,
    pub data: Value,
}

fn empty_object() -> Value {
    Value::Object(Map::new())
}

/// write-message: the text of one message, with no line ending.
pub fn write_message(value: &Value) -> String {
    value.to_string()
}

/// write-request: the line that asks `op` with `args`.
pub fn write_request(op: &str, args: &Value) -> String {
    let mut message = Map::new();
    message.insert("op".to_string(), Value::String(op.to_string()));
    message.insert("args".to_string(), args.clone());
    write_message(&Value::Object(message))
}

/// read-request: the request in a line, or why the line is not one.
pub fn read_request(line: &str) -> Result<Request, String> {
    let value: Value = serde_json::from_str(line).map_err(|why| why.to_string())?;
    let object = match value {
        Value::Object(object) => object,
        _ => return Err(refused(line)),
    };
    let op = match object.get("op") {
        Some(op) => op.clone(),
        None => return Err(refused(line)),
    };
    let args = object.get("args").cloned().unwrap_or_else(empty_object);
    Ok(Request { op, args })
}

/// write-response: the line that answers with `ok` and `data`.
pub fn write_response(ok: bool, data: &Value) -> String {
    let mut message = Map::new();
    message.insert("ok".to_string(), Value::Bool(ok));
    message.insert("data".to_string(), data.clone());
    write_message(&Value::Object(message))
}

/// read-response: the response in a line, or why the line is not one.
pub fn read_response(line: &str) -> Result<Response, String> {
    let value: Value = serde_json::from_str(line).map_err(|why| why.to_string())?;
    let object = match &value {
        Value::Object(object) => object,
        _ => return Err(format!("a line on the wire is not a response: {}", line)),
    };
    let ok = object.get("ok") == Some(&Value::Bool(true));
    let data = object.get("data").cloned().unwrap_or(Value::Bool(false));
    Ok(Response { ok, data })
}

fn refused(line: &str) -> String {
    format!("a line on the wire is not a request: {}", line)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn parsed(text: &str) -> Value {
        serde_json::from_str(text).expect("the message is JSON")
    }

    #[test]
    fn a_request_is_an_op_and_its_args() {
        assert_eq!(
            parsed(&write_request("ping", &json!({"n": "1"}))),
            json!({"op": "ping", "args": {"n": "1"}})
        );
    }

    #[test]
    fn a_request_reads_back_as_written() {
        let line = write_request("echo", &json!({"text": "a b"}));
        assert_eq!(
            read_request(&line),
            Ok(Request {
                op: json!("echo"),
                args: json!({"text": "a b"}),
            })
        );
    }

    #[test]
    fn a_request_without_args_gets_an_empty_object() {
        assert_eq!(
            read_request(r#"{"op":"ping"}"#),
            Ok(Request {
                op: json!("ping"),
                args: json!({}),
            })
        );
    }

    #[test]
    fn args_that_are_there_are_kept_even_when_null() {
        assert_eq!(
            read_request(r#"{"op":"ping","args":null}"#),
            Ok(Request {
                op: json!("ping"),
                args: json!(null),
            })
        );
    }

    #[test]
    fn an_op_is_kept_as_the_json_it_was() {
        assert_eq!(
            read_request(r#"{"op":7,"args":[]}"#),
            Ok(Request {
                op: json!(7),
                args: json!([]),
            })
        );
    }

    #[test]
    fn a_line_that_is_not_a_request_is_refused() {
        let no_op = read_request(r#"{"args":{}}"#).unwrap_err();
        assert_eq!(no_op, "a line on the wire is not a request: {\"args\":{}}");
        let not_object = read_request("[1, 2]").unwrap_err();
        assert_eq!(not_object, "a line on the wire is not a request: [1, 2]");
        assert!(read_request("not json").is_err());
    }

    #[test]
    fn a_response_is_ok_and_its_data() {
        assert_eq!(
            parsed(&write_response(true, &json!({"pong": true}))),
            json!({"ok": true, "data": {"pong": true}})
        );
        assert_eq!(
            parsed(&write_response(false, &json!(null))),
            json!({"ok": false, "data": null})
        );
    }

    #[test]
    fn a_response_reads_back_as_written() {
        let line = write_response(true, &json!({"text": "x"}));
        assert_eq!(
            read_response(&line),
            Ok(Response {
                ok: true,
                data: json!({"text": "x"}),
            })
        );
    }

    #[test]
    fn ok_is_true_only_for_the_boolean_true() {
        assert_eq!(read_response(r#"{"ok":true}"#).unwrap().ok, true);
        assert_eq!(read_response(r#"{"ok":1}"#).unwrap().ok, false);
        assert_eq!(read_response(r#"{"ok":"true"}"#).unwrap().ok, false);
        assert_eq!(read_response(r#"{"ok":false}"#).unwrap().ok, false);
    }

    #[test]
    fn a_missing_data_is_false() {
        assert_eq!(read_response(r#"{"ok":true}"#).unwrap().data, json!(false));
    }

    #[test]
    fn a_line_that_is_not_a_response_is_refused() {
        assert!(read_response("7").is_err());
        assert!(read_response("not json").is_err());
    }

    #[test]
    fn a_message_keeps_its_escapes() {
        assert_eq!(write_message(&json!("a\"b\\c\n")), r#""a\"b\\c\n""#);
        assert_eq!(
            write_message(&json!({"op": "ping", "args": {}})),
            r#"{"args":{},"op":"ping"}"#
        );
    }

    #[test]
    fn a_message_keeps_its_unicode() {
        let value = json!({"text": "é ☃"});
        assert_eq!(parsed(&write_message(&value)), value);
    }
}
