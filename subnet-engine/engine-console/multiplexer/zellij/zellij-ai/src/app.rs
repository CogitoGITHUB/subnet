//! The pane's state: transcript, prompt, pending permission and the agent.

use crate::agent::{Agent, AgentEvent, AgentStatus, ContextItem, PermissionRequest, Usage};
use crate::input::{parse_message, Key, Message, MESSAGE_PREFIX};
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TurnKind {
    User,
    Assistant,
    Thought,
    Tool,
    Context,
    Error,
    Permission,
}

#[derive(Debug, Clone)]
pub struct Turn {
    pub kind: TurnKind,
    pub text: String,
}

impl Turn {
    fn new(kind: TurnKind, text: impl Into<String>) -> Self {
        Turn {
            kind,
            text: text.into(),
        }
    }
}

pub struct App {
    pub turns: Vec<Turn>,
    pub input: String,
    pub context: Vec<ContextItem>,
    pub permission: Option<PermissionRequest>,
    pub usage: Usage,
    pub scroll: usize,
    pub quit: bool,
    agent: Box<dyn Agent>,
    streaming: bool,
    answer_open: bool,
    started: Instant,
}

impl App {
    pub fn new(agent: Box<dyn Agent>) -> Self {
        let mut app = App {
            turns: Vec::new(),
            input: String::new(),
            context: Vec::new(),
            permission: None,
            usage: Usage::default(),
            scroll: 0,
            quit: false,
            agent,
            streaming: false,
            answer_open: false,
            started: Instant::now(),
        };
        app.turns.push(Turn::new(
            TurnKind::Context,
            "zellij-ai: type a prompt. Alt-a pipes the focused pane in as context.",
        ));
        app
    }

    pub fn status(&self) -> AgentStatus {
        self.agent.status()
    }

    pub fn elapsed(&self) -> Duration {
        self.started.elapsed()
    }

    pub fn streaming(&self) -> bool {
        self.streaming
    }

    /// Handle one key; true when the screen needs a redraw.
    pub fn handle_key(&mut self, key: Key) -> bool {
        if let Some(permission) = self.permission.clone() {
            let choice = match &key {
                Key::Char(c) if c.is_ascii_digit() => {
                    let index = c.to_digit(10).unwrap_or(0) as usize;
                    (index >= 1 && index <= permission.options.len()).then(|| index - 1)
                },
                Key::Char('y') | Key::Char('Y') => Some(0),
                Key::Char('n') | Key::Char('N') | Key::Esc => {
                    Some(permission.options.len().saturating_sub(1))
                },
                _ => None,
            };
            if let Some(index) = choice {
                self.answer(index);
                return true;
            }
        }
        match key {
            Key::Char(c) => {
                self.input.push(c);
                true
            },
            Key::Enter => {
                self.send();
                true
            },
            Key::Newline | Key::CtrlJ => {
                self.input.push('\n');
                true
            },
            Key::Backspace => {
                self.input.pop();
                true
            },
            Key::Esc => {
                if self.streaming {
                    self.cancel();
                }
                true
            },
            Key::Up => {
                self.scroll = self.scroll.saturating_add(1);
                true
            },
            Key::Down => {
                self.scroll = self.scroll.saturating_sub(1);
                true
            },
            Key::PageUp => {
                self.scroll = self.scroll.saturating_add(10);
                true
            },
            Key::PageDown => {
                self.scroll = self.scroll.saturating_sub(10);
                true
            },
            Key::CtrlC => {
                self.quit = true;
                true
            },
            Key::CtrlD => {
                if self.input.is_empty() {
                    self.quit = true;
                }
                true
            },
            Key::CtrlL => {
                self.turns.clear();
                self.scroll = 0;
                true
            },
            Key::Paste(text) => {
                if text.starts_with(MESSAGE_PREFIX) {
                    self.deliver(&text);
                } else {
                    self.input.push_str(&text);
                }
                true
            },
            _ => false,
        }
    }

    /// Take one line sent to the pane (from a pipe or a paste) and act on it.
    pub fn deliver(&mut self, line: &str) {
        match parse_message(line) {
            Some(Message::File(path)) => match std::fs::read_to_string(&path) {
                Ok(body) => {
                    let title = path.display().to_string();
                    let lines = body.lines().count();
                    self.turns.push(Turn::new(
                        TurnKind::Context,
                        format!("{} ({} lines)", title, lines),
                    ));
                    self.context.push(ContextItem { title, body });
                    self.scroll = 0;
                },
                Err(e) => self.turns.push(Turn::new(
                    TurnKind::Error,
                    format!("cannot read {}: {}", path.display(), e),
                )),
            },
            Some(Message::Text(text)) => {
                self.turns.push(Turn::new(
                    TurnKind::Context,
                    format!("text ({} chars)", text.len()),
                ));
                self.context.push(ContextItem {
                    title: "text".to_string(),
                    body: text,
                });
                self.scroll = 0;
            },
            Some(Message::Prompt(prompt)) => {
                if !prompt.trim().is_empty() {
                    self.input = prompt;
                    self.send();
                }
            },
            None => self.turns.push(Turn::new(
                TurnKind::Error,
                format!("unknown message: {}", line.trim()),
            )),
        }
    }

