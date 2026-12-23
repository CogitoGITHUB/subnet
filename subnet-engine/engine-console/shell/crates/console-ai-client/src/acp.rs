//! The ACP payloads this client sends and understands.
//!
//! Every type here is a plain record with a `from_json` reader, so the wire
//! shape is stated once, next to the field it names. Unknown fields are
//! ignored on purpose: ACP grows, and a client that refused a new field would
//! break against a newer agent. An update kind nobody here knows is kept whole
//! in [`SessionUpdate::Unknown`] rather than dropped.
//!
//! The protocol version this client speaks is [`PROTOCOL_VERSION`] (ACP v1).

use serde_json::{Value, json};

/// The ACP protocol version this client speaks.
pub const PROTOCOL_VERSION: u64 = 1;

/// The client's name, sent to the agent in `initialize`.
pub const CLIENT_NAME: &str = "console-ai-client";

/// The client's version, sent to the agent in `initialize`.
pub const CLIENT_VERSION: &str = env!("CARGO_PKG_VERSION");

/// Method and notification names, as the agent and client write them.
pub mod method {
    /// Client to agent: start the protocol.
    pub const INITIALIZE: &str = "initialize";
    /// Client to agent: create a conversation.
    pub const SESSION_NEW: &str = "session/new";
    /// Client to agent: continue an existing conversation.
    pub const SESSION_LOAD: &str = "session/load";
    /// Client to agent: send a prompt and stream the turn.
    pub const SESSION_PROMPT: &str = "session/prompt";
    /// Client to agent: stop the running turn.
    pub const SESSION_CANCEL: &str = "session/cancel";
    /// Client to agent: switch the session mode.
    pub const SESSION_SET_MODE: &str = "session/set_mode";
    /// Agent to client: stream one piece of the turn.
    pub const SESSION_UPDATE: &str = "session/update";
    /// Agent to client: ask the user to approve something.
    pub const SESSION_REQUEST_PERMISSION: &str = "session/request_permission";
    /// Agent to client: read a file.
    pub const FS_READ_TEXT_FILE: &str = "fs/read_text_file";
    /// Agent to client: write a file.
    pub const FS_WRITE_TEXT_FILE: &str = "fs/write_text_file";
    /// Agent to client: the prefix of every terminal method.
    pub const TERMINAL_PREFIX: &str = "terminal/";
}

/// What the agent says about itself in the initialize answer.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AgentInfo {
    /// The agent's name, such as `OpenCode`.
    pub name: String,
    /// The agent's version.
    pub version: String,
}

impl AgentInfo {
    /// Read an agent info, if the value is one.
    pub fn from_json(value: &Value) -> Option<Self> {
        Some(Self {
            name: value.get("name")?.as_str()?.to_string(),
            version: value
                .get("version")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string(),
        })
    }
}

/// One way the agent can authenticate the user.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AuthMethod {
    /// The method's id.
    pub id: String,
    /// The method's name, shown to the user.
    pub name: String,
    /// What the user has to do.
    pub description: Option<String>,
}

/// The answer to `initialize`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct InitializeResult {
    /// The protocol version the agent agreed to speak.
    pub protocol_version: u64,
    /// The agent's name and version, when it says.
    pub agent_info: Option<AgentInfo>,
    /// The ways to log in, when the agent asks for one.
    pub auth_methods: Vec<AuthMethod>,
    /// The capabilities the agent reported, kept raw.
    pub capabilities: Value,
}

impl InitializeResult {
    /// Read an initialize answer.
    pub fn from_json(value: &Value) -> Self {
        Self {
            protocol_version: value
                .get("protocolVersion")
                .and_then(Value::as_u64)
                .unwrap_or(PROTOCOL_VERSION),
            agent_info: value.get("agentInfo").and_then(AgentInfo::from_json),
            auth_methods: value
                .get("authMethods")
                .and_then(Value::as_array)
                .map(|methods| {
                    methods
                        .iter()
                        .map(|method| AuthMethod {
                            id: string(method, "id"),
                            name: string(method, "name"),
                            description: method
                                .get("description")
                                .and_then(Value::as_str)
                                .map(str::to_string),
                        })
                        .collect()
                })
                .unwrap_or_default(),
            capabilities: value
                .get("agentCapabilities")
                .cloned()
                .unwrap_or(Value::Null),
        }
    }
}

