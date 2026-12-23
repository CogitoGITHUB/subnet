//! AI mode: the prompt box, the streamed answer, permissions and status.
//!
//! The agent speaks ACP over stdio and never draws: this module owns the
//! screen. A [`AiSession`] is the thin boundary to the protocol client
//! (`console-ai-client`): the UI sends prompts, cancels, answers permissions
//! and drains [`AiEvent`]s; everything else here is rendering and key state.
//!
//! The boxes use the shell's own chrome ([`BoxFrame`]): rounded when idle,
//! thick when focused, titles in the top edge and keys in the bottom one.

use crate::box_frame::BoxFrame;
use crate::input_state::InputState;
use console_ai_client::ollama::OllamaDaemon;
use console_ai_client::server::{ConsoleServer, OpencodeServer, ServerSession, Startup, startup};
use console_ai_client::{
    AcpClient, AcpHandle, AgentCommand, ClientOptions, ConfigOption, Event as AcpEvent,
    PermissionRequest, PermissionResponder, SessionUpdate, Transcript,
};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;
use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

/// The keymap layer AI mode routes its keys through.
pub const LAYER: &str = "ai";

/// One thing the agent sends back.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AiEvent {
    /// A piece of the answer, streamed.
    Chunk(String),
    /// A prompt the agent replayed from the session's history.
    PromptEcho(String),
    /// The agent session is attached: a held prompt can be sent now.
    Ready,
    /// A piece of the model's reasoning, shown collapsed.
    Thought(String),
    /// A tool call started.
    ToolStart { id: String, title: String },
    /// Rows of the running tool call, and whether it finished.
    ToolUpdate {
        id: String,
        rows: Vec<String>,
        done: bool,
    },
    /// The agent wants approval before it continues.
    Permission {
        id: String,
        question: String,
        options: Vec<String>,
    },
    /// Agent, model, mode, tokens or cost changed.
    Status {
        agent: Option<String>,
        model: Option<String>,
        mode: Option<String>,
        tokens: Option<u64>,
        cost: Option<String>,
    },
    /// The turn is over.
    Done,
    /// Something went wrong.
    Error(String),
}

/// The boundary between this UI and the protocol client.
///
/// `console-ai-client` implements it; the UI only ever sees these methods, so
/// the client's ACP details stay out of the shell. `send`, `cancel` and
/// `next_event` are the core; the rest has a default so a minimal agent works.
pub trait AiSession {
    /// Send a prompt as a new turn.
    fn send(&mut self, prompt: &str) -> Result<(), String>;
    /// Cancel the running turn.
    fn cancel(&mut self) -> Result<(), String>;
    /// Take the next event, if one is ready. Never blocks.
    fn next_event(&mut self) -> Option<AiEvent>;
    /// Answer a permission request.
    fn respond_permission(&mut self, id: &str, allow: bool) -> Result<(), String> {
        let _ = (id, allow);
        Err(String::from("this agent asks for no permissions"))
    }
    /// Start a fresh agent session.
    fn new_session(&mut self) -> Result<(), String> {
        Ok(())
    }
    /// Continue an existing session, loading its history.
    fn load_session(&mut self, id: &str) -> Result<(), String> {
        let _ = id;
        Err(String::from("this agent cannot load an existing session"))
    }
    /// Whether a conversation is attached and can take a prompt.
    fn has_session(&self) -> bool {
        true
    }
    /// The conversation as a runfile AI document, when the session keeps one.
    fn transcript(&self) -> Option<String> {
        None
    }
    /// Switch to the next session mode, when the agent has modes.
    fn cycle_mode(&mut self) -> Result<(), String> {
        Err(String::from("this agent has no modes"))
    }
    /// Switch to the next model, when the agent offers a choice.
    fn cycle_model(&mut self) -> Result<(), String> {
        Err(String::from("this agent offers no model choice"))
    }
}

/// One entry of the conversation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Entry {
    Prompt(String),
    Answer { rows: Vec<String>, done: bool },
    Thought { rows: Vec<String>, open: bool },
    Tool {
        id: String,
        title: String,
        rows: Vec<String>,
        open: bool,
        done: bool,
    },
    Permission {
        id: String,
        question: String,
        options: Vec<String>,
    },
    Error(String),
}

/// Whether AI mode is navigating the conversation or typing the prompt.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Editing {
    /// Move through the conversation and act on it; how AI mode opens.
    #[default]
    Visual,
    /// Type into the prompt.
    Insert,
}

impl Editing {
    pub fn name(self) -> &'static str {
        match self {
            Self::Visual => "VISUAL",
            Self::Insert => "INSERT",
        }
    }
}

/// Everything AI mode remembers between frames.
pub struct AiState {
    pub prompt: String,
    pub entries: Vec<Entry>,
    /// The prompts already sent, oldest first, for `ctrl-p` / `ctrl-n`.
    pub history: Vec<String>,
    /// Where the history walk is, when the prompt holds an old one.
    pub history_at: Option<usize>,
    /// Visual (the default) or insert.
    pub editing: Editing,
    /// A leader chord being typed, such as `space`.
    pub pending: Vec<String>,
    /// A prompt waiting for its session to be ready.
    pub held: Option<String>,
    /// Set when a keymap command asks to leave AI mode.
    leave: bool,
    /// The tool call `tab` expands or collapses.
    pub selected: Option<usize>,
    pub scroll: usize,
    pub follow: bool,
    pub streaming: bool,
    pub agent: String,
    pub model: String,
    pub mode_name: String,
    pub tokens: u64,
    pub cost: Option<String>,
    pub started: Option<Instant>,
    pub session: Option<Box<dyn AiSession>>,
    /// The opencode server, once it answered.
    pub server: Option<OpencodeServer>,
    /// The session list, while the user is picking one.
    pub picker: Option<SessionPicker>,
    /// Where the conversation comes from: the server or the ACP fallback.
    pub source: String,
    /// Whether a conversation is attached, so the picker does not reopen.
    pub attached: bool,
    /// The local model daemon, started at most once per shell.
    pub ollama: OllamaDaemon,
    /// The daemon's line in the status box.
    pub local: String,
    pub notice: String,
}

/// The session list box: the server's conversations, running first.
pub struct SessionPicker {
    pub sessions: Vec<ServerSession>,
    pub at: usize,
    pub error: Option<String>,
}

impl SessionPicker {
    pub fn new(sessions: Vec<ServerSession>) -> Self {
        let mut picker = Self {
            sessions: Vec::new(),
            at: 0,
            error: None,
        };
        picker.set_sessions(sessions);
        picker
    }

    /// Replace the list, keeping the selection on something real.
    pub fn set_sessions(&mut self, sessions: Vec<ServerSession>) {
        self.sessions = sort_sessions(sessions);
        if self.at >= self.sessions.len() {
            self.at = self.sessions.len().saturating_sub(1);
        }
    }

    pub fn selected(&self) -> Option<&ServerSession> {
        self.sessions.get(self.at)
    }

    pub fn next(&mut self) {
        if !self.sessions.is_empty() {
            self.at = (self.at + 1) % self.sessions.len();
        }
    }

    pub fn prev(&mut self) {
        if !self.sessions.is_empty() {
            self.at = (self.at + self.sessions.len() - 1) % self.sessions.len();
        }
    }
}

/// Running sessions first, then the most recently updated.
fn sort_sessions(mut sessions: Vec<ServerSession>) -> Vec<ServerSession> {
    sessions.sort_by(|a, b| {
        b.running
            .cmp(&a.running)
            .then(b.updated.cmp(&a.updated))
            .then(a.title.cmp(&b.title))
    });
    sessions
}

impl Default for AiState {
    fn default() -> Self {
        Self::new()
    }
}

impl AiState {
    pub fn new() -> Self {
        Self {
            prompt: String::new(),
            entries: Vec::new(),
            history: Vec::new(),
            history_at: None,
            editing: Editing::Visual,
            pending: Vec::new(),
            held: None,
            leave: false,
            selected: None,
            scroll: 0,
            follow: true,
            streaming: false,
            agent: String::from("opencode"),
            model: String::from("-"),
            mode_name: String::from("code"),
            tokens: 0,
            cost: None,
            started: None,
            session: None,
            server: None,
            picker: None,
            source: String::from("ACP"),
            attached: false,
            ollama: OllamaDaemon::new(),
            local: String::new(),
            notice: String::new(),
        }
    }

    /// Attach the protocol client.
    pub fn set_session(&mut self, session: Box<dyn AiSession>) {
        self.session = Some(session);
    }

    /// Enter the mode: follow the stream, put the cursor in the prompt and
    /// start the agent the first time.
    pub fn open(&mut self) {
        self.follow = true;
        self.editing = Editing::Visual;
        self.pending.clear();
        self.notice.clear();
        // A local model needs its daemon; reuse one that runs, start it at
        // most once, and keep the reason in the status box when it fails.
        self.local = self.ollama.ensure().message();
        if self.session.is_none() {
            let root = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
            match AcpSession::start(root) {
                Ok(session) => self.set_session(Box::new(session)),
                Err(error) => {
                    match self.entries.last_mut() {
                        Some(Entry::Error(last)) => *last = error,
                        _ => self.entries.push(Entry::Error(error)),
                    }
                    return;
                }
            }
        }
        if !self.attached && self.picker.is_none() {
            self.probe_server();
        }
    }

    /// Ask the opencode server for its sessions; fall back to a plain ACP
    /// session when it does not answer.
    fn probe_server(&mut self) {
        let directory = std::env::current_dir()
            .map(|path| path.display().to_string())
            .unwrap_or_default();
        match startup(&ConsoleServer::from_env(), &directory) {
            Startup::Sessions { server, sessions } => {
                self.source = format!("server · {} session(s)", sessions.len());
                self.server = Some(server);
                self.picker = Some(SessionPicker::new(sessions));
            }
            Startup::Acp(why) => {
                self.source = format!("ACP · server unavailable ({why}) · ctrl-r retries");
                self.server = None;
                self.picker = None;
                self.begin_new_session();
            }
        }
    }

    /// Ask the ACP agent for a fresh conversation. True when it was sent.
    fn begin_new_session(&mut self) -> bool {
        let result = match self.session.as_mut() {
            Some(session) => session.new_session(),
            None => Err(String::from("no AI agent connected yet")),
        };
        match result {
            Ok(()) => {
                self.attached = true;
                self.picker = None;
                true
            }
            Err(error) => {
                self.notice = error;
                false
            }
        }
    }

