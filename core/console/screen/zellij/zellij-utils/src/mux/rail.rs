//! The session rail: agents, files, git and hosts in one column of boxed
//! sections.
//!
//! The rail is a model first: each source becomes a section of rows, and the
//! column draws those sections in the multiplexer's box style, a title in
//! every top edge and a body of rows under it. The layout decides where the
//! column sits and how tall it is; the model only says what it holds.

use crate::mux::mux_box::{self, Row, RowRole};

/// The order the sections appear in, top to bottom.
pub const RAIL_ORDER: [&str; 4] = ["agents", "files", "git", "hosts"];

/// The column's default width, and the range a resize may pick from.
pub const RAIL_WIDTH: usize = 26;
pub const RAIL_MIN_WIDTH: usize = 18;
pub const RAIL_MAX_WIDTH: usize = 36;

/// A requested rail width, kept inside the range the rail can draw.
pub fn rail_width(requested: usize) -> usize {
    requested.clamp(RAIL_MIN_WIDTH, RAIL_MAX_WIDTH)
}

/// Which hand of the screen the column sits on. The rows are the same either
/// way; only the layout places them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RailSide {
    Left,
    #[default]
    Right,
}

impl RailSide {
    pub fn label(self) -> &'static str {
        match self {
            RailSide::Left => "left",
            RailSide::Right => "right",
        }
    }
}

/// The state an agent row reports, in the order the rail colors them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AgentState {
    Working,
    NeedsInput,
    #[default]
    Idle,
    Done,
    Errored,
    LimitReached,
}

impl AgentState {
    pub fn label(self) -> &'static str {
        match self {
            AgentState::Working => "working",
            AgentState::NeedsInput => "needs input",
            AgentState::Idle => "idle",
            AgentState::Done => "done",
            AgentState::Errored => "errored",
            AgentState::LimitReached => "limit",
        }
    }

    pub fn glyph(self) -> &'static str {
        match self {
            AgentState::Working => "●",
            AgentState::NeedsInput => "◆",
            AgentState::Idle => "○",
            AgentState::Done => "✓",
            AgentState::Errored => "✗",
            AgentState::LimitReached => "!",
        }
    }

    /// Working and finished read as text, the states that want a human as
    /// errors, and a quiet agent as a dim row.
    pub fn role(self) -> RowRole {
        match self {
            AgentState::Working | AgentState::Done => RowRole::Text,
            AgentState::NeedsInput | AgentState::Errored | AgentState::LimitReached => {
                RowRole::Error
            },
            AgentState::Idle => RowRole::Dim,
        }
    }
}

/// One agent in the agents section: a name and what it is doing.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AgentEntry {
    pub name: String,
    pub state: AgentState,
    /// The agent the rail's cursor is on.
    pub focused: bool,
}

impl AgentEntry {
    pub fn new(name: impl Into<String>, state: AgentState) -> AgentEntry {
        AgentEntry {
            name: name.into(),
            state,
            focused: false,
        }
    }

    pub fn focused(mut self) -> AgentEntry {
        self.focused = true;
        self
    }

    pub fn row(&self, width: usize) -> Row {
        let text = pair_text(
            &format!("{} {}", self.state.glyph(), self.name),
            self.state.label(),
            width,
        );
        let role = if self.focused {
            RowRole::Selected
        } else {
            self.state.role()
        };
        Row { text, role }
    }
}

/// One entry of the files section.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FileEntry {
    pub name: String,
    pub is_dir: bool,
}

impl FileEntry {
    pub fn dir(name: impl Into<String>) -> FileEntry {
        FileEntry {
            name: name.into(),
            is_dir: true,
        }
    }

    pub fn file(name: impl Into<String>) -> FileEntry {
        FileEntry {
            name: name.into(),
            is_dir: false,
        }
    }

    pub fn row(&self, width: usize) -> Row {
        let mark = if self.is_dir { "▸" } else { " " };
        let name = if self.is_dir {
            format!("{}/", self.name)
        } else {
            self.name.clone()
        };
        let role = if self.name.starts_with('.') {
            RowRole::Dim
        } else {
            RowRole::Text
        };
        Row {
            text: mux_box::truncate(&format!("{} {}", mark, name), inner_width(width)),
            role,
        }
    }
}

