//! Agent mail, ask-human prompts and the subagent registry.
//!
//! Three models that let agents talk to each other and to the person:
//! [`Mailbox`] carries [`Message`]s between agents and marks them read,
//! [`AskQueue`] holds the questions an agent put to the person until one is
//! answered, and [`Registry`] keeps the [`Subagent`]s an agent spawned with
//! their parent links and state.
//!
//! The models are std only: whoever receives the events fills them, and each
//! view draws them as its own boxed rows in exactly the size it is given.

use crate::mux::mux_box::{self, Row, RowRole};

/// The narrowest box that still closes on every side; narrower requests draw
/// this wide instead.
const MIN_WIDTH: usize = 5;

/// One message between agents.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Message {
    /// Stable for the message's life; what every verb addresses it by.
    pub id: u64,
    /// The agent that sent it.
    pub from: String,
    /// The agent it is addressed to.
    pub to: String,
    /// One line saying what it is about.
    pub subject: String,
    /// The message itself.
    pub body: String,
    /// Whether the recipient has read it.
    pub read: bool,
}

/// The mailbox an agent sends from and reads in.
///
/// Messages are kept in the order they were sent and are never dropped here:
/// the ring that bounds them belongs to the caller.
#[derive(Clone, Debug)]
pub struct Mailbox {
    messages: Vec<Message>,
    next_id: u64,
    selected: usize,
}

impl Default for Mailbox {
    fn default() -> Mailbox {
        Mailbox::new()
    }
}

impl Mailbox {
    pub fn new() -> Mailbox {
        Mailbox {
            messages: Vec::new(),
            next_id: 1,
            selected: 0,
        }
    }

    /// Sends a message and returns its id.
    pub fn send(
        &mut self,
        from: impl Into<String>,
        to: impl Into<String>,
        subject: impl Into<String>,
        body: impl Into<String>,
    ) -> u64 {
        let id = self.next_id;
        self.next_id += 1;
        self.messages.push(Message {
            id,
            from: from.into(),
            to: to.into(),
            subject: subject.into(),
            body: body.into(),
            read: false,
        });
        id
    }

    /// Every message addressed to `to`, oldest first.
    pub fn inbox(&self, to: &str) -> Vec<&Message> {
        self.messages
            .iter()
            .filter(|message| message.to == to)
            .collect()
    }

    /// Every message, oldest first.
    pub fn list(&self) -> &[Message] {
        &self.messages
    }

    /// The message with this id, read or not.
    pub fn get(&self, id: u64) -> Option<&Message> {
        self.messages.iter().find(|message| message.id == id)
    }

    /// How many messages nobody has read.
    pub fn unread_count(&self) -> usize {
        self.messages.iter().filter(|message| !message.read).count()
    }

    /// How many messages addressed to `to` are unread.
    pub fn unread_for(&self, to: &str) -> usize {
        self.messages
            .iter()
            .filter(|message| message.to == to && !message.read)
            .count()
    }

    /// Marks a message read; true only when that changed it, so a missing or
    /// already read message answers false.
    pub fn mark_read(&mut self, id: u64) -> bool {
        match self.messages.iter_mut().find(|message| message.id == id) {
            Some(message) if !message.read => {
                message.read = true;
                true
            },
            _ => false,
        }
    }

    /// Marks the message at `index` selected, kept in range.
    pub fn select(&mut self, index: usize) {
        self.selected = index.min(self.messages.len().saturating_sub(1));
    }

    pub fn selected_index(&self) -> usize {
        self.selected
    }

    pub fn selected(&self) -> Option<&Message> {
        self.messages.get(self.selected)
    }

    /// The mailbox box in exactly `height` rows of exactly `width` columns:
    /// the titled top edge, one row per message, and the closing rule. The
    /// selected message is highlighted and read mail is dimmed.
    pub fn rows(&self, width: usize, height: usize) -> Vec<Row> {
        let title = format!("mail · {} unread", self.unread_count());
        let mut pieces = Vec::new();
        if self.messages.is_empty() {
            pieces.push(Piece::line(Row::dim("no messages")));
        }
        for (index, message) in self.messages.iter().enumerate() {
            let mark = if message.read { "·" } else { "✉" };
            let line = format!(
                "{} {} → {}  {}",
                mark, message.from, message.to, message.subject
            );
            let role = if index == self.selected {
                RowRole::Selected
            } else if message.read {
                RowRole::Dim
            } else {
                RowRole::Text
            };
            pieces.push(Piece::line(Row { text: line, role }));
        }
        frame(&title, &pieces, width, height)
    }
}