    /// Attach the picked session, or start a new one when the list is empty.
    fn pick_session(&mut self) {
        let chosen = self
            .picker
            .as_ref()
            .and_then(|picker| picker.selected())
            .map(|session| (session.id.clone(), session.title.clone()));
        let Some((id, title)) = chosen else {
            if self.begin_new_session() {
                self.source = String::from("new session");
            }
            return;
        };
        let loaded = match self.session.as_mut() {
            Some(session) => session.load_session(&id),
            None => Err(String::from("no AI agent connected yet")),
        };
        match loaded {
            Ok(()) => {
                self.entries.clear();
                self.selected = None;
                self.scroll = 0;
                self.follow = true;
                self.picker = None;
                self.attached = true;
                self.source = format!("server · {}", title);
            }
            Err(error) => self.notice = error,
        }
    }

    fn picker_move(&mut self, next: bool) {
        if let Some(picker) = &mut self.picker {
            if next {
                picker.next();
            } else {
                picker.prev();
            }
        }
    }

    /// Reload the session list, or probe the server again when it never
    /// answered.
    fn refresh_sessions(&mut self) {
        let Some(server) = self.server.clone() else {
            self.probe_server();
            return;
        };
        match server.sessions() {
            Ok(sessions) => {
                let count = sessions.len();
                if self.picker.is_none() {
                    self.picker = Some(SessionPicker::new(Vec::new()));
                }
                if let Some(picker) = &mut self.picker {
                    picker.set_sessions(sessions);
                    picker.error = None;
                }
                self.source = format!("server · {} session(s)", count);
            }
            Err(error) => {
                let text = error.to_string();
                if let Some(picker) = &mut self.picker {
                    picker.error = Some(text.clone());
                }
                self.notice = text;
            }
        }
    }

    /// `alt-p`: show the picker again, or close it.
    fn toggle_picker(&mut self) {
        if self.picker.is_some() {
            self.picker = None;
        } else {
            self.refresh_sessions();
        }
    }

    pub fn permission_open(&self) -> bool {
        self.entries
            .iter()
            .any(|entry| matches!(entry, Entry::Permission { .. }))
    }

    /// Drain the session's events into the transcript.
    pub fn poll(&mut self) {
        let mut events: Vec<AiEvent> = Vec::new();
        if let Some(session) = self.session.as_mut() {
            while let Some(event) = session.next_event() {
                events.push(event);
            }
        }
        for event in events {
            self.apply(event);
        }
    }

    fn apply(&mut self, event: AiEvent) {
        match event {
            AiEvent::Chunk(text) => {
                self.streaming = true;
                self.append_answer(&text);
            }
            AiEvent::PromptEcho(text) => {
                let text = text.trim_end();
                let duplicate = matches!(
                    self.entries.last(),
                    Some(Entry::Prompt(last)) if last.as_str() == text
                );
                if !text.is_empty() && !duplicate {
                    self.entries.push(Entry::Prompt(text.to_string()));
                }
            }
            AiEvent::Thought(text) => self.append_thought(&text),
            AiEvent::ToolStart { id, title } => {
                self.entries.push(Entry::Tool {
                    id,
                    title,
                    rows: Vec::new(),
                    open: false,
                    done: false,
                });
                self.selected = Some(self.entries.len() - 1);
            }
            AiEvent::ToolUpdate { id, rows, done } => {
                for entry in self.entries.iter_mut() {
                    if let Entry::Tool {
                        id: at,
                        rows: stored,
                        done: finished,
                        ..
                    } = entry
                        && at.as_str() == id.as_str()
                    {
                        stored.extend_from_slice(&rows);
                        *finished = done;
                        break;
                    }
                }
            }
            AiEvent::Permission {
                id,
                question,
                options,
            } => self.entries.push(Entry::Permission {
                id,
                question,
                options,
            }),
            AiEvent::Status {
                agent,
                model,
                mode,
                tokens,
                cost,
            } => {
                if let Some(agent) = agent {
                    self.agent = agent;
                }
                if let Some(model) = model {
                    self.model = model;
                }
                if let Some(mode) = mode {
                    self.mode_name = mode;
                }
                if let Some(tokens) = tokens {
                    self.tokens = tokens;
                }
                if cost.is_some() {
                    self.cost = cost;
                }
            }
            AiEvent::Done => {
                self.streaming = false;
                if let Some(Entry::Answer { done, .. }) = self
                    .entries
                    .iter_mut()
                    .rev()
                    .find(|entry| matches!(entry, Entry::Answer { .. }))
                {
                    *done = true;
                }
            }
            AiEvent::Ready => {
                self.attached = true;
                if let Some(text) = self.held.take() {
                    self.deliver(text);
                }
            }
            AiEvent::Error(text) => {
                self.streaming = false;
                self.held = None;
                if !self
                    .session
                    .as_ref()
                    .map(|session| session.has_session())
                    .unwrap_or(false)
                {
                    self.attached = false;
                }
                self.entries.push(Entry::Error(text));
            }
        }
        if self.follow {
            self.scroll = 0;
        }
    }

    fn append_answer(&mut self, text: &str) {
        let at = self
            .entries
            .iter()
            .rposition(|entry| matches!(entry, Entry::Answer { .. }));
        let Some(at) = at else {
            self.entries.push(Entry::Answer {
                rows: split_chunk(text),
                done: false,
            });
            return;
        };
        if let Entry::Answer { rows, done } = &mut self.entries[at] {
            *done = false;
            append_rows(rows, text);
        }
    }

    fn append_thought(&mut self, text: &str) {
        let at = self
            .entries
            .iter()
            .rposition(|entry| matches!(entry, Entry::Thought { .. }));
        let Some(at) = at else {
            self.entries.push(Entry::Thought {
                rows: split_chunk(text),
                open: false,
            });
            return;
        };
        if let Entry::Thought { rows, .. } = &mut self.entries[at] {
            append_rows(rows, text);
        }
    }

    /// Send the prompt; enter alone never sends an empty one.
    pub fn send(&mut self) {
        if self.permission_open() {
            self.notice = String::from("answer the permission first");
            return;
        }
        let text = self.prompt.trim().to_string();
        if text.is_empty() {
            return;
        }
        if self.held.is_some() {
            self.notice = String::from("waiting for the session to start");
            return;
        }
        if self.history.last() != Some(&text) {
            self.history.push(text.clone());
        }
        self.history_at = None;
        self.prompt.clear();
        self.follow = true;
        self.scroll = 0;
        if self.started.is_none() {
            self.started = Some(Instant::now());
        }
        let needs_session = self
            .session
            .as_ref()
            .map(|session| !session.has_session())
            .unwrap_or(false);
        if needs_session {
            // No dead end: start the session and send the prompt as soon as
            // the agent says it is ready.
            self.entries.push(Entry::Prompt(text.clone()));
            self.held = Some(text);
            self.streaming = true;
            if self.attached {
                // A session is already starting (or loading): just wait.
                self.notice = String::from("waiting for the session to start");
                return;
            }
            let started = match self.session.as_mut() {
                Some(session) => session.new_session(),
                None => Err(String::from("no AI agent connected yet")),
            };
            match started {
                Ok(()) => {
                    self.attached = true;
                    self.source = String::from("new session");
                }
                Err(error) => {
                    self.held = None;
                    self.streaming = false;
                    self.entries.push(Entry::Error(error));
                }
            }
            return;
        }
        self.entries.push(Entry::Prompt(text.clone()));
        self.deliver(text);
    }

    /// Send a prompt whose session is already attached.
    fn deliver(&mut self, text: String) {
        self.entries.push(Entry::Answer {
            rows: Vec::new(),
            done: false,
        });
        self.streaming = true;
        self.follow = true;
        self.scroll = 0;
        let sent = match self.session.as_mut() {
            Some(session) => session.send(&text),
            None => Err(String::from("no AI agent connected yet")),
        };
        if let Err(error) = sent {
            self.entries.pop();
            self.entries.push(Entry::Error(error));
            self.streaming = false;
        }
    }

    /// Stop the running turn, close the pending permission or the picker.
    pub fn cancel(&mut self) {
        if self.held.is_some() {
            self.held = None;
            self.streaming = false;
            self.notice = String::from("prompt dropped");
            return;
        }
        if self.picker.is_some() {
            self.picker = None;
            self.notice = String::from("session picker closed");
            return;
        }
        if self.permission_open() {
            self.approve(false);
            return;
        }
        match self.session.as_mut() {
            Some(session) => match session.cancel() {
                Ok(()) => self.notice = String::from("cancelled"),
                Err(error) => self.notice = error,
            },
            None => self.notice = String::from("nothing to cancel"),
        }
        self.streaming = false;
    }

    /// Start a fresh agent session and forget the transcript.
    pub fn new_session(&mut self) {
        if let Some(session) = self.session.as_mut() {
            if let Err(error) = session.new_session() {
                self.notice = error;
                return;
            }
        }
        self.entries.clear();
        self.selected = None;
        self.scroll = 0;
        self.follow = true;
        self.streaming = false;
        self.held = None;
        self.started = None;
        self.tokens = 0;
        self.cost = None;
        self.picker = None;
        self.attached = true;
        self.source = String::from("new session");
        self.notice = String::from("new session");
    }

    /// Answer the permission box.
    pub fn approve(&mut self, allow: bool) {
        let Some(at) = self
            .entries
            .iter()
            .position(|entry| matches!(entry, Entry::Permission { .. }))
        else {
            self.notice = String::from("no permission pending");
            return;
        };
        let id = match &self.entries[at] {
            Entry::Permission { id, .. } => id.clone(),
            _ => return,
        };
        if let Some(session) = self.session.as_mut() {
            if let Err(error) = session.respond_permission(&id, allow) {
                self.notice = error;
                return;
            }
        }
        self.entries.remove(at);
        self.selected = match self.selected {
            Some(selected) if selected == at => None,
            Some(selected) if selected > at => Some(selected - 1),
            other => other,
        };
        self.notice = if allow {
            String::from("approved")
        } else {
            String::from("denied")
        };
    }

    pub fn scroll_by(&mut self, delta: isize) {
        if delta < 0 {
            self.scroll = self.scroll.saturating_add((-delta) as usize);
            self.follow = false;
        } else {
            self.scroll = self.scroll.saturating_sub(delta as usize);
            if self.scroll == 0 {
                self.follow = true;
            }
        }
    }

