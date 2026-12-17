//! Agent worktrees, diff review and ship: one worktree per agent, a hunk
//! review with a decision per hunk, and what a ship sends out.
//!
//! The three models are the state of one flow. A [`WorktreeSet`] is the
//! registry: every agent has at most one worktree, and adding a second one for
//! the same agent is refused rather than silently replacing the first. A
//! [`Review`] reads the diff of one worktree as files and hunks and keeps a
//! decision per hunk, selected one at a time, so a person accepts or rejects
//! each hunk on its own. A [`Ship`] holds what leaves the machine once the
//! review is done: the commit message, the pull request's title and body, and
//! the checks that gate it.
//!
//! Every view draws itself in the multiplexer's box style: exactly the asked
//! height and width, a titled top edge, body rows and the bottom rule, with a
//! section edge for each group. The models hold no git and run no subprocess:
//! whoever owns the repository fills them and draws them.

use crate::mux::mux_box::{self, Row, RowRole};

/// One agent's git worktree: where the agent works and on what.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Worktree {
    /// The agent that owns the worktree, and the key the registry addresses
    /// it by.
    pub agent: String,
    /// The worktree's root directory.
    pub path: String,
    /// The branch checked out in it.
    pub branch: String,
    /// Whether it holds uncommitted or untracked changes.
    pub dirty: bool,
}

impl Worktree {
    /// A clean worktree of `agent` at `path`, on `branch`.
    pub fn new(
        agent: impl Into<String>,
        path: impl Into<String>,
        branch: impl Into<String>,
    ) -> Worktree {
        Worktree {
            agent: agent.into(),
            path: path.into(),
            branch: branch.into(),
            dirty: false,
        }
    }

    /// The same worktree, marked as holding changes.
    pub fn dirty(mut self) -> Worktree {
        self.dirty = true;
        self
    }

    /// The one line a registry row shows: the agent, its branch, its state and
    /// where it lives.
    pub fn line(&self) -> String {
        let mut line = format!("{}  {}", self.agent, self.branch);
        if self.dirty {
            line.push_str("  ● dirty");
        }
        line.push_str("  ");
        line.push_str(&self.path);
        line
    }
}

/// The worktree registry: at most one worktree per agent, and the row the
/// registry's cursor is on.
#[derive(Clone, Debug, Default)]
pub struct WorktreeSet {
    worktrees: Vec<Worktree>,
    selected: usize,
}

impl WorktreeSet {
    pub fn new() -> WorktreeSet {
        WorktreeSet::default()
    }

    /// Registers a worktree; false when its agent or path is empty, or when
    /// the agent already has one, because an agent owns one worktree at a
    /// time and a second one would have to replace the first.
    pub fn add(&mut self, worktree: Worktree) -> bool {
        if worktree.agent.is_empty()
            || worktree.path.is_empty()
            || self.by_agent(&worktree.agent).is_some()
        {
            return false;
        }
        self.worktrees.push(worktree);
        true
    }

    /// Removes and answers the worktree of `agent`, if it has one. The
    /// selection stays in range.
    pub fn remove(&mut self, agent: &str) -> Option<Worktree> {
        let at = self
            .worktrees
            .iter()
            .position(|worktree| worktree.agent == agent)?;
        let removed = self.worktrees.remove(at);
        self.selected = self.selected.min(self.worktrees.len().saturating_sub(1));
        Some(removed)
    }

    /// Every registered worktree, in the order it was added.
    pub fn list(&self) -> &[Worktree] {
        &self.worktrees
    }

    /// The worktree of `agent`, if it has one.
    pub fn by_agent(&self, agent: &str) -> Option<&Worktree> {
        self.worktrees
            .iter()
            .find(|worktree| worktree.agent == agent)
    }

    /// How many registered worktrees hold changes.
    pub fn dirty_count(&self) -> usize {
        self.worktrees
            .iter()
            .filter(|worktree| worktree.dirty)
            .count()
    }

    /// Marks the row at `index`, kept in range.
    pub fn select(&mut self, index: usize) {
        self.selected = index.min(self.worktrees.len().saturating_sub(1));
    }

    /// Moves the selection by `delta`, stopped at either end.
    pub fn move_selection(&mut self, delta: isize) {
        let at = self.selected.saturating_add_signed(delta);
        self.select(at);
    }

    pub fn selected_index(&self) -> usize {
        self.selected
    }

    pub fn selected(&self) -> Option<&Worktree> {
        self.worktrees.get(self.selected)
    }