/// One choice of a config option.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ConfigOptionChoice {
    /// The value sent back to the agent.
    pub value: String,
    /// The label shown to the user.
    pub name: String,
    /// What the choice does.
    pub description: Option<String>,
}

/// One selectable setting of a session, such as the model or the mode.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ConfigOption {
    /// The setting's id, such as `model`.
    pub id: String,
    /// The setting's label.
    pub name: String,
    /// The setting's group, such as `model` or `mode`.
    pub category: Option<String>,
    /// The value in effect.
    pub current_value: String,
    /// Every value the agent offers.
    pub options: Vec<ConfigOptionChoice>,
}

impl ConfigOption {
    /// Read one config option.
    pub fn from_json(value: &Value) -> Option<Self> {
        Some(Self {
            id: value.get("id")?.as_str()?.to_string(),
            name: value
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string(),
            category: value
                .get("category")
                .and_then(Value::as_str)
                .map(str::to_string),
            current_value: value
                .get("currentValue")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string(),
            options: value
                .get("options")
                .and_then(Value::as_array)
                .map(|options| {
                    options
                        .iter()
                        .map(|option| ConfigOptionChoice {
                            value: string(option, "value"),
                            name: string(option, "name"),
                            description: option
                                .get("description")
                                .and_then(Value::as_str)
                                .map(str::to_string),
                        })
                        .collect()
                })
                .unwrap_or_default(),
        })
    }

    /// Every config option in a JSON array.
    pub fn list_from_json(value: Option<&Value>) -> Vec<Self> {
        value
            .and_then(Value::as_array)
            .map(|options| options.iter().filter_map(ConfigOption::from_json).collect())
            .unwrap_or_default()
    }
}

/// One session mode the agent offers.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SessionMode {
    /// The mode's id.
    pub id: String,
    /// The mode's label.
    pub name: String,
    /// What the mode does.
    pub description: Option<String>,
}

/// The modes of a session and the one in effect.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SessionModes {
    /// The mode in effect.
    pub current_mode_id: String,
    /// Every mode the agent offers.
    pub available_modes: Vec<SessionMode>,
}

impl SessionModes {
    /// Read the `modes` field of a session answer.
    pub fn from_json(value: &Value) -> Option<Self> {
        Some(Self {
            current_mode_id: value.get("currentModeId")?.as_str()?.to_string(),
            available_modes: value
                .get("availableModes")
                .and_then(Value::as_array)
                .map(|modes| {
                    modes
                        .iter()
                        .map(|mode| SessionMode {
                            id: string(mode, "id"),
                            name: string(mode, "name"),
                            description: mode
                                .get("description")
                                .and_then(Value::as_str)
                                .map(str::to_string),
                        })
                        .collect()
                })
                .unwrap_or_default(),
        })
    }
}

/// The answer to `session/new`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SessionNewResult {
    /// The id every later request about this conversation carries.
    pub session_id: String,
    /// The settings the agent exposes, such as the model and the mode.
    pub config_options: Vec<ConfigOption>,
    /// The modes, when the agent reports them the older way.
    pub modes: Option<SessionModes>,
}

impl SessionNewResult {
    /// Read a session answer.
    pub fn from_json(value: &Value) -> Self {
        Self {
            session_id: string(value, "sessionId"),
            config_options: ConfigOption::list_from_json(value.get("configOptions")),
            modes: value.get("modes").and_then(SessionModes::from_json),
        }
    }
}

/// What one turn cost, as the prompt answer reports it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TokenUsage {
    /// Tokens sent to the model.
    pub input_tokens: u64,
    /// Tokens the model wrote.
    pub output_tokens: u64,
    /// Tokens in the whole conversation.
    pub total_tokens: u64,
    /// Tokens the model spent thinking.
    pub thought_tokens: u64,
    /// Input tokens served from cache.
    pub cached_read_tokens: u64,
}

impl TokenUsage {
    /// Read a usage object.
    pub fn from_json(value: &Value) -> Self {
        Self {
            input_tokens: number(value, "inputTokens"),
            output_tokens: number(value, "outputTokens"),
            total_tokens: number(value, "totalTokens"),
            thought_tokens: number(value, "thoughtTokens"),
            cached_read_tokens: number(value, "cachedReadTokens"),
        }
    }
}

/// A price in one currency.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Cost {
    /// The amount.
    pub amount: f64,
    /// The currency, such as `USD`.
    pub currency: String,
}