    pub fn scroll_to_bottom(&mut self) {
        self.scroll = 0;
        self.follow = true;
    }

    /// Walk the sent prompts: `back` goes to older ones, forward returns to
    /// the empty prompt after the newest.
    pub fn history_step(&mut self, back: bool) {
        if self.history.is_empty() {
            self.notice = String::from("no prompt history yet");
            return;
        }
        let next = match self.history_at {
            None => back.then(|| self.history.len() - 1),
            Some(at) if back => Some(at.saturating_sub(1)),
            Some(at) if at + 1 < self.history.len() => Some(at + 1),
            Some(_) => None,
        };
        self.history_at = next;
        self.prompt = next
            .and_then(|at| self.history.get(at).cloned())
            .unwrap_or_default();
    }

    /// Copy the last answer to the clipboard.
    pub fn copy_last_answer(&mut self) {
        let answer = self.entries.iter().rev().find_map(|entry| match entry {
            Entry::Answer { rows, .. } => Some(rows.join("\n")),
            _ => None,
        });
        match answer {
            Some(text) if !text.trim().is_empty() => {
                crate::clipboard_copy::copy_to_clipboard(&text);
                self.notice = String::from("answer copied");
            }
            _ => self.notice = String::from("no answer to copy"),
        }
    }

    /// Save the conversation as a runfile AI document. Returns its path.
    pub fn save_transcript(&mut self) -> Option<PathBuf> {
        let text = self.session.as_ref().and_then(|session| session.transcript())?;
        if text.trim().is_empty() {
            return None;
        }
        match save_run_document(&text) {
            Ok(path) => {
                self.notice = format!("saved {}", path.display());
                Some(path)
            }
            Err(error) => {
                self.notice = error;
                None
            }
        }
    }

    /// Switch the mode or the model, telling the session which.
    fn cycle(&mut self, mode: bool) {
        let result = match self.session.as_mut() {
            Some(session) if mode => session.cycle_mode(),
            Some(session) => session.cycle_model(),
            None => Err(String::from("no AI agent connected yet")),
        };
        match result {
            Ok(()) => {
                self.notice = if mode {
                    String::from("mode switched")
                } else {
                    String::from("model switched")
                };
            }
            Err(error) => self.notice = error,
        }
    }

    /// The entries `tab` walks: collapsible thoughts and tool calls.
    fn block_positions(&self) -> Vec<usize> {
        self.entries
            .iter()
            .enumerate()
            .filter(|(_, entry)| matches!(entry, Entry::Tool { .. } | Entry::Thought { .. }))
            .map(|(at, _)| at)
            .collect()
    }

    pub fn select_block(&mut self, next: bool) {
        let blocks = self.block_positions();
        if blocks.is_empty() {
            self.notice = String::from("no thought or tool call to select");
            return;
        }
        let current = self
            .selected
            .and_then(|selected| blocks.iter().position(|at| *at == selected))
            .unwrap_or(blocks.len() - 1);
        let at = if next {
            (current + 1) % blocks.len()
        } else {
            (current + blocks.len() - 1) % blocks.len()
        };
        self.selected = Some(blocks[at]);
    }

    pub fn toggle_block(&mut self) {
        let Some(at) = self.selected.or_else(|| self.block_positions().last().copied()) else {
            self.notice = String::from("no thought or tool call to expand");
            return;
        };
        match self.entries.get_mut(at) {
            Some(Entry::Tool { open, .. } | Entry::Thought { open, .. }) => *open = !*open,
            _ => self.notice = String::from("no thought or tool call to expand"),
        }
    }

    /// Run a named keymap command. False when the command is the shell's.
    pub fn command(&mut self, command: &str) -> bool {
        if self.picker.is_some() {
            match command {
                "ai-send" => {
                    self.pick_session();
                    return true;
                }
                "ai-scroll-up" => {
                    self.picker_move(false);
                    return true;
                }
                "ai-scroll-down" => {
                    self.picker_move(true);
                    return true;
                }
                "ai-new-session" => {
                    if self.begin_new_session() {
                        self.entries.clear();
                        self.selected = None;
                        self.scroll = 0;
                        self.follow = true;
                        self.source = String::from("new session");
                    }
                    return true;
                }
                "ai-cancel" => {
                    self.picker = None;
                    self.notice = String::from("session picker closed");
                    return true;
                }
                "ai-refresh" => {
                    self.refresh_sessions();
                    return true;
                }
                "ai-pick-sessions" => {
                    self.picker = None;
                    return true;
                }
                "ai-insert" => return true,
                _ => {}
            }
        }
        match command {
            "ai-send" => self.send(),
            "ai-newline" => self.prompt.push('\n'),
            "ai-cancel" => self.cancel(),
            "ai-scroll-up" => self.scroll_by(-3),
            "ai-scroll-down" => self.scroll_by(3),
            "ai-scroll-top" => {
                self.scroll = usize::MAX / 2;
                self.follow = false;
            }
            "ai-scroll-bottom" => self.scroll_to_bottom(),
            "ai-expand" => self.toggle_block(),
            "ai-next-block" => self.select_block(true),
            "ai-prev-block" => self.select_block(false),
            "ai-approve" => self.approve(true),
            "ai-deny" => self.approve(false),
            "ai-new-session" => self.new_session(),
            "ai-history-prev" => self.history_step(true),
            "ai-history-next" => self.history_step(false),
            "ai-copy" => self.copy_last_answer(),
            "ai-mode-cycle" => self.cycle(true),
            "ai-model-cycle" => self.cycle(false),
            "ai-refresh" => self.refresh_sessions(),
            "ai-pick-sessions" => self.toggle_picker(),
            "ai-insert" => self.editing = Editing::Insert,
            "ai-visual" => {
                self.editing = Editing::Visual;
                self.pending.clear();
            }
            "ai-menu" => self.pending = vec![String::from("space")],
            "ai-leave" => self.leave = true,
            "ai-save" => {
                self.notice.clear();
                if self.save_transcript().is_none() && self.notice.is_empty() {
                    self.notice = String::from("nothing to save");
                }
            }
            _ => return false,
        }
        true
    }

    /// The keymap layer for the editing mode: `ai` in visual, `ai-write` in
    /// insert.
    pub fn layer(&self) -> &'static str {
        match self.editing {
            Editing::Visual => LAYER,
            Editing::Insert => "ai-write",
        }
    }

    /// Whether a keymap command asked to leave AI mode, once.
    pub fn take_leave(&mut self) -> bool {
        std::mem::take(&mut self.leave)
    }

    /// Feed a key: the leader chord and keymap commands first, plain text into
    /// the prompt in insert mode after.
    pub fn key(&mut self, key: &KeyEvent) -> bool {
        self.notice.clear();
        let Some(name) = key_name(key) else {
            return self.text_input(key);
        };
        if !self.pending.is_empty() && name == "escape" {
            self.pending.clear();
            return true;
        }
        let layer = self.layer();
        let mut sequence = self.pending.clone();
        sequence.push(name);
        let shared = crate::keymap::shared();
        if let Some(binding) = shared.binding_of(layer, &sequence) {
            self.pending.clear();
            let command = binding.command.clone();
            let letter = matches!(command.as_str(), "ai-approve" | "ai-deny");
            if !letter || self.permission_open() {
                return self.command(&command);
            }
            return false;
        }
        if shared.prefix_of(layer, &sequence) {
            self.pending = sequence;
            return true;
        }
        self.pending.clear();
        self.text_input(key)
    }

    /// Plain text goes into the prompt only in insert mode.
    fn text_input(&mut self, key: &KeyEvent) -> bool {
        if self.editing != Editing::Insert {
            return false;
        }
        match key.code {
            KeyCode::Char(c)
                if !key
                    .modifiers
                    .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT) =>
            {
                self.prompt.push(c);
                true
            }
            KeyCode::Backspace => {
                self.prompt.pop();
                true
            }
            _ => false,
        }
    }

    /// The prompt as rows, wrapped to `width`.
    pub fn prompt_rows(&self, width: usize) -> Vec<String> {
        wrap_text(&self.prompt, width)
    }

    fn status_rows(&self) -> Vec<String> {
        let elapsed = self
            .started
            .map(|started| format!("{:.0}s", started.elapsed().as_secs_f64()))
            .unwrap_or_else(|| String::from("-"));
        let mut rows = vec![
            format!("agent  {}", self.agent),
            format!("model  {}", self.model),
            format!("mode   {}", self.mode_name),
            format!("keys   {} · space menu", self.editing.name()),
            format!("source {}", self.source),
            format!("tokens {}  cost {}", self.tokens, self.cost.as_deref().unwrap_or("-")),
            format!(
                "turn   {}  {}",
                elapsed,
                if self.picker.is_some() {
                    "picking"
                } else if self.streaming {
                    "streaming"
                } else if self.permission_open() {
                    "needs approval"
                } else {
                    "idle"
                }
            ),
        ];
        if !self.local.is_empty() {
            rows.insert(5, format!("local  {}", self.local));
        }
        if !self.notice.is_empty() {
            rows.push(format!("note   {}", self.notice));
        }
        rows
    }

    /// The last errors, wrapped, for their own box.
    fn error_rows(&self, width: usize) -> Vec<String> {
        let texts: Vec<&String> = self
            .entries
            .iter()
            .rev()
            .filter_map(|entry| match entry {
                Entry::Error(text) => Some(text),
                _ => None,
            })
            .take(2)
            .collect();
        let mut rows = Vec::new();
        for text in texts.into_iter().rev() {
            rows.extend(wrap_text(text, width));
        }
        rows
    }

    fn permission_frame(&self) -> Option<BoxFrame> {
        let entry = self
            .entries
            .iter()
            .find(|entry| matches!(entry, Entry::Permission { .. }))?;
        let Entry::Permission {
            question, options, ..
        } = entry
        else {
            return None;
        };
        let mut rows = vec![question.clone()];
        for (index, option) in options.iter().enumerate() {
            let mark = if index == 0 { "❯ " } else { "  " };
            rows.push(format!("{}{}", mark, option));
        }
        if options.is_empty() {
            rows.push(String::from("allow or deny"));
        }
        Some(BoxFrame {
            title: String::from("permission"),
            rows,
        })
    }

    /// The whole conversation as styled rows, wrapped to `width`.
    fn output_rows(&self, width: usize) -> Vec<Line<'static>> {
        let mut rows: Vec<Line<'static>> = Vec::new();
        let mut code = false;
        for entry in &self.entries {
            match entry {
                Entry::Prompt(text) => {
                    for (index, line) in wrap_text(text, width).into_iter().enumerate() {
                        let marker = if index == 0 { "❯ " } else { "  " };
                        rows.push(Line::from(vec![
                            Span::styled(
                                marker.to_string(),
                                Style::default().fg(crate::theme::dim()),
                            ),
                            Span::styled(
                                line,
                                Style::default()
                                    .fg(crate::theme::text())
                                    .add_modifier(Modifier::BOLD),
                            ),
                        ]));
                    }
                }
                Entry::Answer { rows: lines, .. } => {
                    for line in lines {
                        for piece in wrap_text(line, width) {
                            rows.push(markdown_line(&piece, &mut code));
                        }
                    }
                }
                Entry::Thought { rows: lines, open } => {
                    let mark = if *open { "▾" } else { "▸" };
                    let pick = if self
                        .selected
                        .and_then(|at| self.entries.get(at))
                        .is_some_and(|picked| std::ptr::eq(picked, entry))
                    {
                        "❯ "
                    } else {
                        "  "
                    };
                    rows.push(Line::from(Span::styled(
                        format!("{}{} thought ({} rows)", pick, mark, lines.len()),
                        Style::default()
                            .fg(crate::theme::dim())
                            .add_modifier(Modifier::ITALIC),
                    )));
                    if *open {
                        for line in lines {
                            for piece in wrap_text(line, width.saturating_sub(2)) {
                                rows.push(Line::from(Span::styled(
                                    format!("  {}", piece),
                                    Style::default().fg(crate::theme::dim()),
                                )));
                            }
                        }
                    }
                }
                Entry::Tool {
                    title,
                    rows: lines,
                    open,
                    done,
                    ..
                } => {
                    let selected = self
                        .selected
                        .and_then(|at| self.entries.get(at))
                        .is_some_and(|picked| std::ptr::eq(picked, entry));
                    let mark = if *open { "▾" } else { "▸" };
                    let state = if *done { "done" } else { "running" };
                    let pick = if selected { "❯ " } else { "  " };
                    rows.push(Line::from(Span::styled(
                        format!("{}{} {} · {}", pick, mark, title, state),
                        Style::default().fg(if *done {
                            crate::theme::dim()
                        } else {
                            crate::theme::text()
                        }),
                    )));
                    if *open {
                        for line in lines {
                            for piece in wrap_text(line, width.saturating_sub(4)) {
                                rows.push(Line::from(Span::styled(
                                    format!("    {}", piece),
                                    Style::default().fg(crate::theme::dim()),
                                )));
                            }
                        }
                    }
                }
                Entry::Permission { question, .. } => {
                    rows.push(Line::from(Span::styled(
                        format!("? permission: {}", question),
                        Style::default().fg(crate::theme::text()),
                    )));
                }
                // Errors get their own box under the answer.
                Entry::Error(_) => {}
            }
        }
        if rows.is_empty() {
            rows.push(Line::from(Span::styled(
                String::from("a opens AI mode · type a prompt · enter sends"),
                Style::default().fg(crate::theme::dim()),
            )));
        }
        rows
    }
}