    /// The registry box in exactly `height` rows of exactly `width` columns.
    /// The selected worktree is highlighted, a dirty one is an error row.
    pub fn rows(&self, width: usize, height: usize) -> Vec<Row> {
        let mut title = format!("worktrees · {}", self.worktrees.len());
        let dirty = self.dirty_count();
        if dirty > 0 {
            title.push_str(&format!(" · {} dirty", dirty));
        }
        let content: Vec<Row> = if self.worktrees.is_empty() {
            vec![Row::dim("no worktrees")]
        } else {
            self.worktrees
                .iter()
                .enumerate()
                .map(|(index, worktree)| {
                    let role = if index == self.selected {
                        RowRole::Selected
                    } else if worktree.dirty {
                        RowRole::Error
                    } else {
                        RowRole::Text
                    };
                    Row {
                        text: worktree.line(),
                        role,
                    }
                })
                .collect()
        };
        let content = if height == 1 {
            content.into_iter().skip(self.selected).collect::<Vec<_>>()
        } else {
            content
        };
        frame(&title, &content, width, height)
    }
}

/// What one line of a hunk is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LineKind {
    /// A line both sides have.
    #[default]
    Context,
    /// A line only the new side has.
    Added,
    /// A line only the old side has.
    Removed,
}

/// One line of a hunk: its kind and its text without the diff marker.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct HunkLine {
    pub kind: LineKind,
    pub text: String,
}

impl HunkLine {
    /// Reads one line of a unified diff: a leading `+`, `-` or space is the
    /// marker and is dropped, anything else is context with its first
    /// character kept.
    pub fn parse(line: &str) -> HunkLine {
        if let Some(rest) = line.strip_prefix('+') {
            HunkLine {
                kind: LineKind::Added,
                text: rest.to_owned(),
            }
        } else if let Some(rest) = line.strip_prefix('-') {
            HunkLine {
                kind: LineKind::Removed,
                text: rest.to_owned(),
            }
        } else if let Some(rest) = line.strip_prefix(' ') {
            HunkLine {
                kind: LineKind::Context,
                text: rest.to_owned(),
            }
        } else {
            HunkLine {
                kind: LineKind::Context,
                text: line.to_owned(),
            }
        }
    }

    /// The line as a row: added lines read as text, removed ones as errors,
    /// context is dim.
    pub fn row(&self) -> Row {
        let (marker, role) = match self.kind {
            LineKind::Context => (' ', RowRole::Dim),
            LineKind::Added => ('+', RowRole::Text),
            LineKind::Removed => ('-', RowRole::Error),
        };
        Row {
            text: format!("{}{}", marker, self.text),
            role,
        }
    }
}

/// What a person decided about a hunk.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Decision {
    /// Not decided yet.
    #[default]
    Pending,
    /// The hunk goes into the ship.
    Accepted,
    /// The hunk is left out.
    Rejected,
}

impl Decision {
    pub fn label(self) -> &'static str {
        match self {
            Decision::Pending => "pending",
            Decision::Accepted => "accepted",
            Decision::Rejected => "rejected",
        }
    }

    pub fn glyph(self) -> &'static str {
        match self {
            Decision::Pending => "·",
            Decision::Accepted => "✓",
            Decision::Rejected => "✗",
        }
    }

    /// Whether a decision was made, either way.
    pub fn decided(self) -> bool {
        self != Decision::Pending
    }
}

/// One hunk of a file's diff, with the decision made about it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Hunk {
    /// The hunk's header, as git wrote it: `@@ -a,b +c,d @@`.
    pub header: String,
    pub lines: Vec<HunkLine>,
    pub decision: Decision,
}

impl Hunk {
    pub fn new(header: impl Into<String>) -> Hunk {
        Hunk {
            header: header.into(),
            lines: Vec::new(),
            decision: Decision::Pending,
        }
    }

    /// Reads a header and the raw lines under it.
    pub fn from_unified(header: impl Into<String>, lines: &[&str]) -> Hunk {
        let mut hunk = Hunk::new(header);
        for line in lines {
            hunk.lines.push(HunkLine::parse(line));
        }
        hunk
    }

    /// Adds one raw unified-diff line and answers the hunk.
    pub fn push(&mut self, line: &str) -> &mut Hunk {
        self.lines.push(HunkLine::parse(line));
        self
    }

    /// How many added lines the hunk holds.
    pub fn added(&self) -> usize {
        self.lines
            .iter()
            .filter(|line| line.kind == LineKind::Added)
            .count()
    }

