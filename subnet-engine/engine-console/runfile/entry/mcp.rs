//! One job: the `mcp` command - the runfile notation as Model Context Protocol
//! tools over stdio.
//!
//! The protocol is JSON-RPC 2.0, one JSON object per line: a request comes in
//! on stdin and its answer goes out on stdout, one line each. Only the
//! envelope is written here; every answer is built from the parser and the
//! orchestration modules this crate already has, so the notation keeps one
//! reader.
//!
//! The tools:
//!
//! - `runfile_parse` reads a document and lists its elements.
//! - `runfile_validate` reads a document and reports every error.
//! - `runfile_query` finds elements by kind and name, with their fields.
//! - `orchestration_read` reads agents.run, tasks.run and sessions.run.
//! - `orchestration_state` writes one state block back into a document.
//! - `orchestration_render` prints the current orchestration as .run text.

use std::io::{self, BufRead, Write};
use std::path::Path;

use crate::buffer::Buffer;
use crate::data::json::{self, JsonNumber, JsonObject, JsonValue};
use crate::model::orchestration as document_model;
use crate::orchestration::agent::Agent;
use crate::orchestration::document::{Document, Element};
use crate::orchestration::field::Field;
use crate::orchestration::session::Session;
use crate::orchestration::state::State;
use crate::orchestration::task::Task;
use crate::parser::{parse, Block, Node, Tree};

/// The protocol version this server speaks.
pub const PROTOCOL_VERSION: &str = "2024-11-05";

/// The server name a host sees in `initialize`.
pub const SERVER_NAME: &str = "runfile-notation";

/// `mcp` serves the notation tools over stdio until the client exits or stdin
/// closes.
pub fn mcp(_args: &[String]) -> i32 {
    serve(io::stdin().lock(), io::stdout().lock())
}

/// What one incoming line asks for.
enum Reply {
    /// A notification: nothing is written.
    None,
    /// One response to write.
    One(JsonValue),
    /// The client said `exit`: stop after any answer already written.
    Stop,
}

/// The loop: read one line, answer it, and stop on `exit` or the end of input.
fn serve<R: BufRead, W: Write>(input: R, mut output: W) -> i32 {
    for line in input.lines() {
        let line = match line {
            Ok(line) => line,
            Err(_) => return 1,
        };
        if line.trim().is_empty() {
            continue;
        }
        match handle_line(&line) {
            Reply::None => {}
            Reply::One(response) => {
                if writeln!(output, "{}", compact(&response)).is_err() {
                    return 1;
                }
                let _ = output.flush();
            }
            Reply::Stop => return 0,
        }
    }
    0
}

/// Reads one JSON-RPC message and decides what it asks for.
fn handle_line(line: &str) -> Reply {
    let message = match json::parse_json(line) {
        Ok(message) => message,
        Err(error) => {
            return Reply::One(error_reply(
                JsonValue::Null,
                -32700,
                &format!("parse error: {error}"),
            ))
        }
    };
    let object = match message.as_object() {
        Some(object) => object,
        None => {
            return Reply::One(error_reply(
                JsonValue::Null,
                -32600,
                "invalid request: not a JSON object",
            ))
        }
    };
    let id = object.get("id").cloned();
    let method = match object.get("method").and_then(JsonValue::as_str) {
        Some(method) => method,
        None => {
            return Reply::One(error_reply(
                id.unwrap_or(JsonValue::Null),
                -32600,
                "invalid request: no method",
            ))
        }
    };
    let params = object.get("params").cloned().unwrap_or(JsonValue::Null);

    let id = match id {
        Some(id) => id,
        None => {
            return match method {
                "exit" => Reply::Stop,
                _ => Reply::None,
            }
        }
    };

    match method {
        "initialize" => Reply::One(result_reply(id, initialize_result())),
        "ping" => Reply::One(result_reply(id, object_of(vec![]))),
        "tools/list" => Reply::One(result_reply(id, tools_list())),
        "tools/call" => Reply::One(call_tool(id, &params)),
        "shutdown" => Reply::One(result_reply(id, object_of(vec![]))),
        other => Reply::One(error_reply(
            id,
            -32601,
            &format!("method not found: {other}"),
        )),
    }
}