/// How full the context is, as `usage_update` reports it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ContextUsage {
    /// Tokens used.
    pub used: u64,
    /// Tokens the context can hold.
    pub size: u64,
    /// What the turn cost so far.
    pub cost: Option<Cost>,
}

impl ContextUsage {
    /// Read a usage update.
    pub fn from_json(value: &Value) -> Self {
        Self {
            used: number(value, "used"),
            size: number(value, "size"),
            cost: value.get("cost").and_then(|cost| {
                Some(Cost {
                    amount: cost.get("amount").and_then(Value::as_f64)?,
                    currency: cost
                        .get("currency")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_string(),
                })
            }),
        }
    }
}

/// The answer to `session/prompt`: why the turn ended and what it cost.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PromptResult {
    /// Why the turn ended: `end_turn`, `cancelled`, `max_tokens`, ...
    pub stop_reason: String,
    /// The tokens the turn used, when the agent reports them.
    pub usage: Option<TokenUsage>,
}

impl PromptResult {
    /// Read a prompt answer.
    pub fn from_json(value: &Value) -> Self {
        Self {
            stop_reason: value
                .get("stopReason")
                .and_then(Value::as_str)
                .unwrap_or("unknown")
                .to_string(),
            usage: value.get("usage").map(TokenUsage::from_json),
        }
    }
}

/// One chunk of message content.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ContentChunk {
    /// The content kind: `text`, `image`, `audio`, `resource`, ...
    pub kind: String,
    /// The text, when the kind is text.
    pub text: Option<String>,
    /// The chunk as the agent sent it, for kinds this client does not read.
    pub raw: Value,
}

impl ContentChunk {
    /// Read a content block.
    pub fn from_json(value: &Value) -> Self {
        Self {
            kind: value
                .get("type")
                .and_then(Value::as_str)
                .unwrap_or("unknown")
                .to_string(),
            text: value
                .get("text")
                .and_then(Value::as_str)
                .map(str::to_string),
            raw: value.clone(),
        }
    }
}

/// A path a tool call touched.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ToolLocation {
    /// The path.
    pub path: String,
    /// The first line, when the agent names one.
    pub line: Option<u64>,
}

/// One tool call, as the agent first reports it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ToolCall {
    /// The id shared by the call and all its updates.
    pub id: String,
    /// The tool's name, such as `write`.
    pub name: String,
    /// The short title, often the command or the file.
    pub title: String,
    /// The kind: `read`, `edit`, `execute`, `search`, ...
    pub kind: String,
    /// The status: `pending`, `in_progress`, `completed`, `failed`.
    pub status: String,
    /// The paths it touches.
    pub locations: Vec<ToolLocation>,
    /// The arguments as the agent sent them.
    pub raw_input: Value,
}

impl ToolCall {
    /// Read a `tool_call` update.
    pub fn from_json(value: &Value) -> Self {
        Self {
            id: string(value, "toolCallId"),
            name: string(value, "name"),
            title: string(value, "title"),
            kind: string(value, "kind"),
            status: string(value, "status"),
            locations: locations(value),
            raw_input: value.get("rawInput").cloned().unwrap_or(Value::Null),
        }
    }
}

/// A later report about a tool call: its status, its output, its diff.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ToolCallUpdate {
    /// The id of the call it updates.
    pub id: String,
    /// The status, when it changed.
    pub status: Option<String>,
    /// The title, when it changed.
    pub title: Option<String>,
    /// The kind, when it changed.
    pub kind: Option<String>,
    /// The paths it touches.
    pub locations: Vec<ToolLocation>,
    /// The arguments, when they are known now.
    pub raw_input: Value,
    /// The output as text, gathered from the content blocks.
    pub content: String,
    /// The output as the agent sent it.
    pub raw_output: Value,
}

impl ToolCallUpdate {
    /// Read a `tool_call_update` update.
    pub fn from_json(value: &Value) -> Self {
        Self {
            id: string(value, "toolCallId"),
            status: value
                .get("status")
                .and_then(Value::as_str)
                .map(str::to_string),
            title: value
                .get("title")
                .and_then(Value::as_str)
                .map(str::to_string),
            kind: value.get("kind").and_then(Value::as_str).map(str::to_string),
            locations: locations(value),
            raw_input: value.get("rawInput").cloned().unwrap_or(Value::Null),
            content: content_text(value.get("content")),
            raw_output: value.get("rawOutput").cloned().unwrap_or(Value::Null),
        }
    }
}