fn split_chunk(text: &str) -> Vec<String> {
    let mut rows: Vec<String> = Vec::new();
    append_rows(&mut rows, text);
    rows
}

/// Append a streamed chunk to existing rows: the first piece continues the
/// last row, every later one starts a new row.
fn append_rows(rows: &mut Vec<String>, text: &str) {
    for (index, piece) in text.split('\n').enumerate() {
        if index == 0 {
            match rows.last_mut() {
                Some(last) => last.push_str(piece),
                None => rows.push(String::from(piece)),
            }
        } else {
            rows.push(String::from(piece));
        }
    }
}

/// Cut `text` into `width`-sized rows, keeping empty lines.
pub fn wrap_text(text: &str, width: usize) -> Vec<String> {
    let size = width.max(1);
    let mut rows = Vec::new();
    for line in text.split('\n') {
        let letters: Vec<char> = line.chars().collect();
        if letters.is_empty() {
            rows.push(String::new());
            continue;
        }
        for piece in letters.chunks(size) {
            rows.push(piece.iter().collect());
        }
    }
    if rows.is_empty() {
        rows.push(String::new());
    }
    rows
}

/// Where AI transcripts live: the console data directory, under `ai/`.
fn ai_data_dir() -> PathBuf {
    let data_home = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .or_else(|| {
            std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".local").join("share"))
        })
        .unwrap_or_else(|| PathBuf::from("."));
    data_home.join("console").join("ai")
}

fn stamp() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_secs())
        .unwrap_or(0)
}

/// Write the transcript as `ai-<stamp>.run`, never overwriting an earlier one.
fn save_run_document(text: &str) -> Result<PathBuf, String> {
    save_run_document_at(&ai_data_dir(), text, stamp())
}

fn save_run_document_at(dir: &Path, text: &str, stamp: u64) -> Result<PathBuf, String> {
    std::fs::create_dir_all(dir)
        .map_err(|error| format!("cannot make {}: {error}", dir.display()))?;
    for suffix in 0..100u32 {
        let name = if suffix == 0 {
            format!("ai-{stamp}.run")
        } else {
            format!("ai-{stamp}-{suffix}.run")
        };
        let path = dir.join(name);
        if path.exists() {
            continue;
        }
        std::fs::write(&path, text)
            .map_err(|error| format!("cannot write {}: {error}", path.display()))?;
        return Ok(path);
    }
    Err(String::from("too many transcripts in the same second"))
}

/// One markdown-ish row: headings bold, list markers as bullets, inline code
/// dimmed, fences and their body dimmed. Colours come from the style engine.
fn markdown_line(line: &str, in_code: &mut bool) -> Line<'static> {
    let text = Style::default().fg(crate::theme::text());
    let dim = Style::default().fg(crate::theme::dim());
    let trimmed = line.trim_start();
    if trimmed.starts_with("```") {
        *in_code = !*in_code;
        let language = trimmed.trim_start_matches('`').trim();
        let label = if *in_code && !language.is_empty() {
            format!("── {} ──", language)
        } else {
            String::from("──────")
        };
        return Line::from(Span::styled(label, dim));
    }
    if *in_code {
        return Line::from(Span::styled(line.to_string(), dim));
    }
    if let Some(rest) = trimmed.strip_prefix('#') {
        return Line::from(Span::styled(
            rest.trim_start_matches('#').trim().to_string(),
            text.add_modifier(Modifier::BOLD),
        ));
    }
    if let Some(rest) = trimmed
        .strip_prefix("- ")
        .or_else(|| trimmed.strip_prefix("* "))
    {
        let indent = line.len() - trimmed.len();
        let mut spans = vec![Span::styled(
            format!("{}• ", " ".repeat(indent)),
            Style::default().fg(crate::theme::dim()),
        )];
        spans.extend(inline_spans(rest, text, dim));
        return Line::from(spans);
    }
    if let Some(rest) = trimmed.strip_prefix("> ") {
        return Line::from(Span::styled(
            format!("│ {}", rest),
            Style::default().fg(crate::theme::dim()),
        ));
    }
    Line::from(inline_spans(line, text, dim))
}

/// Split a row into plain, `code` and **bold** spans.
fn inline_spans(line: &str, text: Style, dim: Style) -> Vec<Span<'static>> {
    let mut spans: Vec<Span<'static>> = Vec::new();
    let mut plain = String::new();
    let mut code = String::new();
    let mut bold = String::new();
    let mut in_code = false;
    let mut in_bold = false;
    let chars: Vec<char> = line.chars().collect();
    let mut index = 0;
    while index < chars.len() {
        let c = chars[index];
        if c == '`' {
            if in_code {
                spans.push(Span::styled(std::mem::take(&mut code), dim));
                in_code = false;
            } else {
                if !plain.is_empty() {
                    spans.push(Span::styled(std::mem::take(&mut plain), text));
                }
                in_code = true;
            }
            index += 1;
            continue;
        }
        if c == '*' && chars.get(index + 1) == Some(&'*') && !in_code {
            if in_bold {
                spans.push(Span::styled(
                    std::mem::take(&mut bold),
                    text.add_modifier(Modifier::BOLD),
                ));
                in_bold = false;
            } else {
                if !plain.is_empty() {
                    spans.push(Span::styled(std::mem::take(&mut plain), text));
                }
                in_bold = true;
            }
            index += 2;
            continue;
        }
        let target = if in_code {
            &mut code
        } else if in_bold {
            &mut bold
        } else {
            &mut plain
        };
        target.push(c);
        index += 1;
    }
    if !code.is_empty() {
        spans.push(Span::styled(code, dim));
    }
    if !bold.is_empty() {
        spans.push(Span::styled(bold, text.add_modifier(Modifier::BOLD)));
    }
    if !plain.is_empty() {
        spans.push(Span::styled(plain, text));
    }
    if spans.is_empty() {
        spans.push(Span::styled(String::new(), text));
    }
    spans
}

/// The key's name in the keymap's language, e.g. `alt-a`, `shift-enter`.
pub fn key_name(key: &KeyEvent) -> Option<String> {
    let modifiers = key.modifiers;
    let prefix = |name: &str| -> String {
        if modifiers.contains(KeyModifiers::SHIFT) {
            format!("shift-{}", name)
        } else if modifiers.contains(KeyModifiers::ALT) {
            format!("alt-{}", name)
        } else if modifiers.contains(KeyModifiers::CONTROL) {
            format!("ctrl-{}", name)
        } else {
            String::from(name)
        }
    };
    Some(match key.code {
        KeyCode::Enter => prefix("enter"),
        KeyCode::Esc => String::from("escape"),
        KeyCode::Tab => String::from("tab"),
        KeyCode::BackTab => String::from("shift-tab"),
        KeyCode::PageUp => String::from("pageup"),
        KeyCode::PageDown => String::from("pagedown"),
        KeyCode::Up => prefix("up"),
        KeyCode::Down => prefix("down"),
        // The keymap names the leader `space`, not the character.
        KeyCode::Char(' ') => prefix("space"),
        KeyCode::Char(c) => {
            if modifiers.contains(KeyModifiers::ALT) {
                format!("alt-{}", c)
            } else if modifiers.contains(KeyModifiers::CONTROL) {
                format!("ctrl-{}", c)
            } else {
                c.to_string()
            }
        }
        _ => return None,
    })
}