/// The `initialize` answer: the version, the one capability, and who answers.
fn initialize_result() -> JsonValue {
    object_of(vec![
        ("protocolVersion", text(PROTOCOL_VERSION)),
        (
            "capabilities",
            object_of(vec![("tools", object_of(vec![]))]),
        ),
        (
            "serverInfo",
            object_of(vec![
                ("name", text(SERVER_NAME)),
                ("version", text(env!("CARGO_PKG_VERSION"))),
            ]),
        ),
    ])
}

/// The `tools/list` answer.
fn tools_list() -> JsonValue {
    object_of(vec![("tools", array(tool_definitions()))])
}

/// One tool: its name, what it does, and the arguments it reads.
fn tool(
    name: &str,
    description: &str,
    properties: Vec<(&str, JsonValue)>,
    required: Vec<&str>,
) -> JsonValue {
    object_of(vec![
        ("name", text(name)),
        ("description", text(description)),
        (
            "inputSchema",
            object_of(vec![
                ("type", text("object")),
                ("properties", object_of(properties)),
                ("required", array(required.into_iter().map(text).collect())),
            ]),
        ),
    ])
}

/// One argument: its JSON type and what it means.
fn property(kind: &str, description: &str) -> JsonValue {
    object_of(vec![
        ("type", text(kind)),
        ("description", text(description)),
    ])
}

/// Every tool this server offers.
fn tool_definitions() -> Vec<JsonValue> {
    vec![
        tool(
            "runfile_parse",
            "Parse a .run document and list its elements: each block's kind, name and line.",
            vec![
                ("path", property("string", "the file to read")),
                (
                    "text",
                    property("string", "the document text, when no path is given"),
                ),
            ],
            vec![],
        ),
        tool(
            "runfile_validate",
            "Parse a .run document and report every error, or ok.",
            vec![("path", property("string", "the file to read"))],
            vec!["path"],
        ),
        tool(
            "runfile_query",
            "Find the elements of a .run document by kind and name, with their fields.",
            vec![
                ("path", property("string", "the file to read")),
                (
                    "kind",
                    property("string", "a block kind, such as agent or title"),
                ),
                ("name", property("string", "the element's name")),
            ],
            vec!["path"],
        ),
        tool(
            "orchestration_read",
            "Read the orchestration elements of agents.run, tasks.run and sessions.run in a folder.",
            vec![(
                "dir",
                property("string", "the folder holding the orchestration files"),
            )],
            vec!["dir"],
        ),
        tool(
            "orchestration_state",
            "Write a state block about an agent or task into a .run file, replacing the one with the same of.",
            vec![
                ("path", property("string", "the file to write")),
                (
                    "of",
                    property("string", "the agent or task it describes"),
                ),
                ("state", property("string", "the state to report")),
                ("note", property("string", "one short remark")),
            ],
            vec!["path", "of", "state"],
        ),
        tool(
            "orchestration_render",
            "Render the current orchestration state of a folder as boxed .run text.",
            vec![(
                "dir",
                property("string", "the folder holding the orchestration files"),
            )],
            vec!["dir"],
        ),
    ]
}

/// `tools/call`: dispatch by name and answer with text content.
fn call_tool(id: JsonValue, params: &JsonValue) -> JsonValue {
    let params = match params.as_object() {
        Some(params) => params,
        None => return error_reply(id, -32602, "invalid params: tools/call needs an object"),
    };
    let name = match params.get("name").and_then(JsonValue::as_str) {
        Some(name) => name,
        None => return error_reply(id, -32602, "invalid params: tools/call needs a name"),
    };
    let arguments = params
        .get("arguments")
        .cloned()
        .unwrap_or_else(|| object_of(vec![]));
    let outcome = match name {
        "runfile_parse" => tool_parse(&arguments),
        "runfile_validate" => tool_validate(&arguments),
        "runfile_query" => tool_query(&arguments),
        "orchestration_read" => tool_orchestration_read(&arguments),
        "orchestration_state" => tool_orchestration_state(&arguments),
        "orchestration_render" => tool_orchestration_render(&arguments),
        other => Err(format!("there is no tool named {other}")),
    };
    let (answer, is_error) = match outcome {
        Ok(text) => (text, false),
        Err(message) => (message, true),
    };
    result_reply(
        id,
        object_of(vec![
            (
                "content",
                array(vec![object_of(vec![
                    ("type", text("text")),
                    ("text", text(&answer)),
                ])]),
            ),
            ("isError", JsonValue::Bool(is_error)),
        ]),
    )
}

