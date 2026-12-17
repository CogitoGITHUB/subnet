//! Per-pane agent state: what the coding agent in a pane is doing, who said
//! so, and the box the multiplexer draws it in.
//!
//! The model mirrors the way an agent pane is read: several sources can claim
//! the same pane at once (the harness reporting for itself through a hook, a
//! rule matched against the rendered screen, the foreground-process detector,
//! the output-stall timer), so every claim carries a [`Source`] and a claim
//! only replaces one ranked at or below itself. [`PaneAgent`] keeps the
//! winning claim, the harness it belongs to and the time it last changed;
//! [`Agents`] holds one per pane and renders them as rows of the console box
//! style.
//!
//! [`Detector`] turns the two inputs the multiplexer actually has into
//! reports: the tail of a pane's screen text, classified by ordered
//! [`ScreenRule`]s, and harness hook events, classified by [`HookEvent`].
//! The rules are data, so a caller can add its own without touching the
//! classification order.

use std::time::{SystemTime, UNIX_EPOCH};

use crate::mux::mux_box::{body_row, edge_line, rule_line, Row, RowRole};

/// What an agent in a pane is doing.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum AgentState {
    /// The agent is running a turn.
    Working,
    /// The agent waits for a person: an approval, a question or auth.
    NeedsInput,
    /// The agent finished its turn.
    Done,
    /// The agent stopped on an error.
    Errored,
    /// The agent stopped on its harness's usage or rate limit.
    LimitReached,
    /// The agent waits on something else, such as a subagent's prompt.
    BlockedBy,
    /// An agent is present and at rest, with nothing asked of it.
    #[default]
    Ready,
}

impl AgentState {
    /// Every state, in the order they are declared.
    pub const ALL: [AgentState; 7] = [
        AgentState::Working,
        AgentState::NeedsInput,
        AgentState::Done,
        AgentState::Errored,
        AgentState::LimitReached,
        AgentState::BlockedBy,
        AgentState::Ready,
    ];

    /// The wire spelling, as a hook or a config file writes it.
    pub fn name(self) -> &'static str {
        match self {
            AgentState::Working => "working",
            AgentState::NeedsInput => "needs_input",
            AgentState::Done => "done",
            AgentState::Errored => "errored",
            AgentState::LimitReached => "limit_reached",
            AgentState::BlockedBy => "blocked_by",
            AgentState::Ready => "ready",
        }
    }

    /// The short spelling a row shows.
    pub fn label(self) -> &'static str {
        match self {
            AgentState::Working => "working",
            AgentState::NeedsInput => "needs input",
            AgentState::Done => "done",
            AgentState::Errored => "errored",
            AgentState::LimitReached => "limit",
            AgentState::BlockedBy => "blocked",
            AgentState::Ready => "ready",
        }
    }

    /// The mark drawn in front of a pane's name.
    pub fn glyph(self) -> &'static str {
        match self {
            AgentState::Working => "●",
            AgentState::NeedsInput => "◆",
            AgentState::Done => "✓",
            AgentState::Errored => "✗",
            AgentState::LimitReached => "!",
            AgentState::BlockedBy => "◇",
            AgentState::Ready => "○",
        }
    }

    /// The role the row is painted with: a running or finished agent reads as
    /// text, one that wants a person or stopped on a limit reads as an error,
    /// and a quiet one is dim.
    pub fn role(self) -> RowRole {
        match self {
            AgentState::Working | AgentState::Done => RowRole::Text,
            AgentState::NeedsInput
            | AgentState::Errored
            | AgentState::LimitReached
            | AgentState::BlockedBy => RowRole::Error,
            AgentState::Ready => RowRole::Dim,
        }
    }

    /// How urgent the state is when several panes are rolled up into one
    /// summary. Higher wins.
    pub fn rank(self) -> u8 {
        match self {
            AgentState::Errored => 12,
            AgentState::NeedsInput => 10,
            AgentState::BlockedBy => 10,
            AgentState::LimitReached => 9,
            AgentState::Done => 8,
            AgentState::Working => 6,
            AgentState::Ready => 2,
        }
    }

    /// The rank once a person has looked at the pane. Only a finished agent
    /// drops: done stops being urgent the moment it is seen.
    pub fn rank_for(self, seen: bool) -> u8 {
        match (self, seen) {
            (AgentState::Done, true) => 4,
            _ => self.rank(),
        }
    }

    /// Whether a person has to act on the pane now.
    pub fn needs_you(self) -> bool {
        matches!(
            self,
            AgentState::NeedsInput | AgentState::BlockedBy | AgentState::Errored
        )
    }

    /// The coarse reading: what the agent is doing, with the reason for a
    /// block left to the message.
    pub fn activity(self) -> &'static str {
        match self {
            AgentState::Working => "working",
            AgentState::NeedsInput | AgentState::BlockedBy => "waiting",
            AgentState::Done
            | AgentState::Errored
            | AgentState::LimitReached
            | AgentState::Ready => "resting",
        }
    }

    /// Resolve a wire value. Hyphens and spaces are accepted for underscores,
    /// so a display label parses too.
    pub fn parse(name: &str) -> Option<AgentState> {
        let name = name
            .trim()
            .to_ascii_lowercase()
            .replace('-', "_")
            .replace(' ', "_");
        AgentState::ALL
            .into_iter()
            .find(|state| state.name() == name.as_str())
    }
}

/// The coding-agent harness a pane runs.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum AgentKind {
    ClaudeCode,
    Codex,
    Copilot,
    CursorAgent,
    GeminiCli,
    OpenCode,
    Amp,
    Kilo,
    Kimi,
    Omp,
    Pi,
    Qwen,
    Crush,
    Droid,
    Grok,
    Hermes,
    Qoder,
    Antigravity,
    Devin,
    #[default]
    Unknown,
}