/// Draw the AI screen: answer on top, permission, status, prompt at the bottom.
/// Returns the prompt box's rect, where the cursor is.
pub fn draw(frame: &mut Frame, state: &InputState, area: Rect) -> Rect {
    let ai = &state.ai;
    if area.width < 8 || area.height < 4 {
        return Rect::default();
    }
    let width = area.width as usize;
    let prompt_rows = ai.prompt_rows(width.saturating_sub(4));
    let prompt_want = ((prompt_rows.len() + 2) as u16)
        .max(3)
        .min((area.height / 2).max(3));
    let status = ai.status_rows();
    let status_want = status.len() as u16 + 2;
    let permission = ai.permission_frame();
    let permission_want = permission
        .as_ref()
        .map(|frame| frame.height() as u16)
        .unwrap_or(0);
    let errors = ai.error_rows(width.saturating_sub(4));
    let error_want = if errors.is_empty() {
        0
    } else {
        (errors.len() as u16 + 2).min(6)
    };

    // Take the room from the bottom up; the answer gets what is left.
    let mut room = area.height;
    let prompt_height = prompt_want.min(room);
    room -= prompt_height;
    let status_height = status_want.min(room);
    room -= status_height;
    let error_height = error_want.min(room);
    room -= error_height;
    let permission_height = permission_want.min(room);
    room -= permission_height;
    let output_height = room;

    let output = Rect {
        height: output_height,
        ..area
    };
    let permission_rect = Rect {
        y: output.y + output.height,
        height: permission_height,
        ..area
    };
    let error_rect = Rect {
        y: permission_rect.y + permission_rect.height,
        height: error_height,
        ..area
    };
    let status_rect = Rect {
        y: error_rect.y + error_rect.height,
        height: status_height,
        ..area
    };
    let prompt = Rect {
        y: status_rect.y + status_rect.height,
        height: prompt_height,
        ..area
    };

    if ai.picker.is_some() {
        draw_picker(frame, ai, output);
    } else {
        draw_output(frame, ai, output);
    }
    draw_menu(frame, ai, output);
    if let Some(permission) = permission {
        draw_box(
            frame,
            permission_rect,
            &permission.title,
            Some("y approve · n deny"),
            true,
            &permission
                .rows
                .iter()
                .map(|row| {
                    Line::from(Span::styled(
                        row.clone(),
                        Style::default().fg(crate::theme::text()),
                    ))
                })
                .collect::<Vec<Line>>(),
        );
    }
    draw_errors(frame, &errors, error_rect);
    draw_box(
        frame,
        status_rect,
        "status",
        None,
        false,
        &status
            .iter()
            .map(|row| {
                Line::from(Span::styled(
                    row.clone(),
                    Style::default().fg(crate::theme::dim()),
                ))
            })
            .collect::<Vec<Line>>(),
    );
    draw_prompt(frame, ai, prompt, &prompt_rows);
    prompt
}

fn draw_output(frame: &mut Frame, ai: &AiState, rect: Rect) {
    if rect.height < 3 || rect.width < 4 {
        return;
    }
    let width = rect.width.saturating_sub(3) as usize;
    let rows = ai.output_rows(width);
    let window = rect.height as usize - 2;
    let max = rows.len().saturating_sub(window);
    let offset = if ai.follow {
        max
    } else {
        max.saturating_sub(ai.scroll.min(max))
    };
    let shown: Vec<Line> = rows.into_iter().skip(offset).take(window).collect();
    let title = if ai.streaming {
        format!("answer · streaming · {} rows", shown.len())
    } else {
        String::from("answer")
    };
    let keys = if ai.follow {
        String::from("pgup pgdn scroll · tab select block")
    } else {
        String::from("pgdn follows again · tab select block")
    };
    draw_box(frame, rect, &title, Some(&keys), false, &shown);
}

/// The session picker takes the answer's place while it is open.
fn draw_picker(frame: &mut Frame, ai: &AiState, rect: Rect) {
    if rect.height < 3 || rect.width < 4 {
        return;
    }
    let Some(picker) = &ai.picker else {
        return;
    };
    let width = rect.width.saturating_sub(4) as usize;
    let window = rect.height as usize - 2;
    let rows = picker_rows(picker, width);
    let max = rows.len().saturating_sub(window);
    let start = picker
        .at
        .saturating_sub(window.saturating_sub(1))
        .min(max);
    let shown: Vec<Line> = rows.into_iter().skip(start).take(window).collect();
    let title = format!("sessions · {}", picker.sessions.len());
    draw_box(
        frame,
        rect,
        &title,
        Some("enter attaches · alt-n new · ctrl-r refresh · alt-q leaves"),
        true,
        &shown,
    );
}

/// The leader menu: what follows the pending chord, from the keymap.
fn draw_menu(frame: &mut Frame, ai: &AiState, rect: Rect) {
    if ai.pending.is_empty() || rect.height < 4 || rect.width < 8 {
        return;
    }
    let entries = leader_rows(ai);
    if entries.is_empty() {
        return;
    }
    let height = (entries.len() as u16 + 2).min(rect.height);
    let menu = Rect {
        y: rect.y + rect.height - height,
        height,
        ..rect
    };
    let rows: Vec<Line> = entries
        .iter()
        .map(|(keys, label)| {
            Line::from(vec![
                Span::styled(
                    format!("{}  ", keys),
                    Style::default()
                        .fg(crate::theme::text())
                        .add_modifier(Modifier::BOLD),
                ),
                Span::styled(label.clone(), Style::default().fg(crate::theme::dim())),
            ])
        })
        .collect();
    draw_box(
        frame,
        menu,
        "menu · space",
        Some("esc closes"),
        true,
        &rows,
    );
}

/// The leader menu's command entries: the key left to type, its label and the
/// command it runs. The floating picker lists these too.
pub fn leader_entries(ai: &AiState) -> Vec<crate::menu::MenuEntry> {
    crate::keymap::shared()
        .following(ai.layer(), &ai.pending)
        .into_iter()
        .map(|(binding, rest)| {
            let keys = rest
                .iter()
                .map(|key| crate::keymap::kname(key))
                .collect::<Vec<String>>()
                .join(" ");
            crate::menu::MenuEntry::new(&keys, &command_label(&binding.command), &binding.command)
        })
        .collect()
}

/// The leader menu's rows: the key left to type, and the command's label.
fn leader_rows(ai: &AiState) -> Vec<(String, String)> {
    leader_entries(ai)
        .into_iter()
        .map(|entry| (entry.keys, entry.label))
        .collect()
}

/// A short human label for a keymap command.
fn command_label(command: &str) -> String {
    String::from(match command {
        "ai-send" => "send the prompt",
        "ai-newline" => "newline",
        "ai-cancel" => "cancel / deny",
        "ai-scroll-up" => "scroll up",
        "ai-scroll-down" => "scroll down",
        "ai-scroll-top" => "scroll to top",
        "ai-scroll-bottom" => "scroll to bottom",
        "ai-expand" => "expand / collapse block",
        "ai-next-block" => "next block",
        "ai-prev-block" => "previous block",
        "ai-approve" => "approve permission",
        "ai-deny" => "deny permission",
        "ai-new-session" => "new session",
        "ai-history-prev" => "older prompt",
        "ai-history-next" => "newer prompt",
        "ai-copy" => "copy last answer",
        "ai-mode-cycle" => "next mode",
        "ai-model-cycle" => "next model",
        "ai-refresh" => "refresh sessions",
        "ai-pick-sessions" => "session picker",
        "ai-save" => "save transcript",
        "ai-insert" => "insert mode",
        "ai-visual" => "visual mode",
        "ai-menu" => "menu",
        "ai-leave" => "leave AI mode",
        other => other,
    })
}

fn picker_rows(picker: &SessionPicker, width: usize) -> Vec<Line<'static>> {
    if let Some(error) = &picker.error {
        return wrap_text(error, width)
            .into_iter()
            .map(|row| {
                Line::from(Span::styled(
                    row,
                    Style::default().fg(crate::theme::error()),
                ))
            })
            .collect();
    }
    if picker.sessions.is_empty() {
        return vec![Line::from(Span::styled(
            String::from("no sessions yet · alt-n starts one"),
            Style::default().fg(crate::theme::dim()),
        ))];
    }
    let now = now_millis();
    picker
        .sessions
        .iter()
        .enumerate()
        .map(|(index, session)| {
            let pick = if index == picker.at { "❯ " } else { "  " };
            let state = if session.running { "● " } else { "  " };
            let age = age_at(session.updated, now);
            let title = truncate(
                &session.title,
                width.saturating_sub(pick.len() + state.len() + 6),
            );
            Line::from(vec![
                Span::styled(pick.to_string(), Style::default().fg(crate::theme::dim())),
                Span::styled(state.to_string(), Style::default().fg(crate::theme::text())),
                Span::styled(
                    format!("{:>4}  ", age),
                    Style::default().fg(crate::theme::dim()),
                ),
                Span::styled(title, Style::default().fg(crate::theme::text())),
            ])
        })
        .collect()
}

fn now_millis() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_millis() as u64)
        .unwrap_or(0)
}

/// A short age such as `12s`, `5m`, `3h` or `2d`.
fn age_at(then: u64, now: u64) -> String {
    let seconds = now.saturating_sub(then) / 1000;
    match seconds {
        0..=59 => format!("{}s", seconds),
        60..=3599 => format!("{}m", seconds / 60),
        3600..=86399 => format!("{}h", seconds / 3600),
        _ => format!("{}d", seconds / 86400),
    }
}

/// Cut to `width` characters, marking the cut with `…`.
fn truncate(text: &str, width: usize) -> String {
    let size = width.max(1);
    let chars: Vec<char> = text.chars().collect();
    if chars.len() <= size {
        return text.to_string();
    }
    if size == 1 {
        return String::from("…");
    }
    let mut out: String = chars[..size - 1].iter().collect();
    out.push('…');
    out
}

