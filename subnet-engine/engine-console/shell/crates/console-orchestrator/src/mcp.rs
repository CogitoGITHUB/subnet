//! The MCP surface: the orchestrator's tools spoken over standard input and
//! output, so a host such as opencode can call the bus, the approvals, the
//! audit chain and the store without a terminal.
//!
//! Why: one JSON object per line is the whole transport, and every tool is a
//! thin name over the same functions the CLI calls - the protocol lives here
//! and nowhere else. The tools are mirrored from runfile's orchestration
//! tools (orchestration_read, orchestration_state, orchestration_render).
//! This is N9 of plan.run.
//! Called by: cli.rs (`mcp serve`).

use std::io::{BufRead, Write};

use runfile::data::json::{json_object, json_to_text, parse_json, JsonObject, JsonValue};

use crate::error::{Error, Result};
use crate::state_root;
use crate::store::Store;

/// One tool this server offers: its name, what it does, and the JSON schema
/// of its arguments.
pub struct Tool {
    pub name: &'static str,
    pub description: &'static str,
    pub schema: &'static str,
}

/// The tools, in the order a client sees them.
pub const TOOLS: &[Tool] = &[
    Tool {
        name: "orchestrator_send",
        description: "Send one message from an agent to another.",
        schema: "{\"type\":\"object\",\"properties\":{\"from\":{\"type\":\"string\"},\"to\":{\"type\":\"string\"},\"text\":{\"type\":\"string\"}},\"required\":[\"from\",\"to\",\"text\"]}",
    },
    Tool {
        name: "orchestrator_inbox",
        description: "Read the messages waiting for one agent, oldest first.",
        schema: "{\"type\":\"object\",\"properties\":{\"handle\":{\"type\":\"string\"}},\"required\":[\"handle\"]}",
    },
    Tool {
        name: "orchestrator_approval",
        description: "Ask for an approval (request), answer one (allow, deny), read one (state) or list what waits (list).",
        schema: "{\"type\":\"object\",\"properties\":{\"action\":{\"type\":\"string\"},\"agent\":{\"type\":\"string\"},\"wanted\":{\"type\":\"string\"},\"reason\":{\"type\":\"string\"},\"key\":{\"type\":\"string\"},\"by\":{\"type\":\"string\"}}}",
    },
    Tool {
        name: "orchestrator_audit",
        description: "Add one entry to the audit log (add) or check that its chain has no gap (check).",
        schema: "{\"type\":\"object\",\"properties\":{\"action\":{\"type\":\"string\"},\"kind\":{\"type\":\"string\"},\"agent\":{\"type\":\"string\"},\"detail\":{\"type\":\"string\"}}}",
    },
    Tool {
        name: "orchestrator_state",
        description: "Read one record (kind and key) or every record of a kind from the store.",
        schema: "{\"type\":\"object\",\"properties\":{\"kind\":{\"type\":\"string\"},\"key\":{\"type\":\"string\"}},\"required\":[\"kind\"]}",
    },
];

/// Runs the server on standard input and output until the host closes the
/// input. Each request is one line of JSON and each answer is one line back.
pub fn serve() -> Result<()> {
    // The store is opened per call, not held: SurrealKV lets one process hold
    // its folder, and a server holding it all day would stop every command.
    let stdin = std::io::stdin();
    let mut stdout = std::io::stdout();
    for line in stdin.lock().lines() {
        let Ok(line) = line else { continue };
        if line.trim().is_empty() {
            continue;
        }
        let request = match parse_json(&line) {
            Ok(request) => request,
            Err(_) => {
                write_line(&mut stdout, &failure(JsonValue::Null, -32700, "parse error"));
                continue;
            }
        };
        let id = request
            .as_object()
            .and_then(|o| o.get("id"))
            .cloned()
            .unwrap_or(JsonValue::Null);
        let method = request
            .as_object()
            .and_then(|o| o.get("method"))
            .and_then(|m| m.as_str())
            .unwrap_or("");
        let answer = match method {
            "initialize" => Some(success(
                id,
                json_object(vec![
                    (
                        String::from("protocolVersion"),
                        string("2024-11-05"),
                    ),
                    (
                        String::from("capabilities"),
                        JsonValue::Object(json_object(vec![(
                            String::from("tools"),
                            JsonValue::Object(json_object(Vec::new())),
                        )])),
                    ),
                    (
                        String::from("serverInfo"),
                        JsonValue::Object(json_object(vec![
                            (String::from("name"), string("console-orchestrator")),
                            (
                                String::from("version"),
                                string(env!("CARGO_PKG_VERSION")),
                            ),
                        ])),
                    ),
                ]),
            )),
            "ping" => Some(success(id, json_object(Vec::new()))),
            "tools/list" => Some(success(
                id,
                json_object(vec![(String::from("tools"), tools_json())]),
            )),
            "tools/call" => Some(match crate::store::open(&state_root::state_root()) {
                Ok(mut store) => call(id, &mut *store, request.as_object()),
                Err(error) => failure(id, -32603, &error.to_string()),
            }),
            method if method.starts_with("notifications/") => None,
            _ => Some(failure(id, -32601, &format!("no method {method}"))),
        };
        if let Some(answer) = answer {
            write_line(&mut stdout, &answer);
        }
    }
    Ok(())
}