impl AgentKind {
    /// The harness id a hook names itself by.
    pub fn id(self) -> &'static str {
        match self {
            AgentKind::ClaudeCode => "claude-code",
            AgentKind::Codex => "codex",
            AgentKind::Copilot => "copilot",
            AgentKind::CursorAgent => "cursor-agent",
            AgentKind::GeminiCli => "gemini-cli",
            AgentKind::OpenCode => "opencode",
            AgentKind::Amp => "amp",
            AgentKind::Kilo => "kilo",
            AgentKind::Kimi => "kimi",
            AgentKind::Omp => "omp",
            AgentKind::Pi => "pi",
            AgentKind::Qwen => "qwen",
            AgentKind::Crush => "crush",
            AgentKind::Droid => "droid",
            AgentKind::Grok => "grok",
            AgentKind::Hermes => "hermes",
            AgentKind::Qoder => "qoder",
            AgentKind::Antigravity => "antigravity",
            AgentKind::Devin => "devin",
            AgentKind::Unknown => "unknown",
        }
    }

    /// Whether the harness reports the pane's state itself. The others report
    /// only their conversation id and leave the state to the screen rules.
    pub fn reports_state(self) -> bool {
        matches!(
            self,
            AgentKind::ClaudeCode
                | AgentKind::Codex
                | AgentKind::Copilot
                | AgentKind::CursorAgent
                | AgentKind::GeminiCli
                | AgentKind::OpenCode
                | AgentKind::Amp
                | AgentKind::Kilo
                | AgentKind::Kimi
                | AgentKind::Omp
                | AgentKind::Pi
                | AgentKind::Qwen
        )
    }

    /// Resolve a harness id, ignoring case, hyphens and underscores.
    pub fn parse(name: &str) -> AgentKind {
        let name: String = name
            .chars()
            .filter(|c| c.is_ascii_alphanumeric())
            .map(|c| c.to_ascii_lowercase())
            .collect();
        match name.as_str() {
            "claudecode" | "claude" => AgentKind::ClaudeCode,
            "codex" => AgentKind::Codex,
            "copilot" => AgentKind::Copilot,
            "cursoragent" | "cursor" => AgentKind::CursorAgent,
            "geminicli" | "gemini" => AgentKind::GeminiCli,
            "opencode" => AgentKind::OpenCode,
            "amp" => AgentKind::Amp,
            "kilo" => AgentKind::Kilo,
            "kimi" => AgentKind::Kimi,
            "omp" => AgentKind::Omp,
            "pi" => AgentKind::Pi,
            "qwen" => AgentKind::Qwen,
            "crush" => AgentKind::Crush,
            "droid" => AgentKind::Droid,
            "grok" => AgentKind::Grok,
            "hermes" => AgentKind::Hermes,
            "qoder" => AgentKind::Qoder,
            "antigravity" => AgentKind::Antigravity,
            "devin" => AgentKind::Devin,
            _ => AgentKind::Unknown,
        }
    }
}

/// What sort of block a waiting agent is on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PromptKind {
    /// A tool or plan the person has to allow or deny.
    Approval,
    /// A question the person has to answer.
    Question,
    /// A login or key the person has to provide.
    Auth,
}

impl PromptKind {
    /// Every prompt kind.
    pub const ALL: [PromptKind; 3] = [PromptKind::Approval, PromptKind::Question, PromptKind::Auth];

    /// The wire spelling.
    pub fn name(self) -> &'static str {
        match self {
            PromptKind::Approval => "approval",
            PromptKind::Question => "question",
            PromptKind::Auth => "auth",
        }
    }

    /// Resolve a wire value.
    pub fn parse(name: &str) -> Option<PromptKind> {
        let name = name.trim().to_ascii_lowercase();
        PromptKind::ALL
            .into_iter()
            .find(|kind| kind.name() == name.as_str())
    }
}

/// Where a pane's agent state came from. The sources are ranked: a source
/// below the one holding a pane cannot take it over.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Source {
    /// The harness, or its hook shim, reporting for itself.
    #[default]
    Report,
    /// The record file the harness writes as it runs.
    Transcript,
    /// The pane's own in-band report.
    Program,
    /// An escape sequence the pane emitted.
    Osc,
    /// A rule matched against the pane's rendered text.
    Screen,
    /// The foreground-process detector recognising an agent.
    Detect,
    /// The output-stall heuristic, the last resort.
    Stall,
}

impl Source {
    /// Every source, in rank order.
    pub const ALL: [Source; 7] = [
        Source::Report,
        Source::Program,
        Source::Transcript,
        Source::Osc,
        Source::Screen,
        Source::Detect,
        Source::Stall,
    ];

    /// The wire spelling.
    pub fn name(self) -> &'static str {
        match self {
            Source::Report => "report",
            Source::Transcript => "transcript",
            Source::Program => "program",
            Source::Osc => "osc",
            Source::Screen => "screen",
            Source::Detect => "detect",
            Source::Stall => "stall",
        }
    }

    /// The precedence. Only the order matters; the numbers are spaced so a
    /// tier can be inserted.
    pub fn rank(self) -> u8 {
        match self {
            Source::Report => 40,
            Source::Program => 38,
            Source::Transcript => 35,
            Source::Osc => 30,
            Source::Screen => 20,
            Source::Detect => 10,
            Source::Stall => 0,
        }
    }

    /// Resolve a wire value. An empty value means a report, which keeps the
    /// authority of a caller predating sources.
    pub fn parse(name: &str) -> Option<Source> {
        let name = name.trim().to_ascii_lowercase();
        if name.is_empty() {
            return Some(Source::Report);
        }
        Source::ALL
            .into_iter()
            .find(|source| source.name() == name.as_str())
    }
}

/// One source's claim on a pane's agent state.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Report {
    /// The state being claimed.
    pub state: AgentState,
    /// What the agent is doing, in the harness's or the screen's words.
    pub message: String,
    /// What sort of block a waiting state is, when the source named one.
    pub prompt: Option<PromptKind>,
    /// Who is claiming.
    pub source: Source,
    /// The harness the claim belongs to, when it is known.
    pub kind: AgentKind,
    /// When not empty, the claim applies only while the pane is in one of
    /// these states. It is how a hook says "clear the block once the tool
    /// ran" without also turning a finished pane back to working.
    pub if_state: Vec<AgentState>,
    /// The report of a conversation starting or resuming.
    pub session_start: bool,
}

impl Report {
    /// A claim of `state` from the default source, a harness report.
    pub fn new(state: AgentState) -> Report {
        Report {
            state,
            ..Report::default()
        }
    }

    pub fn message(mut self, message: impl Into<String>) -> Report {
        self.message = message.into();
        self
    }

