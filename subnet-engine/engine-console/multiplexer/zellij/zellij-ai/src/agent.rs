//! The agent boundary.
//!
//! The AI pane speaks ACP (Agent Client Protocol): the plan is
//! `console/ai/ai-mode-plan.run` and the shared client will be
//! `console/crates/console-ai-client`. That crate is being written
//! concurrently, so this module owns only the boundary the UI needs:
//! [`Agent`] with prompts, an event queue and permission answers.
//!
//! When console-ai-client lands, add a path dependency and implement
//! `Agent` for its client here. Nothing else in this crate needs to change:
//! the UI drains [`AgentEvent`]s and never knows which agent produced them.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

/// One piece of context attached to a prompt.
#[derive(Debug, Clone)]
pub struct ContextItem {
    pub title: String,
    pub body: String,
}

/// A permission the agent asks for before acting.
#[derive(Debug, Clone)]
pub struct PermissionRequest {
    pub id: String,
    pub question: String,
    pub options: Vec<String>,
}

/// What a turn cost, as far as the agent reports it.
#[derive(Debug, Clone, Default)]
pub struct Usage {
    pub tokens: Option<u64>,
    pub cost: Option<f64>,
}

/// Everything the agent pushes at the UI.
#[derive(Debug, Clone)]
pub enum AgentEvent {
    /// A chunk of the answer, appended as it streams.
    Chunk(String),
    /// A chunk of the agent's reasoning; kept out of the answer.
    Thought(String),
    /// The agent is calling a tool.
    ToolCall { name: String, detail: String },
    /// The agent needs an answer before it continues.
    Permission(PermissionRequest),
    /// The turn is over.
    Done(Usage),
    /// Something went wrong.
    Error(String),
}

#[derive(Debug, Clone)]
pub struct AgentStatus {
    pub agent: String,
    pub mode: String,
    pub model: Option<String>,
}

/// The one interface every backend implements.
pub trait Agent {
    /// Send a prompt with its attached context.
    fn prompt(&mut self, prompt: &str, context: &[ContextItem]) -> anyhow::Result<()>;
    /// Take the events that arrived since the last call.
    fn poll(&mut self) -> Vec<AgentEvent>;
    /// Stop the current turn.
    fn cancel(&mut self);
    /// Answer a permission request with one of its options.
    fn answer(&mut self, request_id: &str, option: &str);
    /// What to show in the status line.
    fn status(&self) -> AgentStatus;
}

/// A stand-in agent until console-ai-client exists: it streams the prompt
/// back, and asks for permission when the prompt mentions writing a file, so
/// every part of the UI can be exercised without an agent process.
pub struct EchoAgent {
    queue: VecDeque<AgentEvent>,
    pending: VecDeque<char>,
    last_tick: Instant,
    finished: bool,
    status: AgentStatus,
}

impl EchoAgent {
    pub fn new() -> Self {
        EchoAgent {
            queue: VecDeque::new(),
            pending: VecDeque::new(),
            last_tick: Instant::now(),
            finished: false,
            status: AgentStatus {
                agent: "echo".to_string(),
                mode: "ask".to_string(),
                model: None,
            },
        }
    }
}

impl Default for EchoAgent {
    fn default() -> Self {
        Self::new()
    }
}

impl Agent for EchoAgent {
    fn prompt(&mut self, prompt: &str, context: &[ContextItem]) -> anyhow::Result<()> {
        self.finished = false;
        let answer = if context.is_empty() {
            format!("You said: {}", prompt)
        } else {
            format!(
                "You said: {} (with {} context item{})",
                prompt,
                context.len(),
                if context.len() == 1 { "" } else { "s" }
            )
        };
        self.pending.extend(answer.chars());
        if prompt.to_ascii_lowercase().contains("write") {
            self.queue
                .push_back(AgentEvent::Permission(PermissionRequest {
                    id: "echo-1".to_string(),
                    question: "EchoAgent wants to write a file.".to_string(),
                    options: vec!["Allow once".to_string(), "Deny".to_string()],
                }));
        }
        Ok(())
    }

    fn poll(&mut self) -> Vec<AgentEvent> {
        // Release a few characters per call so the answer visibly streams.
        if self.last_tick.elapsed() >= Duration::from_millis(20) {
            self.last_tick = Instant::now();
            if !self.pending.is_empty() {
                let mut chunk = String::new();
                for _ in 0..4 {
                    if let Some(c) = self.pending.pop_front() {
                        chunk.push(c);
                    }
                }
                self.queue.push_back(AgentEvent::Chunk(chunk));
            } else if !self.finished {
                self.finished = true;
                self.queue.push_back(AgentEvent::Done(Usage::default()));
            }
        }
        self.queue.drain(..).collect()
    }

    fn cancel(&mut self) {
        self.pending.clear();
        self.queue.clear();
    }

    fn answer(&mut self, _request_id: &str, option: &str) {
        self.queue.push_back(AgentEvent::Chunk(format!(
            "\n(permission answered: {})",
            option
        )));
    }

    fn status(&self) -> AgentStatus {
        self.status.clone()
    }
}