/// The repository state under the files section.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GitStatus {
    pub branch: String,
    pub ahead: usize,
    pub behind: usize,
    pub staged: usize,
    pub changed: usize,
    pub untracked: usize,
}

impl GitStatus {
    pub fn branch(branch: impl Into<String>) -> GitStatus {
        GitStatus {
            branch: branch.into(),
            ..Default::default()
        }
    }

    pub fn clean(&self) -> bool {
        self.ahead == 0
            && self.behind == 0
            && self.staged == 0
            && self.changed == 0
            && self.untracked == 0
    }

    /// One row per figure so every row keeps a single role: the branch, the
    /// divergence, then what the working tree holds.
    pub fn rows(&self, width: usize) -> Vec<Row> {
        let inner = inner_width(width);
        let mut rows = Vec::new();
        if !self.branch.is_empty() {
            rows.push(Row::text(mux_box::truncate(
                &format!("⎇ {}", self.branch),
                inner,
            )));
        }
        if self.ahead > 0 {
            rows.push(Row::text(format!("↑ {} ahead", self.ahead)));
        }
        if self.behind > 0 {
            rows.push(Row::error(format!("↓ {} behind", self.behind)));
        }
        if self.staged > 0 {
            rows.push(Row::text(format!("+ {} staged", self.staged)));
        }
        if self.changed > 0 {
            rows.push(Row::error(format!("~ {} changed", self.changed)));
        }
        if self.untracked > 0 {
            rows.push(Row::dim(format!("? {} untracked", self.untracked)));
        }
        if self.clean() {
            rows.push(Row::dim("clean"));
        }
        rows
    }
}

/// Whether a host in the hosts section answers.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum HostStatus {
    Up,
    Down,
    #[default]
    Unknown,
}

impl HostStatus {
    pub fn label(self) -> &'static str {
        match self {
            HostStatus::Up => "up",
            HostStatus::Down => "down",
            HostStatus::Unknown => "unknown",
        }
    }

    pub fn glyph(self) -> &'static str {
        match self {
            HostStatus::Up => "●",
            HostStatus::Down => "✗",
            HostStatus::Unknown => "○",
        }
    }

    pub fn role(self) -> RowRole {
        match self {
            HostStatus::Up => RowRole::Text,
            HostStatus::Down => RowRole::Error,
            HostStatus::Unknown => RowRole::Dim,
        }
    }
}

/// One machine the session can reach.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct HostEntry {
    pub name: String,
    pub status: HostStatus,
}

impl HostEntry {
    pub fn new(name: impl Into<String>, status: HostStatus) -> HostEntry {
        HostEntry {
            name: name.into(),
            status,
        }
    }

    pub fn row(&self, width: usize) -> Row {
        Row {
            text: pair_text(
                &format!("{} {}", self.status.glyph(), self.name),
                self.status.label(),
                width,
            ),
            role: self.status.role(),
        }
    }
}

/// One boxed section: its title for the top edge and the rows of its body.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RailSection {
    pub title: String,
    pub rows: Vec<Row>,
}

impl RailSection {
    pub fn new(title: impl Into<String>, rows: Vec<Row>) -> RailSection {
        RailSection {
            title: title.into(),
            rows,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }
}

/// The whole rail: whether it shows, which hand it sits on, and the four
/// sources it draws.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rail {
    pub open: bool,
    pub side: RailSide,
    pub agents: Vec<AgentEntry>,
    pub files: Vec<FileEntry>,
    pub git: Option<GitStatus>,
    pub hosts: Vec<HostEntry>,
}

impl Default for Rail {
    fn default() -> Rail {
        Rail {
            open: false,
            side: RailSide::Right,
            agents: Vec::new(),
            files: Vec::new(),
            git: None,
            hosts: Vec::new(),
        }
    }
}

impl Rail {
    pub fn new() -> Rail {
        Rail::default()
    }

    pub fn is_open(&self) -> bool {
        self.open
    }

    pub fn show(&mut self) {
        self.open = true;
    }

    pub fn hide(&mut self) {
        self.open = false;
    }

    /// Flip the rail and answer whether it now shows.
    pub fn toggle(&mut self) -> bool {
        self.open = !self.open;
        self.open
    }

