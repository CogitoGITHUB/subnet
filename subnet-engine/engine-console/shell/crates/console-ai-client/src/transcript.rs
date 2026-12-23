//! The transcript: every event of a conversation, kept in order.
//!
//! A [`Transcript`] is what a UI shows and what a saved conversation holds.
//! It collects the streamed pieces of each turn -- answers, thoughts, tool
//! calls, permission asks -- without knowing how to draw them, and it writes
//! itself as runfile blocks: a `prompt`, `answer`, `thought`, `tool` or
//! `permission` block per piece, the same blocks the `ai` filetype allows.
//!
//! A permission decision is not in the event stream: the user makes it
//! through the responder, and the UI records it with
//! [`Transcript::record_permission`]. Until then the request is kept with no
//! decision.

use crate::acp::{
    PermissionOption, PermissionRequest, PlanEntry, SessionUpdate, TokenUsage, ToolCall,
    ToolCallUpdate,
};
use crate::client::Event;

/// One tool call, followed from its start to its last update.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ToolRecord {
    /// The id shared by the call and its updates.
    pub id: String,
    /// The tool's name, such as `write`.
    pub name: String,
    /// The short title, often the command or the file.
    pub title: String,
    /// The kind: `read`, `edit`, `execute`, `search`, ...
    pub kind: String,
    /// `pending`, `in_progress`, `completed` or `failed`.
    pub status: String,
    /// The paths it touched.
    pub locations: Vec<String>,
    /// The arguments as the agent sent them.
    pub raw_input: serde_json::Value,
    /// The output as text.
    pub content: String,
}

/// One permission request and, once the user chose, its decision.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PermissionRecord {
    /// What the agent asked about.
    pub title: String,
    /// The options the user could pick.
    pub options: Vec<PermissionOption>,
    /// The option id the user picked, or `cancelled`.
    pub decision: Option<String>,
}

/// One piece of a turn, in the order it happened.
#[derive(Debug, Clone, PartialEq)]
pub enum Piece {
    /// A chunk of the agent's answer.
    Answer(String),
    /// A chunk of the agent's reasoning.
    Thought(String),
    /// A tool call and its updates.
    Tool(ToolRecord),
    /// A permission ask and its decision.
    Permission(PermissionRecord),
    /// The agent's plan, whole each time it changed.
    Plan(Vec<PlanEntry>),
}

/// One prompt and everything the agent did for it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Turn {
    /// What the user asked.
    pub prompt: String,
    /// Everything that came after, in order.
    pub pieces: Vec<Piece>,
    /// Why the turn ended, once it did.
    pub stop_reason: Option<String>,
    /// What it cost, when the agent said.
    pub usage: Option<TokenUsage>,
}

impl Turn {
    /// The answer text, all answer pieces joined.
    pub fn answer(&self) -> String {
        let mut out = String::new();
        for piece in &self.pieces {
            if let Piece::Answer(text) = piece {
                out.push_str(text);
            }
        }
        out
    }

    /// The reasoning text, all thought pieces joined.
    pub fn thoughts(&self) -> String {
        let mut out = String::new();
        for piece in &self.pieces {
            if let Piece::Thought(text) = piece {
                out.push_str(text);
            }
        }
        out
    }

    /// Every tool call of the turn.
    pub fn tools(&self) -> Vec<&ToolRecord> {
        self.pieces
            .iter()
            .filter_map(|piece| match piece {
                Piece::Tool(tool) => Some(tool),
                _ => None,
            })
            .collect()
    }

    /// Whether the turn is over.
    pub fn finished(&self) -> bool {
        self.stop_reason.is_some()
    }

    fn push_text(&mut self, answer: bool, text: &str) {
        let same_kind = matches!(
            (answer, self.pieces.last()),
            (true, Some(Piece::Answer(_))) | (false, Some(Piece::Thought(_)))
        );
        if same_kind {
            if let Some(piece) = self.pieces.last_mut() {
                match piece {
                    Piece::Answer(current) | Piece::Thought(current) => current.push_str(text),
                    _ => {}
                }
            }
        } else if answer {
            self.pieces.push(Piece::Answer(text.to_string()));
        } else {
            self.pieces.push(Piece::Thought(text.to_string()));
        }
    }
}

/// A whole conversation, turn by turn.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Transcript {
    turns: Vec<Turn>,
}

impl Transcript {
    /// An empty transcript.
    pub fn new() -> Self {
        Self::default()
    }

    /// Every turn, oldest first.
    pub fn turns(&self) -> &[Turn] {
        &self.turns
    }

    /// The turn in progress, or the last one.
    pub fn current(&self) -> Option<&Turn> {
        self.turns.last()
    }

