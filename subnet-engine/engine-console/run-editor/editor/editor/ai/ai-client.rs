//! The agent boundary of the editor's ai command.
//!
//! The ACP client is console-ai-client, a crate of its own. This module is the
//! seam the ai command talks to: it names the events a client streams and the
//! calls the editor makes, so the command is written once and the real client
//! is wired in at the end. Until it lands, [`Unavailable`] says so, and
//! [`Scripted`] replays a recorded event script for tests and for trying the
//! boxes without an agent.

use std::fs;
use std::path::Path;

use super::diff::Diff;

/// The id of a conversation with the agent.
pub type SessionId = String;

/// What kind of work a tool call does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToolKind {
    /// It edits the document.
    Edit,
    /// It reads something.
    Read,
    /// It runs a program.
    Run,
    /// Anything else.
    Other,
}

impl ToolKind {
    pub fn name(self) -> &'static str {
        match self {
            ToolKind::Edit => "edit",
            ToolKind::Read => "read",
            ToolKind::Run => "run",
            ToolKind::Other => "other",
        }
    }

    pub fn from_name(name: &str) -> Self {
        match name {
            "edit" => ToolKind::Edit,
            "read" => ToolKind::Read,
            "run" => ToolKind::Run,
            _ => ToolKind::Other,
        }
    }
}

/// Where a tool call stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToolStatus {
    Pending,
    Running,
    Completed,
    Failed,
}

impl ToolStatus {
    pub fn name(self) -> &'static str {
        match self {
            ToolStatus::Pending => "pending",
            ToolStatus::Running => "running",
            ToolStatus::Completed => "completed",
            ToolStatus::Failed => "failed",
        }
    }

    pub fn from_name(name: &str) -> Self {
        match name {
            "pending" => ToolStatus::Pending,
            "running" => ToolStatus::Running,
            "completed" => ToolStatus::Completed,
            "failed" => ToolStatus::Failed,
            _ => ToolStatus::Pending,
        }
    }
}

/// A tool call the agent made.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ToolCall {
    pub id: String,
    pub title: String,
    pub kind: ToolKind,
    pub status: ToolStatus,
}

/// A question the agent asks before it acts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PermissionRequest {
    /// The id the answer is sent back with.
    pub id: String,
    /// What the agent wants to do.
    pub question: String,
    /// The choices, the first one being the one an "allow" key picks.
    pub options: Vec<String>,
}

/// What an agent can send while it answers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AgentEvent {
    /// A chunk of the answer.
    Answer(String),
    /// A chunk of the agent's reasoning.
    Thought(String),
    /// A tool call the agent started.
    ToolCall(ToolCall),
    /// A change to a tool call already started, with the change it proposes.
    ToolCallUpdate {
        id: String,
        status: ToolStatus,
        diff: Option<Diff>,
    },
    /// The agent's plan.
    Plan(String),
    /// The agent asks permission for something.
    Permission(PermissionRequest),
    /// The tokens the agent has used so far.
    Usage { input: u64, output: u64 },
    /// The turn is over.
    Done,
    /// The turn failed.
    Failed(String),
}

/// Why an agent call could not be made.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AiError {
    /// No client is wired: the ACP client is not here yet.
    NoClient(String),
    /// The client was there and refused or broke.
    Failed(String),
}

impl std::fmt::Display for AiError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            AiError::NoClient(why) => write!(formatter, "no ai client: {why}"),
            AiError::Failed(why) => write!(formatter, "the ai client failed: {why}"),
        }
    }
}

impl std::error::Error for AiError {}

/// The calls the ai command makes on an agent.
///
/// A client is single threaded: the command polls it for events between the
/// keys it reads, so [`AgentClient::poll_event`] never blocks.
pub trait AgentClient {
    /// The agent's name, as the box title shows it.
    fn agent(&self) -> &str;
    /// The model's name, as the box title shows it.
    fn model(&self) -> &str;
    /// Opens a conversation.
    fn start(&mut self) -> Result<SessionId, AiError>;
    /// Sends a prompt into the conversation.
    fn prompt(&mut self, session: &SessionId, text: &str) -> Result<(), AiError>;
    /// The next event, or `None` while there is none yet.
    fn poll_event(&mut self) -> Option<AgentEvent>;
    /// Asks the agent to stop the turn it is working on.
    fn cancel(&mut self, session: &SessionId);
    /// Answers a permission request with one of its options.
    fn answer_permission(&mut self, request: &str, decision: &str);
}

/// The client that is not there yet.
///
/// It answers every call with the reason the ACP client is missing, so the
/// command and its boxes can be used and tested before the real client lands.
#[derive(Clone, Debug)]
pub struct Unavailable {
    agent: String,
    model: String,
    reason: String,
}

impl Unavailable {
    pub fn new(
        agent: impl Into<String>,
        model: impl Into<String>,
        reason: impl Into<String>,
    ) -> Self {
        Self {
            agent: agent.into(),
            model: model.into(),
            reason: reason.into(),
        }
    }
}