    /// How many removed lines the hunk holds.
    pub fn removed(&self) -> usize {
        self.lines
            .iter()
            .filter(|line| line.kind == LineKind::Removed)
            .count()
    }

    /// Accepts the hunk; false when it was already accepted.
    pub fn accept(&mut self) -> bool {
        if self.decision == Decision::Accepted {
            return false;
        }
        self.decision = Decision::Accepted;
        true
    }

    /// Rejects the hunk; false when it was already rejected.
    pub fn reject(&mut self) -> bool {
        if self.decision == Decision::Rejected {
            return false;
        }
        self.decision = Decision::Rejected;
        true
    }

    /// Puts the hunk back to pending; false when it was pending already.
    pub fn reset(&mut self) -> bool {
        if self.decision == Decision::Pending {
            return false;
        }
        self.decision = Decision::Pending;
        true
    }
}

/// One changed file under review: its path and its hunks.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FileReview {
    pub path: String,
    pub hunks: Vec<Hunk>,
}

impl FileReview {
    pub fn new(path: impl Into<String>) -> FileReview {
        FileReview {
            path: path.into(),
            hunks: Vec::new(),
        }
    }

    /// Adds a hunk and answers the file.
    pub fn push(&mut self, hunk: Hunk) -> &mut FileReview {
        self.hunks.push(hunk);
        self
    }

    /// How many hunks are accepted.
    pub fn accepted(&self) -> usize {
        self.hunks
            .iter()
            .filter(|hunk| hunk.decision == Decision::Accepted)
            .count()
    }

    /// How many hunks are rejected.
    pub fn rejected(&self) -> usize {
        self.hunks
            .iter()
            .filter(|hunk| hunk.decision == Decision::Rejected)
            .count()
    }

    /// How many hunks are still undecided.
    pub fn pending(&self) -> usize {
        self.hunks
            .iter()
            .filter(|hunk| hunk.decision == Decision::Pending)
            .count()
    }

    /// How many added lines the file's hunks hold.
    pub fn added(&self) -> usize {
        self.hunks.iter().map(Hunk::added).sum()
    }

    /// How many removed lines the file's hunks hold.
    pub fn removed(&self) -> usize {
        self.hunks.iter().map(Hunk::removed).sum()
    }

    /// Accepts every hunk; answers how many changed.
    pub fn accept_all(&mut self) -> usize {
        let mut changed = 0;
        for hunk in &mut self.hunks {
            if hunk.accept() {
                changed += 1;
            }
        }
        changed
    }

    /// Rejects every hunk; answers how many changed.
    pub fn reject_all(&mut self) -> usize {
        let mut changed = 0;
        for hunk in &mut self.hunks {
            if hunk.reject() {
                changed += 1;
            }
        }
        changed
    }
}

/// The review of one worktree: changed files, their hunks, and the one hunk
/// the person is deciding.
#[derive(Clone, Debug, Default)]
pub struct Review {
    files: Vec<FileReview>,
    selected: usize,
}

impl Review {
    pub fn new() -> Review {
        Review::default()
    }

    /// Adds a file and answers the review.
    pub fn push(&mut self, file: FileReview) -> &mut Review {
        self.files.push(file);
        self
    }

    /// Every file under review, in the order it was added.
    pub fn files(&self) -> &[FileReview] {
        &self.files
    }

    /// How many hunks the review holds in all.
    pub fn hunks(&self) -> usize {
        self.files.iter().map(|file| file.hunks.len()).sum()
    }

    /// How many hunks are accepted.
    pub fn accepted(&self) -> usize {
        self.files.iter().map(FileReview::accepted).sum()
    }

    /// How many hunks are rejected.
    pub fn rejected(&self) -> usize {
        self.files.iter().map(FileReview::rejected).sum()
    }

    /// How many hunks are still undecided.
    pub fn pending(&self) -> usize {
        self.files.iter().map(FileReview::pending).sum()
    }

    /// Whether every hunk has a decision.
    pub fn decided(&self) -> bool {
        self.pending() == 0
    }

    /// The flat index of the selected hunk.
    pub fn selected_index(&self) -> usize {
        self.selected
    }

    /// Selects the hunk at flat `index`, kept in range.
    pub fn select(&mut self, index: usize) {
        self.selected = index.min(self.hunks().saturating_sub(1));
    }

    /// Moves the selection by `delta` hunks, stopped at either end.
    pub fn move_selection(&mut self, delta: isize) {
        if self.hunks() == 0 {
            self.selected = 0;
            return;
        }
        let at = self.selected.saturating_add_signed(delta);
        self.select(at);
    }

