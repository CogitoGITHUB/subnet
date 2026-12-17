//! The actionable inbox: what waits on the person, one boxed row each.
//!
//! Items arrive from agents and sessions as typed requests (an approval, a
//! question, a plan review, a limit, an error) and keep their identity until
//! they are answered or dismissed. Answering is a state change on the item,
//! so the same row shows the request while it waits and the answer once it is
//! given; a typed answer is shown in place while it is written.
//!
//! The model is std only: whoever receives the requests fills it, and the
//! multiplexer draws it as its own boxed rows.

use crate::mux::mux_box::{self, Row, RowRole};

/// What an inbox item asks of the person.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InboxKind {
    /// An agent asks to run something.
    Approval,
    /// An agent asks a question, with options or a free answer.
    Question,
    /// An agent in plan mode asks to approve its plan.
    Plan,
    /// An agent reached a usage limit and waits for it to lift.
    Limit,
    /// An agent or a command failed.
    Error,
}

impl InboxKind {
    /// The short name shown at the start of an item's row.
    pub fn name(self) -> &'static str {
        match self {
            InboxKind::Approval => "approval",
            InboxKind::Question => "question",
            InboxKind::Plan => "plan",
            InboxKind::Limit => "limit",
            InboxKind::Error => "error",
        }
    }

    /// Whether an item of this kind can be answered, not only dismissed.
    pub fn answerable(self) -> bool {
        matches!(
            self,
            InboxKind::Approval | InboxKind::Question | InboxKind::Plan
        )
    }
}

/// The answer given to an item.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Answer {
    /// The request is allowed.
    Approve,
    /// The request is refused.
    Deny,
    /// The option at this index of the item's options is picked.
    Choose(usize),
    /// A free answer is written.
    Text(String),
}

impl Answer {
    /// The answer as the item's row shows it.
    pub fn label(&self) -> String {
        match self {
            Answer::Approve => "approved".to_owned(),
            Answer::Deny => "denied".to_owned(),
            Answer::Choose(index) => format!("chose {}", index + 1),
            Answer::Text(text) => text.clone(),
        }
    }
}

/// Where an item is in its life.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum AnswerState {
    /// Still waiting on the person.
    #[default]
    Waiting,
    /// Answered, with what was answered.
    Answered(Answer),
}

/// One thing waiting on the person.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InboxItem {
    /// Stable for the item's life; what every verb addresses it by.
    pub id: u64,
    pub kind: InboxKind,
    /// The agent or session that asked.
    pub source: String,
    /// The request itself, one line.
    pub text: String,
    /// The answers the request offers, in order.
    pub options: Vec<String>,
    pub state: AnswerState,
}

impl InboxItem {
    /// Whether the item still waits on the person.
    pub fn waiting(&self) -> bool {
        matches!(self.state, AnswerState::Waiting)
    }

    /// Whether this kind and its options take `answer`.
    pub fn accepts(&self, answer: &Answer) -> bool {
        match (self.kind, answer) {
            (InboxKind::Approval | InboxKind::Plan, Answer::Approve | Answer::Deny) => true,
            (InboxKind::Question, Answer::Choose(index)) => *index < self.options.len(),
            (InboxKind::Question, Answer::Text(text)) => !text.trim().is_empty(),
            _ => false,
        }
    }
}

/// A typed answer being written to an item.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Draft {
    /// The item the draft answers.
    pub item: u64,
    /// What has been typed so far.
    pub text: String,
}

/// The inbox: its items, its selection and the answer being written.
#[derive(Clone, Debug)]
pub struct Inbox {
    items: Vec<InboxItem>,
    selected: usize,
    next_id: u64,
    draft: Option<Draft>,
}

impl Inbox {
    pub fn new() -> Inbox {
        Inbox {
            items: Vec::new(),
            selected: 0,
            next_id: 1,
            draft: None,
        }
    }