fn draw_errors(frame: &mut Frame, rows: &[String], rect: Rect) {
    if rows.is_empty() || rect.height < 3 || rect.width < 4 {
        return;
    }
    let lines: Vec<Line> = rows
        .iter()
        .map(|row| {
            Line::from(Span::styled(
                row.clone(),
                Style::default().fg(crate::theme::error()),
            ))
        })
        .collect();
    draw_box(
        frame,
        rect,
        "error",
        Some("alt-n starts a new session"),
        false,
        &lines,
    );
}

fn draw_prompt(frame: &mut Frame, ai: &AiState, rect: Rect, rows: &[String]) {
    let title = if ai.picker.is_some() {
        String::from("ai · pick a session · enter attaches · alt-n new")
    } else {
        match ai.editing {
            Editing::Visual => format!(
                "ai · VISUAL · space menu · i insert · {} · alt-q leaves",
                ai.mode_name
            ),
            Editing::Insert => format!(
                "ai · INSERT · enter sends · shift-enter newline · esc visual · {}",
                ai.mode_name
            ),
        }
    };
    let bottom = format!(
        "{} · {} chars · alt-l model · alt-m mode",
        ai.agent,
        ai.prompt.chars().count()
    );
    let focused = !ai.permission_open() && ai.picker.is_none();
    let lines: Vec<Line> = rows
        .iter()
        .map(|row| {
            Line::from(Span::styled(
                row.clone(),
                Style::default().fg(crate::theme::text()),
            ))
        })
        .collect();
    draw_box(frame, rect, &title, Some(&bottom), focused, &lines);
    if ai.editing != Editing::Insert || ai.picker.is_some() || rect.height < 3 {
        return;
    }
    let last = (rows.len().saturating_sub(1) as u16).min(rect.height - 3);
    let column = rows.last().map(|row| row.chars().count()).unwrap_or(0) as u16;
    let x = (rect.x + 2 + column).min(rect.x + rect.width.saturating_sub(2));
    frame.set_cursor_position((x, rect.y + 1 + last));
}

/// Draw the shared box chrome and render styled rows inside it.
fn draw_box(
    frame: &mut Frame,
    rect: Rect,
    title: &str,
    bottom: Option<&str>,
    focused: bool,
    rows: &[Line],
) {
    if rect.height < 2 || rect.width < 4 {
        return;
    }
    let chrome = BoxFrame {
        title: title.to_string(),
        rows: vec![String::new(); rect.height.saturating_sub(2) as usize],
    };
    let mut view = chrome
        .view(Style::default().fg(crate::theme::text()))
        .focused(focused);
    if let Some(bottom) = bottom {
        view = view.label_bottom(bottom);
    }
    frame.render_widget(view, rect);
    let inner = Rect {
        x: rect.x + 2,
        y: rect.y + 1,
        width: rect.width.saturating_sub(3),
        height: rect.height.saturating_sub(2),
    };
    let lines: Vec<Line> = rows
        .iter()
        .take(inner.height as usize)
        .cloned()
        .collect();
    frame.render_widget(Paragraph::new(lines), inner);
}

/// The real session: the ACP client from `console-ai-client`, over stdio.
///
/// It spawns `opencode acp`, opens one conversation in the shell's folder and
/// turns every protocol event into the [`AiEvent`]s this screen draws. The
/// transcript it keeps is the runfile AI document `alt-s` saves.
pub struct AcpSession {
    client: AcpClient,
    handle: AcpHandle,
    root: PathBuf,
    session_id: Option<String>,
    /// The session id a `session/load` is attaching, until it answers.
    pending_load: Option<String>,
    queue: VecDeque<AiEvent>,
    permissions: HashMap<String, PendingPermission>,
    next_permission: usize,
    transcript: Transcript,
    configs: Vec<ConfigOption>,
    modes: Vec<(String, String)>,
    mode_id: String,
    mode_name: String,
    model_name: String,
    agent: String,
}

/// One permission request waiting for the user's answer.
struct PendingPermission {
    request: PermissionRequest,
    responder: PermissionResponder,
}

impl AcpSession {
    /// Spawn `opencode acp` in `root` and start the protocol.
    pub fn start(root: impl Into<PathBuf>) -> Result<Self, String> {
        let root = root.into();
        let client = AcpClient::spawn(
            AgentCommand::opencode(),
            ClientOptions::new(&root).allow_writes(),
        )
        .map_err(|error| format!("cannot start opencode acp: {error}"))?;
        let handle = client.handle();
        handle
            .initialize()
            .map_err(|error| format!("cannot initialize the agent: {error}"))?;
        Ok(Self {
            client,
            handle,
            root,
            session_id: None,
            pending_load: None,
            queue: VecDeque::new(),
            permissions: HashMap::new(),
            next_permission: 0,
            transcript: Transcript::new(),
            configs: Vec::new(),
            modes: Vec::new(),
            mode_id: String::new(),
            mode_name: String::from("code"),
            model_name: String::from("-"),
            agent: String::from("opencode"),
        })
    }

    fn session(&self) -> Result<String, String> {
        self.session_id.clone().ok_or_else(|| {
            String::from("no agent session yet: pick one or press alt-n")
        })
    }

    fn push_status(&mut self) {
        let status = self.status_event();
        self.queue.push_back(status);
    }

    fn status_event(&self) -> AiEvent {
        AiEvent::Status {
            agent: Some(self.agent.clone()),
            model: Some(self.model_name.clone()),
            mode: Some(self.mode_name.clone()),
            tokens: None,
            cost: None,
        }
    }

    /// Read the agent's settings into the names the status box shows.
    fn refresh_names(&mut self) {
        if let Some(option) = self
            .configs
            .iter()
            .find(|option| is_option(option, "model"))
        {
            self.model_name = current_choice(option);
        }
        if self.mode_id.is_empty()
            && let Some(option) = self
                .configs
                .iter()
                .find(|option| is_option(option, "mode"))
        {
            self.mode_id = option.current_value.clone();
        }
        let named = self
            .modes
            .iter()
            .find(|(id, _)| id == &self.mode_id)
            .map(|(_, name)| name.clone());
        self.mode_name = named.unwrap_or_else(|| {
            if self.mode_id.is_empty() {
                String::from("code")
            } else {
                self.mode_id.clone()
            }
        });
    }

    /// Fold one protocol event into the queue the screen drains.
    fn fold(&mut self, event: AcpEvent) {
        self.transcript.apply(&event);
        match event {
            AcpEvent::Initialized(info) => {
                if let Some(info) = info.agent_info {
                    self.agent = info.name;
                }
                self.push_status();
            }
            AcpEvent::SessionLoaded { config_options } => {
                self.session_id = self.pending_load.take();
                self.configs = config_options;
                self.refresh_names();
                self.push_status();
                self.queue.push_back(AiEvent::Ready);
            }
            AcpEvent::SessionCreated(result) => {
                self.session_id = Some(result.session_id);
                self.configs = result.config_options;
                if let Some(modes) = result.modes {
                    self.modes = modes
                        .available_modes
                        .iter()
                        .map(|mode| (mode.id.clone(), mode.name.clone()))
                        .collect();
                    self.mode_id = modes.current_mode_id;
                }
                self.refresh_names();
                self.push_status();
                self.queue.push_back(AiEvent::Ready);
            }
            AcpEvent::Update { update, .. } => self.fold_update(update),
            AcpEvent::PermissionRequest { request, responder } => {
                self.next_permission += 1;
                let id = format!("p{}", self.next_permission);
                let question = request
                    .tool_call
                    .title
                    .clone()
                    .filter(|title| !title.is_empty())
                    .unwrap_or_else(|| String::from("the agent asks to continue"));
                let options = request
                    .options
                    .iter()
                    .map(|option| option.name.clone())
                    .collect();
                self.permissions
                    .insert(id.clone(), PendingPermission { request, responder });
                self.queue.push_back(AiEvent::Permission {
                    id,
                    question,
                    options,
                });
            }
            AcpEvent::PromptFinished(result) => {
                if let Some(tokens) = result
                    .usage
                    .map(|usage| usage.total_tokens)
                    .filter(|tokens| *tokens > 0)
                {
                    self.queue.push_back(AiEvent::Status {
                        agent: None,
                        model: None,
                        mode: None,
                        tokens: Some(tokens),
                        cost: None,
                    });
                }
                self.queue.push_back(AiEvent::Done);
            }
            AcpEvent::RequestFailed { error, .. } => {
                self.pending_load = None;
                self.queue.push_back(AiEvent::Error(error.message));
            }
            AcpEvent::AgentExited => {
                self.queue.push_back(AiEvent::Error(String::from("the agent exited")));
            }
            _ => {}
        }
    }

    fn fold_update(&mut self, update: SessionUpdate) {
        match update {
            SessionUpdate::MessageChunk(chunk) => {
                if let Some(text) = chunk.text {
                    self.queue.push_back(AiEvent::Chunk(text));
                }
            }
            SessionUpdate::ThoughtChunk(chunk) => {
                if let Some(text) = chunk.text {
                    self.queue.push_back(AiEvent::Thought(text));
                }
            }
            SessionUpdate::UserMessageChunk(chunk) => {
                if let Some(text) = chunk.text {
                    self.queue.push_back(AiEvent::PromptEcho(text));
                }
            }
            SessionUpdate::ToolCall(call) => {
                let title = if call.title.is_empty() {
                    call.name
                } else {
                    call.title
                };
                self.queue.push_back(AiEvent::ToolStart {
                    id: call.id,
                    title,
                });
            }
            SessionUpdate::ToolCallUpdate(update) => {
                let done = matches!(update.status.as_deref(), Some("completed" | "failed"));
                self.queue.push_back(AiEvent::ToolUpdate {
                    id: update.id,
                    rows: update.content.lines().map(str::to_string).collect(),
                    done,
                });
            }
            SessionUpdate::CurrentMode { mode_id } => {
                self.mode_id = mode_id;
                self.refresh_names();
                self.push_status();
            }
            SessionUpdate::ConfigOptions(options) => {
                self.configs = options;
                self.refresh_names();
                self.push_status();
            }
            SessionUpdate::Usage(usage) => {
                let cost = usage
                    .cost
                    .map(|cost| format_cost(cost.amount, &cost.currency));
                self.queue.push_back(AiEvent::Status {
                    agent: None,
                    model: None,
                    mode: None,
                    tokens: Some(usage.used),
                    cost,
                });
            }
            _ => {}
        }
    }