/// One entry of the agent's plan.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PlanEntry {
    /// What the step is.
    pub content: String,
    /// `high`, `medium` or `low`.
    pub priority: String,
    /// `pending`, `in_progress` or `completed`.
    pub status: String,
}

/// One command the agent offers.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AvailableCommand {
    /// The command's name.
    pub name: String,
    /// What it does.
    pub description: String,
}

/// One piece of the agent's stream, read from a `session/update`.
#[derive(Debug, Clone, PartialEq)]
pub enum SessionUpdate {
    /// A chunk of the agent's answer.
    MessageChunk(ContentChunk),
    /// A chunk of the agent's reasoning.
    ThoughtChunk(ContentChunk),
    /// A chunk of what the user sent, echoed by the agent.
    UserMessageChunk(ContentChunk),
    /// A tool call started.
    ToolCall(ToolCall),
    /// A tool call changed.
    ToolCallUpdate(ToolCallUpdate),
    /// The plan, whole, each time.
    Plan(Vec<PlanEntry>),
    /// The commands the agent offers.
    AvailableCommands(Vec<AvailableCommand>),
    /// The mode changed.
    CurrentMode { mode_id: String },
    /// The config options changed.
    ConfigOptions(Vec<ConfigOption>),
    /// How full the context is.
    Usage(ContextUsage),
    /// An update kind this client does not know, kept whole.
    Unknown { kind: String, raw: Value },
}

impl SessionUpdate {
    /// Read the `update` object of a `session/update` notification.
    pub fn from_json(value: &Value) -> Self {
        let kind = value
            .get("sessionUpdate")
            .and_then(Value::as_str)
            .unwrap_or("unknown");
        match kind {
            "agent_message_chunk" => Self::MessageChunk(chunk(value)),
            "agent_thought_chunk" => Self::ThoughtChunk(chunk(value)),
            "user_message_chunk" => Self::UserMessageChunk(chunk(value)),
            "tool_call" => Self::ToolCall(ToolCall::from_json(value)),
            "tool_call_update" => Self::ToolCallUpdate(ToolCallUpdate::from_json(value)),
            "plan" => Self::Plan(
                value
                    .get("entries")
                    .and_then(Value::as_array)
                    .map(|entries| {
                        entries
                            .iter()
                            .map(|entry| PlanEntry {
                                content: string(entry, "content"),
                                priority: string(entry, "priority"),
                                status: string(entry, "status"),
                            })
                            .collect()
                    })
                    .unwrap_or_default(),
            ),
            "available_commands_update" => Self::AvailableCommands(
                value
                    .get("availableCommands")
                    .and_then(Value::as_array)
                    .map(|commands| {
                        commands
                            .iter()
                            .map(|command| AvailableCommand {
                                name: string(command, "name"),
                                description: string(command, "description"),
                            })
                            .collect()
                    })
                    .unwrap_or_default(),
            ),
            "current_mode_update" => Self::CurrentMode {
                mode_id: string(value, "currentModeId"),
            },
            "config_option_update" => {
                Self::ConfigOptions(ConfigOption::list_from_json(value.get("configOptions")))
            }
            "usage_update" => Self::Usage(ContextUsage::from_json(value)),
            other => Self::Unknown {
                kind: other.to_string(),
                raw: value.clone(),
            },
        }
    }

    /// The update kind's wire name.
    pub fn kind(&self) -> &str {
        match self {
            Self::MessageChunk(_) => "agent_message_chunk",
            Self::ThoughtChunk(_) => "agent_thought_chunk",
            Self::UserMessageChunk(_) => "user_message_chunk",
            Self::ToolCall(_) => "tool_call",
            Self::ToolCallUpdate(_) => "tool_call_update",
            Self::Plan(_) => "plan",
            Self::AvailableCommands(_) => "available_commands_update",
            Self::CurrentMode { .. } => "current_mode_update",
            Self::ConfigOptions(_) => "config_option_update",
            Self::Usage(_) => "usage_update",
            Self::Unknown { kind, .. } => kind,
        }
    }
}

/// One option of a permission request.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PermissionOption {
    /// The id sent back in the answer.
    pub option_id: String,
    /// The label shown to the user.
    pub name: String,
    /// The kind: `allow_once`, `allow_always`, `reject_once`, `reject_always`.
    pub kind: String,
}