    pub fn prompt(mut self, prompt: PromptKind) -> Report {
        self.prompt = Some(prompt);
        self
    }

    pub fn source(mut self, source: Source) -> Report {
        self.source = source;
        self
    }

    pub fn kind(mut self, kind: AgentKind) -> Report {
        self.kind = kind;
        self
    }

    pub fn if_state(mut self, states: impl IntoIterator<Item = AgentState>) -> Report {
        self.if_state = states.into_iter().collect();
        self
    }
}

/// One pane's agent: the winning claim, the harness it runs, and when it last
/// changed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PaneAgent {
    /// The pane's id or name.
    pub pane: String,
    /// The harness the pane runs, when it is known.
    pub kind: AgentKind,
    /// What the agent is doing.
    pub state: AgentState,
    /// What the agent is doing, in words.
    pub message: String,
    /// What sort of block the agent waits on, for a waiting state.
    pub prompt: Option<PromptKind>,
    /// The source of the winning claim.
    pub source: Source,
    /// When the state last changed, in milliseconds on the caller's clock.
    pub last_activity: u64,
    /// Whether a person has looked at the pane since the state was set.
    pub seen: bool,
}

impl PaneAgent {
    /// A pane with nothing claimed yet: at rest, held by no source, so any
    /// report can take it.
    pub fn new(pane: impl Into<String>) -> PaneAgent {
        PaneAgent {
            pane: pane.into(),
            kind: AgentKind::Unknown,
            state: AgentState::Ready,
            message: String::new(),
            prompt: None,
            source: Source::Stall,
            last_activity: 0,
            seen: false,
        }
    }

    /// Record `report` if it may take the pane, stamping `now` as the last
    /// activity, and say whether it did.
    ///
    /// A report from a source ranked below the one holding the pane is
    /// refused, and refusing is not an error: a screen rule guessing at a
    /// pane whose harness reports for itself is the ordinary case, and the
    /// weaker guess has to leave the better answer alone. A report with
    /// `if_state` is refused when the pane is in none of those states.
    pub fn apply(&mut self, report: &Report, now: u64) -> bool {
        if !report.if_state.is_empty() && !report.if_state.contains(&self.state) {
            return false;
        }
        if report.source.rank() < self.source.rank() {
            return false;
        }
        self.state = report.state;
        self.source = report.source;
        if report.kind != AgentKind::Unknown {
            self.kind = report.kind;
        }
        self.message = report.message.clone();
        self.prompt = match report.state {
            AgentState::NeedsInput | AgentState::BlockedBy => Some(
                report
                    .prompt
                    .unwrap_or_else(|| guess_prompt(&report.message)),
            ),
            _ => None,
        };
        self.last_activity = now;
        self.seen = false;
        true
    }

    /// Note that a person has looked at the pane.
    pub fn mark_seen(&mut self) {
        self.seen = true;
    }

    /// The row's words: the mark, the pane and the state, then the message.
    pub fn line(&self) -> String {
        let mut line = format!(
            "{} {} {}",
            self.state.glyph(),
            self.pane,
            self.state.label()
        );
        if !self.message.is_empty() {
            line.push_str(": ");
            line.push_str(&self.message);
        }
        line
    }

    /// The row, painted with the state's role.
    pub fn row(&self) -> Row {
        Row {
            text: self.line(),
            role: self.state.role(),
        }
    }
}

impl Default for PaneAgent {
    fn default() -> PaneAgent {
        PaneAgent::new("")
    }
}

/// Every pane's agent, one entry per pane.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Agents {
    pub panes: Vec<PaneAgent>,
}

impl Agents {
    /// An empty set.
    pub fn new() -> Agents {
        Agents::default()
    }

    /// Apply a report to the named pane, creating it if it is new.
    pub fn apply(&mut self, pane: &str, report: &Report, now: u64) -> bool {
        if let Some(agent) = self.panes.iter_mut().find(|agent| agent.pane == pane) {
            return agent.apply(report, now);
        }
        let mut agent = PaneAgent::new(pane);
        if agent.apply(report, now) {
            self.panes.push(agent);
            true
        } else {
            false
        }
    }

    /// Insert or replace a pane's agent.
    pub fn upsert(&mut self, agent: PaneAgent) {
        match self.panes.iter().position(|held| held.pane == agent.pane) {
            Some(at) => self.panes[at] = agent,
            None => self.panes.push(agent),
        }
    }

    /// Forget a pane, returning its agent.
    pub fn remove(&mut self, pane: &str) -> Option<PaneAgent> {
        let at = self.panes.iter().position(|agent| agent.pane == pane)?;
        Some(self.panes.remove(at))
    }

    pub fn get(&self, pane: &str) -> Option<&PaneAgent> {
        self.panes.iter().find(|agent| agent.pane == pane)
    }

    pub fn get_mut(&mut self, pane: &str) -> Option<&mut PaneAgent> {
        self.panes.iter_mut().find(|agent| agent.pane == pane)
    }

    pub fn len(&self) -> usize {
        self.panes.len()
    }

    pub fn is_empty(&self) -> bool {
        self.panes.is_empty()
    }

    /// How many panes want a person now.
    pub fn needs_you(&self) -> usize {
        self.panes
            .iter()
            .filter(|agent| agent.state.needs_you())
            .count()
    }

    /// The most urgent state, for a one-line summary.
    pub fn summary(&self) -> Option<AgentState> {
        self.panes
            .iter()
            .max_by_key(|agent| agent.state.rank_for(agent.seen))
            .map(|agent| agent.state)
    }

    /// The panes, most urgent first and by name within a rank.
    pub fn sorted(&self) -> Vec<&PaneAgent> {
        let mut panes: Vec<&PaneAgent> = self.panes.iter().collect();
        panes.sort_by(|a, b| {
            b.state
                .rank_for(b.seen)
                .cmp(&a.state.rank_for(a.seen))
                .then_with(|| a.pane.cmp(&b.pane))
        });
        panes
    }