    /// The selected hunk, if the review holds one.
    pub fn selected(&self) -> Option<&Hunk> {
        let (file, hunk) = self.locate(self.selected)?;
        self.files[file].hunks.get(hunk)
    }

    /// Accepts the selected hunk; false when there is none or it was accepted.
    pub fn accept(&mut self) -> bool {
        match self.locate_mut(self.selected) {
            Some(hunk) => hunk.accept(),
            None => false,
        }
    }

    /// Rejects the selected hunk; false when there is none or it was rejected.
    pub fn reject(&mut self) -> bool {
        match self.locate_mut(self.selected) {
            Some(hunk) => hunk.reject(),
            None => false,
        }
    }

    /// The (file, hunk) pair a flat index names, if it names one.
    fn locate(&self, mut index: usize) -> Option<(usize, usize)> {
        for (file_index, file) in self.files.iter().enumerate() {
            if index < file.hunks.len() {
                return Some((file_index, index));
            }
            index -= file.hunks.len();
        }
        None
    }

    fn locate_mut(&mut self, index: usize) -> Option<&mut Hunk> {
        let (file, hunk) = self.locate(index)?;
        self.files[file].hunks.get_mut(hunk)
    }

    /// Every row of the review before the box is drawn, and where the
    /// selected hunk header sits in it.
    fn content(&self) -> (Vec<Row>, Option<usize>) {
        let mut rows = Vec::new();
        let mut selected_row = None;
        let mut flat = 0;
        for file in &self.files {
            let mut title = file.path.clone();
            if file.accepted() > 0 {
                title.push_str(&format!("  ✓{}", file.accepted()));
            }
            if file.rejected() > 0 {
                title.push_str(&format!("  ✗{}", file.rejected()));
            }
            rows.push(Row::border(title));
            for hunk in &file.hunks {
                let selected = flat == self.selected;
                if selected {
                    selected_row = Some(rows.len());
                }
                let header = if hunk.header.is_empty() {
                    "@@"
                } else {
                    hunk.header.as_str()
                };
                rows.push(Row {
                    text: format!(
                        "{}  {} {}",
                        header,
                        hunk.decision.glyph(),
                        hunk.decision.label()
                    ),
                    role: if selected {
                        RowRole::Selected
                    } else {
                        RowRole::Dim
                    },
                });
                rows.extend(hunk.lines.iter().map(HunkLine::row));
                flat += 1;
            }
        }
        if rows.is_empty() {
            rows.push(Row::dim("no changes to review"));
        }
        (rows, selected_row)
    }

    /// The review box in exactly `height` rows of exactly `width` columns,
    /// one section edge per file, the selected hunk kept in view.
    pub fn rows(&self, width: usize, height: usize) -> Vec<Row> {
        let title = format!(
            "review · {} files · {} pending",
            self.files.len(),
            self.pending()
        );
        let (content, selected) = self.content();
        let capacity = height.saturating_sub(2);
        let start = match selected {
            Some(row) if height == 1 => row,
            Some(row) if capacity > 0 => row.saturating_add(1).saturating_sub(capacity),
            _ => 0,
        };
        let window: Vec<Row> = content.into_iter().skip(start).collect();
        frame(&title, &window, width, height)
    }
}

/// How a check ended.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CheckState {
    /// Still running.
    #[default]
    Pending,
    /// Finished well.
    Passing,
    /// Finished badly.
    Failing,
    /// Did not need to run.
    Skipped,
}

impl CheckState {
    pub fn label(self) -> &'static str {
        match self {
            CheckState::Pending => "pending",
            CheckState::Passing => "passing",
            CheckState::Failing => "failing",
            CheckState::Skipped => "skipped",
        }
    }

    pub fn glyph(self) -> &'static str {
        match self {
            CheckState::Pending => "○",
            CheckState::Passing => "✓",
            CheckState::Failing => "✗",
            CheckState::Skipped => "–",
        }
    }

    /// The color of the check's row.
    pub fn role(self) -> RowRole {
        match self {
            CheckState::Passing => RowRole::Text,
            CheckState::Failing => RowRole::Error,
            CheckState::Pending | CheckState::Skipped => RowRole::Dim,
        }
    }

    /// Whether the check does not stand in a ship's way.
    pub fn ok(self) -> bool {
        matches!(self, CheckState::Passing | CheckState::Skipped)
    }
}

/// One check that gates a ship.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Check {
    pub name: String,
    pub state: CheckState,
}

impl Check {
    pub fn new(name: impl Into<String>, state: CheckState) -> Check {
        Check {
            name: name.into(),
            state,
        }
    }
}

