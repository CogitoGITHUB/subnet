//! mcp-read-only.rs -- the `mcp` command: the package manager as Model
//! Context Protocol tools over stdio, for agents.
//!
//! The protocol is JSON-RPC 2.0, one JSON object per line: a request comes
//! in on stdin and its answer goes out on stdout, one line each. Only the
//! envelope is written here; every answer is built by the same `parse_args`
//! and `command_json` the command line uses, so the tools and the CLI keep
//! one reader.
//!
//! Every tool is READ-ONLY: the tool table below can only produce the
//! commands that inspect state (status, plan, lock, check, a dry apply,
//! why, owner, verify, held, outdated), never one that changes it. The
//! methods are initialize, ping, tools/list, tools/call and shutdown;
//! notifications (no id) get no reply.

use std::error::Error;
use std::io::{self, BufRead, Write};

use crate::entry::cli::{command_json, parse_args};
use crate::entry::mcp_tools::{Json, parse_json, write_json};

// ---------------------------------------------------------------------------
// The tool table. Data, not code: the list a client sees is the list here.

/// One named argument of a tool.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ToolParam {
    pub name: &'static str,
    pub required: bool,
}

/// One read-only tool: the state command it runs and the arguments it takes,
/// in the order the command line wants them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReadTool {
    pub name: &'static str,
    pub summary: &'static str,
    pub command: &'static str,
    pub params: &'static [ToolParam],
    /// The tool takes a `lock` argument that is a `--lock` flag, not an
    /// operand (apply's dry run).
    pub lock: bool,
}

const PROFILE: ToolParam = ToolParam {
    name: "profile",
    required: true,
};
const LOCKFILE: ToolParam = ToolParam {
    name: "lockfile",
    required: true,
};
const SPECS: ToolParam = ToolParam {
    name: "specs",
    required: true,
};
const MANIFEST: ToolParam = ToolParam {
    name: "manifest",
    required: true,
};
const NAME: ToolParam = ToolParam {
    name: "name",
    required: true,
};
const VAULT: ToolParam = ToolParam {
    name: "vault",
    required: true,
};
const REL: ToolParam = ToolParam {
    name: "rel",
    required: true,
};
const DIR: ToolParam = ToolParam {
    name: "dir",
    required: true,
};
const LOCK: ToolParam = ToolParam {
    name: "lock",
    required: false,
};

pub const READ_TOOLS: &[ReadTool] = &[
    ReadTool {
        name: "pm_status",
        summary: "what a profile has installed, with held marks",
        command: "status",
        params: &[PROFILE, LOCKFILE],
        lock: false,
    },
    ReadTool {
        name: "pm_plan",
        summary: "show the install plan for a specs directory",
        command: "plan",
        params: &[SPECS],
        lock: false,
    },
    ReadTool {
        name: "pm_lock",
        summary: "show what a lockfile pins",
        command: "lock",
        params: &[LOCKFILE],
        lock: false,
    },
    ReadTool {
        name: "pm_check",
        summary: "validate every spec file in a directory",
        command: "check",
        params: &[DIR],
        lock: false,
    },
    ReadTool {
        name: "pm_apply_dry",
        summary: "show the apply plan for a specs directory; changes nothing",
        command: "apply",
        params: &[SPECS, LOCK],
        lock: true,
    },
    ReadTool {
        name: "pm_why",
        summary: "explain why a package is declared",
        command: "why",
        params: &[LOCKFILE, MANIFEST, NAME],
        lock: false,
    },
    ReadTool {
        name: "pm_owner",
        summary: "who claims a relative installed path",
        command: "owner",
        params: &[PROFILE, REL],
        lock: false,
    },
    ReadTool {
        name: "pm_verify",
        summary: "re-check a package against its pin",
        command: "verify",
        params: &[VAULT, LOCKFILE, NAME],
        lock: false,
    },
    ReadTool {
        name: "pm_held",
        summary: "what a profile holds",
        command: "held",
        params: &[PROFILE],
        lock: false,
    },
    ReadTool {
        name: "pm_outdated",
        summary: "what is behind, from the vault",
        command: "outdated",
        params: &[VAULT, LOCKFILE, PROFILE],
        lock: false,
    },
];

fn tool_by_name(name: &str) -> Option<&'static ReadTool> {
    READ_TOOLS.iter().find(|tool| tool.name == name)
}

// ---------------------------------------------------------------------------
// tools/list: one schema per tool, properties and required both explicit.

