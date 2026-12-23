//! The ai conversation: its state, its keys, and its two loops.
//!
//! One conversation is a [`State`]: the transcript, the prompt line, the
//! status, how far it is scrolled and which boxes are open. [`on_key`] and
//! [`on_event`] are the whole behaviour, as plain functions, so the box can be
//! tested without a terminal. [`run_interactive`] draws that state in the
//! alternate screen and reads real keys; [`run_headless`] reads and writes
//! lines, for a pipe or a file.

use std::collections::HashSet;
use std::io::{BufRead, Write};
use std::time::{Duration, Instant};

use super::box_ui::{BoxLine, BoxModel};
use super::client::{AgentClient, AgentEvent, PermissionRequest};
use super::diff::Diff;
use super::transcript::{Kind, Transcript};

/// How far one scroll key moves the box.
const SCROLL_STEP: usize = 5;

/// What the agent is doing right now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Status {
    /// Waiting for the user to type a prompt.
    Idle,
    /// The agent is answering.
    Streaming,
    /// The agent asked permission.
    Permission,
    /// A change waits for the user's approval.
    Approval,
    /// The last turn ended.
    Done,
    /// The last turn failed.
    Failed(String),
}

impl Status {
    /// The word the status line shows.
    pub fn name(&self) -> &str {
        match self {
            Status::Idle => "idle",
            Status::Streaming => "streaming",
            Status::Permission => "permission",
            Status::Approval => "approval",
            Status::Done => "done",
            Status::Failed(_) => "failed",
        }
    }
}

/// A change the agent proposed and the user has not answered yet.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pending {
    /// The tool call it came from.
    pub id: String,
    pub diff: Diff,
}

/// One conversation.
pub struct State {
    pub agent: String,
    pub model: String,
    pub transcript: Transcript,
    pub input: String,
    pub status: Status,
    pub scroll: usize,
    /// The block indices whose box is open.
    pub expanded: HashSet<usize>,
    pub pending: Option<Pending>,
    pub permission: Option<PermissionRequest>,
    /// Short notes shown with the status, such as a cancel.
    pub notes: Vec<String>,
    pub started: Instant,
}

impl State {
    pub fn new(agent: impl Into<String>, model: impl Into<String>) -> Self {
        Self {
            agent: agent.into(),
            model: model.into(),
            transcript: Transcript::new(),
            input: String::new(),
            status: Status::Idle,
            scroll: 0,
            expanded: HashSet::new(),
            pending: None,
            permission: None,
            notes: Vec::new(),
            started: Instant::now(),
        }
    }

    /// The seconds since the conversation began.
    pub fn elapsed(&self) -> u64 {
        self.started.elapsed().as_secs()
    }

    /// Toggles the box of the last block.
    pub fn toggle_last(&mut self) {
        let Some(index) = self.transcript.blocks().len().checked_sub(1) else {
            return;
        };
        if !self.expanded.remove(&index) {
            self.expanded.insert(index);
        }
    }

    fn note(&mut self, text: impl Into<String>) {
        self.notes.push(text.into());
        if self.notes.len() > 3 {
            self.notes.remove(0);
        }
    }

    /// Marks the pending tool block with the user's answer.
    fn settle(&mut self, approved: bool) {
        if let Some(pending) = self.pending.take() {
            if let Some(block) = self
                .transcript
                .block_with_field_mut("id", &pending.id)
            {
                block.set_field("approved", if approved { "yes" } else { "no" });
            }
        }
    }
}

/// A key the ai box acts on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    Char(char),
    Enter,
    Escape,
    Backspace,
    Tab,
    Up,
    Down,
    PageUp,
    PageDown,
    Ctrl(char),
    Other,
}

/// What a key asked the loop to do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Action {
    None,
    /// Send the prompt line.
    Send,
    /// Stop the agent's turn.
    Cancel,
    /// Accept the pending change or permission.
    Approve,
    /// Refuse the pending change or permission.
    Deny,
    /// Leave the ai box.
    Quit,
}