impl AgentClient for Unavailable {
    fn agent(&self) -> &str {
        &self.agent
    }

    fn model(&self) -> &str {
        &self.model
    }

    fn start(&mut self) -> Result<SessionId, AiError> {
        Err(AiError::NoClient(self.reason.clone()))
    }

    fn prompt(&mut self, _session: &SessionId, _text: &str) -> Result<(), AiError> {
        Err(AiError::NoClient(self.reason.clone()))
    }

    fn poll_event(&mut self) -> Option<AgentEvent> {
        None
    }

    fn cancel(&mut self, _session: &SessionId) {}

    fn answer_permission(&mut self, _request: &str, _decision: &str) {}
}

/// A client that replays a written script of events.
///
/// The script is one event per line, and the long ones use pipes between
/// their parts:
///
/// ```text
/// answer the answer text
/// thought the reasoning text
/// tool ID | TITLE | KIND
/// diff ID | LABEL
/// -a line before
/// +a line after
///  a line both have
/// end
/// permission ID | QUESTION | OPTION,OPTION
/// usage INPUT OUTPUT
/// done
/// fail WHY
/// ```
///
/// A `diff` runs until an `end` line; blank lines and lines starting with
/// `#` are skipped everywhere else.
#[derive(Clone, Debug)]
pub struct Scripted {
    agent: String,
    model: String,
    events: Vec<AgentEvent>,
    at: usize,
}

impl Scripted {
    pub fn from_text(text: &str) -> Result<Self, String> {
        let mut events = Vec::new();
        let lines: Vec<&str> = text.lines().collect();
        let mut i = 0;
        while i < lines.len() {
            let line = lines[i].trim_end();
            i += 1;
            if line.trim().is_empty() || line.trim_start().starts_with('#') {
                continue;
            }
            let (head, rest) = match line.split_once(' ') {
                Some((head, rest)) => (head, rest),
                None => (line, ""),
            };
            match head {
                "answer" => events.push(AgentEvent::Answer(rest.to_string())),
                "thought" => events.push(AgentEvent::Thought(rest.to_string())),
                "tool" => {
                    let parts = piped(rest);
                    events.push(AgentEvent::ToolCall(ToolCall {
                        id: parts.first().cloned().unwrap_or_default(),
                        title: parts.get(1).cloned().unwrap_or_default(),
                        kind: parts.get(2).map(|k| ToolKind::from_name(k)).unwrap_or(ToolKind::Other),
                        status: ToolStatus::Running,
                    }));
                }
                "diff" => {
                    let parts = piped(rest);
                    let id = parts.first().cloned().unwrap_or_default();
                    let label = parts.get(1).cloned().unwrap_or_else(|| id.clone());
                    let mut before = Vec::new();
                    let mut after = Vec::new();
                    while i < lines.len() && lines[i].trim_end() != "end" {
                        let text = lines[i].trim_end();
                        i += 1;
                        match text.chars().next() {
                            Some('-') => before.push(text[1..].to_string()),
                            Some('+') => after.push(text[1..].to_string()),
                            Some(' ') => {
                                let both = text[1..].to_string();
                                before.push(both.clone());
                                after.push(both);
                            }
                            _ => {
                                before.push(text.to_string());
                                after.push(text.to_string());
                            }
                        }
                    }
                    if i < lines.len() {
                        i += 1;
                    }
                    events.push(AgentEvent::ToolCallUpdate {
                        id,
                        status: ToolStatus::Completed,
                        diff: Some(Diff::new(
                            label,
                            before.join("\n"),
                            after.join("\n"),
                        )),
                    });
                }
                "permission" => {
                    let parts = piped(rest);
                    events.push(AgentEvent::Permission(PermissionRequest {
                        id: parts.first().cloned().unwrap_or_default(),
                        question: parts.get(1).cloned().unwrap_or_default(),
                        options: parts
                            .get(2)
                            .map(|options| options.split(',').map(str::to_string).collect())
                            .unwrap_or_default(),
                    }));
                }
                "usage" => {
                    let numbers: Vec<u64> = rest
                        .split_whitespace()
                        .filter_map(|number| number.parse().ok())
                        .collect();
                    events.push(AgentEvent::Usage {
                        input: numbers.first().copied().unwrap_or(0),
                        output: numbers.get(1).copied().unwrap_or(0),
                    });
                }
                "done" => events.push(AgentEvent::Done),
                "fail" => events.push(AgentEvent::Failed(rest.to_string())),
                other => return Err(format!("unknown script line: {other}")),
            }
        }
        Ok(Self {
            agent: "scripted".to_string(),
            model: "scripted".to_string(),
            events,
            at: 0,
        })
    }

    pub fn from_file(path: &Path) -> Result<Self, String> {
        let text = fs::read_to_string(path).map_err(|error| format!("{}: {error}", path.display()))?;
        Self::from_text(&text)
    }