/// One question an agent put to the person.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Ask {
    /// Stable for the question's life.
    pub id: u64,
    /// The agent that asked.
    pub from: String,
    /// What it asks, one line.
    pub question: String,
    /// The answers it offers, in order; empty takes a free answer.
    pub options: Vec<String>,
    /// The answer once given, `None` while it waits.
    pub answer: Option<String>,
}

impl Ask {
    /// Whether the question still waits on the person.
    pub fn waiting(&self) -> bool {
        self.answer.is_none()
    }
}

/// The questions waiting on the person, oldest first.
#[derive(Clone, Debug)]
pub struct AskQueue {
    asks: Vec<Ask>,
    next_id: u64,
}

impl Default for AskQueue {
    fn default() -> AskQueue {
        AskQueue::new()
    }
}

impl AskQueue {
    pub fn new() -> AskQueue {
        AskQueue {
            asks: Vec::new(),
            next_id: 1,
        }
    }

    /// Puts a question in the queue and returns its id.
    pub fn ask(
        &mut self,
        from: impl Into<String>,
        question: impl Into<String>,
        options: Vec<String>,
    ) -> u64 {
        let id = self.next_id;
        self.next_id += 1;
        self.asks.push(Ask {
            id,
            from: from.into(),
            question: question.into(),
            options,
            answer: None,
        });
        id
    }

    /// Every question, answered or waiting, oldest first.
    pub fn list(&self) -> &[Ask] {
        &self.asks
    }

    /// The question with this id.
    pub fn get(&self, id: u64) -> Option<&Ask> {
        self.asks.iter().find(|ask| ask.id == id)
    }

    /// How many questions still wait.
    pub fn waiting_count(&self) -> usize {
        self.asks.iter().filter(|ask| ask.waiting()).count()
    }

    /// Answers a waiting question; false when it is gone, already answered,
    /// the answer is empty, or it is not one of the offered options.
    pub fn answer(&mut self, id: u64, answer: impl Into<String>) -> bool {
        let answer = answer.into();
        let Some(ask) = self.asks.iter_mut().find(|ask| ask.id == id) else {
            return false;
        };
        if !ask.waiting()
            || answer.trim().is_empty()
            || (!ask.options.is_empty() && !ask.options.iter().any(|option| option == &answer))
        {
            return false;
        }
        ask.answer = Some(answer);
        true
    }

    /// The ask box in exactly `height` rows of exactly `width` columns. A
    /// waiting question lists its options; an answered one is dimmed.
    pub fn rows(&self, width: usize, height: usize) -> Vec<Row> {
        let title = format!("ask · {} waiting", self.waiting_count());
        let mut pieces = Vec::new();
        if self.asks.is_empty() {
            pieces.push(Piece::line(Row::dim("no questions")));
        }
        for ask in &self.asks {
            let mut line = format!("#{} {}", ask.id, ask.from);
            if !ask.question.is_empty() {
                line.push_str(": ");
                line.push_str(&ask.question);
            }
            match &ask.answer {
                Some(answer) => {
                    line.push_str("  ✓ ");
                    line.push_str(answer);
                },
                None if !ask.options.is_empty() => {
                    line.push_str("  ");
                    line.push_str(&options_line(&ask.options));
                },
                None => {},
            }
            let role = if ask.waiting() {
                RowRole::Text
            } else {
                RowRole::Dim
            };
            pieces.push(Piece::line(Row { text: line, role }));
        }
        frame(&title, &pieces, width, height)
    }
}

/// `1) one  2) two`, the offered answers as one line.
fn options_line(options: &[String]) -> String {
    options
        .iter()
        .enumerate()
        .map(|(index, option)| format!("{}) {}", index + 1, option))
        .collect::<Vec<_>>()
        .join("  ")
}