    /// Start a turn: call it when the prompt is sent.
    pub fn begin_prompt(&mut self, prompt: impl Into<String>) {
        self.turns.push(Turn {
            prompt: prompt.into(),
            ..Turn::default()
        });
    }

    /// Fold one event into the transcript. Events about no turn (initialize,
    /// session creation, stderr) are ignored.
    pub fn apply(&mut self, event: &Event) {
        match event {
            Event::Update { update, .. } => self.apply_update(update),
            Event::PermissionRequest { request, .. } => self.apply_permission(request),
            Event::PromptFinished(result) => {
                if let Some(turn) = self.turns.last_mut() {
                    turn.stop_reason = Some(result.stop_reason.clone());
                    turn.usage = result.usage.clone();
                }
            }
            _ => {}
        }
    }

    /// Fold one session update in. A turn in progress gets it; with no turn, one
    /// with an empty prompt is started, so nothing is lost.
    pub fn apply_update(&mut self, update: &SessionUpdate) {
        if self.turns.is_empty() {
            self.turns.push(Turn::default());
        }
        let Some(turn) = self.turns.last_mut() else {
            return;
        };
        match update {
            SessionUpdate::MessageChunk(chunk) => {
                if let Some(text) = &chunk.text {
                    turn.push_text(true, text)
                }
            }
            SessionUpdate::ThoughtChunk(chunk) => {
                if let Some(text) = &chunk.text {
                    turn.push_text(false, text)
                }
            }
            SessionUpdate::UserMessageChunk(chunk) => {
                // A loaded session replays the user's side too; the first
                // echo names the turn the transcript is rebuilding.
                if let Some(text) = &chunk.text
                    && turn.prompt.is_empty()
                {
                    turn.prompt = text.clone();
                }
            }
            SessionUpdate::ToolCall(call) => turn.pieces.push(Piece::Tool(tool_from_call(call))),
            SessionUpdate::ToolCallUpdate(update) => turn.apply_tool_update(update),
            SessionUpdate::Plan(entries) => turn.pieces.push(Piece::Plan(entries.clone())),
            SessionUpdate::AvailableCommands(_)
            | SessionUpdate::CurrentMode { .. }
            | SessionUpdate::ConfigOptions(_)
            | SessionUpdate::Usage(_)
            | SessionUpdate::Unknown { .. } => {}
        }
    }

    fn apply_permission(&mut self, request: &PermissionRequest) {
        if self.turns.is_empty() {
            self.turns.push(Turn::default());
        }
        if let Some(turn) = self.turns.last_mut() {
            turn.pieces.push(Piece::Permission(PermissionRecord {
                title: request.tool_call.title.clone().unwrap_or_default(),
                options: request.options.clone(),
                decision: None,
            }));
        }
    }

    /// Record the user's decision for the last permission request still open.
    pub fn record_permission(&mut self, option_id: impl Into<String>) -> bool {
        let option_id = option_id.into();
        for turn in self.turns.iter_mut().rev() {
            for piece in turn.pieces.iter_mut().rev() {
                if let Piece::Permission(record) = piece
                    && record.decision.is_none()
                {
                    record.decision = Some(option_id);
                    return true;
                }
            }
        }
        false
    }

    /// The transcript as runfile blocks: a title, then each turn's prompt and
    /// pieces. The text is a valid `ai` page.
    pub fn render_run(&self) -> String {
        let mut out = String::new();
        out.push_str("title start\nkind: ai\n");
        out.push_str(&format!("AI transcript: {} turn(s)\n", self.turns.len()));
        out.push_str("title end\n");

        for turn in &self.turns {
            if !turn.prompt.is_empty() {
                out.push_str("\nprompt start\n");
                out.push_str(&guarded("prompt", &turn.prompt));
                out.push_str("\nprompt end\n");
            }
            for piece in &turn.pieces {
                match piece {
                    Piece::Answer(text) => block(&mut out, "answer", "", text),
                    Piece::Thought(text) => block(&mut out, "thought", "", text),
                    Piece::Tool(tool) => {
                        let mut fields = String::new();
                        fields.push_str(&format!("tool: {}\n", one_line(&tool.name)));
                        fields.push_str(&format!("kind: {}\n", one_line(&tool.kind)));
                        fields.push_str(&format!("status: {}\n", one_line(&tool.status)));
                        if !tool.locations.is_empty() {
                            fields.push_str(&format!(
                                "locations: {}\n",
                                one_line(&tool.locations.join(" "))
                            ));
                        }
                        if !tool.raw_input.is_null() {
                            fields.push_str(&format!("args: {}\n", one_line(&tool.raw_input.to_string())));
                        }
                        block(&mut out, "tool", &fields, &tool.content);
                    }
                    Piece::Permission(permission) => {
                        let mut fields = String::new();
                        fields.push_str(&format!("request: {}\n", one_line(&permission.title)));
                        let options: Vec<String> = permission
                            .options
                            .iter()
                            .map(|option| format!("{}={}", option.kind, option.name))
                            .collect();
                        fields.push_str(&format!("options: {}\n", one_line(&options.join("; "))));
                        fields.push_str(&format!(
                            "decision: {}\n",
                            permission.decision.as_deref().unwrap_or("pending")
                        ));
                        block(&mut out, "permission", &fields, "");
                    }
                    Piece::Plan(entries) => {
                        let text: Vec<String> = entries
                            .iter()
                            .map(|entry| format!("[{}] {}", entry.status, entry.content))
                            .collect();
                        block(&mut out, "comment", "", &text.join("\n"));
                    }
                }
            }
        }
        out
    }