/// Acts on one key, changing the state.
pub fn on_key(state: &mut State, key: Key) -> Action {
    if key == Key::Ctrl('q') {
        return Action::Quit;
    }
    match key {
        Key::PageUp => {
            state.scroll += SCROLL_STEP;
            return Action::None;
        }
        Key::PageDown => {
            state.scroll = state.scroll.saturating_sub(SCROLL_STEP);
            return Action::None;
        }
        Key::Up => {
            state.scroll += 1;
            return Action::None;
        }
        Key::Down => {
            state.scroll = state.scroll.saturating_sub(1);
            return Action::None;
        }
        Key::Tab => {
            state.toggle_last();
            return Action::None;
        }
        _ => {}
    }
    let status = state.status.clone();
    match status {
        Status::Approval => match key {
            Key::Char('y') | Key::Enter => Action::Approve,
            Key::Char('n') | Key::Escape => Action::Deny,
            _ => Action::None,
        },
        Status::Permission => match key {
            Key::Char('a') | Key::Char('y') | Key::Enter => Action::Approve,
            Key::Char('d') | Key::Char('n') | Key::Escape => Action::Deny,
            _ => Action::None,
        },
        Status::Streaming => match key {
            Key::Escape => Action::Cancel,
            _ => Action::None,
        },
        Status::Idle | Status::Done | Status::Failed(_) => match key {
            Key::Enter => {
                if state.input.trim().is_empty() {
                    Action::None
                } else {
                    Action::Send
                }
            }
            Key::Escape => {
                state.input.clear();
                Action::None
            }
            Key::Backspace => {
                state.input.pop();
                Action::None
            }
            Key::Char(ch) => {
                state.input.push(ch);
                Action::None
            }
            _ => Action::None,
        },
    }
}

/// Takes in one event from the agent, changing the state.
pub fn on_event(state: &mut State, event: AgentEvent) {
    match event {
        AgentEvent::Answer(chunk) => {
            state.transcript.append(Kind::Answer, &chunk);
            state.status = Status::Streaming;
        }
        AgentEvent::Thought(chunk) => {
            state.transcript.append(Kind::Thought, &chunk);
            state.status = Status::Streaming;
        }
        AgentEvent::ToolCall(call) => {
            let index = state.transcript.push(Kind::Tool, call.title.clone());
            let block = &mut state.transcript.blocks_mut()[index];
            block.set_field("id", call.id);
            block.set_field("kind", call.kind.name());
            block.set_field("status", call.status.name());
            state.status = Status::Streaming;
        }
        AgentEvent::ToolCallUpdate { id, status, diff } => {
            if let Some(block) = state.transcript.block_with_field_mut("id", &id) {
                block.set_field("status", status.name());
                if let Some(diff) = &diff {
                    block.text.push('\n');
                    for line in diff.lines() {
                        block.text.push_str(&line.rendered());
                        block.text.push('\n');
                    }
                }
            }
            if let Some(diff) = diff {
                if !diff.is_empty() {
                    state.pending = Some(Pending { id, diff });
                    state.status = Status::Approval;
                    state.scroll = 0;
                }
            }
        }
        AgentEvent::Plan(text) => {
            let index = state.transcript.push(Kind::Thought, text);
            state.transcript.blocks_mut()[index].set_field("kind", "plan");
        }
        AgentEvent::Permission(request) => {
            let index = state.transcript.push(Kind::Permission, request.question.clone());
            let block = &mut state.transcript.blocks_mut()[index];
            block.set_field("id", request.id.clone());
            block.set_field("options", request.options.join(", "));
            state.permission = Some(request);
            state.status = Status::Permission;
            state.scroll = 0;
        }
        AgentEvent::Usage { input, output } => state.transcript.add_usage(input, output),
        AgentEvent::Done => state.status = Status::Done,
        AgentEvent::Failed(why) => {
            let index = state.transcript.push(Kind::Thought, why.clone());
            state.transcript.blocks_mut()[index].set_field("level", "error");
            state.status = Status::Failed(why);
        }
    }
}