    pub fn send(&mut self) {
        let prompt = std::mem::take(&mut self.input);
        if prompt.trim().is_empty() {
            return;
        }
        self.turns.push(Turn::new(TurnKind::User, prompt.clone()));
        match self.agent.prompt(&prompt, &self.context) {
            Ok(()) => {
                self.streaming = true;
                self.answer_open = false;
            },
            Err(e) => self.turns.push(Turn::new(TurnKind::Error, e.to_string())),
        }
        self.context.clear();
        self.scroll = 0;
    }

    /// Drain what the agent produced; true when something changed.
    pub fn pump(&mut self) -> bool {
        let events = self.agent.poll();
        let mut changed = false;
        for event in events {
            changed = true;
            match event {
                AgentEvent::Chunk(chunk) => self.append_answer(&chunk),
                AgentEvent::Thought(thought) => {
                    self.turns.push(Turn::new(TurnKind::Thought, thought))
                },
                AgentEvent::ToolCall { name, detail } => self
                    .turns
                    .push(Turn::new(TurnKind::Tool, format!("{}: {}", name, detail))),
                AgentEvent::Permission(request) => {
                    self.turns
                        .push(Turn::new(TurnKind::Permission, request.question.clone()));
                    self.permission = Some(request);
                },
                AgentEvent::Done(usage) => {
                    self.streaming = false;
                    self.answer_open = false;
                    self.usage = usage;
                },
                AgentEvent::Error(e) => {
                    self.streaming = false;
                    self.answer_open = false;
                    self.turns.push(Turn::new(TurnKind::Error, e));
                },
            }
        }
        changed
    }

    fn append_answer(&mut self, chunk: &str) {
        if self.answer_open {
            if let Some(last) = self.turns.last_mut() {
                if last.kind == TurnKind::Assistant {
                    last.text.push_str(chunk);
                    return;
                }
            }
        }
        self.turns
            .push(Turn::new(TurnKind::Assistant, chunk.to_string()));
        self.answer_open = true;
    }

    fn answer(&mut self, index: usize) {
        if let Some(request) = self.permission.take() {
            if let Some(option) = request.options.get(index).cloned() {
                self.agent.answer(&request.id, &option);
                self.turns
                    .push(Turn::new(TurnKind::Permission, format!("→ {}", option)));
            }
        }
    }

    fn cancel(&mut self) {
        self.agent.cancel();
        self.streaming = false;
        self.answer_open = false;
        self.turns.push(Turn::new(TurnKind::Thought, "(cancelled)"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent::EchoAgent;
    use std::time::{Duration, Instant};

    fn app() -> App {
        App::new(Box::new(EchoAgent::new()))
    }

    fn pump_until_idle(app: &mut App) {
        let deadline = Instant::now() + Duration::from_secs(2);
        while app.streaming() && Instant::now() < deadline {
            app.pump();
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn typing_goes_into_the_prompt() {
        let mut app = app();
        app.handle_key(Key::Char('h'));
        app.handle_key(Key::Char('i'));
        assert_eq!(app.input, "hi");
        app.handle_key(Key::Backspace);
        assert_eq!(app.input, "h");
    }

    #[test]
    fn enter_sends_and_the_answer_streams_in() {
        let mut app = app();
        for c in "hello".chars() {
            app.handle_key(Key::Char(c));
        }
        app.handle_key(Key::Enter);
        assert!(app.streaming());
        assert_eq!(app.turns.last().map(|t| t.kind), Some(TurnKind::User));
        pump_until_idle(&mut app);
        assert!(!app.streaming());
        assert!(app
            .turns
            .iter()
            .any(|t| t.kind == TurnKind::Assistant && t.text.contains("You said: hello")));
    }

    #[test]
    fn a_pipe_message_becomes_context() {
        let path = std::env::temp_dir().join(format!("zellij-ai-test-{}.txt", std::process::id()));
        std::fs::write(&path, "one\ntwo\n").unwrap();
        let mut app = app();
        app.deliver(&format!("zai:file:{}", path.display()));
        assert_eq!(app.context.len(), 1);
        assert!(app.turns.iter().any(|t| t.kind == TurnKind::Context));
        std::fs::remove_file(&path).ok();
    }

    #[test]
    fn a_piped_prompt_sends_itself() {
        let mut app = app();
        app.deliver("summarize this");
        assert!(app.streaming());
        pump_until_idle(&mut app);
    }

    #[test]
    fn a_permission_is_answered_with_y() {
        let mut app = app();
        for c in "write a file".chars() {
            app.handle_key(Key::Char(c));
        }
        app.handle_key(Key::Enter);
        app.pump();
        assert!(app.permission.is_some());
        app.handle_key(Key::Char('y'));
        assert!(app.permission.is_none());
    }
}