/// What a ship sends: the commit message, the pull request, and the checks
/// that gate it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Ship {
    /// The commit message.
    pub message: String,
    /// The pull request's title.
    pub title: String,
    /// The pull request's description.
    pub body: String,
    pub checks: Vec<Check>,
}

impl Ship {
    pub fn new(
        message: impl Into<String>,
        title: impl Into<String>,
        body: impl Into<String>,
    ) -> Ship {
        Ship {
            message: message.into(),
            title: title.into(),
            body: body.into(),
            checks: Vec::new(),
        }
    }

    /// Adds a check and answers the ship.
    pub fn push_check(&mut self, check: Check) -> &mut Ship {
        self.checks.push(check);
        self
    }

    /// The one line that sums the checks up: how many there are and how they
    /// ended.
    pub fn checks_summary(&self) -> String {
        if self.checks.is_empty() {
            return "no checks".to_owned();
        }
        let count = |state: CheckState| {
            self.checks
                .iter()
                .filter(|check| check.state == state)
                .count()
        };
        let mut parts = vec![format!("{} checks", self.checks.len())];
        for state in [
            CheckState::Passing,
            CheckState::Skipped,
            CheckState::Pending,
            CheckState::Failing,
        ] {
            let n = count(state);
            if n > 0 {
                parts.push(format!("{} {}", n, state.label()));
            }
        }
        parts.join(" · ")
    }

    /// Whether the ship can leave: a message, a title, and no check pending
    /// or failing.
    pub fn ready(&self) -> bool {
        !self.message.trim().is_empty()
            && !self.title.trim().is_empty()
            && self.checks.iter().all(|check| check.state.ok())
    }

    /// What the ship holds, before the box is drawn: a section edge per
    /// group, then the message, the pull request and the checks.
    pub fn preview(&self) -> Vec<Row> {
        let mut rows = Vec::new();
        rows.push(Row::border("commit"));
        if self.message.is_empty() {
            rows.push(Row::dim("no commit message"));
        } else {
            rows.extend(self.message.lines().map(|line| Row::text(line)));
        }
        rows.push(Row::border("pull request"));
        if self.title.is_empty() {
            rows.push(Row::dim("untitled"));
        } else {
            rows.push(Row::text(self.title.clone()));
        }
        if self.body.is_empty() {
            rows.push(Row::dim("no description"));
        } else {
            rows.extend(self.body.lines().map(|line| Row::dim(line)));
        }
        rows.push(Row::border("checks"));
        if self.checks.is_empty() {
            rows.push(Row::dim("no checks"));
        } else {
            rows.extend(self.checks.iter().map(|check| Row {
                text: format!(
                    "{} {}  {}",
                    check.state.glyph(),
                    check.name,
                    check.state.label()
                ),
                role: check.state.role(),
            }));
        }
        rows.push(Row::dim(self.checks_summary()));
        rows
    }

    /// The ship box in exactly `height` rows of exactly `width` columns: a
    /// section edge per group, the message as text, the description dim and a
    /// failing check as an error.
    pub fn rows(&self, width: usize, height: usize) -> Vec<Row> {
        let title = format!("ship · {}", if self.ready() { "ready" } else { "blocked" });
        frame(&title, &self.preview(), width, height)
    }
}