    pub fn is_left(&self) -> bool {
        self.side == RailSide::Left
    }

    pub fn set_side(&mut self, side: RailSide) {
        self.side = side;
    }

    pub fn set_agents(&mut self, agents: Vec<AgentEntry>) {
        self.agents = agents;
    }

    pub fn set_files(&mut self, files: Vec<FileEntry>) {
        self.files = files;
    }

    pub fn set_git(&mut self, git: GitStatus) {
        self.git = Some(git);
    }

    pub fn clear_git(&mut self) {
        self.git = None;
    }

    pub fn set_hosts(&mut self, hosts: Vec<HostEntry>) {
        self.hosts = hosts;
    }

    /// The sections that hold something, in rail order, sized to `width`.
    /// An empty rail still names itself, so the column is never a bare box.
    pub fn sections(&self, width: usize) -> Vec<RailSection> {
        let mut sections = Vec::new();
        for name in RAIL_ORDER {
            let section = match name {
                "agents" => RailSection::new(
                    "agents",
                    self.agents.iter().map(|agent| agent.row(width)).collect(),
                ),
                "files" => RailSection::new(
                    "files",
                    self.files.iter().map(|file| file.row(width)).collect(),
                ),
                "git" => RailSection::new(
                    "git",
                    self.git
                        .as_ref()
                        .map(|git| git.rows(width))
                        .unwrap_or_default(),
                ),
                _ => RailSection::new(
                    "hosts",
                    self.hosts.iter().map(|host| host.row(width)).collect(),
                ),
            };
            if !section.is_empty() {
                sections.push(section);
            }
        }
        if sections.is_empty() {
            sections.push(RailSection::new("rail", vec![Row::dim("nothing to show")]));
        }
        sections
    }

    /// The column's rows: nothing while the rail is hidden, otherwise boxes
    /// exactly `height` tall and `width` wide, every section joined to the
    /// next by a titled branch edge and closed by the bottom rule.
    pub fn rows(&self, width: usize, height: usize) -> Vec<Row> {
        if !self.open {
            return Vec::new();
        }
        self.column_rows(width, height)
    }

    fn column_rows(&self, width: usize, height: usize) -> Vec<Row> {
        let width = width.max(6);
        let height = height.max(1);
        let sections = self.sections(width);
        if height == 1 {
            let body = sections
                .first()
                .and_then(|section| section.rows.first())
                .cloned()
                .unwrap_or_else(|| Row::dim("rail"));
            return vec![mux_box::body_row(body, width)];
        }
        if height == 2 {
            let title = sections
                .first()
                .map(|section| section.title.as_str())
                .unwrap_or("rail");
            return vec![
                Row::border(mux_box::edge_line("╭", "╮", title, "", width)),
                Row::border(mux_box::rule_line("╰", "╯", width)),
            ];
        }
        let mut out: Vec<Row> = Vec::new();
        for (index, section) in sections.iter().enumerate() {
            if !out.is_empty() && out.len() + 3 > height {
                break;
            }
            let (left, right) = if index == 0 {
                ("╭", "╮")
            } else {
                ("├", "┤")
            };
            out.push(Row::border(mux_box::edge_line(
                left,
                right,
                &section.title,
                "",
                width,
            )));
            for row in &section.rows {
                if out.len() + 1 >= height {
                    break;
                }
                out.push(mux_box::body_row(row.clone(), width));
            }
        }
        while out.len() + 1 < height {
            out.push(Row::text(mux_box::body_line("", width)));
        }
        out.push(Row::border(mux_box::rule_line("╰", "╯", width)));
        out.truncate(height);
        out
    }
}

fn inner_width(width: usize) -> usize {
    width.saturating_sub(4).max(1)
}