/// `runfile_parse`: the elements of one document.
fn tool_parse(arguments: &JsonValue) -> Result<String, String> {
    let arguments = arguments_object(arguments)?;
    let document = input_text(arguments)?;
    let tree = parse(&Buffer::from_text(&document));
    let elements: Vec<JsonValue> = elements_of(&tree)
        .iter()
        .map(ElementInfo::summary)
        .collect();
    Ok(json::json_to_text(&array(elements)))
}

/// `runfile_validate`: every parse error, or `ok`.
fn tool_validate(arguments: &JsonValue) -> Result<String, String> {
    let arguments = arguments_object(arguments)?;
    let path = string_argument(arguments, "path")?;
    let document = read_text(&path)?;
    let tree = parse(&Buffer::from_text(&document));
    let errors = tree.errors();
    if errors.is_empty() {
        return Ok(String::from("ok"));
    }
    let mut out = format!("{} error(s) in {path}:\n", errors.len());
    for error in errors {
        out.push_str(&format!(
            "line {}: {}: {}\n  what to do: {}\n",
            error.line,
            error.kind.name(),
            error.what,
            error.what_to_do
        ));
    }
    Ok(out)
}

/// `runfile_query`: the elements matching kind and name, with fields.
fn tool_query(arguments: &JsonValue) -> Result<String, String> {
    let arguments = arguments_object(arguments)?;
    let path = string_argument(arguments, "path")?;
    let kind = optional_string_argument(arguments, "kind")?;
    let name = optional_string_argument(arguments, "name")?;
    let document = read_text(&path)?;
    let tree = parse(&Buffer::from_text(&document));
    let mut found = Vec::new();
    for element in elements_of(&tree) {
        if kind.as_deref().is_some_and(|kind| element.kind != kind) {
            continue;
        }
        if name.as_deref().is_some_and(|name| element.name != name) {
            continue;
        }
        found.push(element.matching());
    }
    Ok(json::json_to_text(&array(found)))
}

/// `orchestration_read`: every element of the folder's orchestration files.
fn tool_orchestration_read(arguments: &JsonValue) -> Result<String, String> {
    let arguments = arguments_object(arguments)?;
    let dir = string_argument(arguments, "dir")?;
    let document = read_document(&dir)?;
    let value = object_of(vec![
        (
            "agents",
            array(document.agents.iter().map(agent_value).collect()),
        ),
        (
            "tasks",
            array(document.tasks.iter().map(task_value).collect()),
        ),
        (
            "sessions",
            array(document.sessions.iter().map(session_value).collect()),
        ),
        (
            "states",
            array(document.states.iter().map(state_value).collect()),
        ),
    ]);
    Ok(json::json_to_text(&value))
}