impl PermissionOption {
    /// Whether this option lets the action happen.
    pub fn allows(&self) -> bool {
        self.kind.starts_with("allow")
    }
}

/// A request from the agent for the user's approval.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PermissionRequest {
    /// The session it belongs to.
    pub session_id: String,
    /// The tool call it asks about.
    pub tool_call: ToolCallUpdate,
    /// The options the user may choose.
    pub options: Vec<PermissionOption>,
}

impl PermissionRequest {
    /// Read the params of a `session/request_permission` request.
    pub fn from_json(value: &Value) -> Self {
        Self {
            session_id: string(value, "sessionId"),
            tool_call: value
                .get("toolCall")
                .map(ToolCallUpdate::from_json)
                .unwrap_or_default(),
            options: value
                .get("options")
                .and_then(Value::as_array)
                .map(|options| {
                    options
                        .iter()
                        .map(|option| PermissionOption {
                            option_id: string(option, "optionId"),
                            name: string(option, "name"),
                            kind: string(option, "kind"),
                        })
                        .collect()
                })
                .unwrap_or_default(),
        }
    }

    /// The first option of a kind, such as `allow_once`.
    pub fn option_of_kind(&self, kind: &str) -> Option<&PermissionOption> {
        self.options.iter().find(|option| option.kind == kind)
    }
}

/// The params of an `fs/read_text_file` or `fs/write_text_file` request.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FsRequest {
    /// The session it belongs to.
    pub session_id: String,
    /// The file.
    pub path: String,
    /// For a read: the file text, when the agent sent it.
    pub content: Option<String>,
    /// For a read: the first line to read, 1-based.
    pub line: Option<u64>,
    /// For a read: how many lines to read.
    pub limit: Option<u64>,
}

impl FsRequest {
    /// Read the params of an fs request.
    pub fn from_json(value: &Value) -> Self {
        Self {
            session_id: string(value, "sessionId"),
            path: string(value, "path"),
            content: value
                .get("content")
                .and_then(Value::as_str)
                .map(str::to_string),
            line: value.get("line").and_then(Value::as_u64),
            limit: value.get("limit").and_then(Value::as_u64),
        }
    }
}

/// The initialize params this client sends.
pub fn initialize_params(read_files: bool, write_files: bool) -> Value {
    json!({
        "protocolVersion": PROTOCOL_VERSION,
        "clientCapabilities": {
            "fs": {
                "readTextFile": read_files,
                "writeTextFile": write_files,
            },
            "terminal": false,
        },
        "clientInfo": {
            "name": CLIENT_NAME,
            "version": CLIENT_VERSION,
        },
    })
}

fn chunk(value: &Value) -> ContentChunk {
    value
        .get("content")
        .map(ContentChunk::from_json)
        .unwrap_or_default()
}

fn locations(value: &Value) -> Vec<ToolLocation> {
    value
        .get("locations")
        .and_then(Value::as_array)
        .map(|locations| {
            locations
                .iter()
                .map(|location| ToolLocation {
                    path: string(location, "path"),
                    line: location.get("line").and_then(Value::as_u64),
                })
                .collect()
        })
        .unwrap_or_default()
}

fn content_text(value: Option<&Value>) -> String {
    let Some(items) = value.and_then(Value::as_array) else {
        return String::new();
    };
    let mut out = String::new();
    for item in items {
        let body = item.get("content").unwrap_or(item);
        match body.get("type").and_then(Value::as_str) {
            Some("text") => {
                if let Some(text) = body.get("text").and_then(Value::as_str) {
                    out.push_str(text);
                }
            }
            Some("diff") => {
                out.push_str(&format!(
                    "--- {}\n+++ {}\n",
                    body.get("path").and_then(Value::as_str).unwrap_or("?"),
                    body.get("path").and_then(Value::as_str).unwrap_or("?")
                ));
                if let Some(old) = body.get("oldText").and_then(Value::as_str) {
                    for line in old.lines() {
                        out.push_str(&format!("-{line}\n"));
                    }
                }
                if let Some(new) = body.get("newText").and_then(Value::as_str) {
                    for line in new.lines() {
                        out.push_str(&format!("+{line}\n"));
                    }
                }
            }
            _ => {}
        }
    }
    out
}