/// `left` at the start and `right` at the end of the box's inner width, one
/// space between them when both fit.
///
/// The name keeps its room first, like the old rail's row budget: a narrow
/// column cuts the state before it cuts the name, and drops the state whole
/// when not even one of its characters fits.
fn pair_text(left: &str, right: &str, width: usize) -> String {
    let inner = inner_width(width);
    if right.is_empty() {
        return mux_box::box_pad(&mux_box::truncate(left, inner), inner);
    }
    let reserve = mux_box::char_len(left).min(inner);
    let right = mux_box::truncate(right, inner.saturating_sub(reserve + 1));
    let right_len = mux_box::char_len(&right);
    if right_len == 0 {
        return mux_box::box_pad(&mux_box::truncate(left, inner), inner);
    }
    let left = mux_box::truncate(left, inner - right_len - 1);
    let gap = inner - mux_box::char_len(&left) - right_len;
    format!("{}{}{}", left, " ".repeat(gap), right)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rail() -> Rail {
        let mut rail = Rail::new();
        rail.show();
        rail.set_agents(vec![
            AgentEntry::new("build", AgentState::Working),
            AgentEntry::new("review", AgentState::NeedsInput),
            AgentEntry::new("docs", AgentState::Idle),
        ]);
        rail.set_files(vec![
            FileEntry::dir("src"),
            FileEntry::file("main.rs"),
            FileEntry::file(".env"),
        ]);
        rail.set_git(GitStatus {
            branch: "main".to_owned(),
            changed: 2,
            ..Default::default()
        });
        rail.set_hosts(vec![
            HostEntry::new("phone", HostStatus::Up),
            HostEntry::new("buildbox", HostStatus::Down),
        ]);
        rail
    }

    #[test]
    fn a_hidden_rail_draws_nothing() {
        assert!(Rail::new().rows(26, 20).is_empty());
    }

    #[test]
    fn a_toggle_flips_the_rail() {
        let mut rail = Rail::new();
        assert!(!rail.is_open());
        assert!(rail.toggle());
        assert!(rail.is_open());
        assert!(!rail.toggle());
    }

    #[test]
    fn the_column_is_exactly_the_asked_size() {
        let rows = rail().rows(26, 20);
        assert_eq!(rows.len(), 20);
        assert!(rows.iter().all(|row| mux_box::char_len(&row.text) == 26));
    }

    #[test]
    fn every_section_puts_its_title_in_a_top_edge() {
        let rows = rail().rows(26, 20);
        let text = Row::joined(&rows, "\n");
        assert!(text.starts_with("╭─┤ agents ├"));
        assert!(text.contains("├─┤ files ├"));
        assert!(text.contains("├─┤ git ├"));
        assert!(text.contains("├─┤ hosts ├"));
        assert!(text.ends_with("╯"));
    }

    #[test]
    fn an_agent_row_keeps_its_state_role() {
        let rows = rail().rows(26, 20);
        assert_eq!(rows[1].role, RowRole::Text);
        assert_eq!(rows[2].role, RowRole::Error);
        assert_eq!(rows[3].role, RowRole::Dim);
        assert!(rows[1].text.contains("build"));
        assert!(rows[1].text.contains("working"));
    }

    #[test]
    fn a_focused_agent_is_the_selected_row() {
        let entry = AgentEntry::new("build", AgentState::Working).focused();
        assert_eq!(entry.row(26).role, RowRole::Selected);
    }

    #[test]
    fn a_short_column_still_closes_its_box() {
        let rows = rail().rows(26, 5);
        assert_eq!(rows.len(), 5);
        assert!(rows.last().unwrap().text.starts_with('╰'));
        assert!(rows.last().unwrap().text.ends_with('╯'));
    }

    #[test]
    fn a_clean_repository_says_so() {
        let rows = GitStatus::branch("main").rows(26);
        assert_eq!(rows, vec![Row::text("⎇ main"), Row::dim("clean")]);
    }

    #[test]
    fn the_width_stays_inside_the_range() {
        assert_eq!(rail_width(4), RAIL_MIN_WIDTH);
        assert_eq!(rail_width(26), RAIL_WIDTH);
        assert_eq!(rail_width(200), RAIL_MAX_WIDTH);
    }

    #[test]
    fn a_pair_row_fills_the_inner_width() {
        let text = pair_text("left", "right", 26);
        assert_eq!(mux_box::char_len(&text), 22);
        assert!(text.starts_with("left"));
        assert!(text.ends_with("right"));
    }

    #[test]
    fn a_narrow_pair_row_keeps_the_name_before_the_state() {
        let text = pair_text("a-long-agent-name", "needs input", 12);
        assert_eq!(mux_box::char_len(&text), 8);
        assert!(text.starts_with("a-long-a"));
        assert!(!text.contains("needs"));
    }
}