    /// The transcript as plain text, for a terminal or a log.
    pub fn render_text(&self) -> String {
        let mut out = String::new();
        for turn in &self.turns {
            if !turn.prompt.is_empty() {
                out.push_str(&format!("> {}\n", turn.prompt));
            }
            for piece in &turn.pieces {
                match piece {
                    Piece::Answer(text) => out.push_str(text),
                    Piece::Thought(text) => out.push_str(&format!("\n[thought] {text}")),
                    Piece::Tool(tool) => out.push_str(&format!(
                        "\n[tool {}] {} {}\n{}",
                        tool.status, tool.name, tool.title, tool.content
                    )),
                    Piece::Permission(permission) => out.push_str(&format!(
                        "\n[permission] {}\n",
                        permission.title
                    )),
                    Piece::Plan(entries) => {
                        for entry in entries {
                            out.push_str(&format!("\n[plan {}] {}", entry.status, entry.content));
                        }
                    }
                }
            }
            if let Some(reason) = &turn.stop_reason {
                out.push_str(&format!("\n[{reason}]\n"));
            }
        }
        out
    }
}

impl Turn {
    fn apply_tool_update(&mut self, update: &ToolCallUpdate) {
        let position = self.pieces.iter().position(
            |piece| matches!(piece, Piece::Tool(tool) if tool.id == update.id),
        );
        match position {
            Some(index) => {
                let Some(Piece::Tool(tool)) = self.pieces.get_mut(index) else {
                    return;
                };
                if let Some(status) = &update.status {
                    tool.status = status.clone();
                }
                if let Some(title) = &update.title {
                    tool.title = title.clone();
                }
                if let Some(kind) = &update.kind {
                    tool.kind = kind.clone();
                }
                if !update.locations.is_empty() {
                    tool.locations = update.locations.iter().map(|l| l.path.clone()).collect();
                }
                if !update.raw_input.is_null() {
                    tool.raw_input = update.raw_input.clone();
                }
                if !update.content.is_empty() {
                    if !tool.content.is_empty() {
                        tool.content.push('\n');
                    }
                    tool.content.push_str(&update.content);
                }
            }
            None => {
                // An update for a call that was never announced: keep it anyway.
                self.pieces.push(Piece::Tool(ToolRecord {
                    id: update.id.clone(),
                    status: update.status.clone().unwrap_or_default(),
                    title: update.title.clone().unwrap_or_default(),
                    kind: update.kind.clone().unwrap_or_default(),
                    locations: update.locations.iter().map(|l| l.path.clone()).collect(),
                    raw_input: update.raw_input.clone(),
                    content: update.content.clone(),
                    ..ToolRecord::default()
                }));
            }
        }
    }
}

fn tool_from_call(call: &ToolCall) -> ToolRecord {
    ToolRecord {
        id: call.id.clone(),
        name: call.name.clone(),
        title: call.title.clone(),
        kind: call.kind.clone(),
        status: call.status.clone(),
        locations: call.locations.iter().map(|l| l.path.clone()).collect(),
        raw_input: call.raw_input.clone(),
        content: String::new(),
    }
}

/// Write one block: `<name> start`, the fields, the body, `<name> end`.
fn block(out: &mut String, name: &str, fields: &str, body: &str) {
    out.push('\n');
    out.push_str(name);
    out.push_str(" start\n");
    out.push_str(fields);
    if !body.is_empty() {
        out.push_str(&guarded(name, body));
        out.push('\n');
    }
    out.push_str(name);
    out.push_str(" end\n");
}

/// Prefix a line that would close (or open) the block early with one space, so
/// the body can never end its own block. The content keeps its words.
fn guarded(name: &str, text: &str) -> String {
    let mut out = String::new();
    for (index, line) in text.lines().enumerate() {
        if index > 0 {
            out.push('\n');
        }
        let trimmed = line.trim();
        if trimmed == format!("{name} start").as_str() || trimmed == format!("{name} end").as_str() {
            out.push(' ');
        }
        out.push_str(line);
    }
    out
}