    /// Adds an item in arrival order and returns its id.
    pub fn push(
        &mut self,
        kind: InboxKind,
        source: impl Into<String>,
        text: impl Into<String>,
        options: Vec<String>,
    ) -> u64 {
        let id = self.next_id;
        self.next_id += 1;
        self.items.push(InboxItem {
            id,
            kind,
            source: source.into(),
            text: text.into(),
            options,
            state: AnswerState::Waiting,
        });
        id
    }

    /// Every item, in the order it arrived.
    pub fn list(&self) -> &[InboxItem] {
        &self.items
    }

    /// The item with this id, answered or not.
    pub fn get(&self, id: u64) -> Option<&InboxItem> {
        self.items.iter().find(|item| item.id == id)
    }

    /// How many items still wait on an answer.
    pub fn waiting_count(&self) -> usize {
        self.items.iter().filter(|item| item.waiting()).count()
    }

    fn item_mut(&mut self, id: u64) -> Option<&mut InboxItem> {
        self.items.iter_mut().find(|item| item.id == id)
    }

    /// Answers an item; false when it is gone, already answered, or the
    /// answer does not fit its kind and options.
    pub fn answer(&mut self, id: u64, answer: Answer) -> bool {
        let accepted = {
            let Some(item) = self.item_mut(id) else {
                return false;
            };
            if item.waiting() && item.accepts(&answer) {
                item.state = AnswerState::Answered(answer);
                true
            } else {
                false
            }
        };
        if accepted && self.draft.as_ref().is_some_and(|draft| draft.item == id) {
            self.draft = None;
        }
        accepted
    }

    pub fn approve(&mut self, id: u64) -> bool {
        self.answer(id, Answer::Approve)
    }

    pub fn deny(&mut self, id: u64) -> bool {
        self.answer(id, Answer::Deny)
    }

    pub fn choose(&mut self, id: u64, option: usize) -> bool {
        self.answer(id, Answer::Choose(option))
    }

    pub fn reply(&mut self, id: u64, text: impl Into<String>) -> bool {
        self.answer(id, Answer::Text(text.into()))
    }

    /// Removes an item for good, answered or not.
    pub fn dismiss(&mut self, id: u64) -> bool {
        let before = self.items.len();
        self.items.retain(|item| item.id != id);
        if self.items.len() == before {
            return false;
        }
        if self.draft.as_ref().is_some_and(|draft| draft.item == id) {
            self.draft = None;
        }
        self.selected = self.selected.min(self.items.len().saturating_sub(1));
        true
    }

    /// Marks the item at `index`, kept in range.
    pub fn select(&mut self, index: usize) {
        self.selected = index.min(self.items.len().saturating_sub(1));
    }

    /// Moves the selection by `delta`, stopped at either end.
    pub fn move_selection(&mut self, delta: isize) {
        let at = self.selected.saturating_add_signed(delta);
        self.select(at);
    }

    pub fn selected_index(&self) -> usize {
        self.selected
    }

    pub fn selected(&self) -> Option<&InboxItem> {
        self.items.get(self.selected)
    }

    /// Opens a typed answer on a waiting question.
    pub fn begin_answer(&mut self, id: u64) -> bool {
        let opens = self
            .get(id)
            .is_some_and(|item| item.waiting() && item.kind == InboxKind::Question);
        if opens {
            self.draft = Some(Draft {
                item: id,
                text: String::new(),
            });
        }
        opens
    }

    pub fn draft(&self) -> Option<&Draft> {
        self.draft.as_ref()
    }

    pub fn type_char(&mut self, character: char) -> bool {
        match &mut self.draft {
            Some(draft) => {
                draft.text.push(character);
                true
            },
            None => false,
        }
    }

    pub fn backspace(&mut self) -> bool {
        match &mut self.draft {
            Some(draft) if !draft.text.is_empty() => {
                draft.text.pop();
                true
            },
            _ => false,
        }
    }

    /// Sends the draft as the item's text answer; false when there is no
    /// draft or it is empty, and then the draft stays.
    pub fn submit_answer(&mut self) -> bool {
        let Some(draft) = self.draft.clone() else {
            return false;
        };
        self.answer(draft.item, Answer::Text(draft.text))
    }