/// Where a subagent is in its life.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SubagentState {
    #[default]
    Running,
    Waiting,
    Done,
    Failed,
    Stopped,
}

impl SubagentState {
    /// The name the registry box shows.
    pub fn name(self) -> &'static str {
        match self {
            SubagentState::Running => "running",
            SubagentState::Waiting => "waiting",
            SubagentState::Done => "done",
            SubagentState::Failed => "failed",
            SubagentState::Stopped => "stopped",
        }
    }

    /// The role the registry box paints it with: failed is an error, a
    /// finished or waiting one dims, and a running one is plain text.
    pub fn role(self) -> RowRole {
        match self {
            SubagentState::Running => RowRole::Text,
            SubagentState::Waiting => RowRole::Dim,
            SubagentState::Done => RowRole::Dim,
            SubagentState::Failed => RowRole::Error,
            SubagentState::Stopped => RowRole::Dim,
        }
    }
}

/// One agent another agent spawned.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Subagent {
    /// Stable for the agent's life.
    pub id: u64,
    /// What it is called.
    pub name: String,
    /// What it was asked to do.
    pub task: String,
    pub state: SubagentState,
    /// The agent that spawned it, `None` for a top-level agent.
    pub parent: Option<u64>,
}

/// The subagents of a session and their parent/child links.
#[derive(Clone, Debug)]
pub struct Registry {
    agents: Vec<Subagent>,
    next_id: u64,
}

impl Default for Registry {
    fn default() -> Registry {
        Registry::new()
    }
}

impl Registry {
    pub fn new() -> Registry {
        Registry {
            agents: Vec::new(),
            next_id: 1,
        }
    }

    /// Spawns a subagent under `parent` and returns its id.
    pub fn spawn(
        &mut self,
        name: impl Into<String>,
        task: impl Into<String>,
        parent: Option<u64>,
    ) -> u64 {
        let id = self.next_id;
        self.next_id += 1;
        self.agents.push(Subagent {
            id,
            name: name.into(),
            task: task.into(),
            state: SubagentState::Running,
            parent,
        });
        id
    }

    /// Every subagent, in spawn order.
    pub fn list(&self) -> &[Subagent] {
        &self.agents
    }

    pub fn get(&self, id: u64) -> Option<&Subagent> {
        self.agents.iter().find(|agent| agent.id == id)
    }

    /// The subagents spawned directly under `parent`, in spawn order.
    pub fn children(&self, parent: u64) -> Vec<&Subagent> {
        self.agents
            .iter()
            .filter(|agent| agent.parent == Some(parent))
            .collect()
    }

    /// How many subagents have not ended.
    pub fn running_count(&self) -> usize {
        self.agents
            .iter()
            .filter(|agent| agent.state == SubagentState::Running)
            .count()
    }

    /// Sets a subagent's state; false when there is no such subagent.
    pub fn set_state(&mut self, id: u64, state: SubagentState) -> bool {
        match self.agents.iter_mut().find(|agent| agent.id == id) {
            Some(agent) => {
                agent.state = state;
                true
            },
            None => false,
        }
    }

    /// The registry box in exactly `height` rows of exactly `width` columns:
    /// each top-level agent, a section edge naming its children, then the
    /// children indented under it.
    pub fn rows(&self, width: usize, height: usize) -> Vec<Row> {
        let title = format!(
            "agents · {} running / {}",
            self.running_count(),
            self.agents.len()
        );
        let mut pieces = Vec::new();
        if self.agents.is_empty() {
            pieces.push(Piece::line(Row::dim("no agents")));
        }
        self.push_tree(None, 0, &mut pieces, width.max(MIN_WIDTH));
        frame(&title, &pieces, width, height)
    }

    fn push_tree(&self, parent: Option<u64>, depth: usize, pieces: &mut Vec<Piece>, width: usize) {
        for agent in self.agents.iter().filter(|agent| agent.parent == parent) {
            pieces.push(Piece::line(agent_row(agent, depth)));
            if depth == 0 {
                let count = self.children(agent.id).len();
                if count > 0 {
                    let label = format!("{} · {}", agent.name, count);
                    pieces.push(Piece::edge(Row::border(mux_box::edge_line("├", "┤", &label, "", width))));
                }
            }
            self.push_tree(Some(agent.id), depth + 1, pieces, width);
        }
    }
}