/// One line: newlines become spaces, so a field stays a field.
fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::acp::ContentChunk;
    use serde_json::json;
    fn chunk(text: &str) -> ContentChunk {
        ContentChunk {
            kind: "text".to_string(),
            text: Some(text.to_string()),
            raw: json!({ "type": "text", "text": text }),
        }
    }

    fn update(update: SessionUpdate) -> Event {
        Event::Update {
            session_id: "s1".to_string(),
            update,
        }
    }

    #[test]
    fn chunks_join_and_tools_keep_their_order() {
        let mut transcript = Transcript::new();
        transcript.begin_prompt("write it");
        transcript.apply(&update(SessionUpdate::ThoughtChunk(chunk("thinking"))));
        transcript.apply(&update(SessionUpdate::ToolCall(ToolCall {
            id: "t1".to_string(),
            name: "write".to_string(),
            title: "write hello.txt".to_string(),
            kind: "edit".to_string(),
            status: "pending".to_string(),
            ..ToolCall::default()
        })));
        transcript.apply(&update(SessionUpdate::ToolCallUpdate(ToolCallUpdate {
            id: "t1".to_string(),
            status: Some("completed".to_string()),
            content: "done".to_string(),
            ..ToolCallUpdate::default()
        })));
        transcript.apply(&update(SessionUpdate::MessageChunk(chunk("he"))));
        transcript.apply(&update(SessionUpdate::MessageChunk(chunk("llo"))));

        let turn = transcript.current().expect("a turn");
        assert_eq!(turn.answer(), "hello");
        assert_eq!(turn.thoughts(), "thinking");
        assert_eq!(turn.tools()[0].status, "completed");
        assert_eq!(turn.tools()[0].content, "done");
        assert!(matches!(&turn.pieces[0], Piece::Thought(_)));
        assert!(matches!(&turn.pieces[1], Piece::Tool(_)));
    }

    #[test]
    fn a_replayed_user_message_names_an_empty_turn() {
        let mut transcript = Transcript::new();
        transcript.apply(&update(SessionUpdate::UserMessageChunk(chunk("hello"))));
        assert_eq!(
            transcript.current().map(|turn| turn.prompt.as_str()),
            Some("hello")
        );
    }

    #[test]
    fn a_permission_request_gets_the_users_decision() {
        let mut transcript = Transcript::new();
        transcript.begin_prompt("write");
        let request = PermissionRequest {
            session_id: "s1".to_string(),
            tool_call: ToolCallUpdate {
                title: Some("write hello.txt".to_string()),
                ..ToolCallUpdate::default()
            },
            options: vec![PermissionOption {
                option_id: "once".to_string(),
                name: "Allow once".to_string(),
                kind: "allow_once".to_string(),
            }],
        };
        transcript.apply_permission(&request);
        assert!(transcript.record_permission("once"));
        let rendered = transcript.render_run();
        assert!(rendered.contains("permission start"));
        assert!(rendered.contains("decision: once"));
    }

    #[test]
    fn the_run_text_holds_the_ai_blocks() {
        let mut transcript = Transcript::new();
        transcript.begin_prompt("say hi");
        transcript.apply(&update(SessionUpdate::MessageChunk(chunk("hi"))));
        transcript.apply(&Event::PromptFinished(crate::acp::PromptResult {
            stop_reason: "end_turn".to_string(),
            usage: None,
        }));
        let text = transcript.render_run();
        assert!(text.starts_with("title start\nkind: ai\n"));
        assert!(text.contains("\nprompt start\nsay hi\nprompt end\n"));
        assert!(text.contains("\nanswer start\nhi\nanswer end\n"));
        assert!(transcript.current().is_some_and(Turn::finished));
    }

    #[test]
    fn a_body_cannot_close_its_own_block() {
        let mut transcript = Transcript::new();
        transcript.begin_prompt("p");
        transcript.apply(&update(SessionUpdate::MessageChunk(chunk(
            "answer end\nnot really",
        ))));
        let text = transcript.render_run();
        assert!(text.contains(" answer end\nnot really"));
        assert_eq!(text.matches("\nanswer end\n").count(), 1);
    }

    #[test]
    fn text_rendering_is_readable() {
        let mut transcript = Transcript::new();
        transcript.begin_prompt("say hi");
        transcript.apply(&update(SessionUpdate::MessageChunk(chunk("hi"))));
        let text = transcript.render_text();
        assert!(text.contains("> say hi"));
        assert!(text.contains("hi"));
    }
}