fn param_description(name: &str) -> &'static str {
    match name {
        "profile" => "profile directory (the active generation link)",
        "lockfile" => "lockfile path",
        "specs" => "specs directory",
        "manifest" => "manifest path (a .run file)",
        "name" => "package name",
        "vault" => "vault directory",
        "rel" => "relative path a package installed",
        "dir" => "directory of spec files to validate",
        "lock" => "lockfile the declaration must agree with",
        _ => "argument",
    }
}

fn tool_schema(tool: &ReadTool) -> Json {
    let properties: Vec<(&str, Json)> = tool
        .params
        .iter()
        .map(|param| {
            (
                param.name,
                Json::object(vec![
                    ("type", Json::str("string")),
                    ("description", Json::str(param_description(param.name))),
                ]),
            )
        })
        .collect();
    let required: Vec<Json> = tool
        .params
        .iter()
        .filter(|param| param.required)
        .map(|param| Json::str(param.name))
        .collect();
    Json::object(vec![
        ("type", Json::str("object")),
        ("properties", Json::object(properties)),
        ("required", Json::array(required)),
        ("additionalProperties", Json::Bool(false)),
    ])
}

fn tool_json(tool: &ReadTool) -> Json {
    Json::object(vec![
        ("name", Json::str(tool.name)),
        ("description", Json::str(tool.summary)),
        ("inputSchema", tool_schema(tool)),
        (
            "annotations",
            Json::object(vec![
                ("readOnlyHint", Json::Bool(true)),
                ("idempotentHint", Json::Bool(true)),
            ]),
        ),
    ])
}

// ---------------------------------------------------------------------------
// tools/call: arguments in, the command's --format json document out.

/// Builds the argv for one tool from its arguments object, refusing what the
/// tool does not take. Only names in the table can reach the command line, so
/// no argument can add a flag the tool did not declare.
fn tool_argv(tool: &ReadTool, arguments: &Json) -> Result<Vec<String>, String> {
    let entries = match arguments {
        Json::Object(entries) => entries,
        _ => return Err("arguments must be an object".to_string()),
    };
    for key in entries.keys() {
        if !tool.params.iter().any(|param| param.name == key) {
            return Err(format!("{} has no argument named {}", tool.name, key));
        }
    }

    let mut argv = Vec::new();
    let mut lock: Option<String> = None;
    for param in tool.params {
        let value = match entries.get(param.name) {
            Some(value) => match value.as_str() {
                Some(text) => Some(text.to_string()),
                None => return Err(format!("{} must be a string", param.name)),
            },
            None => None,
        };
        let Some(value) = value else {
            if param.required {
                return Err(format!("{} needs {}", tool.name, param.name));
            }
            continue;
        };
        if tool.lock && param.name == "lock" {
            lock = Some(value);
        } else {
            argv.push(value);
        }
    }
    if let Some(lock) = lock {
        argv.push("--lock".to_string());
        argv.push(lock);
    }
    Ok(argv)
}

fn text_content(text: String, is_error: bool) -> Json {
    Json::object(vec![
        (
            "content",
            Json::array(vec![Json::object(vec![
                ("type", Json::str("text")),
                ("text", Json::String(text)),
            ])]),
        ),
        ("isError", Json::Bool(is_error)),
    ])
}

fn handle_call(params: &Json) -> Body {
    if !params.is_object() {
        return Body::Error(-32602, "tools/call needs a params object".to_string());
    }
    let name = match params.get("name") {
        Some(Json::String(name)) => name.clone(),
        Some(_) => return Body::Error(-32602, "tool name must be a string".to_string()),
        None => return Body::Error(-32602, "tools/call needs a name".to_string()),
    };
    let tool = match tool_by_name(&name) {
        Some(tool) => tool,
        None => return Body::Error(-32602, format!("no such tool: {}", name)),
    };
    let arguments = match params.get("arguments") {
        None => Json::object(Vec::new()),
        Some(value) if value.is_object() => value.clone(),
        Some(_) => return Body::Error(-32602, "arguments must be an object".to_string()),
    };
    let argv = match tool_argv(tool, &arguments) {
        Ok(argv) => argv,
        Err(message) => return Body::Error(-32602, message),
    };

    let mut words = Vec::with_capacity(argv.len() + 1);
    words.push(tool.command.to_string());
    words.extend(argv);

    match parse_args(&words).and_then(|command| command_json(&command)) {
        Ok(document) => Body::Result(text_content(document, false)),
        Err(error) => Body::Result(text_content(error.to_string(), true)),
    }
}

// ---------------------------------------------------------------------------
// JSON-RPC envelopes. A result or an error, then the id makes the reply.

enum Body {
    Result(Json),
    Error(i64, String),
}