/// One box of exactly `height` rows of exactly `width` columns around
/// `content`.
///
/// A content row whose role is [`RowRole::Border`] is a section edge: its
/// text is the section's title and it is drawn as a branch of the outer box,
/// so groups read as one box with named parts. Every other row is a body row
/// and keeps its role. Below the width a box needs, the rows are the same
/// size but a plain narrow bar, and a zero height is no rows at all.
fn frame(title: &str, content: &[Row], width: usize, height: usize) -> Vec<Row> {
    if height == 0 {
        return Vec::new();
    }
    if width == 0 {
        return vec![Row::default(); height];
    }
    if width == 1 {
        return (0..height)
            .map(|index| {
                let (text, role) = if height == 1 {
                    ("│", RowRole::Text)
                } else if index == 0 {
                    ("╭", RowRole::Border)
                } else if index + 1 == height {
                    ("╰", RowRole::Border)
                } else {
                    ("│", RowRole::Text)
                };
                Row {
                    text: text.to_owned(),
                    role,
                }
            })
            .collect();
    }
    if width < 5 {
        if height == 1 {
            let first = content.first().cloned().unwrap_or_default();
            let text = if first.text.is_empty() {
                title.to_owned()
            } else {
                format!("{}  {}", title, first.text)
            };
            return vec![Row {
                text: narrow_body(&text, width),
                role: first.role,
            }];
        }
        let mut out = vec![Row::border(mux_box::rule_line("╭", "╮", width))];
        for row in content.iter().take(height - 2) {
            out.push(Row {
                text: narrow_body(&row.text, width),
                role: row.role,
            });
        }
        while out.len() + 1 < height {
            out.push(Row::text(narrow_body("", width)));
        }
        out.push(Row::border(mux_box::rule_line("╰", "╯", width)));
        return out;
    }
    if height == 1 {
        let first = content.first().cloned().unwrap_or_default();
        let text = if first.text.is_empty() {
            title.to_owned()
        } else {
            format!("{}  {}", title, first.text)
        };
        return vec![mux_box::body_row(
            Row {
                text,
                role: first.role,
            },
            width,
        )];
    }
    let mut out = vec![Row::border(mux_box::edge_line("╭", "╮", title, "", width))];
    for row in content.iter().take(height - 2) {
        if row.role == RowRole::Border {
            out.push(Row::border(mux_box::join_edge(&mux_box::edge_line(
                "╭", "╮", &row.text, "", width,
            ))));
        } else {
            out.push(mux_box::body_row(row.clone(), width));
        }
    }
    while out.len() + 1 < height {
        out.push(mux_box::body_row(Row::default(), width));
    }
    out.push(Row::border(mux_box::rule_line("╰", "╯", width)));
    out
}