/// `orchestration_state`: replace or append one state block and write the file.
fn tool_orchestration_state(arguments: &JsonValue) -> Result<String, String> {
    let arguments = arguments_object(arguments)?;
    let path = string_argument(arguments, "path")?;
    let of = string_argument(arguments, "of")?;
    let state = string_argument(arguments, "state")?;
    let note = optional_string_argument(arguments, "note")?;
    for (key, value) in [("of", &of), ("state", &state)] {
        if value.contains('\n') || value.contains('\r') {
            return Err(format!("{key} must be one line"));
        }
    }
    if let Some(note) = &note {
        if note.contains('\n') || note.contains('\r') {
            return Err(String::from("note must be one line"));
        }
    }

    let text = match std::fs::read_to_string(&path) {
        Ok(text) => text,
        Err(error) if error.kind() == io::ErrorKind::NotFound => String::new(),
        Err(error) => return Err(format!("cannot read {path}: {error}")),
    };
    let buffer = Buffer::from_text(&text);
    let tree = parse(&buffer);
    let mut blocks = Vec::new();
    collect_state_blocks(&tree.nodes, &mut blocks);

    let mut existing: Option<State> = None;
    let mut spans: Vec<(usize, usize)> = Vec::new();
    for block in blocks {
        let fields = fields_of(block);
        let read = State::read(&fields).map_err(|error| {
            format!(
                "the state block at line {} is not readable: {error}",
                block.line
            )
        })?;
        if read.of == of {
            if existing.is_none() {
                existing = Some(read);
            }
            spans.push((block.span.start, block.span.end));
        }
    }

    let written = State {
        of,
        state,
        since: existing.as_ref().and_then(|state| state.since.clone()),
        note: note.or_else(|| existing.as_ref().and_then(|state| state.note.clone())),
        pane: existing.as_ref().and_then(|state| state.pane.clone()),
        session: existing.as_ref().and_then(|state| state.session.clone()),
    };
    // The one reader checks the written block, so a bad state is refused
    // before the file changes.
    let checked = State::read(&written.write()).map_err(|error| error.to_string())?;
    let rendered = checked.render();

    let mut updated = text;
    let appended = spans.is_empty();
    for (start, end) in spans.iter().rev() {
        let mut end = *end;
        if end < updated.len() && updated.as_bytes()[end] == b'\n' {
            end += 1;
        }
        updated.replace_range(*start..end, &rendered);
    }
    if appended {
        if !updated.is_empty() {
            if !updated.ends_with('\n') {
                updated.push('\n');
            }
            if !updated.ends_with("\n\n") {
                updated.push('\n');
            }
        }
        updated.push_str(&rendered);
    }
    std::fs::write(&path, &updated).map_err(|error| format!("cannot write {path}: {error}"))?;

    Ok(format!(
        "{} the state of {} in {path}:\n{}",
        if appended { "appended" } else { "updated" },
        checked.of,
        rendered
    ))
}

/// `orchestration_render`: the current state as boxed .run text.
fn tool_orchestration_render(arguments: &JsonValue) -> Result<String, String> {
    let arguments = arguments_object(arguments)?;
    let dir = string_argument(arguments, "dir")?;
    let document = read_document(&dir)?;
    let mut out = String::new();
    for (index, element) in document.write().iter().enumerate() {
        if index > 0 {
            out.push('\n');
        }
        out.push_str(&render_element(element));
    }
    Ok(out)
}

/// One element as a block: opener, fields, closer.
fn render_element(element: &Element) -> String {
    let mut out = format!("{} start\n", element.block);
    for field in &element.fields {
        out.push_str(&format!("{}: {}\n", field.keyword, field.value));
    }
    out.push_str(&format!("{} end\n", element.block));
    out
}

/// Reads agents.run, tasks.run and sessions.run in a folder as one document.
fn read_document(dir: &str) -> Result<Document, String> {
    let folder = Path::new(dir);
    if !folder.is_dir() {
        return Err(format!("{dir} is not a folder"));
    }
    let mut elements = Vec::new();
    let mut found = Vec::new();
    for file in ["agents.run", "tasks.run", "sessions.run"] {
        let path = folder.join(file);
        if !path.exists() {
            continue;
        }
        found.push(file);
        let text = read_text(&path)?;
        let tree = parse(&Buffer::from_text(&text));
        elements.extend(document_model::elements(&tree));
    }
    if found.is_empty() {
        return Err(format!("no agents.run, tasks.run or sessions.run in {dir}"));
    }
    Document::read(&elements).map_err(|error| error.to_string())
}

/// Every state block of a tree, in the order it appears.
fn collect_state_blocks<'a>(nodes: &'a [Node], out: &mut Vec<&'a Block>) {
    for node in nodes {
        if let Node::Block(block) = node {
            if block.name == "state" {
                out.push(block);
            }
            collect_state_blocks(&block.children, out);
        }
    }
}