fn string(value: &Value, key: &str) -> String {
    value
        .get(key)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

fn number(value: &Value, key: &str) -> u64 {
    value.get(key).and_then(Value::as_u64).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn an_initialize_answer_is_read() {
        let value = json!({
            "protocolVersion": 1,
            "agentCapabilities": { "loadSession": true },
            "authMethods": [{ "id": "login", "name": "Log in", "description": "Run opencode auth login" }],
            "agentInfo": { "name": "OpenCode", "version": "2.1.4" }
        });
        let read = InitializeResult::from_json(&value);
        assert_eq!(read.protocol_version, 1);
        assert_eq!(read.agent_info.map(|info| info.name), Some("OpenCode".to_string()));
        assert_eq!(read.auth_methods.len(), 1);
    }

    #[test]
    fn a_session_answer_carries_the_model_options() {
        let value = json!({
            "sessionId": "ses_1",
            "configOptions": [{
                "id": "model", "name": "Model", "category": "model", "type": "select",
                "currentValue": "opencode/big-pickle",
                "options": [{ "value": "opencode/big-pickle", "name": "Big Pickle" }]
            }]
        });
        let read = SessionNewResult::from_json(&value);
        assert_eq!(read.session_id, "ses_1");
        assert_eq!(read.config_options[0].id, "model");
        assert_eq!(read.config_options[0].current_value, "opencode/big-pickle");
        assert_eq!(read.config_options[0].options[0].name, "Big Pickle");
    }

    #[test]
    fn a_message_chunk_keeps_its_text() {
        let value = json!({ "sessionUpdate": "agent_message_chunk", "messageId": "m1", "content": { "type": "text", "text": "hello" } });
        match SessionUpdate::from_json(&value) {
            SessionUpdate::MessageChunk(chunk) => assert_eq!(chunk.text.as_deref(), Some("hello")),
            other => panic!("expected a message chunk, got {other:?}"),
        }
    }

    #[test]
    fn a_tool_call_and_its_update_share_an_id() {
        let call = json!({ "sessionUpdate": "tool_call", "toolCallId": "t1", "name": "write", "title": "write", "kind": "edit", "status": "pending", "locations": [], "rawInput": {} });
        let update = json!({ "sessionUpdate": "tool_call_update", "toolCallId": "t1", "status": "completed", "content": [{ "type": "content", "content": { "type": "text", "text": "done" } }] });
        match SessionUpdate::from_json(&call) {
            SessionUpdate::ToolCall(call) => assert_eq!(call.id, "t1"),
            other => panic!("expected a tool call, got {other:?}"),
        }
        match SessionUpdate::from_json(&update) {
            SessionUpdate::ToolCallUpdate(update) => {
                assert_eq!(update.id, "t1");
                assert_eq!(update.status.as_deref(), Some("completed"));
                assert_eq!(update.content, "done");
            }
            other => panic!("expected a tool call update, got {other:?}"),
        }
    }

    #[test]
    fn a_plan_is_a_list_of_steps() {
        let value = json!({ "sessionUpdate": "plan", "entries": [{ "content": "read", "priority": "high", "status": "pending" }] });
        match SessionUpdate::from_json(&value) {
            SessionUpdate::Plan(entries) => assert_eq!(entries[0].content, "read"),
            other => panic!("expected a plan, got {other:?}"),
        }
    }

    #[test]
    fn a_permission_request_names_its_options() {
        let value = json!({
            "sessionId": "s1",
            "toolCall": { "toolCallId": "t1", "title": "write hello.txt" },
            "options": [
                { "optionId": "once", "name": "Allow once", "kind": "allow_once" },
                { "optionId": "no", "name": "Reject", "kind": "reject_once" }
            ]
        });
        let request = PermissionRequest::from_json(&value);
        assert_eq!(request.tool_call.title.as_deref(), Some("write hello.txt"));
        assert_eq!(request.option_of_kind("allow_once").map(|o| o.option_id.as_str()), Some("once"));
    }

    #[test]
    fn an_unknown_update_is_kept_whole() {
        let value = json!({ "sessionUpdate": "something_new", "detail": 4 });
        match SessionUpdate::from_json(&value) {
            SessionUpdate::Unknown { kind, raw } => {
                assert_eq!(kind, "something_new");
                assert_eq!(raw["detail"], 4);
            }
            other => panic!("expected an unknown update, got {other:?}"),
        }
    }
}