    /// Drops the draft; whether there was one.
    pub fn cancel_answer(&mut self) -> bool {
        self.draft.take().is_some()
    }

    /// The inbox box in exactly `height` rows of exactly `width` columns: the
    /// titled top edge, one boxed row per visible item, and the closing rule.
    /// The selected item is kept in view.
    pub fn rows(&self, width: usize, height: usize) -> Vec<Row> {
        let height = height.max(1);
        let title = format!("inbox · {} waiting", self.waiting_count());
        if height == 1 {
            let line = self
                .selected()
                .map(|item| self.item_line(item))
                .unwrap_or_else(|| "nothing waiting".to_owned());
            return vec![Row::text(mux_box::body_line(
                &format!("{}  {}", title, line),
                width,
            ))];
        }
        let mut out = vec![Row::border(mux_box::edge_line("╭", "╮", &title, "", width))];
        let capacity = height - 2;
        if self.items.is_empty() && capacity > 0 {
            out.push(mux_box::body_row(Row::dim("nothing waiting"), width));
        }
        let start = self.window_start(capacity);
        for item in self.items.iter().skip(start).take(capacity) {
            let role = self.item_role(item);
            out.push(mux_box::body_row(
                Row {
                    text: self.item_line(item),
                    role,
                },
                width,
            ));
        }
        while out.len() + 1 < height {
            out.push(mux_box::body_row(Row::default(), width));
        }
        out.push(Row::border(mux_box::rule_line("╰", "╯", width)));
        out
    }

    /// The first item shown, so the selected one is inside `capacity` rows.
    fn window_start(&self, capacity: usize) -> usize {
        if capacity == 0 || self.items.is_empty() {
            return 0;
        }
        let selected = self.selected.min(self.items.len() - 1);
        selected.saturating_add(1).saturating_sub(capacity)
    }

    fn item_role(&self, item: &InboxItem) -> RowRole {
        if self
            .selected()
            .is_some_and(|selected| selected.id == item.id)
        {
            return RowRole::Selected;
        }
        if matches!(item.state, AnswerState::Answered(_)) {
            return RowRole::Dim;
        }
        match item.kind {
            InboxKind::Error => RowRole::Error,
            InboxKind::Limit => RowRole::Dim,
            _ => RowRole::Text,
        }
    }

    fn item_line(&self, item: &InboxItem) -> String {
        let mut line = format!("{} {}", item.kind.name(), item.source);
        if !item.text.is_empty() {
            line.push_str("  ");
            line.push_str(&item.text);
        }
        match &item.state {
            AnswerState::Waiting => {
                if let Some(draft) = self.draft.as_ref().filter(|draft| draft.item == item.id) {
                    line.push_str("  answer: ");
                    line.push_str(&draft.text);
                    line.push('▏');
                } else if !item.options.is_empty() {
                    line.push_str("  ");
                    line.push_str(&options_line(item));
                }
            },
            AnswerState::Answered(answer) => {
                line.push_str("  ✓ ");
                line.push_str(&answer.label());
            },
        }
        line
    }
}

impl Default for Inbox {
    fn default() -> Inbox {
        Inbox::new()
    }
}