/// One block's declaration lines as fields.
fn fields_of(block: &Block) -> Vec<Field> {
    block
        .declarations
        .iter()
        .map(|declaration| Field::new(declaration.keyword.as_str(), declaration.value.as_str()))
        .collect()
}

/// One element of a parsed tree, as the parse and query tools show it.
struct ElementInfo {
    kind: String,
    name: String,
    line: usize,
    fields: Vec<(String, String)>,
    children: usize,
}

impl ElementInfo {
    /// The short form `runfile_parse` prints.
    fn summary(&self) -> JsonValue {
        let mut entries = vec![
            ("kind", text(&self.kind)),
            ("line", number(self.line as i64)),
        ];
        if !self.name.is_empty() {
            entries.push(("name", text(&self.name)));
        }
        entries.push(("children", number(self.children as i64)));
        object_of(entries)
    }

    /// The full form `runfile_query` prints.
    fn matching(&self) -> JsonValue {
        let mut entries = vec![
            ("kind", text(&self.kind)),
            ("line", number(self.line as i64)),
        ];
        if !self.name.is_empty() {
            entries.push(("name", text(&self.name)));
        }
        if !self.fields.is_empty() {
            entries.push(("fields", fields_value(&self.fields)));
        }
        object_of(entries)
    }
}

/// Every element of a tree, parents before children, in file order.
fn elements_of(tree: &Tree) -> Vec<ElementInfo> {
    let mut out = Vec::new();
    for node in &tree.nodes {
        collect_elements(node, &mut out);
    }
    out
}

fn collect_elements(node: &Node, out: &mut Vec<ElementInfo>) {
    match node {
        Node::Block(block) => {
            let name = block
                .declarations
                .iter()
                .find(|declaration| declaration.keyword == "name")
                .map(|declaration| declaration.value.clone())
                .unwrap_or_else(|| block.name.clone());
            out.push(ElementInfo {
                kind: block.name.clone(),
                name,
                line: block.line,
                fields: block
                    .declarations
                    .iter()
                    .map(|declaration| (declaration.keyword.clone(), declaration.value.clone()))
                    .collect(),
                children: block.children.len(),
            });
            for child in &block.children {
                collect_elements(child, out);
            }
        }
        Node::Error(error) => out.push(ElementInfo {
            kind: error.kind.name().to_string(),
            name: String::new(),
            line: error.line,
            fields: vec![
                (String::from("what"), error.what.clone()),
                (String::from("what-to-do"), error.what_to_do.clone()),
            ],
            children: 0,
        }),
    }
}

/// One agent as JSON.
fn agent_value(agent: &Agent) -> JsonValue {
    let mut entries = vec![
        ("name", text(&agent.name)),
        ("kind", text(&agent.kind)),
        ("session", text(&agent.session)),
        ("pane", text(&agent.pane)),
        ("workdir", text(&agent.workdir)),
        ("state", text(&agent.state)),
    ];
    if let Some(command) = &agent.command {
        entries.push(("command", text(command)));
    }
    if let Some(model) = &agent.model {
        entries.push(("model", text(model)));
    }
    object_of(entries)
}

/// One task as JSON.
fn task_value(task: &Task) -> JsonValue {
    let mut entries = vec![
        ("name", text(&task.name)),
        ("priority", text(&task.priority)),
        ("state", text(&task.state)),
    ];
    if let Some(assignee) = &task.assignee {
        entries.push(("assignee", text(assignee)));
    }
    if let Some(note) = &task.note {
        entries.push(("note", text(note)));
    }
    if !task.depends_on.is_empty() {
        entries.push((
            "depends-on",
            array(task.depends_on.iter().map(|name| text(name)).collect()),
        ));
    }
    object_of(entries)
}

/// One session as JSON.
fn session_value(session: &Session) -> JsonValue {
    object_of(vec![
        ("name", text(&session.name)),
        ("layout", text(&session.layout)),
        ("cwd", text(&session.cwd)),
        ("keep", JsonValue::Bool(session.keep)),
    ])
}