    /// The agents box, exactly `height` rows of `width` characters: a branch
    /// edge naming the box, a body of the most urgent panes, then the bottom
    /// rule. A one-row bar is one closed content row, and a two-row bar is two
    /// content rows, so the box is always closed horizontally.
    pub fn rows(&self, width: usize, height: usize) -> Vec<Row> {
        let width = width.max(3);
        let height = height.max(1);
        let sorted = self.sorted();
        let lines: Vec<Row> = if sorted.is_empty() {
            vec![Row::dim("no agents")]
        } else {
            sorted.iter().map(|agent| agent.row()).collect()
        };
        if height == 1 {
            let (text, role) = match sorted.first() {
                Some(agent) => (format!("agents  {}", agent.line()), agent.state.role()),
                None => ("agents  no agents".to_owned(), RowRole::Dim),
            };
            return vec![body_row(Row { text, role }, width)];
        }
        if height == 2 {
            let mut out: Vec<Row> = lines.into_iter().take(2).collect();
            while out.len() < 2 {
                out.push(Row::default());
            }
            return out.into_iter().map(|line| body_row(line, width)).collect();
        }
        let mut out = vec![Row::border(edge_line("╭", "╮", "agents", "", width))];
        let capacity = height - 2;
        for line in lines.into_iter().take(capacity) {
            out.push(body_row(line, width));
        }
        while out.len() < height - 1 {
            out.push(body_row(Row::default(), width));
        }
        out.push(Row::border(rule_line("╰", "╯", width)));
        out
    }
}

/// One ordered rule of screen classification: if the pane's text holds any of
/// `needles`, the pane is in `state`.
#[derive(Clone, Copy, Debug)]
pub struct ScreenRule {
    pub state: AgentState,
    /// The prompt kind the rule knows, when it knows one.
    pub prompt: Option<PromptKind>,
    /// Lower-case fragments matched against the lower-cased screen text.
    pub needles: &'static [&'static str],
}

/// The rules a screen is read with, most urgent first: a limit outranks an
/// error, an error a prompt, a prompt a finished turn, a finished turn work,
/// and work the resting prompt.
pub const DEFAULT_SCREEN_RULES: &[ScreenRule] = &[
    ScreenRule {
        state: AgentState::LimitReached,
        prompt: None,
        needles: &[
            "usage limit reached",
            "rate limit",
            "hit your limit",
            "limit will reset",
            "quota exceeded",
            "too many requests",
            "out of credits",
            "5-hour limit",
            "weekly limit",
        ],
    },
    ScreenRule {
        state: AgentState::Errored,
        prompt: None,
        needles: &[
            "error:",
            "fatal:",
            "panic:",
            "traceback (most recent call last)",
            "command not found",
            "api error",
            "exception:",
            "failed to",
        ],
    },
    ScreenRule {
        state: AgentState::NeedsInput,
        prompt: Some(PromptKind::Approval),
        needles: &[
            "do you want to proceed",
            "allow this",
            "approve this",
            "waiting for approval",
            "permission to",
            "requires permission",
            "[y/n]",
            "(y/n)",
            "yes/no",
            "press enter to continue",
        ],
    },
    ScreenRule {
        state: AgentState::NeedsInput,
        prompt: Some(PromptKind::Question),
        needles: &[
            "how can i help",
            "what would you like",
            "please provide",
            "enter a value",
            "choose an option",
            "select an option",
            "which one",
        ],
    },
    ScreenRule {
        state: AgentState::Done,
        prompt: None,
        needles: &[
            "task completed",
            "completed successfully",
            "all done",
            "finished successfully",
            "✓ done",
            "done.",
        ],
    },
    ScreenRule {
        state: AgentState::Working,
        prompt: None,
        needles: &[
            "esc to interrupt",
            "thinking",
            "working…",
            "working...",
            "running…",
            "running tests",
            "⠋",
            "⠙",
            "⠹",
            "⠸",
            "✻",
            "tokens",
        ],
    },
    ScreenRule {
        state: AgentState::Ready,
        prompt: None,
        needles: &["ready", "waiting for input", "❯ ", "> "],
    },
];

/// A harness hook event, as the hook command receives it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum HookEvent {
    SessionStart,
    SessionEnd,
    UserPromptSubmit,
    PreToolUse,
    PostToolUse,
    PostToolUseFailure,
    PermissionRequest,
    Notification,
    Stop,
    StopFailure,
    SubagentStart,
    SubagentStop,
}