fn options_line(item: &InboxItem) -> String {
    item.options
        .iter()
        .enumerate()
        .map(|(index, option)| format!("{}) {}", index + 1, option))
        .collect::<Vec<_>>()
        .join("  ")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn inbox() -> Inbox {
        let mut inbox = Inbox::new();
        inbox.push(
            InboxKind::Approval,
            "build",
            "run cargo test?",
            vec!["allow".to_owned(), "deny".to_owned()],
        );
        inbox.push(
            InboxKind::Question,
            "deploy",
            "which port?",
            vec!["8080".to_owned(), "9000".to_owned()],
        );
        inbox
    }

    #[test]
    fn pushing_an_item_lists_it_and_counts_it_waiting() {
        let inbox = inbox();
        assert_eq!(inbox.list().len(), 2);
        assert_eq!(inbox.waiting_count(), 2);
        assert_eq!(
            inbox.get(1).map(|item| item.text.as_str()),
            Some("run cargo test?")
        );
        assert!(inbox.get(99).is_none());
    }

    #[test]
    fn an_approval_is_approved_and_stops_waiting() {
        let mut inbox = inbox();
        assert!(inbox.approve(1));
        assert_eq!(inbox.waiting_count(), 1);
        assert_eq!(
            inbox.get(1).map(|item| item.state.clone()),
            Some(AnswerState::Answered(Answer::Approve))
        );
        assert!(!inbox.approve(1), "an answered item takes no second answer");
    }

    #[test]
    fn a_question_refuses_an_approval_and_an_approval_refuses_a_choice() {
        let mut inbox = inbox();
        assert!(!inbox.approve(2));
        assert!(!inbox.choose(1, 0));
        assert!(!inbox.deny(99));
        assert_eq!(inbox.waiting_count(), 2);
    }

    #[test]
    fn a_choice_must_name_an_offered_option() {
        let mut inbox = inbox();
        assert!(!inbox.choose(2, 2));
        assert!(inbox.choose(2, 1));
        assert_eq!(
            inbox.get(2).map(|item| item.state.clone()),
            Some(AnswerState::Answered(Answer::Choose(1)))
        );
    }

    #[test]
    fn a_typed_answer_goes_through_the_draft() {
        let mut inbox = inbox();
        assert!(!inbox.begin_answer(1), "an approval takes no typed answer");
        assert!(inbox.begin_answer(2));
        assert!(!inbox.submit_answer(), "an empty draft is not an answer");
        for character in "900".chars() {
            assert!(inbox.type_char(character));
        }
        assert!(inbox.backspace());
        assert_eq!(inbox.draft().map(|draft| draft.text.as_str()), Some("90"));
        assert!(inbox.submit_answer());
        assert!(inbox.draft().is_none());
        assert_eq!(
            inbox.get(2).map(|item| item.state.clone()),
            Some(AnswerState::Answered(Answer::Text("90".to_owned())))
        );
    }

    #[test]
    fn cancelling_a_draft_leaves_the_item_waiting() {
        let mut inbox = inbox();
        assert!(inbox.begin_answer(2));
        assert!(inbox.type_char('x'));
        assert!(inbox.cancel_answer());
        assert!(!inbox.cancel_answer());
        assert!(inbox.get(2).is_some_and(|item| item.waiting()));
    }

    #[test]
    fn dismissing_removes_an_item_and_keeps_the_selection_in_range() {
        let mut inbox = inbox();
        inbox.select(1);
        assert!(inbox.dismiss(2));
        assert_eq!(inbox.list().len(), 1);
        assert_eq!(inbox.selected_index(), 0);
        assert!(inbox.selected().is_some());
        assert!(!inbox.dismiss(2));
        assert!(inbox.dismiss(1));
        assert!(inbox.selected().is_none());
        assert_eq!(inbox.waiting_count(), 0);
    }

    #[test]
    fn dismissing_an_item_drops_its_draft() {
        let mut inbox = inbox();
        inbox.begin_answer(2);
        assert!(inbox.dismiss(2));
        assert!(inbox.draft().is_none());
    }

    #[test]
    fn the_selection_moves_within_the_list() {
        let mut inbox = inbox();
        assert_eq!(inbox.selected_index(), 0);
        inbox.move_selection(1);
        assert_eq!(inbox.selected().map(|item| item.id), Some(2));
        inbox.move_selection(1);
        assert_eq!(inbox.selected_index(), 1);
        inbox.move_selection(-9);
        assert_eq!(inbox.selected_index(), 0);
    }

    #[test]
    fn the_box_is_the_requested_size_with_a_titled_edge_and_a_rule() {
        let inbox = inbox();
        let rows = inbox.rows(40, 5);
        assert_eq!(rows.len(), 5);
        assert!(rows.iter().all(|row| mux_box::char_len(&row.text) == 40));
        assert!(rows[0].text.starts_with("╭─┤ inbox · 2 waiting ├"));
        assert_eq!(rows[0].role, RowRole::Border);
        assert_eq!(rows[4].text, mux_box::rule_line("╰", "╯", 40));
        assert_eq!(rows[4].role, RowRole::Border);
    }

    #[test]
    fn the_selected_item_is_the_highlighted_row() {
        let mut inbox = inbox();
        inbox.select(1);
        let rows = inbox.rows(40, 5);
        assert_eq!(rows[1].role, RowRole::Text);
        assert_eq!(rows[2].role, RowRole::Selected);
    }

    #[test]
    fn an_error_and_a_limit_keep_their_roles() {
        let mut inbox = Inbox::new();
        inbox.push(InboxKind::Error, "worker", "exit 1", Vec::new());
        inbox.push(InboxKind::Limit, "claude", "usage limit", Vec::new());
        let rows = inbox.rows(40, 5);
        assert_eq!(rows[1].role, RowRole::Selected);
        assert_eq!(rows[2].role, RowRole::Dim);
        inbox.select(1);
        let rows = inbox.rows(40, 5);
        assert_eq!(rows[1].role, RowRole::Error);
        assert_eq!(rows[2].role, RowRole::Selected);
    }

    #[test]
    fn answering_shows_in_the_item_row() {
        let mut inbox = inbox();
        inbox.choose(2, 0);
        let rows = inbox.rows(60, 5);
        assert!(rows[2].text.contains("✓ chose 1"));
        assert_eq!(rows[2].role, RowRole::Dim);
    }

    #[test]
    fn a_waiting_question_lists_its_options() {
        let inbox = inbox();
        let rows = inbox.rows(60, 5);
        assert!(rows[2].text.contains("1) 8080"));
        assert!(rows[2].text.contains("2) 9000"));
    }

    #[test]
    fn a_draft_shows_in_place_with_its_cursor() {
        let mut inbox = inbox();
        inbox.begin_answer(2);
        inbox.type_char('9');
        let rows = inbox.rows(60, 5);
        assert!(rows[2].text.contains("answer: 9▏"));
        assert!(!rows[2].text.contains("1) 8080"));
    }

    #[test]
    fn the_title_counts_only_waiting_items() {
        let mut inbox = inbox();
        inbox.approve(1);
        let rows = inbox.rows(40, 4);
        assert!(rows[0].text.contains("inbox · 1 waiting"));
    }

    #[test]
    fn a_short_box_keeps_the_selected_item_visible() {
        let mut inbox = Inbox::new();
        for index in 0..6 {
            inbox.push(
                InboxKind::Error,
                format!("agent {}", index),
                "failed",
                Vec::new(),
            );
        }
        inbox.select(5);
        let rows = inbox.rows(40, 4);
        assert_eq!(rows.len(), 4);
        assert!(rows[1].text.contains("agent 4"));
        assert!(rows[2].text.contains("agent 5"));
        assert_eq!(rows[2].role, RowRole::Selected);
    }

    #[test]
    fn a_one_row_box_is_one_closed_row() {
        let inbox = inbox();
        let rows = inbox.rows(40, 1);
        assert_eq!(rows.len(), 1);
        assert_eq!(mux_box::char_len(&rows[0].text), 40);
        assert!(rows[0].text.starts_with('│'));
        assert!(rows[0].text.ends_with('│'));
        assert!(rows[0].text.contains("inbox · 2 waiting"));
        assert!(rows[0].text.contains("approval build"));
    }

    #[test]
    fn an_empty_inbox_says_nothing_is_waiting() {
        let inbox = Inbox::new();
        let rows = inbox.rows(30, 4);
        assert_eq!(rows.len(), 4);
        assert!(rows[0].text.starts_with("╭─┤ inbox · 0 waiting ├"));
        assert!(rows[1].text.contains("nothing waiting"));
        assert_eq!(rows[1].role, RowRole::Dim);
        assert_eq!(rows[3].text, mux_box::rule_line("╰", "╯", 30));
    }
}