    /// The events the script holds, for a test to check the parse.
    pub fn events(&self) -> &[AgentEvent] {
        &self.events
    }
}

/// The parts of a line between pipes, trimmed.
fn piped(text: &str) -> Vec<String> {
    text.split('|').map(|part| part.trim().to_string()).collect()
}

impl AgentClient for Scripted {
    fn agent(&self) -> &str {
        &self.agent
    }

    fn model(&self) -> &str {
        &self.model
    }

    fn start(&mut self) -> Result<SessionId, AiError> {
        self.at = 0;
        Ok("scripted".to_string())
    }

    fn prompt(&mut self, _session: &SessionId, _text: &str) -> Result<(), AiError> {
        Ok(())
    }

    fn poll_event(&mut self) -> Option<AgentEvent> {
        let event = self.events.get(self.at).cloned();
        if event.is_some() {
            self.at += 1;
        }
        event
    }

    fn cancel(&mut self, _session: &SessionId) {}

    fn answer_permission(&mut self, _request: &str, _decision: &str) {}
}

/// The agent named in the environment, "opencode" by default.
pub fn agent_from_environment() -> String {
    named("CONSOLE_AI_AGENT", "opencode")
}

/// The model named in the environment, "unknown" by default.
pub fn model_from_environment() -> String {
    named("CONSOLE_AI_MODEL", "unknown")
}

fn named(variable: &str, fallback: &str) -> String {
    match std::env::var(variable) {
        Ok(value) if !value.is_empty() => value,
        _ => fallback.to_string(),
    }
}

/// The client this environment asks for.
///
/// CONSOLE_AI_SCRIPT names an event script to replay; without it there is no
/// client until console-ai-client is wired in here.
pub fn client_from_environment() -> Box<dyn AgentClient> {
    let agent = agent_from_environment();
    let model = model_from_environment();
    match std::env::var("CONSOLE_AI_SCRIPT") {
        Ok(path) if !path.is_empty() => match Scripted::from_file(Path::new(&path)) {
            Ok(client) => Box::new(client),
            Err(error) => Box::new(Unavailable::new(agent, model, error)),
        },
        _ => Box::new(Unavailable::new(
            agent,
            model,
            "the ACP client (console-ai-client) is not wired in yet; set CONSOLE_AI_SCRIPT to replay an event script",
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_script_reads_every_event_in_order() {
        let script = "\
# a conversation
answer hello
thought thinking it over
tool t1 | edit the page | edit
diff t1 | the page
-old line
+new line
 shared
end
permission p1 | Allow the edit? | allow,deny
usage 12 34
done
";
        let client = Scripted::from_text(script).unwrap();
        let events = client.events();
        assert_eq!(events[0], AgentEvent::Answer("hello".into()));
        assert_eq!(events[1], AgentEvent::Thought("thinking it over".into()));
        assert_eq!(
            events[2],
            AgentEvent::ToolCall(ToolCall {
                id: "t1".into(),
                title: "edit the page".into(),
                kind: ToolKind::Edit,
                status: ToolStatus::Running,
            })
        );
        match &events[3] {
            AgentEvent::ToolCallUpdate { id, status, diff } => {
                assert_eq!(id, "t1");
                assert_eq!(*status, ToolStatus::Completed);
                let diff = diff.as_ref().unwrap();
                assert_eq!(diff.label, "the page");
                assert_eq!(diff.before, "old line\nshared");
                assert_eq!(diff.after, "new line\nshared");
            }
            other => panic!("expected a diff update, got {other:?}"),
        }
        assert_eq!(
            events[4],
            AgentEvent::Permission(PermissionRequest {
                id: "p1".into(),
                question: "Allow the edit?".into(),
                options: vec!["allow".into(), "deny".into()],
            })
        );
        assert_eq!(
            events[5],
            AgentEvent::Usage {
                input: 12,
                output: 34
            }
        );
        assert_eq!(events[6], AgentEvent::Done);
    }

    #[test]
    fn the_scripted_client_plays_once() {
        let mut client = Scripted::from_text("answer one\nanswer two\n").unwrap();
        let session = client.start().unwrap();
        assert_eq!(session, "scripted");
        assert_eq!(client.poll_event(), Some(AgentEvent::Answer("one".into())));
        assert_eq!(client.poll_event(), Some(AgentEvent::Answer("two".into())));
        assert_eq!(client.poll_event(), None);
    }

    #[test]
    fn the_unavailable_client_names_the_reason() {
        let mut client = Unavailable::new("opencode", "unknown", "not here");
        assert_eq!(client.agent(), "opencode");
        assert_eq!(client.model(), "unknown");
        match client.start() {
            Err(AiError::NoClient(why)) => assert_eq!(why, "not here"),
            other => panic!("expected no client, got {other:?}"),
        }
        assert_eq!(client.poll_event(), None);
    }
}