    /// Send the next value of one config option, such as the model.
    fn cycle_config(&mut self, session: &str, needle: &str) -> Result<(), String> {
        let at = self
            .configs
            .iter()
            .position(|option| is_option(option, needle))
            .ok_or_else(|| format!("the agent offers no {needle} setting"))?;
        let option = self.configs[at].clone();
        if option.options.is_empty() {
            return Err(format!("the agent offers no {needle} choice"));
        }
        let current = option
            .options
            .iter()
            .position(|choice| choice.value == option.current_value)
            .unwrap_or(0);
        let choice = option.options[(current + 1) % option.options.len()].clone();
        self.handle
            .raw_request(
                "session/set_config_option",
                serde_json::json!({
                    "sessionId": session,
                    "configId": option.id,
                    "value": choice.value,
                }),
            )
            .map_err(|error| error.to_string())?;
        if needle == "model" {
            self.model_name = choice.name;
        }
        self.push_status();
        Ok(())
    }
}

impl AiSession for AcpSession {
    fn has_session(&self) -> bool {
        self.session_id.is_some()
    }

    fn send(&mut self, prompt: &str) -> Result<(), String> {
        let session = self.session()?;
        self.handle
            .prompt(&session, prompt)
            .map_err(|error| error.to_string())?;
        self.transcript.begin_prompt(prompt);
        Ok(())
    }

    fn cancel(&mut self) -> Result<(), String> {
        let session = self.session()?;
        self.handle
            .cancel(&session)
            .map_err(|error| error.to_string())
    }

    fn next_event(&mut self) -> Option<AiEvent> {
        loop {
            if let Some(event) = self.queue.pop_front() {
                return Some(event);
            }
            let event = self.client.try_next_event()?;
            self.fold(event);
        }
    }

    fn respond_permission(&mut self, id: &str, allow: bool) -> Result<(), String> {
        let Some(mut pending) = self.permissions.remove(id) else {
            return Err(String::from("no such permission request"));
        };
        let request = pending.request.clone();
        let answered = if allow {
            pending.responder.allow(&request)
        } else {
            pending.responder.reject(&request)
        };
        answered.map_err(|error| error.to_string())?;
        let option = if allow {
            request
                .option_of_kind("allow_once")
                .or_else(|| request.option_of_kind("allow_always"))
        } else {
            request
                .option_of_kind("reject_once")
                .or_else(|| request.option_of_kind("reject_always"))
        };
        self.transcript.record_permission(
            option
                .map(|option| option.option_id.clone())
                .unwrap_or_else(|| String::from("cancelled")),
        );
        Ok(())
    }

    fn new_session(&mut self) -> Result<(), String> {
        self.handle
            .new_session(&self.root, Vec::new())
            .map_err(|error| error.to_string())?;
        self.session_id = None;
        self.pending_load = None;
        self.queue.clear();
        self.permissions.clear();
        self.transcript = Transcript::new();
        Ok(())
    }

    fn load_session(&mut self, id: &str) -> Result<(), String> {
        self.handle
            .load_session(id, &self.root, Vec::new())
            .map_err(|error| error.to_string())?;
        self.queue.clear();
        self.transcript = Transcript::new();
        self.pending_load = Some(id.to_string());
        Ok(())
    }

    fn transcript(&self) -> Option<String> {
        if self.transcript.turns().is_empty() {
            return None;
        }
        Some(self.transcript.render_run())
    }

    fn cycle_mode(&mut self) -> Result<(), String> {
        let session = self.session()?;
        if self.modes.is_empty() {
            return self.cycle_config(&session, "mode");
        }
        let at = self
            .modes
            .iter()
            .position(|(id, _)| id == &self.mode_id)
            .unwrap_or(0);
        let (id, name) = self.modes[(at + 1) % self.modes.len()].clone();
        self.handle
            .set_mode(&session, &id)
            .map_err(|error| error.to_string())?;
        self.mode_id = id;
        self.mode_name = name;
        self.push_status();
        Ok(())
    }

    fn cycle_model(&mut self) -> Result<(), String> {
        let session = self.session()?;
        self.cycle_config(&session, "model")
    }
}

/// Whether a config option is the one called `needle` by id or category.
fn is_option(option: &ConfigOption, needle: &str) -> bool {
    option.id.eq_ignore_ascii_case(needle)
        || option
            .category
            .as_deref()
            .is_some_and(|category| category.eq_ignore_ascii_case(needle))
}

/// The label of a config option's current value.
fn current_choice(option: &ConfigOption) -> String {
    option
        .options
        .iter()
        .find(|choice| choice.value == option.current_value)
        .map(|choice| choice.name.clone())
        .unwrap_or_else(|| option.current_value.clone())
}

fn format_cost(amount: f64, currency: &str) -> String {
    if currency.is_empty() {
        format!("{amount:.4}")
    } else {
        format!("{amount:.4} {currency}")
    }
}

/// A session that echoes the prompt back, for headless dumps and tests.
pub struct EchoSession {
    queue: VecDeque<AiEvent>,
}

impl Default for EchoSession {
    fn default() -> Self {
        Self::new()
    }
}

impl EchoSession {
    pub fn new() -> Self {
        Self {
            queue: VecDeque::new(),
        }
    }
}

impl AiSession for EchoSession {
    fn send(&mut self, prompt: &str) -> Result<(), String> {
        self.queue.push_back(AiEvent::Status {
            agent: Some(String::from("echo")),
            model: Some(String::from("demo")),
            mode: Some(String::from("chat")),
            tokens: Some(prompt.len() as u64),
            cost: Some(String::from("$0.00")),
        });
        for word in prompt.split_whitespace() {
            self.queue
                .push_back(AiEvent::Chunk(format!("{} ", word.to_uppercase())));
        }
        self.queue.push_back(AiEvent::Done);
        Ok(())
    }

    fn cancel(&mut self) -> Result<(), String> {
        self.queue.clear();
        Ok(())
    }

    fn next_event(&mut self) -> Option<AiEvent> {
        self.queue.pop_front()
    }
}