/// Answers one tools/call: the tool's text when it worked, the same text with
/// isError when it did not.
fn call(id: JsonValue, store: &mut dyn Store, params: Option<&JsonObject>) -> JsonValue {
    let empty = JsonObject::new(Vec::new());
    let params = params.unwrap_or(&empty);
    let name = params.get("name").and_then(|n| n.as_str()).unwrap_or("");
    let empty_args = JsonObject::new(Vec::new());
    let args = params
        .get("arguments")
        .and_then(|a| a.as_object())
        .unwrap_or(&empty_args);
    let outcome: Result<String> = match name {
        "orchestrator_send" => crate::bus::send(
            store,
            arg(args, "from"),
            arg(args, "to"),
            arg(args, "text"),
        ),
        "orchestrator_inbox" => Ok(crate::bus::inbox(store, arg(args, "handle"))
            .iter()
            .map(|(key, message)| format!("{key} {}\n", field(message, "text")))
            .collect()),
        "orchestrator_approval" => approval(args, store),
        "orchestrator_audit" => audit(args, store),
        "orchestrator_state" => {
            let kind = arg(args, "kind");
            let key = arg(args, "key");
            Ok(if key.is_empty() {
                store
                    .all(kind)
                    .iter()
                    .map(|(key, value)| format!("{key} {}\n", json_to_text(value)))
                    .collect()
            } else {
                store
                    .get(kind, key)
                    .map(json_to_text)
                    .unwrap_or_default()
            })
        }
        _ => Err(Error::new(
            "orchestrator.unknown-tool",
            format!("no tool named {name}"),
        )),
    };
    let (text, is_error) = match outcome {
        Ok(text) => (text, false),
        Err(error) => (error.to_string(), true),
    };
    let mut entries = vec![(
        String::from("content"),
        JsonValue::Array(vec![JsonValue::Object(json_object(vec![
            (String::from("type"), string("text")),
            (String::from("text"), string(&text)),
        ]))]),
    )];
    if is_error {
        entries.push((String::from("isError"), JsonValue::Bool(true)));
    }
    success(id, json_object(entries))
}

/// The approval tool: request, allow, deny, state or list.
fn approval(args: &JsonObject, store: &mut dyn Store) -> Result<String> {
    match arg(args, "action") {
        "request" => crate::approval::request(
            store,
            arg(args, "agent"),
            arg(args, "wanted"),
            arg(args, "reason"),
        ),
        "allow" | "deny" => {
            let key = arg(args, "key");
            crate::approval::decide(store, key, arg(args, "action") == "allow", arg(args, "by"))?;
            Ok(format!("{}{key}", arg(args, "action")))
        }
        "state" => Ok(crate::approval::state(store, arg(args, "key"))
            .unwrap_or("unknown")
            .to_string()),
        _ => Ok(crate::approval::pending(store).join(" ")),
    }
}

/// The audit tool: add one entry, or check the chain.
fn audit(args: &JsonObject, store: &mut dyn Store) -> Result<String> {
    match arg(args, "action") {
        "add" => crate::audit::append(
            store,
            arg(args, "kind"),
            arg(args, "agent"),
            arg(args, "detail"),
        ),
        _ => Ok(match crate::audit::intact(store) {
            true => String::from("intact"),
            false => String::from("broken"),
        }),
    }
}

/// Every tool as the client's tools/list expects it: name, description and
/// the parsed argument schema.
fn tools_json() -> JsonValue {
    JsonValue::Array(
        TOOLS
            .iter()
            .map(|tool| {
                let schema = parse_json(tool.schema).unwrap_or(JsonValue::Null);
                JsonValue::Object(json_object(vec![
                    (String::from("name"), string(tool.name)),
                    (String::from("description"), string(tool.description)),
                    (String::from("inputSchema"), schema),
                ]))
            })
            .collect(),
    )
}

fn arg<'a>(args: &'a JsonObject, name: &str) -> &'a str {
    args.get(name).and_then(|v| v.as_str()).unwrap_or("")
}

fn field<'a>(value: &'a JsonValue, name: &str) -> &'a str {
    value
        .as_object()
        .and_then(|o| o.get(name))
        .and_then(|v| v.as_str())
        .unwrap_or("")
}

fn string(value: &str) -> JsonValue {
    JsonValue::String(value.to_string())
}

/// A JSON-RPC answer that worked.
fn success(id: JsonValue, result: JsonObject) -> JsonValue {
    JsonValue::Object(json_object(vec![
        (String::from("jsonrpc"), string("2.0")),
        (String::from("id"), id),
        (String::from("result"), JsonValue::Object(result)),
    ]))
}

/// A JSON-RPC answer that failed.
fn failure(id: JsonValue, code: i128, message: &str) -> JsonValue {
    JsonValue::Object(json_object(vec![
        (String::from("jsonrpc"), string("2.0")),
        (String::from("id"), id),
        (
            String::from("error"),
            JsonValue::Object(json_object(vec![
                (
                    String::from("code"),
                    JsonValue::Number(runfile::data::json::JsonNumber::Integer(code)),
                ),
                (String::from("message"), string(message)),
            ])),
        ),
    ]))
}

fn write_line(stdout: &mut std::io::Stdout, value: &JsonValue) {
    let _ = writeln!(stdout, "{}", json_to_text(value));
    let _ = stdout.flush();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_tool_names_itself_and_has_a_parsed_schema() {
        let listed = tools_json();
        let tools = listed.as_array().unwrap();
        assert_eq!(tools.len(), TOOLS.len());
        for tool in tools {
            let object = tool.as_object().unwrap();
            assert!(object.get("name").and_then(|n| n.as_str()).is_some());
            assert!(matches!(
                object.get("inputSchema"),
                Some(JsonValue::Object(_))
            ));
        }
    }

    #[test]
    fn an_unknown_method_is_answered_with_an_error() {
        let answer = failure(string("1"), -32601, "no method nope");
        let object = answer.as_object().unwrap();
        assert!(object.get("error").is_some());
        assert_eq!(object.get("id").and_then(|i| i.as_str()), Some("1"));
    }
}