impl HookEvent {
    /// The event's harness spelling.
    pub fn name(self) -> &'static str {
        match self {
            HookEvent::SessionStart => "SessionStart",
            HookEvent::SessionEnd => "SessionEnd",
            HookEvent::UserPromptSubmit => "UserPromptSubmit",
            HookEvent::PreToolUse => "PreToolUse",
            HookEvent::PostToolUse => "PostToolUse",
            HookEvent::PostToolUseFailure => "PostToolUseFailure",
            HookEvent::PermissionRequest => "PermissionRequest",
            HookEvent::Notification => "Notification",
            HookEvent::Stop => "Stop",
            HookEvent::StopFailure => "StopFailure",
            HookEvent::SubagentStart => "SubagentStart",
            HookEvent::SubagentStop => "SubagentStop",
        }
    }

    /// Resolve an event name, ignoring case and punctuation, so a harness's
    /// own spelling (`pre_tool_use`, `permission.asked`) lands on the same
    /// event.
    pub fn parse(name: &str) -> Option<HookEvent> {
        let name: String = name
            .chars()
            .filter(|c| c.is_ascii_alphanumeric())
            .map(|c| c.to_ascii_lowercase())
            .collect();
        match name.as_str() {
            "sessionstart" => Some(HookEvent::SessionStart),
            "sessionend" => Some(HookEvent::SessionEnd),
            "userpromptsubmit" | "prompt" => Some(HookEvent::UserPromptSubmit),
            "pretooluse" | "tool" => Some(HookEvent::PreToolUse),
            "posttooluse" => Some(HookEvent::PostToolUse),
            "posttoolusefailure" | "toolfailed" => Some(HookEvent::PostToolUseFailure),
            "permissionrequest" | "permissionasked" => Some(HookEvent::PermissionRequest),
            "notification" => Some(HookEvent::Notification),
            "stop" => Some(HookEvent::Stop),
            "stopfailure" => Some(HookEvent::StopFailure),
            "subagentstart" => Some(HookEvent::SubagentStart),
            "subagentstop" => Some(HookEvent::SubagentStop),
            _ => None,
        }
    }

    /// What the event claims about the pane, as tuios maps them: a submitted
    /// prompt and a tool call are work, a permission request or notification
    /// is a block, the end of a turn is done, a failed stop is an error, a
    /// session start is at rest, and a subagent's own events never move the
    /// pane's state.
    pub fn classify(self, kind: AgentKind, payload: &HookPayload) -> Option<Report> {
        let mut report = Report::new(AgentState::Ready);
        report.kind = kind;
        report.source = Source::Report;
        match self {
            HookEvent::SessionStart => {
                report.message = "session started".to_owned();
                report.session_start = true;
            },
            HookEvent::SessionEnd => report.message = "session ended".to_owned(),
            HookEvent::UserPromptSubmit | HookEvent::PreToolUse => {
                report.state = AgentState::Working;
            },
            HookEvent::PostToolUse | HookEvent::PostToolUseFailure => {
                report.state = AgentState::Working;
                report.if_state = vec![AgentState::NeedsInput, AgentState::BlockedBy];
                if self == HookEvent::PostToolUseFailure {
                    report.message = "tool failed".to_owned();
                }
            },
            HookEvent::PermissionRequest => {
                report.state = AgentState::NeedsInput;
                report.prompt = Some(payload.prompt.unwrap_or(PromptKind::Approval));
                report.message = payload.message.clone();
            },
            HookEvent::Notification => {
                report.state = AgentState::NeedsInput;
                report.prompt = Some(
                    payload
                        .prompt
                        .unwrap_or_else(|| guess_prompt(&payload.message)),
                );
                report.message = payload.message.clone();
            },
            HookEvent::Stop => {
                report.state = AgentState::Done;
                report.message = payload.message.clone();
            },
            HookEvent::StopFailure => {
                report.state = AgentState::Errored;
                report.message = if payload.message.is_empty() {
                    "the agent stopped on an error".to_owned()
                } else {
                    payload.message.clone()
                };
            },
            HookEvent::SubagentStart | HookEvent::SubagentStop => return None,
        }
        Some(report)
    }
}

/// What a hook event carries besides its name.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct HookPayload {
    /// The prompt or error text, already cut to one line by the caller.
    pub message: String,
    /// The prompt kind, when the payload named one.
    pub prompt: Option<PromptKind>,
}

impl HookPayload {
    pub fn new(message: impl Into<String>) -> HookPayload {
        HookPayload {
            message: message.into(),
            prompt: None,
        }
    }

    pub fn prompt(mut self, prompt: PromptKind) -> HookPayload {
        self.prompt = Some(prompt);
        self
    }
}

/// Reads agent state from a pane's screen text and from its harness's hook
/// events.
#[derive(Clone, Debug)]
pub struct Detector {
    /// The screen rules, tried in order.
    pub rules: Vec<ScreenRule>,
}

impl Detector {
    /// A detector with the default rules.
    pub fn new() -> Detector {
        Detector {
            rules: DEFAULT_SCREEN_RULES.to_vec(),
        }
    }

    /// Classify the tail of a pane's screen text, if a rule matches it.
    pub fn classify_screen(&self, text: &str) -> Option<Report> {
        if text.is_empty() {
            return None;
        }
        let lower = text.to_lowercase();
        for rule in &self.rules {
            let matched = rule.needles.iter().find(|needle| lower.contains(**needle));
            let Some(needle) = matched else { continue };
            let line = text
                .lines()
                .find(|line| line.to_lowercase().contains(*needle))
                .map(clean_line)
                .unwrap_or_default();
            let mut report = Report::new(rule.state);
            report.source = Source::Screen;
            report.prompt = rule.prompt;
            report.message = match rule.state {
                AgentState::LimitReached => limit_message(&line, reset_hint(text).as_deref()),
                _ => line,
            };
            if rule.state == AgentState::NeedsInput && report.prompt.is_none() {
                report.prompt = Some(guess_prompt(&report.message));
            }
            return Some(report);
        }
        None
    }

    /// Classify the last lines of a pane's screen text.
    pub fn classify_screen_tail(&self, lines: &[&str]) -> Option<Report> {
        self.classify_screen(&lines.join("\n"))
    }

    /// Classify a harness hook event.
    pub fn classify_hook(
        &self,
        kind: AgentKind,
        event: HookEvent,
        payload: &HookPayload,
    ) -> Option<Report> {
        event.classify(kind, payload)
    }
}

impl Default for Detector {
    fn default() -> Detector {
        Detector::new()
    }
}

/// Now, in milliseconds since the unix epoch, for a caller that has no clock
/// of its own to pass.
pub fn now_millis() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_millis() as u64)
        .unwrap_or(0)
}

/// A screen line with its prompt decorations stripped.
fn clean_line(line: &str) -> String {
    let cleaned = line.trim().trim_start_matches(|c: char| {
        matches!(
            c,
            '⎿' | '>'
                | '❯'
                | '●'
                | '◆'
                | '✓'
                | '✗'
                | '◊'
                | '○'
                | '*'
                | '✻'
                | '⠋'
                | '⠙'
                | '⠹'
                | '⠸'
                | ' '
        )
    });
    cleaned.trim().to_owned()
}

/// The first line that mentions a reset, for a limit's message.
fn reset_hint(text: &str) -> Option<String> {
    text.lines()
        .find(|line| line.to_lowercase().contains("reset"))
        .map(clean_line)
        .filter(|line| !line.is_empty())
}

/// A limit's message, with the reset when the screen named one and the line
/// did not already say it.
fn limit_message(line: &str, reset: Option<&str>) -> String {
    let line = if line.is_empty() {
        "usage limit reached"
    } else {
        line
    };
    match reset {
        Some(reset) if !reset.is_empty() && !line.to_lowercase().contains("reset") => {
            format!("{} ({})", line, reset)
        },
        _ => line.to_owned(),
    }
}