/// The lines of a text, each with a prefix.
fn prefixed(text: &str, first: &str, rest: &str) -> Vec<String> {
    text.lines()
        .enumerate()
        .map(|(n, line)| format!("{}{line}", if n == 0 { first } else { rest }))
        .collect()
}

/// The box of the conversation, ready to draw.
pub fn view(state: &State) -> BoxModel {
    let mut body = Vec::new();
    for (index, block) in state.transcript.blocks().iter().enumerate() {
        let open = state.expanded.contains(&index);
        match block.kind {
            Kind::Prompt => {
                for line in prefixed(&block.text, "› ", "  ") {
                    body.push(BoxLine::new("text", line));
                }
            }
            Kind::Answer => {
                for line in block.text.lines() {
                    body.push(BoxLine::new("text", format!("  {line}")));
                }
            }
            Kind::Thought => {
                let role = if block.field("level") == Some("error") {
                    "error"
                } else {
                    "dim"
                };
                if open {
                    for line in block.text.lines() {
                        body.push(BoxLine::new(role, format!("· {line}")));
                    }
                } else {
                    let first = block.text.lines().next().unwrap_or("");
                    body.push(BoxLine::new(role, format!("· {first}  [tab]")));
                }
            }
            Kind::Tool => {
                let status = block.field("status").unwrap_or("pending");
                let title = block.text.lines().next().unwrap_or("");
                let approved = block.field("approved");
                let mark = match approved {
                    Some("yes") => " ✓",
                    Some("no") => " ✗",
                    _ => "",
                };
                body.push(BoxLine::new(
                    "text",
                    format!("⚙ {title} [{status}]{mark}"),
                ));
                if open {
                    for line in block.text.lines().skip(1) {
                        let role = if line.starts_with('-') {
                            "error"
                        } else if line.starts_with('+') {
                            "text"
                        } else {
                            "dim"
                        };
                        body.push(BoxLine::new(role, format!("  {line}")));
                    }
                }
            }
            Kind::Permission => {
                body.push(BoxLine::new(
                    "error",
                    format!("? {}", block.text),
                ));
                if let Some(options) = block.field("options") {
                    body.push(BoxLine::new("dim", format!("  {options}")));
                }
            }
        }
    }
    for note in &state.notes {
        body.push(BoxLine::new("dim", note.clone()));
    }

    let mut status = format!(
        "{} · {} · {} tokens · {} · {}s",
        state.agent,
        state.model,
        state.transcript.tokens(),
        state.status.name(),
        state.elapsed()
    );
    match &state.status {
        Status::Failed(why) => status.push_str(&format!(": {why}")),
        Status::Approval => status.push_str("  [y] apply  [n] keep  [pgup/pgdn] scroll"),
        Status::Permission => status.push_str("  [a] allow  [d] deny"),
        Status::Streaming => status.push_str("  [esc] cancel  [tab] expand"),
        _ => status.push_str("  [enter] send  [tab] expand  [ctrl-q] quit"),
    }
    let hint = match &state.status {
        Status::Approval => "  approve the change above? y/n",
        Status::Permission => "  allow the agent? a/d",
        _ => "",
    };

    BoxModel {
        title: format!("ai · {}", state.agent),
        right: state.model.clone(),
        body,
        status: vec![BoxLine::new("dim", status)],
        input: Some(BoxLine::new("text", format!("> {}{hint}", state.input))),
        focused: true,
    }
}

/// Converts a crossterm key into the box's key.
pub fn key_of(code: crossterm::event::KeyCode, modifiers: crossterm::event::KeyModifiers) -> Key {
    use crossterm::event::{KeyCode, KeyModifiers};
    let control = modifiers.contains(KeyModifiers::CONTROL);
    match code {
        KeyCode::Char(ch) if control => Key::Ctrl(ch),
        KeyCode::Char(ch) => Key::Char(ch),
        KeyCode::Enter => Key::Enter,
        KeyCode::Esc => Key::Escape,
        KeyCode::Backspace => Key::Backspace,
        KeyCode::Tab => Key::Tab,
        KeyCode::Up => Key::Up,
        KeyCode::Down => Key::Down,
        KeyCode::PageUp => Key::PageUp,
        KeyCode::PageDown => Key::PageDown,
        _ => Key::Other,
    }
}