/// One state as JSON.
fn state_value(state: &State) -> JsonValue {
    let mut entries = vec![("of", text(&state.of)), ("state", text(&state.state))];
    if let Some(since) = &state.since {
        entries.push(("since", text(since)));
    }
    if let Some(note) = &state.note {
        entries.push(("note", text(note)));
    }
    if let Some(pane) = &state.pane {
        entries.push(("pane", text(pane)));
    }
    if let Some(session) = &state.session {
        entries.push(("session", text(session)));
    }
    object_of(entries)
}

/// A list of keyword/value pairs as a JSON object, in order.
fn fields_value(fields: &[(String, String)]) -> JsonValue {
    object_of(
        fields
            .iter()
            .map(|(keyword, value)| (keyword.as_str(), text(value)))
            .collect(),
    )
}

/// The arguments of a call, which must be an object.
fn arguments_object(arguments: &JsonValue) -> Result<&JsonObject, String> {
    arguments
        .as_object()
        .ok_or_else(|| String::from("arguments must be a JSON object"))
}

/// One argument that must be a string.
fn string_argument(arguments: &JsonObject, key: &str) -> Result<String, String> {
    match arguments.get(key) {
        Some(JsonValue::String(value)) => Ok(value.clone()),
        Some(_) => Err(format!("{key} must be a string")),
        None => Err(format!("{key} is required")),
    }
}

/// One argument that may be absent.
fn optional_string_argument(arguments: &JsonObject, key: &str) -> Result<Option<String>, String> {
    match arguments.get(key) {
        None | Some(JsonValue::Null) => Ok(None),
        Some(JsonValue::String(value)) => Ok(Some(value.clone())),
        Some(_) => Err(format!("{key} must be a string")),
    }
}

/// The document a parse or query call names: its path, or its text.
fn input_text(arguments: &JsonObject) -> Result<String, String> {
    let path = optional_string_argument(arguments, "path")?;
    let text = optional_string_argument(arguments, "text")?;
    match (path, text) {
        (Some(path), _) => read_text(&path),
        (None, Some(text)) => Ok(text),
        (None, None) => Err(String::from("name a path or give the document text")),
    }
}

/// Reads one file as text.
fn read_text(path: impl AsRef<Path>) -> Result<String, String> {
    let path = path.as_ref();
    std::fs::read_to_string(path)
        .map_err(|error| format!("cannot read {}: {error}", path.display()))
}

/// One successful JSON-RPC answer.
fn result_reply(id: JsonValue, result: JsonValue) -> JsonValue {
    object_of(vec![
        ("jsonrpc", text("2.0")),
        ("id", id),
        ("result", result),
    ])
}

/// One refused JSON-RPC answer, with the code the protocol names.
fn error_reply(id: JsonValue, code: i64, message: &str) -> JsonValue {
    object_of(vec![
        ("jsonrpc", text("2.0")),
        ("id", id),
        (
            "error",
            object_of(vec![("code", number(code)), ("message", text(message))]),
        ),
    ])
}

/// A JSON object from its members, in order.
fn object_of(entries: Vec<(&str, JsonValue)>) -> JsonValue {
    JsonValue::Object(JsonObject::new(
        entries
            .into_iter()
            .map(|(key, value)| (key.to_string(), value))
            .collect(),
    ))
}

/// A JSON array.
fn array(items: Vec<JsonValue>) -> JsonValue {
    JsonValue::Array(items)
}

/// A JSON string.
fn text(value: &str) -> JsonValue {
    JsonValue::String(value.to_string())
}

/// A JSON whole number.
fn number(value: i64) -> JsonValue {
    JsonValue::Number(JsonNumber::Integer(value as i128))
}

/// One value as a single line of JSON, for the protocol envelope: the protocol
/// is one object per line, so the pretty writer cannot be used here.
fn compact(value: &JsonValue) -> String {
    let mut out = String::new();
    write_compact(&mut out, value);
    out
}