/// The state the headless `console-screen ai` dump draws.
pub fn demo_state() -> AiState {
    let mut ai = AiState::new();
    ai.set_session(Box::new(EchoSession::new()));
    ai.prompt = String::from("explain the box chrome");
    ai.send();
    ai.poll();
    ai
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::{Cell, RefCell};
    use std::rc::Rc;

    /// A session that records what the screen sends it.
    struct FakeSession {
        sent: Rc<RefCell<Vec<String>>>,
        answered: Rc<RefCell<Vec<(String, bool)>>>,
        loaded: Rc<RefCell<Vec<String>>>,
        ready: Rc<Cell<bool>>,
        started: Rc<RefCell<usize>>,
    }

    impl AiSession for FakeSession {
        fn send(&mut self, prompt: &str) -> Result<(), String> {
            self.sent.borrow_mut().push(prompt.to_string());
            Ok(())
        }

        fn cancel(&mut self) -> Result<(), String> {
            Ok(())
        }

        fn next_event(&mut self) -> Option<AiEvent> {
            None
        }

        fn respond_permission(&mut self, id: &str, allow: bool) -> Result<(), String> {
            self.answered
                .borrow_mut()
                .push((id.to_string(), allow));
            Ok(())
        }

        fn load_session(&mut self, id: &str) -> Result<(), String> {
            self.loaded.borrow_mut().push(id.to_string());
            Ok(())
        }

        fn has_session(&self) -> bool {
            self.ready.get()
        }

        fn new_session(&mut self) -> Result<(), String> {
            *self.started.borrow_mut() += 1;
            Ok(())
        }
    }

    fn fake_session(loaded: Rc<RefCell<Vec<String>>>) -> FakeSession {
        FakeSession {
            sent: Rc::new(RefCell::new(Vec::new())),
            answered: Rc::new(RefCell::new(Vec::new())),
            loaded,
            ready: Rc::new(Cell::new(true)),
            started: Rc::new(RefCell::new(0)),
        }
    }

    fn session(id: &str, updated: u64) -> ServerSession {
        ServerSession {
            id: id.to_string(),
            title: id.to_string(),
            updated,
            ..ServerSession::default()
        }
    }

    #[test]
    fn chunks_continue_the_last_row() {
        let mut rows = vec![String::from("hel")];
        append_rows(&mut rows, "lo\nwor");
        append_rows(&mut rows, "ld");
        assert_eq!(rows, vec!["hello", "world"]);
    }

    #[test]
    fn wrap_keeps_every_character() {
        let rows = wrap_text("abcdef\n\nxy", 3);
        assert_eq!(rows, vec!["abc", "def", "", "xy"]);
    }

    #[test]
    fn echo_streams_the_prompt_back() {
        let mut ai = AiState::new();
        ai.set_session(Box::new(EchoSession::new()));
        ai.prompt = String::from("hi there");
        ai.send();
        ai.poll();
        assert!(matches!(ai.entries[0], Entry::Prompt(_)));
        assert!(matches!(ai.entries[1], Entry::Answer { .. }));
        assert!(ai.entries.iter().any(|entry| matches!(entry, Entry::Answer { rows, .. } if rows.join(" ").contains("HI"))));
        assert!(!ai.streaming);
    }

    #[test]
    fn sending_without_an_agent_is_an_error_entry() {
        let mut ai = AiState::new();
        ai.prompt = String::from("hello");
        ai.send();
        assert!(matches!(ai.entries.last(), Some(Entry::Error(_))));
    }

    #[test]
    fn permission_takes_the_letters() {
        let mut ai = AiState::new();
        ai.entries.push(Entry::Permission {
            id: String::from("1"),
            question: String::from("run ls?"),
            options: vec![String::from("allow"), String::from("deny")],
        });
        ai.prompt = String::from("abc");
        let key = KeyEvent::new(KeyCode::Char('y'), KeyModifiers::NONE);
        assert!(ai.key(&key));
        assert!(ai.entries.iter().all(|entry| !matches!(entry, Entry::Permission { .. })));
        assert_eq!(ai.prompt, "abc");
    }

    #[test]
    fn approving_a_permission_answers_the_session() {
        let answered = Rc::new(RefCell::new(Vec::new()));
        let mut ai = AiState::new();
        ai.set_session(Box::new(FakeSession {
            sent: Rc::new(RefCell::new(Vec::new())),
            answered: Rc::clone(&answered),
            loaded: Rc::new(RefCell::new(Vec::new())),
            ready: Rc::new(Cell::new(true)),
            started: Rc::new(RefCell::new(0)),
        }));
        ai.entries.push(Entry::Permission {
            id: String::from("p1"),
            question: String::from("run ls?"),
            options: vec![String::from("Allow once")],
        });
        ai.approve(true);
        let answered = answered.borrow();
        assert_eq!(answered.len(), 1);
        assert_eq!(answered[0], (String::from("p1"), true));
        assert!(!ai.permission_open());
    }

    #[test]
    fn tool_updates_find_their_own_call() {
        let mut ai = AiState::new();
        ai.apply(AiEvent::ToolStart {
            id: String::from("t1"),
            title: String::from("first"),
        });
        ai.apply(AiEvent::ToolStart {
            id: String::from("t2"),
            title: String::from("second"),
        });
        ai.apply(AiEvent::ToolUpdate {
            id: String::from("t1"),
            rows: vec![String::from("done")],
            done: true,
        });
        match &ai.entries[0] {
            Entry::Tool { rows, done, .. } => {
                assert_eq!(rows, &[String::from("done")]);
                assert!(*done);
            }
            other => panic!("expected a tool, got {other:?}"),
        }
        match &ai.entries[1] {
            Entry::Tool { rows, done, .. } => {
                assert!(rows.is_empty());
                assert!(!*done);
            }
            other => panic!("expected a tool, got {other:?}"),
        }
    }

    #[test]
    fn thoughts_and_tools_are_selectable_blocks() {
        let mut ai = AiState::new();
        ai.apply(AiEvent::Thought(String::from("why")));
        ai.apply(AiEvent::ToolStart {
            id: String::from("t1"),
            title: String::from("run"),
        });
        ai.select_block(false);
        ai.toggle_block();
        match &ai.entries[0] {
            Entry::Thought { open, .. } => assert!(*open),
            other => panic!("expected a thought, got {other:?}"),
        }
    }

    #[test]
    fn history_walks_the_sent_prompts() {
        let mut ai = AiState::new();
        ai.set_session(Box::new(EchoSession::new()));
        ai.prompt = String::from("one");
        ai.send();
        ai.poll();
        ai.prompt = String::from("two");
        ai.send();
        ai.poll();

        let back = KeyEvent::new(KeyCode::Char('p'), KeyModifiers::CONTROL);
        let forward = KeyEvent::new(KeyCode::Char('n'), KeyModifiers::CONTROL);
        assert!(ai.key(&back));
        assert_eq!(ai.prompt, "two");
        ai.history_step(true);
        assert_eq!(ai.prompt, "one");
        assert!(ai.key(&forward));
        assert_eq!(ai.prompt, "two");
        ai.history_step(false);
        assert_eq!(ai.prompt, "");
    }

    #[test]
    fn errors_get_their_own_rows() {
        let mut ai = AiState::new();
        ai.entries.push(Entry::Error(String::from("first")));
        ai.entries.push(Entry::Error(String::from("second")));
        assert_eq!(ai.error_rows(80), vec!["first", "second"]);
    }

    #[test]
    fn saving_never_overwrites_in_the_same_second() {
        let dir = std::env::temp_dir().join(format!("console-ai-save-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let first = save_run_document_at(&dir, "title start\n", 7).expect("first");
        let second = save_run_document_at(&dir, "title start\n", 7).expect("second");
        assert_ne!(first, second);
        assert!(first.to_string_lossy().ends_with("ai-7.run"));
        assert!(second.to_string_lossy().ends_with("ai-7-1.run"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn markdown_marks_headings_and_code() {
        let mut code = false;
        let heading = markdown_line("# Title", &mut code);
        assert!(
            heading.spans[0]
                .style
                .add_modifier
                .contains(Modifier::BOLD)
        );
        let fence = markdown_line("```rust", &mut code);
        assert!(fence.spans[0].content.contains("rust"));
        assert!(code);
        let body = markdown_line("let x = 1;", &mut code);
        assert_eq!(&*body.spans[0].content, "let x = 1;");
    }

    #[test]
    fn config_options_are_found_by_id_or_category() {
        let mut option = ConfigOption::default();
        option.id = String::from("model");
        option.category = Some(String::from("model"));
        option.current_value = String::from("sonnet");
        assert!(is_option(&option, "MODEL"));
        assert_eq!(current_choice(&option), "sonnet");
    }

    #[test]
    fn cost_keeps_its_currency() {
        assert_eq!(format_cost(0.0123, "USD"), "0.0123 USD");
        assert_eq!(format_cost(1.0, ""), "1.0000");
    }

    #[test]
    fn the_picker_puts_running_sessions_first() {
        let sessions = vec![
            session("old", 10),
            ServerSession {
                running: true,
                ..session("running", 1)
            },
            session("new", 20),
        ];
        let picker = SessionPicker::new(sessions);
        let order: Vec<&str> = picker.sessions.iter().map(|s| s.id.as_str()).collect();
        assert_eq!(order, ["running", "new", "old"]);
    }

    #[test]
    fn picker_moves_both_ways_and_wraps() {
        let mut picker = SessionPicker::new(vec![session("a", 1), session("b", 2)]);
        assert_eq!(picker.selected().map(|s| s.id.as_str()), Some("b"));
        picker.next();
        assert_eq!(picker.selected().map(|s| s.id.as_str()), Some("a"));
        picker.prev();
        assert_eq!(picker.selected().map(|s| s.id.as_str()), Some("b"));
    }

    #[test]
    fn picking_a_session_loads_it_into_the_agent() {
        let loaded = Rc::new(RefCell::new(Vec::new()));
        let mut ai = AiState::new();
        ai.set_session(Box::new(fake_session(Rc::clone(&loaded))));
        ai.picker = Some(SessionPicker::new(vec![session("ses_1", 1)]));
        assert!(ai.command("ai-send"));
        assert_eq!(loaded.borrow().len(), 1);
        assert_eq!(loaded.borrow()[0], "ses_1");
        assert!(ai.picker.is_none());
        assert!(ai.attached);
    }

    #[test]
    fn the_picker_answers_scroll_keys_before_the_chat() {
        let mut ai = AiState::new();
        ai.picker = Some(SessionPicker::new(vec![session("a", 1), session("b", 2)]));
        assert!(ai.command("ai-scroll-down"));
        let at = ai.picker.as_ref().and_then(|picker| picker.selected());
        assert_eq!(at.map(|session| session.id.as_str()), Some("a"));
    }

    #[test]
    fn the_status_shows_the_ollama_line() {
        use console_ai_client::ollama::Daemon;
        let mut ai = AiState::new();
        ai.local = Daemon::Failed(String::from("no binary")).message();
        assert!(
            ai.status_rows()
                .iter()
                .any(|row| row.contains("ollama is not running"))
        );
    }

    #[test]
    fn ages_and_titles_stay_short() {
        assert_eq!(age_at(0, 5_000), "5s");
        assert_eq!(age_at(0, 125_000), "2m");
        assert_eq!(age_at(0, 3_725_000), "1h");
        assert_eq!(age_at(0, 200_000_000), "2d");
        assert_eq!(truncate("abcdef", 4), "abc…");
        assert_eq!(truncate("abc", 4), "abc");
    }

    #[test]
    fn ai_opens_in_visual_and_i_inserts() {
        let mut ai = AiState::new();
        assert_eq!(ai.editing, Editing::Visual);
        let h = KeyEvent::new(KeyCode::Char('h'), KeyModifiers::NONE);
        assert!(!ai.key(&h));
        assert!(ai.prompt.is_empty());

        let i = KeyEvent::new(KeyCode::Char('i'), KeyModifiers::NONE);
        assert!(ai.key(&i));
        assert_eq!(ai.editing, Editing::Insert);
        assert!(ai.key(&h));
        assert_eq!(ai.prompt, "h");

        let escape = KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE);
        assert!(ai.key(&escape));
        assert_eq!(ai.editing, Editing::Visual);
        assert_eq!(ai.prompt, "h");
    }

    #[test]
    fn the_leader_menu_runs_its_commands() {
        let mut ai = AiState::new();
        let space = KeyEvent::new(KeyCode::Char(' '), KeyModifiers::NONE);
        assert!(ai.key(&space));
        assert_eq!(ai.pending, vec![String::from("space")]);
        let n = KeyEvent::new(KeyCode::Char('n'), KeyModifiers::NONE);
        assert!(ai.key(&n));
        assert!(ai.pending.is_empty());
        assert_eq!(ai.notice, "new session");
    }

    #[test]
    fn the_leader_menu_lists_the_ai_commands() {
        let mut ai = AiState::new();
        ai.pending = vec![String::from("space")];
        let rows = leader_rows(&ai);
        assert!(rows
            .iter()
            .any(|(keys, label)| keys == "m" && label == "next model"));
        assert!(rows
            .iter()
            .any(|(keys, label)| keys == "q" && label == "leave AI mode"));
    }

    #[test]
    fn escape_closes_the_leader_menu() {
        let mut ai = AiState::new();
        let space = KeyEvent::new(KeyCode::Char(' '), KeyModifiers::NONE);
        assert!(ai.key(&space));
        let escape = KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE);
        assert!(ai.key(&escape));
        assert!(ai.pending.is_empty());
    }

    #[test]
    fn a_prompt_without_a_session_starts_one_and_sends_when_ready() {
        let sent = Rc::new(RefCell::new(Vec::new()));
        let started = Rc::new(RefCell::new(0));
        let mut ai = AiState::new();
        ai.set_session(Box::new(FakeSession {
            sent: Rc::clone(&sent),
            answered: Rc::new(RefCell::new(Vec::new())),
            loaded: Rc::new(RefCell::new(Vec::new())),
            ready: Rc::new(Cell::new(false)),
            started: Rc::clone(&started),
        }));
        ai.prompt = String::from("hey");
        ai.send();
        assert_eq!(*started.borrow(), 1);
        assert!(sent.borrow().is_empty());
        assert_eq!(ai.held.as_deref(), Some("hey"));
        assert!(!ai.entries.iter().any(|entry| matches!(entry, Entry::Error(_))));

        ai.apply(AiEvent::Ready);
        assert_eq!(sent.borrow().len(), 1);
        assert_eq!(sent.borrow()[0], "hey");
        assert!(ai.held.is_none());
    }
}