/// What the loops do with the keys and events they read.
struct Conversation<'a> {
    state: &'a mut State,
    client: &'a mut dyn AgentClient,
    session: String,
    approved: Vec<Diff>,
}

impl Conversation<'_> {
    /// Sends the prompt line, when there is one.
    fn send(&mut self) {
        let text = std::mem::take(&mut self.state.input);
        if text.trim().is_empty() {
            return;
        }
        self.state.transcript.push(Kind::Prompt, text.clone());
        self.state.status = Status::Streaming;
        self.state.scroll = 0;
        if let Err(error) = self.client.prompt(&self.session, &text) {
            self.state.status = Status::Failed(error.to_string());
        }
    }

    /// Answers the pending approval or permission with yes or no.
    fn answer(&mut self, yes: bool) {
        if self.state.pending.is_some() {
            if yes {
                if let Some(pending) = &self.state.pending {
                    self.approved.push(pending.diff.clone());
                }
            }
            self.state.settle(yes);
            self.state.status = Status::Idle;
            return;
        }
        if let Some(request) = self.state.permission.take() {
            let decision = if yes {
                request
                    .options
                    .first()
                    .cloned()
                    .unwrap_or_else(|| "allow".to_string())
            } else {
                "deny".to_string()
            };
            self.client.answer_permission(&request.id, &decision);
            self.state.status = Status::Streaming;
        }
    }

    /// Cancels the turn.
    fn cancel(&mut self) {
        self.client.cancel(&self.session);
        self.state.note("cancelled");
        self.state.status = Status::Idle;
    }
}

/// Runs the conversation in the terminal box until the user quits.
///
/// Answers the changes the user approved, in order. Nothing is written into
/// the document here: the caller applies the returned diffs.
pub fn run_interactive(state: &mut State, client: &mut dyn AgentClient) -> Vec<Diff> {
    use crossterm::event::{self, Event, KeyEventKind};
    use crossterm::terminal::{self, EnterAlternateScreen, LeaveAlternateScreen};
    use crossterm::{cursor, execute, terminal::Clear, terminal::ClearType};
    use std::io::{stdout, IsTerminal};

    if !std::io::stdin().is_terminal() {
        return Vec::new();
    }
    let session = match client.start() {
        Ok(session) => session,
        Err(error) => {
            state.status = Status::Failed(error.to_string());
            println!("{error}");
            return Vec::new();
        }
    };
    let mut talk = Conversation {
        state,
        client,
        session,
        approved: Vec::new(),
    };

    if terminal::enable_raw_mode().is_err() {
        return Vec::new();
    }
    let mut out = stdout();
    let _ = execute!(out, EnterAlternateScreen, cursor::Hide);
    loop {
        let (width, height) = terminal::size().unwrap_or((80, 24));
        let model = view(talk.state);
        let lines = model.draw(width as usize, height as usize, talk.state.scroll);
        let _ = execute!(out, cursor::MoveTo(0, 0), Clear(ClearType::FromCursorDown));
        for line in lines {
            let _ = write!(out, "{line}\r\n");
        }
        let _ = out.flush();

        if event::poll(Duration::from_millis(30)).unwrap_or(false) {
            if let Ok(Event::Key(key)) = event::read() {
                if matches!(key.kind, KeyEventKind::Press | KeyEventKind::Repeat) {
                    match on_key(talk.state, key_of(key.code, key.modifiers)) {
                        Action::Send => talk.send(),
                        Action::Cancel => talk.cancel(),
                        Action::Approve => talk.answer(true),
                        Action::Deny => talk.answer(false),
                        Action::Quit => break,
                        Action::None => {}
                    }
                }
            }
        }
        while let Some(event) = talk.client.poll_event() {
            on_event(talk.state, event);
        }
    }
    let _ = execute!(out, LeaveAlternateScreen, cursor::Show);
    let _ = terminal::disable_raw_mode();
    talk.approved
}