/// `│ text │` for a width too narrow for [`mux_box::body_row`].
fn narrow_body(text: &str, width: usize) -> String {
    let inner = width.saturating_sub(2);
    let text = mux_box::box_pad(&mux_box::truncate(text, inner), inner);
    format!("│{}│", text)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn assert_box(rows: &[Row], width: usize, height: usize) {
        assert_eq!(rows.len(), height, "height");
        assert!(
            rows.iter().all(|row| mux_box::char_len(&row.text) == width),
            "width {width}: {:?}",
            Row::texts(rows)
        );
    }

    fn worktrees() -> WorktreeSet {
        let mut set = WorktreeSet::new();
        set.add(Worktree::new("build", "/src/build", "agent/build"));
        set.add(Worktree::new("review", "/src/review", "agent/review").dirty());
        set
    }

    fn file(path: &str) -> FileReview {
        let mut file = FileReview::new(path);
        file.push(Hunk::from_unified(
            "@@ -1,3 +1,4 @@ fn main",
            &[
                " context one",
                "-removed line",
                "+added line",
                " context two",
            ],
        ));
        file.push(Hunk::from_unified("@@ -10,2 +11,2 @@", &["-old", "+new"]));
        file
    }

    fn review() -> Review {
        let mut review = Review::new();
        review.push(file("src/main.rs"));
        review.push(file("src/lib.rs"));
        review
    }

    fn ship() -> Ship {
        let mut ship = Ship::new(
            "add the retry",
            "Retry the fetch",
            "A retry on a flaky fetch.",
        );
        ship.push_check(Check::new("build", CheckState::Passing));
        ship.push_check(Check::new("test", CheckState::Pending));
        ship.push_check(Check::new("lint", CheckState::Failing));
        ship
    }

    #[test]
    fn an_agent_owns_one_worktree() {
        let mut set = WorktreeSet::new();
        assert!(set.add(Worktree::new("build", "/src/build", "agent/build")));
        assert!(!set.add(Worktree::new("build", "/src/other", "agent/other")));
        assert!(!set.add(Worktree::new("", "/src/empty", "agent/empty")));
        assert_eq!(set.list().len(), 1);
        assert_eq!(
            set.by_agent("build").map(|worktree| worktree.path.as_str()),
            Some("/src/build")
        );
    }

    #[test]
    fn removing_a_worktree_answers_it_and_keeps_the_selection_in_range() {
        let mut set = worktrees();
        set.select(1);
        let removed = set.remove("review");
        assert_eq!(
            removed.map(|worktree| worktree.agent),
            Some("review".to_owned())
        );
        assert_eq!(set.selected_index(), 0);
        assert!(set.by_agent("review").is_none());
        assert!(set.remove("review").is_none());
        assert_eq!(set.list().len(), 1);
    }

    #[test]
    fn the_selection_moves_within_the_registry() {
        let mut set = worktrees();
        set.move_selection(1);
        assert_eq!(
            set.selected().map(|worktree| worktree.agent.as_str()),
            Some("review")
        );
        set.move_selection(4);
        assert_eq!(set.selected_index(), 1);
        set.move_selection(-9);
        assert_eq!(set.selected_index(), 0);
    }

    #[test]
    fn the_registry_box_is_exactly_the_asked_size() {
        let set = worktrees();
        let rows = set.rows(40, 6);
        assert_box(&rows, 40, 6);
        assert!(rows[0].text.starts_with("╭─┤ worktrees · 2"));
        assert_eq!(rows[0].role, RowRole::Border);
        assert_eq!(rows[5].text, mux_box::rule_line("╰", "╯", 40));
    }

    #[test]
    fn a_dirty_worktree_is_an_error_row_and_the_selected_one_is_selected() {
        let mut set = worktrees();
        let rows = set.rows(50, 6);
        assert_eq!(rows[1].role, RowRole::Selected);
        assert_eq!(rows[2].role, RowRole::Error);
        assert!(rows[2].text.contains("dirty"));
        set.select(1);
        let rows = set.rows(50, 6);
        assert_eq!(rows[1].role, RowRole::Text);
        assert_eq!(rows[2].role, RowRole::Selected);
    }

    #[test]
    fn an_empty_registry_says_so() {
        let rows = WorktreeSet::new().rows(30, 4);
        assert_box(&rows, 30, 4);
        assert!(rows[1].text.contains("no worktrees"));
        assert_eq!(rows[1].role, RowRole::Dim);
    }

    #[test]
    fn a_hunk_reads_unified_lines_into_kinds() {
        let hunk = Hunk::from_unified("@@ -1 +1 @@", &[" context", "-gone", "+new", "\\ tail"]);
        assert_eq!(hunk.added(), 1);
        assert_eq!(hunk.removed(), 1);
        assert_eq!(hunk.lines[0].kind, LineKind::Context);
        assert_eq!(hunk.lines[0].text, "context");
        assert_eq!(hunk.lines[1].kind, LineKind::Removed);
        assert_eq!(hunk.lines[2].kind, LineKind::Added);
        assert_eq!(
            hunk.lines[3],
            HunkLine {
                kind: LineKind::Context,
                text: "\\ tail".to_owned()
            }
        );
    }

    #[test]
    fn a_hunk_decides_once() {
        let mut hunk = Hunk::new("@@");
        assert!(hunk.accept());
        assert!(!hunk.accept());
        assert_eq!(hunk.decision, Decision::Accepted);
        assert!(hunk.reject());
        assert_eq!(hunk.decision, Decision::Rejected);
        assert!(hunk.reset());
        assert!(!hunk.reset());
        assert_eq!(hunk.decision, Decision::Pending);
    }

    #[test]
    fn accepting_and_rejecting_count_per_file_and_in_all() {
        let mut review = review();
        assert_eq!(review.hunks(), 4);
        review.select(0);
        assert!(review.accept());
        assert!(!review.accept());
        review.select(1);
        assert!(review.reject());
        assert!(!review.reject());
        assert_eq!(review.files()[0].accepted(), 1);
        assert_eq!(review.files()[0].rejected(), 1);
        assert_eq!(review.accepted(), 1);
        assert_eq!(review.rejected(), 1);
        assert_eq!(review.pending(), 2);
        assert!(!review.decided());
        assert_eq!(review.files()[1].accept_all(), 2);
        assert_eq!(review.accepted(), 3);
        assert!(review.decided());
    }

    #[test]
    fn the_selection_clamps_to_the_hunks() {
        let mut review = review();
        review.select(99);
        assert_eq!(review.selected_index(), 3);
        review.move_selection(-2);
        assert_eq!(review.selected_index(), 1);
        review.move_selection(99);
        assert_eq!(review.selected_index(), 3);
        review.move_selection(-99);
        assert_eq!(review.selected_index(), 0);
        let mut empty = Review::new();
        empty.move_selection(2);
        assert_eq!(empty.selected_index(), 0);
        assert!(empty.selected().is_none());
        assert!(!empty.accept());
        assert!(!empty.reject());
    }

    #[test]
    fn the_review_box_is_exactly_the_asked_size_and_groups_files() {
        let review = review();
        let rows = review.rows(50, 14);
        assert_box(&rows, 50, 14);
        assert!(rows[0].text.starts_with("╭─┤ review · 2 files · 4 pending"));
        let text = Row::joined(&rows, "\n");
        assert!(text.contains("├─┤ src/main.rs ├"));
        assert!(text.contains("├─┤ src/lib.rs ├"));
        assert_eq!(rows[13].text, mux_box::rule_line("╰", "╯", 50));
    }

    #[test]
    fn added_lines_are_text_removed_lines_error_and_headers_dim() {
        let mut review = review();
        review.select(2);
        let rows = review.rows(60, 24);
        let added = rows
            .iter()
            .find(|row| row.text.contains("+added line"))
            .expect("added line");
        assert_eq!(added.role, RowRole::Text);
        let removed = rows
            .iter()
            .find(|row| row.text.contains("-removed line"))
            .expect("removed line");
        assert_eq!(removed.role, RowRole::Error);
        let header = rows
            .iter()
            .find(|row| row.text.contains("@@ -1,3 +1,4 @@ fn main"))
            .expect("header");
        assert_eq!(header.role, RowRole::Dim);
        assert!(header.text.contains("· pending"));
    }

    #[test]
    fn the_selected_hunk_header_is_the_selected_row() {
        let review = review();
        let rows = review.rows(60, 24);
        assert_eq!(rows[2].role, RowRole::Selected);
        assert!(rows[2].text.contains("@@ -1,3 +1,4 @@ fn main"));
    }

    #[test]
    fn a_short_review_keeps_the_selected_hunk_visible() {
        let mut review = review();
        review.select(3);
        let rows = review.rows(40, 5);
        assert_box(&rows, 40, 5);
        assert_eq!(rows[3].role, RowRole::Selected);
        assert!(rows[3].text.contains("@@ -10,2 +11,2 @@"));
    }

    #[test]
    fn an_empty_review_says_there_is_nothing() {
        let rows = Review::new().rows(30, 4);
        assert_box(&rows, 30, 4);
        assert!(rows[1].text.contains("no changes to review"));
        assert_eq!(rows[1].role, RowRole::Dim);
    }

    #[test]
    fn a_ship_summary_counts_every_state() {
        let ship = ship();
        let summary = ship.checks_summary();
        assert!(summary.contains("3 checks"));
        assert!(summary.contains("1 passing"));
        assert!(summary.contains("1 pending"));
        assert!(summary.contains("1 failing"));
        assert!(!ship.ready());
        assert_eq!(Ship::new("m", "t", "").checks_summary(), "no checks");
    }

    #[test]
    fn a_ship_is_ready_with_a_message_a_title_and_no_bad_check() {
        let mut ship = Ship::new("add the retry", "Retry the fetch", "");
        assert!(ship.ready());
        ship.push_check(Check::new("build", CheckState::Passing));
        ship.push_check(Check::new("docs", CheckState::Skipped));
        assert!(ship.ready());
        ship.push_check(Check::new("test", CheckState::Pending));
        assert!(!ship.ready());
        ship.push_check(Check::new("lint", CheckState::Failing));
        assert!(!ship.ready());
        assert!(!Ship::new("", "title", "").ready());
        assert!(!Ship::new("message", " ", "").ready());
    }

    #[test]
    fn the_ship_preview_holds_the_message_the_pull_request_and_the_checks() {
        let preview = Row::joined(&ship().preview(), "\n");
        assert!(preview.contains("├─┤ commit ├"));
        assert!(preview.contains("add the retry"));
        assert!(preview.contains("├─┤ pull request ├"));
        assert!(preview.contains("Retry the fetch"));
        assert!(preview.contains("A retry on a flaky fetch."));
        assert!(preview.contains("├─┤ checks ├"));
        assert!(preview.contains("✓ build"));
        assert!(preview.contains("✗ lint"));
    }

    #[test]
    fn the_ship_box_is_exactly_the_asked_size() {
        let ship = ship();
        let rows = ship.rows(44, 12);
        assert_box(&rows, 44, 12);
        assert!(rows[0].text.starts_with("╭─┤ ship · blocked"));
        let failing = rows
            .iter()
            .find(|row| row.text.contains("lint"))
            .expect("failing check");
        assert_eq!(failing.role, RowRole::Error);
        let passing = rows
            .iter()
            .find(|row| row.text.contains("build"))
            .expect("passing check");
        assert_eq!(passing.role, RowRole::Text);
    }

    #[test]
    fn every_view_is_exactly_its_size_however_narrow() {
        let set = worktrees();
        let review = review();
        let ship = ship();
        for width in [0, 1, 2, 4, 5, 33] {
            for height in [0, 1, 2, 7] {
                assert_box(&set.rows(width, height), width, height);
                assert_box(&review.rows(width, height), width, height);
                assert_box(&ship.rows(width, height), width, height);
            }
        }
    }
}