/// One registry row: the agent's name, state and task, indented by depth.
fn agent_row(agent: &Subagent, depth: usize) -> Row {
    let indent = "  ".repeat(depth);
    let lead = if depth == 0 { "" } else { "└ " };
    let mut text = format!("{}{}{}  {}", indent, lead, agent.name, agent.state.name());
    if !agent.task.is_empty() {
        text.push_str("  ");
        text.push_str(&agent.task);
    }
    Row {
        text,
        role: agent.state.role(),
    }
}

/// One thing a view puts inside its frame: a content line, or a section edge
/// that is already drawn to the full width.
enum Piece {
    Line(Row),
    Edge(Row),
}

impl Piece {
    fn line(row: Row) -> Piece {
        Piece::Line(row)
    }

    fn edge(row: Row) -> Piece {
        Piece::Edge(row)
    }
}

/// Draw `pieces` inside one box of exactly `height` rows and `width` columns.
///
/// The first row is the titled top edge, the last the closing rule, and the
/// rows between hold the pieces in order, padded with blank content rows when
/// they run out. A one-row box is one closed content row carrying the title
/// and the first line, so it is closed horizontally whatever the height.
fn frame(title: &str, pieces: &[Piece], width: usize, height: usize) -> Vec<Row> {
    let width = width.max(MIN_WIDTH);
    let height = height.max(1);
    if height == 1 {
        let first = pieces
            .iter()
            .find_map(|piece| match piece {
                Piece::Line(row) => Some(row.text.as_str()),
                Piece::Edge(_) => None,
            })
            .unwrap_or("");
        let text = if first.is_empty() {
            title.to_owned()
        } else {
            format!("{}  {}", title, first)
        };
        return vec![Row::text(mux_box::body_line(&text, width))];
    }
    let mut out = vec![Row::border(mux_box::edge_line("╭", "╮", title, "", width))];
    for piece in pieces {
        if out.len() + 1 >= height {
            break;
        }
        out.push(match piece {
            Piece::Line(row) => mux_box::body_row(row.clone(), width),
            Piece::Edge(row) => row.clone(),
        });
    }
    while out.len() + 1 < height {
        out.push(mux_box::body_row(Row::default(), width));
    }
    out.push(Row::border(mux_box::rule_line("╰", "╯", width)));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mailbox() -> Mailbox {
        let mut mailbox = Mailbox::new();
        mailbox.send("build", "scout", "status", "all green");
        mailbox.send("scout", "build", "question", "which port?");
        mailbox
    }

    fn asks() -> AskQueue {
        let mut queue = AskQueue::new();
        queue.ask(
            "deploy",
            "which port?",
            vec!["8080".to_owned(), "9000".to_owned()],
        );
        queue.ask("build", "retry the flaky test?", Vec::new());
        queue
    }

    fn registry() -> Registry {
        let mut registry = Registry::new();
        let parent = registry.spawn("primary", "ship the feature", None);
        registry.spawn("scout", "read the tests", Some(parent));
        registry.spawn("worker", "fix the build", Some(parent));
        registry
    }

    #[test]
    fn sending_numbers_messages_and_fills_the_inbox() {
        let mailbox = mailbox();
        assert_eq!(mailbox.list().len(), 2);
        assert_eq!(
            mailbox.get(1).map(|message| message.from.as_str()),
            Some("build")
        );
        assert_eq!(mailbox.inbox("scout").len(), 1);
        assert_eq!(mailbox.inbox("nobody").len(), 0);
        assert!(mailbox.get(99).is_none());
    }

    #[test]
    fn mail_counts_unread_by_recipient_and_in_all() {
        let mut mailbox = mailbox();
        assert_eq!(mailbox.unread_count(), 2);
        assert_eq!(mailbox.unread_for("scout"), 1);
        assert!(mailbox.mark_read(1));
        assert_eq!(mailbox.unread_count(), 1);
        assert_eq!(mailbox.unread_for("scout"), 0);
    }

    #[test]
    fn marking_read_is_a_one_way_change() {
        let mut mailbox = mailbox();
        assert!(mailbox.mark_read(2));
        assert!(!mailbox.mark_read(2), "already read changes nothing");
        assert!(!mailbox.mark_read(99), "a missing message changes nothing");
    }

    #[test]
    fn the_selection_stays_in_range() {
        let mut mailbox = mailbox();
        mailbox.select(9);
        assert_eq!(mailbox.selected_index(), 1);
        assert_eq!(mailbox.selected().map(|message| message.id), Some(2));
    }

    #[test]
    fn the_mailbox_box_is_the_requested_size_with_a_titled_edge_and_a_rule() {
        let mailbox = mailbox();
        let rows = mailbox.rows(40, 5);
        assert_eq!(rows.len(), 5);
        assert!(rows.iter().all(|row| mux_box::char_len(&row.text) == 40));
        assert!(rows[0].text.starts_with("╭─┤ mail · 2 unread ├"));
        assert_eq!(rows[0].role, RowRole::Border);
        assert_eq!(rows[4].text, mux_box::rule_line("╰", "╯", 40));
        assert_eq!(rows[4].role, RowRole::Border);
    }

    #[test]
    fn mail_roles_are_selected_unread_and_read() {
        let mut mailbox = mailbox();
        mailbox.select(1);
        mailbox.mark_read(1);
        let rows = mailbox.rows(50, 4);
        assert_eq!(rows[1].role, RowRole::Dim, "read mail dims");
        assert_eq!(rows[2].role, RowRole::Selected, "the cursor wins");
        mailbox.select(0);
        mailbox.mark_read(2);
        let rows = mailbox.rows(50, 4);
        assert_eq!(rows[2].role, RowRole::Dim);
    }

    #[test]
    fn an_empty_mailbox_says_so() {
        let rows = Mailbox::new().rows(30, 4);
        assert_eq!(rows.len(), 4);
        assert!(rows[0].text.starts_with("╭─┤ mail · 0 unread ├"));
        assert!(rows[1].text.contains("no messages"));
        assert_eq!(rows[1].role, RowRole::Dim);
    }

    #[test]
    fn a_one_row_mailbox_is_one_closed_row() {
        let rows = mailbox().rows(30, 1);
        assert_eq!(rows.len(), 1);
        assert_eq!(mux_box::char_len(&rows[0].text), 30);
        assert!(rows[0].text.starts_with('│'));
        assert!(rows[0].text.ends_with('│'));
        assert!(rows[0].text.contains("mail · 2 unread"));
    }

    #[test]
    fn asking_queues_a_waiting_question() {
        let queue = asks();
        assert_eq!(queue.list().len(), 2);
        assert_eq!(queue.waiting_count(), 2);
        assert!(queue.get(1).is_some_and(|ask| ask.waiting()));
    }

    #[test]
    fn an_answer_must_be_an_offered_option() {
        let mut queue = asks();
        assert!(!queue.answer(1, "7000"));
        assert!(!queue.answer(99, "8080"));
        assert!(queue.answer(1, "8080"));
        assert_eq!(queue.waiting_count(), 1);
        assert!(
            !queue.answer(1, "9000"),
            "an answered question takes no second answer"
        );
    }

    #[test]
    fn a_question_without_options_takes_a_free_answer() {
        let mut queue = asks();
        assert!(!queue.answer(2, "  "), "an empty answer is refused");
        assert!(queue.answer(2, "yes"));
        assert_eq!(
            queue.get(2).and_then(|ask| ask.answer.as_deref()),
            Some("yes")
        );
    }

    #[test]
    fn the_ask_box_is_the_requested_size_and_shows_options_and_answers() {
        let mut queue = asks();
        let rows = queue.rows(60, 5);
        assert_eq!(rows.len(), 5);
        assert!(rows.iter().all(|row| mux_box::char_len(&row.text) == 60));
        assert!(rows[0].text.starts_with("╭─┤ ask · 2 waiting ├"));
        assert!(rows[1].text.contains("1) 8080"));
        assert!(rows[2].text.contains("retry the flaky test?"));
        queue.answer(1, "9000");
        let rows = queue.rows(60, 5);
        assert!(rows[1].text.contains("✓ 9000"));
        assert_eq!(rows[1].role, RowRole::Dim);
        assert_eq!(rows[4].text, mux_box::rule_line("╰", "╯", 60));
    }

    #[test]
    fn an_empty_ask_queue_says_so() {
        let rows = AskQueue::new().rows(30, 3);
        assert_eq!(rows.len(), 3);
        assert!(rows[1].text.contains("no questions"));
        assert_eq!(rows[1].role, RowRole::Dim);
    }

    #[test]
    fn spawning_links_children_to_their_parent() {
        let registry = registry();
        assert_eq!(registry.list().len(), 3);
        assert_eq!(
            registry.get(2).map(|agent| agent.name.as_str()),
            Some("scout")
        );
        assert_eq!(registry.get(2).and_then(|agent| agent.parent), Some(1));
        assert_eq!(registry.children(1).len(), 2);
        assert_eq!(registry.children(2).len(), 0);
        assert!(registry.get(99).is_none());
    }

    #[test]
    fn setting_a_state_changes_running_and_fails_for_a_stranger() {
        let mut registry = registry();
        assert_eq!(registry.running_count(), 3);
        assert!(registry.set_state(2, SubagentState::Done));
        assert_eq!(registry.running_count(), 2);
        assert_eq!(
            registry.get(2).map(|agent| agent.state),
            Some(SubagentState::Done)
        );
        assert!(!registry.set_state(99, SubagentState::Failed));
    }

    #[test]
    fn the_registry_box_is_the_requested_size_with_a_section_edge() {
        let mut registry = registry();
        registry.set_state(3, SubagentState::Failed);
        let rows = registry.rows(50, 8);
        assert_eq!(rows.len(), 8);
        assert!(rows.iter().all(|row| mux_box::char_len(&row.text) == 50));
        assert!(rows[0].text.starts_with("╭─┤ agents · 2 running / 3 ├"));
        assert!(rows[1].text.contains("primary"));
        assert_eq!(rows[1].role, RowRole::Text);
        assert_eq!(
            rows[2].text,
            mux_box::edge_line("├", "┤", "primary · 2", "", 50)
        );
        assert_eq!(rows[2].role, RowRole::Border);
        assert!(rows[3].text.contains("scout"));
        assert!(rows[4].text.contains("worker"));
        assert_eq!(rows[4].role, RowRole::Error, "a failed child is an error");
        assert_eq!(rows[7].text, mux_box::rule_line("╰", "╯", 50));
    }

    #[test]
    fn nested_children_are_indented_under_their_parent() {
        let mut registry = Registry::new();
        let root = registry.spawn("primary", "", None);
        let child = registry.spawn("scout", "", Some(root));
        registry.spawn("reader", "", Some(child));
        let rows = registry.rows(50, 6);
        assert!(rows[1].text.contains("primary"));
        assert!(rows[3].text.contains("scout"));
        assert!(
            rows[4].text.contains("  └ reader"),
            "a grandchild is one level deeper"
        );
    }

    #[test]
    fn an_empty_registry_says_so() {
        let rows = Registry::new().rows(30, 3);
        assert_eq!(rows.len(), 3);
        assert!(rows[0].text.starts_with("╭─┤ agents · 0 running / 0 ├"));
        assert!(rows[1].text.contains("no agents"));
    }

    #[test]
    fn every_box_is_exactly_as_wide_and_tall_for_odd_sizes() {
        let mailbox = mailbox();
        let queue = asks();
        let registry = registry();
        for (width, height) in [(5, 2), (9, 3), (17, 4), (33, 7)] {
            for rows in [
                mailbox.rows(width, height),
                queue.rows(width, height),
                registry.rows(width, height),
            ] {
                assert_eq!(rows.len(), height);
                for row in &rows {
                    assert_eq!(mux_box::char_len(&row.text), width, "{:?}", row.text);
                }
                assert!(rows[0].text.starts_with('╭'));
                assert!(rows[height - 1].text.starts_with('╰'));
            }
        }
    }
}