/// Runs one turn without a terminal: the prompt is sent, the events are
/// printed as they come, and the questions are answered from `answers`.
///
/// Answers the changes the user approved, in order.
pub fn run_headless(
    state: &mut State,
    client: &mut dyn AgentClient,
    prompt: &str,
    answers: &mut dyn BufRead,
    out: &mut dyn Write,
) -> Vec<Diff> {
    let session = match client.start() {
        Ok(session) => session,
        Err(error) => {
            state.status = Status::Failed(error.to_string());
            let _ = writeln!(out, "{error}");
            return Vec::new();
        }
    };
    let mut talk = Conversation {
        state,
        client,
        session,
        approved: Vec::new(),
    };
    talk.state.transcript.push(Kind::Prompt, prompt.to_string());
    talk.state.status = Status::Streaming;
    if let Err(error) = talk.client.prompt(&talk.session, prompt) {
        talk.state.status = Status::Failed(error.to_string());
        let _ = writeln!(out, "{error}");
        return Vec::new();
    }

    loop {
        let Some(event) = talk.client.poll_event() else {
            // The turn ends with a done or failed event: until one comes the
            // client is still working.
            std::thread::sleep(Duration::from_millis(10));
            continue;
        };
        match event {
            AgentEvent::Answer(chunk) => {
                on_event(talk.state, AgentEvent::Answer(chunk.clone()));
                let _ = write!(out, "{chunk}");
            }
            AgentEvent::Thought(chunk) => {
                on_event(talk.state, AgentEvent::Thought(chunk.clone()));
                let _ = writeln!(out, "· {chunk}");
            }
            AgentEvent::ToolCall(call) => {
                let _ = writeln!(out, "⚙ {} [{}]", call.title, call.status.name());
                on_event(talk.state, AgentEvent::ToolCall(call));
            }
            AgentEvent::ToolCallUpdate { id, status, diff } => {
                let _ = writeln!(out, "⚙ {id} [{}]", status.name());
                if let Some(diff) = &diff {
                    let _ = writeln!(out, "--- {}", diff.label);
                    for line in diff.lines() {
                        let _ = writeln!(out, "{}", line.rendered());
                    }
                }
                let approved = diff.is_some() && ask_yes(answers, out, "apply the change? [y/N] ");
                on_event(
                    talk.state,
                    AgentEvent::ToolCallUpdate {
                        id,
                        status,
                        diff: diff.clone(),
                    },
                );
                if diff.is_some() {
                    talk.answer(approved);
                }
            }
            AgentEvent::Permission(request) => {
                let _ = writeln!(out, "? {}", request.question);
                if !request.options.is_empty() {
                    let _ = writeln!(out, "  {}", request.options.join(", "));
                }
                let line = read_answer(answers);
                let decision = line.trim().to_string();
                let decision = if decision.is_empty() {
                    "deny".to_string()
                } else {
                    decision
                };
                let _ = writeln!(out, "  answered: {decision}");
                talk.client.answer_permission(&request.id, &decision);
                on_event(talk.state, AgentEvent::Permission(request));
                talk.state.permission = None;
                talk.state.status = Status::Streaming;
            }
            AgentEvent::Plan(text) => {
                let _ = writeln!(out, "plan: {text}");
                on_event(talk.state, AgentEvent::Plan(text));
            }
            AgentEvent::Usage { input, output } => {
                let _ = writeln!(out, "tokens: {input} in, {output} out");
                on_event(talk.state, AgentEvent::Usage { input, output });
            }
            AgentEvent::Done => {
                on_event(talk.state, AgentEvent::Done);
                let _ = writeln!(out);
                break;
            }
            AgentEvent::Failed(why) => {
                let _ = writeln!(out, "failed: {why}");
                on_event(talk.state, AgentEvent::Failed(why));
                break;
            }
        }
    }
    let _ = out.flush();
    talk.approved
}

/// Reads an answer line; the end of the input is an empty answer.
fn read_answer(answers: &mut dyn BufRead) -> String {
    let mut line = String::new();
    match answers.read_line(&mut line) {
        Ok(0) | Err(_) => String::new(),
        Ok(_) => line,
    }
}