fn rpc_ok(id: Json, result: Json) -> Json {
    Json::object(vec![
        ("jsonrpc", Json::str("2.0")),
        ("id", id),
        ("result", result),
    ])
}

fn rpc_error(id: Json, code: i64, message: &str) -> Json {
    Json::object(vec![
        ("jsonrpc", Json::str("2.0")),
        ("id", id),
        (
            "error",
            Json::object(vec![
                ("code", Json::num(code)),
                ("message", Json::str(message)),
            ]),
        ),
    ])
}

/// What one incoming message asks for: a reply, silence (a notification), or
/// the end of the session.
pub struct Reply {
    pub message: Option<Json>,
    pub stop: bool,
}

fn initialize_result(params: &Json) -> Json {
    let protocol = params
        .get("protocolVersion")
        .and_then(Json::as_str)
        .unwrap_or("2024-11-05");
    Json::object(vec![
        ("protocolVersion", Json::str(protocol)),
        (
            "capabilities",
            Json::object(vec![("tools", Json::object(Vec::new()))]),
        ),
        (
            "serverInfo",
            Json::object(vec![
                ("name", Json::str("subnet-pm")),
                ("version", Json::str("0.1.0")),
            ]),
        ),
    ])
}

fn handle_method(method: &str, params: &Json) -> (Body, bool) {
    match method {
        "initialize" => (Body::Result(initialize_result(params)), false),
        "ping" => (Body::Result(Json::object(Vec::new())), false),
        "tools/list" => (
            Body::Result(Json::object(vec![(
                "tools",
                Json::array(READ_TOOLS.iter().map(tool_json).collect()),
            )])),
            false,
        ),
        "tools/call" => (handle_call(params), false),
        "shutdown" => (Body::Result(Json::Null), true),
        other => (
            Body::Error(-32601, format!("unknown method: {}", other)),
            false,
        ),
    }
}

/// One message in, at most one reply out. Never raises: a server that dies on
/// bad input is not a server.
pub fn handle_message(message: &Json) -> Reply {
    if !message.is_object() {
        return Reply {
            message: Some(rpc_error(
                Json::Null,
                -32600,
                "request must be a JSON object",
            )),
            stop: false,
        };
    }
    let id = message.get("id").cloned();
    if message.get("jsonrpc").and_then(Json::as_str) != Some("2.0") {
        return Reply {
            message: id.map(|id| rpc_error(id, -32600, "jsonrpc must be \"2.0\"")),
            stop: false,
        };
    }
    let method = match message.get("method").and_then(Json::as_str) {
        Some(method) => method,
        None => {
            return Reply {
                message: id.map(|id| rpc_error(id, -32600, "method must be a string")),
                stop: false,
            };
        }
    };

    // A notification (no id) is answered by nothing, and it never runs a
    // tool: a call nobody hears back from should not change what a reader
    // sees.
    let Some(id) = id else {
        return Reply {
            message: None,
            stop: method == "shutdown",
        };
    };

    let params = message.get("params").cloned().unwrap_or(Json::Null);
    let (body, stop) = handle_method(method, &params);
    let message = match body {
        Body::Result(value) => rpc_ok(id, value),
        Body::Error(code, text) => rpc_error(id, code, &text),
    };
    Reply {
        message: Some(message),
        stop,
    }
}

// ---------------------------------------------------------------------------
// The stdio loop. One JSON object per line, flushed per line, so a client can
// pipeline. No prompt, no banner: stdout is the protocol.

fn write_line<W: Write>(output: &mut W, message: &Json) -> io::Result<()> {
    write_json(output, message)?;
    output.write_all(b"\n")?;
    output.flush()
}

pub fn serve_loop<R: BufRead, W: Write>(
    input: &mut R,
    output: &mut W,
) -> Result<(), Box<dyn Error>> {
    let mut line = String::new();
    loop {
        line.clear();
        if input.read_line(&mut line)? == 0 {
            break;
        }
        let line = line.trim_end_matches(|ch| ch == '\n' || ch == '\r');
        if line.trim().is_empty() {
            continue;
        }
        let message = match parse_json(line) {
            Ok(message) => message,
            Err(error) => {
                write_line(
                    output,
                    &rpc_error(
                        Json::Null,
                        -32700,
                        &format!("could not parse that line as JSON: {}", error),
                    ),
                )?;
                continue;
            }
        };
        let reply = handle_message(&message);
        if let Some(message) = reply.message {
            write_line(output, &message)?;
        }
        if reply.stop {
            break;
        }
    }
    Ok(())
}