/// Whether a message reads as an approval or as a question.
fn guess_prompt(message: &str) -> PromptKind {
    const APPROVAL: [&str; 8] = [
        "approve",
        "allow",
        "permission",
        "proceed",
        "[y/n]",
        "(y/n)",
        "yes/no",
        "confirm",
    ];
    let lower = message.to_lowercase();
    if APPROVAL.iter().any(|needle| lower.contains(needle)) {
        PromptKind::Approval
    } else {
        PromptKind::Question
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn report(state: AgentState, source: Source) -> Report {
        Report::new(state).source(source)
    }

    #[test]
    fn every_state_round_trips_through_its_wire_name() {
        for state in AgentState::ALL {
            assert_eq!(AgentState::parse(state.name()), Some(state));
        }
        assert_eq!(
            AgentState::parse("needs input"),
            Some(AgentState::NeedsInput)
        );
        assert_eq!(
            AgentState::parse("Needs-Input"),
            Some(AgentState::NeedsInput)
        );
        assert_eq!(AgentState::parse("nope"), None);
    }

    #[test]
    fn markers_and_roles_follow_the_console_rail() {
        assert_eq!(AgentState::Working.glyph(), "●");
        assert_eq!(AgentState::NeedsInput.glyph(), "◆");
        assert_eq!(AgentState::Ready.glyph(), "○");
        assert_eq!(AgentState::Working.role(), RowRole::Text);
        assert_eq!(AgentState::Done.role(), RowRole::Text);
        assert_eq!(AgentState::NeedsInput.role(), RowRole::Error);
        assert_eq!(AgentState::Errored.role(), RowRole::Error);
        assert_eq!(AgentState::LimitReached.role(), RowRole::Error);
        assert_eq!(AgentState::BlockedBy.role(), RowRole::Error);
        assert_eq!(AgentState::Ready.role(), RowRole::Dim);
    }

    #[test]
    fn only_a_block_an_error_or_a_wait_needs_a_person() {
        assert!(AgentState::NeedsInput.needs_you());
        assert!(AgentState::BlockedBy.needs_you());
        assert!(AgentState::Errored.needs_you());
        assert!(!AgentState::Working.needs_you());
        assert!(!AgentState::Done.needs_you());
        assert!(!AgentState::LimitReached.needs_you());
        assert!(!AgentState::Ready.needs_you());
    }

    #[test]
    fn urgency_orders_errors_before_blocks_before_work() {
        assert!(AgentState::Errored.rank() > AgentState::NeedsInput.rank());
        assert!(AgentState::NeedsInput.rank() > AgentState::LimitReached.rank());
        assert!(AgentState::LimitReached.rank() > AgentState::Done.rank());
        assert!(AgentState::Done.rank() > AgentState::Working.rank());
        assert!(AgentState::Working.rank() > AgentState::Ready.rank());
    }

    #[test]
    fn a_seen_done_drops_below_work() {
        assert_eq!(AgentState::Done.rank_for(false), 8);
        assert_eq!(AgentState::Done.rank_for(true), 4);
        assert!(AgentState::Done.rank_for(true) < AgentState::Working.rank_for(false));
    }

    #[test]
    fn sources_rank_report_first_and_stall_last() {
        assert!(Source::Report.rank() > Source::Program.rank());
        assert!(Source::Program.rank() > Source::Transcript.rank());
        assert!(Source::Transcript.rank() > Source::Osc.rank());
        assert!(Source::Osc.rank() > Source::Screen.rank());
        assert!(Source::Screen.rank() > Source::Detect.rank());
        assert!(Source::Detect.rank() > Source::Stall.rank());
    }

    #[test]
    fn a_source_parses_and_an_empty_one_is_a_report() {
        assert_eq!(Source::parse(""), Some(Source::Report));
        assert_eq!(Source::parse("screen"), Some(Source::Screen));
        assert_eq!(Source::parse("OSC"), Some(Source::Osc));
        assert_eq!(Source::parse("bogus"), None);
    }

    #[test]
    fn a_harness_parses_from_its_id_or_its_short_name() {
        assert_eq!(AgentKind::parse("claude-code"), AgentKind::ClaudeCode);
        assert_eq!(AgentKind::parse("Claude"), AgentKind::ClaudeCode);
        assert_eq!(AgentKind::parse("gemini-cli"), AgentKind::GeminiCli);
        assert_eq!(AgentKind::parse("cursor-agent"), AgentKind::CursorAgent);
        assert_eq!(AgentKind::parse("opencode"), AgentKind::OpenCode);
        assert_eq!(AgentKind::parse(""), AgentKind::Unknown);
        assert_eq!(AgentKind::parse("nope"), AgentKind::Unknown);
        assert!(AgentKind::ClaudeCode.reports_state());
        assert!(!AgentKind::Crush.reports_state());
    }

    #[test]
    fn prompt_kinds_round_trip() {
        for kind in PromptKind::ALL {
            assert_eq!(PromptKind::parse(kind.name()), Some(kind));
        }
        assert_eq!(PromptKind::parse("nope"), None);
    }

    #[test]
    fn hook_events_parse_a_harness_spelling() {
        assert_eq!(HookEvent::parse("PreToolUse"), Some(HookEvent::PreToolUse));
        assert_eq!(
            HookEvent::parse("pre_tool_use"),
            Some(HookEvent::PreToolUse)
        );
        assert_eq!(
            HookEvent::parse("permission.asked"),
            Some(HookEvent::PermissionRequest)
        );
        assert_eq!(HookEvent::parse("nope"), None);
    }

    #[test]
    fn a_permission_request_is_a_block() {
        let detector = Detector::new();
        let report = detector
            .classify_hook(
                AgentKind::ClaudeCode,
                HookEvent::PermissionRequest,
                &HookPayload::new("approve Bash"),
            )
            .expect("a permission request reports");
        assert_eq!(report.state, AgentState::NeedsInput);
        assert_eq!(report.prompt, Some(PromptKind::Approval));
        assert_eq!(report.source, Source::Report);
        assert_eq!(report.kind, AgentKind::ClaudeCode);
    }

    #[test]
    fn a_notification_guesses_its_prompt_kind() {
        let detector = Detector::new();
        let ask = detector
            .classify_hook(
                AgentKind::Codex,
                HookEvent::Notification,
                &HookPayload::new("How can I help?"),
            )
            .unwrap();
        assert_eq!(ask.state, AgentState::NeedsInput);
        assert_eq!(ask.prompt, Some(PromptKind::Question));
        let approve = detector
            .classify_hook(
                AgentKind::Codex,
                HookEvent::Notification,
                &HookPayload::new("Allow this command?"),
            )
            .unwrap();
        assert_eq!(approve.prompt, Some(PromptKind::Approval));
    }

    #[test]
    fn the_end_of_a_turn_is_done_and_a_failed_stop_is_an_error() {
        let detector = Detector::new();
        let done = detector
            .classify_hook(
                AgentKind::ClaudeCode,
                HookEvent::Stop,
                &HookPayload::new("all tests pass"),
            )
            .unwrap();
        assert_eq!(done.state, AgentState::Done);
        assert_eq!(done.message, "all tests pass");
        let failed = detector
            .classify_hook(
                AgentKind::ClaudeCode,
                HookEvent::StopFailure,
                &HookPayload::default(),
            )
            .unwrap();
        assert_eq!(failed.state, AgentState::Errored);
        assert!(!failed.message.is_empty());
    }

    #[test]
    fn a_finished_tool_only_clears_a_block() {
        let detector = Detector::new();
        let cleared = detector
            .classify_hook(
                AgentKind::ClaudeCode,
                HookEvent::PostToolUse,
                &HookPayload::default(),
            )
            .unwrap();
        assert_eq!(cleared.state, AgentState::Working);
        assert_eq!(
            cleared.if_state,
            vec![AgentState::NeedsInput, AgentState::BlockedBy]
        );
    }

    #[test]
    fn a_subagents_own_event_moves_nothing() {
        let detector = Detector::new();
        assert_eq!(
            detector.classify_hook(
                AgentKind::ClaudeCode,
                HookEvent::SubagentStart,
                &HookPayload::default(),
            ),
            None
        );
        assert_eq!(
            detector.classify_hook(
                AgentKind::ClaudeCode,
                HookEvent::SubagentStop,
                &HookPayload::default(),
            ),
            None
        );
    }

    #[test]
    fn a_limit_outranks_everything_a_screen_shows() {
        let detector = Detector::new();
        let report = detector
            .classify_screen("error: rate limit reached\nplease wait")
            .expect("the limit rule matches");
        assert_eq!(report.state, AgentState::LimitReached);
        assert_eq!(report.source, Source::Screen);
        assert!(report.message.contains("rate limit"));
    }

    #[test]
    fn a_limit_message_keeps_the_reset_it_is_given() {
        let detector = Detector::new();
        let report = detector
            .classify_screen("You've hit your limit\nresets at 5pm")
            .unwrap();
        assert_eq!(report.state, AgentState::LimitReached);
        assert!(report.message.contains("resets at 5pm"));
    }

    #[test]
    fn an_approval_prompt_is_a_block() {
        let detector = Detector::new();
        let report = detector
            .classify_screen("Do you want to proceed?\n❯ 1. Yes\n  2. No")
            .unwrap();
        assert_eq!(report.state, AgentState::NeedsInput);
        assert_eq!(report.prompt, Some(PromptKind::Approval));
    }

    #[test]
    fn a_question_prompt_is_a_block() {
        let detector = Detector::new();
        let report = detector
            .classify_screen("How can I help you today?")
            .unwrap();
        assert_eq!(report.state, AgentState::NeedsInput);
        assert_eq!(report.prompt, Some(PromptKind::Question));
    }

    #[test]
    fn a_spinner_is_work() {
        let detector = Detector::new();
        let report = detector
            .classify_screen("✻ Thinking…\n(esc to interrupt)")
            .unwrap();
        assert_eq!(report.state, AgentState::Working);
    }

    #[test]
    fn a_finished_task_is_done() {
        let detector = Detector::new();
        let report = detector
            .classify_screen("Task completed successfully.")
            .unwrap();
        assert_eq!(report.state, AgentState::Done);
    }

    #[test]
    fn an_error_line_is_an_error() {
        let detector = Detector::new();
        let report = detector
            .classify_screen("error: could not connect")
            .unwrap();
        assert_eq!(report.state, AgentState::Errored);
        assert_eq!(report.message, "error: could not connect");
    }

    #[test]
    fn a_resting_prompt_is_ready() {
        let detector = Detector::new();
        let report = detector.classify_screen("❯ ").unwrap();
        assert_eq!(report.state, AgentState::Ready);
    }

    #[test]
    fn a_tail_is_read_as_one_screen() {
        let detector = Detector::new();
        let report = detector
            .classify_screen_tail(&["some output", "error: boom"])
            .unwrap();
        assert_eq!(report.state, AgentState::Errored);
        assert_eq!(report.message, "error: boom");
    }

    #[test]
    fn a_screen_line_drops_its_prompt_decoration() {
        let detector = Detector::new();
        let report = detector.classify_screen("⎿ error: boom").unwrap();
        assert_eq!(report.message, "error: boom");
    }

    #[test]
    fn nothing_on_an_empty_screen() {
        assert_eq!(Detector::new().classify_screen(""), None);
        assert_eq!(Detector::new().classify_screen("plain output"), None);
    }

    #[test]
    fn a_higher_source_takes_the_pane_and_stamps_the_time() {
        let mut agent = PaneAgent::new("claude");
        assert!(agent.apply(&report(AgentState::Working, Source::Screen), 10));
        let hook = Report::new(AgentState::NeedsInput)
            .source(Source::Report)
            .prompt(PromptKind::Approval)
            .message("approve Bash");
        assert!(agent.apply(&hook, 20));
        assert_eq!(agent.state, AgentState::NeedsInput);
        assert_eq!(agent.prompt, Some(PromptKind::Approval));
        assert_eq!(agent.last_activity, 20);
    }

    #[test]
    fn a_lower_source_leaves_the_pane_alone() {
        let mut agent = PaneAgent::new("claude");
        assert!(agent.apply(&report(AgentState::NeedsInput, Source::Report), 10));
        assert!(!agent.apply(&report(AgentState::Done, Source::Screen), 20));
        assert_eq!(agent.state, AgentState::NeedsInput);
        assert_eq!(agent.last_activity, 10);
    }

    #[test]
    fn an_if_state_report_applies_only_in_that_state() {
        let clear = Report::new(AgentState::Working).if_state([AgentState::NeedsInput]);
        let mut blocked = PaneAgent::new("a");
        assert!(blocked.apply(&report(AgentState::NeedsInput, Source::Report), 1));
        assert!(blocked.apply(&clear, 2));
        assert_eq!(blocked.state, AgentState::Working);
        assert_eq!(blocked.prompt, None);
        let mut busy = PaneAgent::new("b");
        assert!(busy.apply(&report(AgentState::Working, Source::Report), 1));
        assert!(!busy.apply(&clear, 2));
        assert_eq!(busy.state, AgentState::Working);
    }

    #[test]
    fn a_prompt_is_kept_only_while_the_agent_is_blocked() {
        let mut agent = PaneAgent::new("a");
        assert!(agent.apply(
            &Report::new(AgentState::NeedsInput).prompt(PromptKind::Question),
            1
        ));
        assert_eq!(agent.prompt, Some(PromptKind::Question));
        assert!(agent.apply(&Report::new(AgentState::Done), 2));
        assert_eq!(agent.prompt, None);
    }

    #[test]
    fn a_report_that_names_no_harness_keeps_the_one_known() {
        let mut agent = PaneAgent::new("a");
        assert!(agent.apply(
            &Report::new(AgentState::Working).kind(AgentKind::ClaudeCode),
            1
        ));
        assert!(agent.apply(&Report::new(AgentState::Working), 2));
        assert_eq!(agent.kind, AgentKind::ClaudeCode);
    }

    #[test]
    fn a_seen_pane_can_be_marked() {
        let mut agent = PaneAgent::new("a");
        assert!(agent.apply(&Report::new(AgentState::Done), 1));
        assert_eq!(agent.state.rank_for(agent.seen), 8);
        agent.mark_seen();
        assert_eq!(agent.state.rank_for(agent.seen), 4);
    }

    #[test]
    fn agents_keep_one_entry_per_pane() {
        let mut agents = Agents::new();
        assert!(agents.apply("a", &report(AgentState::Working, Source::Report), 1));
        assert!(agents.apply("a", &report(AgentState::Done, Source::Report), 2));
        assert_eq!(agents.len(), 1);
        assert_eq!(agents.get("a").unwrap().state, AgentState::Done);
        assert!(agents.remove("a").is_some());
        assert!(agents.is_empty());
    }

    #[test]
    fn a_summary_picks_the_most_urgent_pane() {
        let mut agents = Agents::new();
        assert!(agents.apply("a", &report(AgentState::Working, Source::Report), 1));
        assert!(agents.apply("b", &report(AgentState::Errored, Source::Report), 2));
        assert!(agents.apply("c", &report(AgentState::Ready, Source::Report), 3));
        assert_eq!(agents.summary(), Some(AgentState::Errored));
        assert_eq!(agents.needs_you(), 1);
    }

    #[test]
    fn a_tall_box_is_exactly_its_height_and_closes() {
        let mut agents = Agents::new();
        assert!(agents.apply(
            "claude",
            &Report::new(AgentState::NeedsInput).message("approve Bash"),
            1
        ));
        assert!(agents.apply("codex", &report(AgentState::Working, Source::Report), 2));
        let rows = agents.rows(24, 5);
        assert_eq!(rows.len(), 5);
        assert_eq!(rows[0].role, RowRole::Border);
        assert!(rows[0].text.starts_with("╭─┤ agents ├"));
        assert_eq!(rows[0].text.chars().count(), 24);
        assert_eq!(rows[4].role, RowRole::Border);
        assert_eq!(rows[4].text, format!("╰{}╯", "─".repeat(22)));
        for row in &rows[1..4] {
            assert!(row.text.starts_with('│'));
            assert!(row.text.ends_with('│'));
            assert_eq!(row.text.chars().count(), 24);
        }
        assert!(rows[1].text.contains("claude"));
        assert!(rows[2].text.contains("codex"));
        assert_eq!(rows[1].role, RowRole::Error);
        assert_eq!(rows[2].role, RowRole::Text);
        assert_eq!(rows[3].text, format!("│{}│", " ".repeat(22)));
    }

    #[test]
    fn a_one_row_bar_is_one_closed_row() {
        let mut agents = Agents::new();
        assert!(agents.apply("claude", &report(AgentState::NeedsInput, Source::Report), 1));
        let rows = agents.rows(30, 1);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].role, RowRole::Error);
        assert!(rows[0].text.starts_with('│'));
        assert!(rows[0].text.ends_with('│'));
        assert_eq!(rows[0].text.chars().count(), 30);
        assert!(rows[0].text.contains("agents"));
        assert!(rows[0].text.contains("claude"));
    }

    #[test]
    fn a_two_row_bar_has_no_partial_edges() {
        let rows = Agents::new().rows(14, 2);
        assert_eq!(rows.len(), 2);
        for row in &rows {
            assert!(row.text.starts_with('│'));
            assert!(row.text.ends_with('│'));
            assert_eq!(row.text.chars().count(), 14);
        }
        assert!(rows[0].text.contains("no agents"));
    }

    #[test]
    fn rows_put_the_most_urgent_pane_first() {
        let mut agents = Agents::new();
        assert!(agents.apply("ready", &report(AgentState::Ready, Source::Report), 1));
        assert!(agents.apply("broken", &report(AgentState::Errored, Source::Report), 2));
        let rows = agents.rows(24, 4);
        assert!(rows[1].text.contains("broken"));
        assert!(rows[2].text.contains("ready"));
    }

    #[test]
    fn a_box_pads_the_space_it_does_not_use() {
        let mut agents = Agents::new();
        assert!(agents.apply("a", &report(AgentState::Working, Source::Report), 1));
        let rows = agents.rows(12, 6);
        assert_eq!(rows.len(), 6);
        assert_eq!(rows[2].text, format!("│{}│", " ".repeat(10)));
    }

    #[test]
    fn an_empty_box_says_so() {
        let rows = Agents::new().rows(20, 3);
        assert_eq!(rows.len(), 3);
        assert_eq!(rows[0].text.chars().count(), 20);
        assert!(rows[1].text.contains("no agents"));
        assert_eq!(rows[1].role, RowRole::Dim);
        assert_eq!(rows[2].text, format!("╰{}╯", "─".repeat(18)));
    }

    #[test]
    fn a_clock_is_a_number() {
        assert!(now_millis() > 0);
    }
}