/// Asks a yes or no question, no by default.
fn ask_yes(answers: &mut dyn BufRead, out: &mut dyn Write, question: &str) -> bool {
    let _ = write!(out, "{question}");
    let _ = out.flush();
    let answer = read_answer(answers);
    matches!(answer.trim(), "y" | "yes")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ai::client::{self, Scripted};

    fn scripted(text: &str) -> Scripted {
        Scripted::from_text(text).unwrap()
    }

    #[test]
    fn a_key_is_a_key() {
        use crossterm::event::{KeyCode, KeyModifiers};
        assert_eq!(key_of(KeyCode::Char('a'), KeyModifiers::NONE), Key::Char('a'));
        assert_eq!(key_of(KeyCode::Char('q'), KeyModifiers::CONTROL), Key::Ctrl('q'));
        assert_eq!(key_of(KeyCode::Enter, KeyModifiers::NONE), Key::Enter);
        assert_eq!(key_of(KeyCode::PageUp, KeyModifiers::NONE), Key::PageUp);
        assert_eq!(key_of(KeyCode::F(1), KeyModifiers::NONE), Key::Other);
    }

    #[test]
    fn typing_and_sending() {
        let mut state = State::new("opencode", "model");
        assert_eq!(on_key(&mut state, Key::Enter), Action::None);
        on_key(&mut state, Key::Char('h'));
        on_key(&mut state, Key::Char('i'));
        assert_eq!(state.input, "hi");
        on_key(&mut state, Key::Backspace);
        assert_eq!(state.input, "h");
        on_key(&mut state, Key::Char('i'));
        assert_eq!(on_key(&mut state, Key::Enter), Action::Send);
        on_key(&mut state, Key::Escape);
        assert_eq!(state.input, "");
    }

    #[test]
    fn escaping_while_streaming_cancels_and_scrolling_moves() {
        let mut state = State::new("opencode", "model");
        state.status = Status::Streaming;
        assert_eq!(on_key(&mut state, Key::Escape), Action::Cancel);
        assert_eq!(on_key(&mut state, Key::PageUp), Action::None);
        assert_eq!(state.scroll, SCROLL_STEP);
        assert_eq!(on_key(&mut state, Key::PageDown), Action::None);
        assert_eq!(state.scroll, 0);
        assert_eq!(on_key(&mut state, Key::Ctrl('q')), Action::Quit);
    }

    #[test]
    fn a_tool_diff_waits_for_approval() {
        let mut state = State::new("opencode", "model");
        on_event(
            &mut state,
            AgentEvent::ToolCall(client::ToolCall {
                id: "t1".into(),
                title: "edit".into(),
                kind: client::ToolKind::Edit,
                status: client::ToolStatus::Running,
            }),
        );
        on_event(
            &mut state,
            AgentEvent::ToolCallUpdate {
                id: "t1".into(),
                status: client::ToolStatus::Completed,
                diff: Some(Diff::new("page", "old", "new")),
            },
        );
        assert_eq!(state.status, Status::Approval);
        assert!(state.pending.is_some());
        assert_eq!(on_key(&mut state, Key::Char('y')), Action::Approve);
        assert_eq!(on_key(&mut state, Key::Char('n')), Action::Deny);
        // The transcript now holds the tool and its diff.
        let tool = state.transcript.last_of(Kind::Tool).unwrap();
        assert_eq!(tool.field("status"), Some("completed"));
        assert!(tool.text.contains("-old"));
        assert!(tool.text.contains("+new"));
    }

    #[test]
    fn a_permission_is_a_question_with_options() {
        let mut state = State::new("opencode", "model");
        on_event(
            &mut state,
            AgentEvent::Permission(PermissionRequest {
                id: "p1".into(),
                question: "Allow the edit?".into(),
                options: vec!["allow".into(), "deny".into()],
            }),
        );
        assert_eq!(state.status, Status::Permission);
        assert_eq!(on_key(&mut state, Key::Char('a')), Action::Approve);
        assert_eq!(on_key(&mut state, Key::Char('d')), Action::Deny);
        assert_eq!(state.permission.as_ref().unwrap().id, "p1");
        let block = state.transcript.last_of(Kind::Permission).unwrap();
        assert_eq!(block.field("options"), Some("allow, deny"));
    }

    #[test]
    fn tab_opens_and_closes_the_last_box() {
        let mut state = State::new("opencode", "model");
        on_event(&mut state, AgentEvent::Thought("a thought".into()));
        on_key(&mut state, Key::Tab);
        assert!(state.expanded.contains(&0));
        on_key(&mut state, Key::Tab);
        assert!(!state.expanded.contains(&0));
    }

    #[test]
    fn the_view_names_the_agent_model_tokens_and_status() {
        let mut state = State::new("opencode", "gpt");
        on_event(&mut state, AgentEvent::Answer("hello".into()));
        on_event(&mut state, AgentEvent::Usage { input: 3, output: 4 });
        let model = view(&state);
        assert!(model.title.contains("opencode"));
        assert_eq!(model.right, "gpt");
        assert!(model.body.iter().any(|line| line.text.contains("hello")));
        let status = &model.status[0].text;
        assert!(status.contains("7 tokens"));
        assert!(status.contains("streaming"));
    }

    #[test]
    fn a_headless_turn_prints_the_answer_and_approves_the_diff() {
        let mut state = State::new("scripted", "scripted");
        let mut client = scripted(
            "answer hello\nthought hmm\ntool t1 | edit | edit\ndiff t1 | page\n-old\n+new\nend\ndone\n",
        );
        let mut answers = std::io::Cursor::new(b"y\n".to_vec());
        let mut out = Vec::new();
        let approved = run_headless(
            &mut state,
            &mut client,
            "change it",
            &mut answers,
            &mut out,
        );
        let printed = String::from_utf8(out).unwrap();
        assert!(printed.contains("hello"));
        assert!(printed.contains("-old"));
        assert!(printed.contains("+new"));
        assert_eq!(approved, vec![Diff::new("page", "old", "new")]);
        let tool = state.transcript.last_of(Kind::Tool).unwrap();
        assert_eq!(tool.field("approved"), Some("yes"));
    }

    #[test]
    fn a_headless_turn_keeps_the_diff_when_denied() {
        let mut state = State::new("scripted", "scripted");
        let mut client = scripted("diff t1 | page\n-old\n+new\nend\ndone\n");
        let mut answers = std::io::Cursor::new(b"n\n".to_vec());
        let mut out = Vec::new();
        let approved = run_headless(&mut state, &mut client, "change it", &mut answers, &mut out);
        assert!(approved.is_empty());
    }

    #[test]
    fn a_headless_turn_answers_a_permission() {
        let mut state = State::new("scripted", "scripted");
        let mut client = scripted("permission p1 | Allow? | allow,deny\ndone\n");
        let mut answers = std::io::Cursor::new(b"deny\n".to_vec());
        let mut out = Vec::new();
        run_headless(&mut state, &mut client, "go", &mut answers, &mut out);
        assert_eq!(
            state.transcript.last_of(Kind::Permission).unwrap().field("id"),
            Some("p1")
        );
    }

    #[test]
    fn a_failed_turn_is_recorded_and_shown() {
        let mut state = State::new("scripted", "scripted");
        let mut client = scripted("fail the agent left\n");
        let mut answers = std::io::Cursor::new(Vec::new());
        let mut out = Vec::new();
        run_headless(&mut state, &mut client, "go", &mut answers, &mut out);
        assert_eq!(state.status, Status::Failed("the agent left".into()));
        let block = state.transcript.last_of(Kind::Thought).unwrap();
        assert_eq!(block.field("level"), Some("error"));
        assert!(String::from_utf8(out).unwrap().contains("failed: the agent left"));
    }

    #[test]
    fn an_empty_prompt_is_not_sent() {
        let mut state = State::new("opencode", "model");
        assert_eq!(on_key(&mut state, Key::Enter), Action::None);
    }
}