fn write_compact(out: &mut String, value: &JsonValue) {
    match value {
        JsonValue::Object(object) => {
            out.push('{');
            for (index, (key, member)) in object.entries().iter().enumerate() {
                if index > 0 {
                    out.push(',');
                }
                write_quoted(out, key);
                out.push(':');
                write_compact(out, member);
            }
            out.push('}');
        }
        JsonValue::Array(items) => {
            out.push('[');
            for (index, item) in items.iter().enumerate() {
                if index > 0 {
                    out.push(',');
                }
                write_compact(out, item);
            }
            out.push(']');
        }
        JsonValue::String(string) => write_quoted(out, string),
        JsonValue::Number(number) => out.push_str(&json::number_to_json(number)),
        JsonValue::Bool(flag) => out.push_str(if *flag { "true" } else { "false" }),
        JsonValue::Null => out.push_str("null"),
    }
}

fn write_quoted(out: &mut String, value: &str) {
    out.push('"');
    for character in value.chars() {
        match character {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{8}' => out.push_str("\\b"),
            '\u{c}' => out.push_str("\\f"),
            other if (other as u32) < 32 => {
                out.push_str(&format!("\\u{:04x}", other as u32));
            }
            other => out.push(other),
        }
    }
    out.push('"');
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request(line: &str) -> String {
        match handle_line(line) {
            Reply::One(response) => compact(&response),
            _ => String::new(),
        }
    }

    #[test]
    fn initialize_names_the_protocol_and_the_server() {
        let answer = request(r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}"#);
        assert!(answer.contains("\"protocolVersion\":\"2024-11-05\""));
        assert!(answer.contains("\"name\":\"runfile-notation\""));
        assert!(answer.contains("\"tools\":{}"));
    }

    #[test]
    fn a_notification_gets_no_answer() {
        assert!(matches!(
            handle_line(r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#),
            Reply::None
        ));
        assert!(matches!(
            handle_line(r#"{"jsonrpc":"2.0","method":"exit"}"#),
            Reply::Stop
        ));
    }

    #[test]
    fn ping_answers_an_empty_result() {
        assert_eq!(
            request(r#"{"jsonrpc":"2.0","id":2,"method":"ping"}"#),
            r#"{"jsonrpc":"2.0","id":2,"result":{}}"#
        );
    }

    #[test]
    fn an_unknown_method_is_refused_not_answered() {
        let answer = request(r#"{"jsonrpc":"2.0","id":3,"method":"nope"}"#);
        assert!(answer.contains("\"error\""));
        assert!(answer.contains("-32601"));
    }

    #[test]
    fn broken_json_is_a_parse_error() {
        let answer = request("{not json");
        assert!(answer.contains("-32700"));
        assert!(answer.contains("\"id\":null"));
    }

    #[test]
    fn every_tool_is_listed_with_a_schema() {
        let answer = request(r#"{"jsonrpc":"2.0","id":4,"method":"tools/list"}"#);
        for name in [
            "runfile_parse",
            "runfile_validate",
            "runfile_query",
            "orchestration_read",
            "orchestration_state",
            "orchestration_render",
        ] {
            assert!(answer.contains(name), "{name} is missing");
        }
        assert!(answer.contains("\"inputSchema\""));
    }

    #[test]
    fn a_parse_call_reads_text_and_lists_elements() {
        let arguments = r#"{"text":"title start\nA page\ntitle end\n"}"#;
        let line = format!(
            r#"{{"jsonrpc":"2.0","id":5,"method":"tools/call","params":{{"name":"runfile_parse","arguments":{arguments}}}}}"#
        );
        let answer = request(&line);
        assert!(answer.contains("\"isError\":false"));
        assert!(answer.contains("title"));
    }

    #[test]
    fn a_call_without_its_argument_is_an_error() {
        let line = r#"{"jsonrpc":"2.0","id":6,"method":"tools/call","params":{"name":"runfile_validate","arguments":{}}}"#;
        let answer = request(line);
        assert!(answer.contains("\"isError\":true"));
        assert!(answer.contains("path is required"));
    }

    #[test]
    fn the_compact_writer_keeps_one_line() {
        let value = object_of(vec![
            ("a", text("one\ntwo")),
            ("b", array(vec![JsonValue::Bool(true), JsonValue::Null])),
        ]);
        let line = compact(&value);
        assert!(!line.contains('\n'));
        assert_eq!(
            json::parse_json(&line).unwrap(),
            value,
            "the line reads back as the same value"
        );
    }
}
