//! Pane grants: least-authority scopes for agents driving the multiplexer.
//!
//! One [`Grant`] says what an agent may do in a session, who gave it and when
//! it runs out. [`GrantTable`] keeps the grants, decides each request against
//! them with [`allows`], and keeps an audit log of requests and decisions that
//! [`GrantTable::rows`] draws as the grants box.

use crate::mux::mux_box::{self, Row, RowRole};

/// What an agent may do in the multiplexer, narrowest first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Scope {
    Read,
    Write,
    Fan,
    Respond,
    Admin,
}

impl Scope {
    /// Every scope, narrowest first.
    pub const ALL: [Scope; 5] = [
        Scope::Read,
        Scope::Write,
        Scope::Fan,
        Scope::Respond,
        Scope::Admin,
    ];

    /// The name a grant is written and read with.
    pub fn name(self) -> &'static str {
        match self {
            Scope::Read => "read",
            Scope::Write => "write",
            Scope::Fan => "fan",
            Scope::Respond => "respond",
            Scope::Admin => "admin",
        }
    }

    /// The scope `name` names, if any.
    pub fn named(name: &str) -> Option<Scope> {
        Scope::ALL.into_iter().find(|scope| scope.name() == name)
    }

    /// Admin holds every scope; the rest hold only themselves.
    pub fn holds(self, wanted: Scope) -> bool {
        self == Scope::Admin || self == wanted
    }
}

/// A thing an agent asks to do while driving the multiplexer.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Action {
    ReadPane,
    ListPanes,
    WritePane,
    SendKeys,
    SpawnPane,
    FanOut,
    RespondPrompt,
    GrantScopes,
    KillPane,
}

impl Action {
    /// Every action, in the order the audit log reads them.
    pub const ALL: [Action; 9] = [
        Action::ReadPane,
        Action::ListPanes,
        Action::WritePane,
        Action::SendKeys,
        Action::SpawnPane,
        Action::FanOut,
        Action::RespondPrompt,
        Action::GrantScopes,
        Action::KillPane,
    ];

    /// The name the audit log and the box show.
    pub fn name(self) -> &'static str {
        match self {
            Action::ReadPane => "read pane",
            Action::ListPanes => "list panes",
            Action::WritePane => "write pane",
            Action::SendKeys => "send keys",
            Action::SpawnPane => "spawn pane",
            Action::FanOut => "fan out",
            Action::RespondPrompt => "respond",
            Action::GrantScopes => "grant scopes",
            Action::KillPane => "kill pane",
        }
    }

    /// The scope the action needs.
    pub fn scope(self) -> Scope {
        match self {
            Action::ReadPane | Action::ListPanes => Scope::Read,
            Action::WritePane | Action::SendKeys => Scope::Write,
            Action::SpawnPane | Action::FanOut => Scope::Fan,
            Action::RespondPrompt => Scope::Respond,
            Action::GrantScopes | Action::KillPane => Scope::Admin,
        }
    }
}

/// Whether holding `scope` allows `action`.
pub fn allows(scope: Scope, action: Action) -> bool {
    scope.holds(action.scope())
}

/// What was decided about one request.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Decision {
    Granted,
    Denied,
    Pending,
}

impl Decision {
    pub fn name(self) -> &'static str {
        match self {
            Decision::Granted => "granted",
            Decision::Denied => "denied",
            Decision::Pending => "pending",
        }
    }

    /// The role the grants box paints the decision with: granted is plain
    /// text, denied is an error, and pending waits dim.
    pub fn role(self) -> RowRole {
        match self {
            Decision::Granted => RowRole::Text,
            Decision::Denied => RowRole::Error,
            Decision::Pending => RowRole::Dim,
        }
    }
}

/// One request and what was decided about it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AuditEntry {
    /// When the request came in, on the caller's clock.
    pub at: u64,
    pub agent: String,
    pub action: Action,
    pub decision: Decision,
    /// Why it was decided that way, in words a person can act on.
    pub reason: String,
}

/// What one agent may do in one session, who gave it and when it runs out.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Grant {
    pub agent: String,
    pub session: String,
    pub scopes: Vec<Scope>,
    /// Who gave the grant: a person, or another agent.
    pub granted_by: String,
    /// When it was given, on the caller's clock.
    pub granted_at: u64,
    /// When it runs out, or `None` for a grant that does not expire.
    pub expires_at: Option<u64>,
}

impl Grant {
    pub fn new(
        agent: impl Into<String>,
        session: impl Into<String>,
        granted_by: impl Into<String>,
    ) -> Grant {
        Grant {
            agent: agent.into(),
            session: session.into(),
            scopes: Vec::new(),
            granted_by: granted_by.into(),
            granted_at: 0,
            expires_at: None,
        }
    }

    /// The scopes held, kept in [`Scope::ALL`] order without repeats.
    pub fn holding(mut self, scopes: impl IntoIterator<Item = Scope>) -> Grant {
        self.scopes = scopes.into_iter().collect();
        self.scopes.sort();
        self.scopes.dedup();
        self
    }

    pub fn at(mut self, now: u64) -> Grant {
        self.granted_at = now;
        self
    }

    pub fn until(mut self, expires_at: u64) -> Grant {
        self.expires_at = Some(expires_at);
        self
    }

    pub fn expired(&self, now: u64) -> bool {
        self.expires_at
            .map_or(false, |expires_at| now >= expires_at)
    }

    /// Whether the grant holds `scope`, counting what admin implies.
    pub fn holds(&self, scope: Scope) -> bool {
        self.scopes.iter().any(|held| held.holds(scope))
    }

    /// Whether the grant is live at `now` and holds what the action needs.
    pub fn allows(&self, action: Action, now: u64) -> bool {
        !self.expired(now) && self.holds(action.scope())
    }

    pub fn scope_words(&self) -> String {
        if self.scopes.is_empty() {
            return "none".to_owned();
        }
        self.scopes
            .iter()
            .map(|scope| scope.name())
            .collect::<Vec<&str>>()
            .join(" ")
    }

    /// How long the grant has left, short enough for one box row.
    pub fn expiry_words(&self, now: u64) -> String {
        match self.expires_at {
            None => "never".to_owned(),
            Some(_) if self.expired(now) => "expired".to_owned(),
            Some(at) => format!("{}s", at.saturating_sub(now)),
        }
    }
}

/// The grants of the multiplexer, the policy that decides with them, and the
/// audit log of what was asked and decided.
#[derive(Clone, Debug)]
pub struct GrantTable {
    grants: Vec<Grant>,
    log: Vec<AuditEntry>,
    log_limit: usize,
    now: u64,
}

impl Default for GrantTable {
    fn default() -> Self {
        GrantTable::new()
    }
}

impl GrantTable {
    pub fn new() -> GrantTable {
        GrantTable {
            grants: Vec::new(),
            log: Vec::new(),
            log_limit: 64,
            now: 0,
        }
    }

    /// Keep at most `limit` audit entries, oldest dropped first.
    pub fn with_log_limit(mut self, limit: usize) -> GrantTable {
        self.log_limit = limit.max(1);
        self
    }

    /// The caller's clock, in seconds; expiry and the box read it.
    pub fn now(&self) -> u64 {
        self.now
    }

    pub fn set_now(&mut self, now: u64) {
        self.now = now;
    }

    /// Add a grant, or replace the one the same agent already holds in the
    /// same session.
    pub fn set(&mut self, grant: Grant) {
        match self
            .grants
            .iter_mut()
            .find(|held| held.agent == grant.agent && held.session == grant.session)
        {
            Some(slot) => *slot = grant,
            None => self.grants.push(grant),
        }
        self.grants
            .sort_by(|a, b| a.agent.cmp(&b.agent).then(a.session.cmp(&b.session)));
    }

    pub fn get(&self, agent: &str, session: &str) -> Option<&Grant> {
        self.grants
            .iter()
            .find(|grant| grant.agent == agent && grant.session == session)
    }

    pub fn revoke(&mut self, agent: &str, session: &str) -> bool {
        let before = self.grants.len();
        self.grants
            .retain(|grant| !(grant.agent == agent && grant.session == session));
        self.grants.len() != before
    }

    pub fn grants(&self) -> &[Grant] {
        &self.grants
    }

    pub fn log(&self) -> &[AuditEntry] {
        &self.log
    }

    /// The decision for a request, without recording it. The agent's newest
    /// live grant that holds the action's scope decides; otherwise the reason
    /// says what the agent holds and what the action needed.
    pub fn decide(&self, agent: &str, action: Action) -> (Decision, String) {
        let mut grants: Vec<&Grant> = self
            .grants
            .iter()
            .filter(|grant| grant.agent == agent)
            .collect();
        if grants.is_empty() {
            return (Decision::Denied, "no grant for this agent".to_owned());
        }
        grants.sort_by(|a, b| b.granted_at.cmp(&a.granted_at));
        let mut live = 0usize;
        let mut held: Vec<String> = Vec::new();
        for grant in grants {
            if grant.expired(self.now) {
                continue;
            }
            live += 1;
            if grant.holds(action.scope()) {
                return (
                    Decision::Granted,
                    format!("{} holds {}", grant.session, grant.scope_words()),
                );
            }
            held.push(grant.scope_words());
        }
        if live == 0 {
            return (
                Decision::Denied,
                "every grant for this agent has expired".to_owned(),
            );
        }
        (
            Decision::Denied,
            format!(
                "{} needs {}, holds {}",
                action.name(),
                action.scope().name(),
                held.join(", ")
            ),
        )
    }

    /// Decide a request and write the request and its decision to the log.
    pub fn request(&mut self, agent: &str, action: Action) -> Decision {
        let (decision, reason) = self.decide(agent, action);
        self.record(agent, action, decision, reason);
        decision
    }

    /// Log a request that waits for a person and return its log index; the
    /// entry stays pending until [`GrantTable::resolve`] decides it. The
    /// index is good until the next request, since the log drops its oldest
    /// entry when it is full.
    pub fn ask(&mut self, agent: &str, action: Action) -> usize {
        self.record(
            agent,
            action,
            Decision::Pending,
            "waiting for a person".to_owned(),
        );
        self.log.len() - 1
    }

    /// Decide a pending entry from the grants as they stand now.
    pub fn resolve(&mut self, index: usize) -> Option<Decision> {
        let (agent, action, decision) = {
            let entry = self.log.get(index)?;
            (entry.agent.clone(), entry.action, entry.decision)
        };
        if decision != Decision::Pending {
            return Some(decision);
        }
        let (decision, reason) = self.decide(&agent, action);
        let entry = self.log.get_mut(index)?;
        entry.decision = decision;
        entry.reason = reason;
        Some(decision)
    }

    fn record(&mut self, agent: &str, action: Action, decision: Decision, reason: String) {
        self.log.push(AuditEntry {
            at: self.now,
            agent: agent.to_owned(),
            action,
            decision,
            reason,
        });
        let over = self.log.len().saturating_sub(self.log_limit);
        if over > 0 {
            self.log.drain(..over);
        }
    }

    /// The grants box: one row per grant, then the newest audit entries, in
    /// `width` columns and at most `height` rows, closed on every side when
    /// the height leaves room for edges.
    pub fn rows(&self, width: usize, height: usize) -> Vec<Row> {
        let width = width.max(4);
        let height = height.max(1);
        if height == 1 {
            let summary = format!("grants {}  audit {}", self.grants.len(), self.log.len());
            return vec![Row::text(mux_box::body_line(&summary, width))];
        }
        let mut out = vec![Row::border(mux_box::edge_line(
            "╭", "╮", "grants", "", width,
        ))];
        if height > 2 {
            if self.grants.is_empty() {
                out.push(Row::dim(mux_box::body_line("no grants", width)));
            }
            for grant in &self.grants {
                if out.len() + 2 > height {
                    break;
                }
                let line = format!(
                    "{}  {}  by {}  {}",
                    grant.agent,
                    grant.scope_words(),
                    grant.granted_by,
                    grant.expiry_words(self.now)
                );
                let role = if grant.expired(self.now) {
                    RowRole::Dim
                } else {
                    RowRole::Text
                };
                out.push(Row {
                    text: mux_box::body_line(&line, width),
                    role,
                });
            }
            for entry in self.log.iter().rev() {
                if out.len() + 2 > height {
                    break;
                }
                let line = format!(
                    "{} {} {}",
                    entry.agent,
                    entry.action.name(),
                    entry.decision.name()
                );
                out.push(Row {
                    text: mux_box::body_line(&line, width),
                    role: entry.decision.role(),
                });
            }
        }
        out.truncate(height - 1);
        while out.len() + 1 < height {
            out.push(Row::text(mux_box::body_line("", width)));
        }
        out.push(Row::border(mux_box::rule_line("╰", "╯", width)));
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scout(scopes: impl IntoIterator<Item = Scope>) -> Grant {
        Grant::new("scout", "main", "person").holding(scopes)
    }

    #[test]
    fn every_scope_round_trips_through_its_name() {
        for scope in Scope::ALL {
            assert_eq!(Scope::named(scope.name()), Some(scope));
        }
        assert_eq!(Scope::named("everything"), None);
    }

    #[test]
    fn admin_allows_every_action_and_the_rest_only_their_own() {
        for action in Action::ALL {
            assert!(allows(Scope::Admin, action));
        }
        assert!(allows(Scope::Read, Action::ReadPane));
        assert!(!allows(Scope::Read, Action::KillPane));
        assert!(allows(Scope::Write, Action::SendKeys));
        assert!(!allows(Scope::Write, Action::SpawnPane));
        assert!(allows(Scope::Fan, Action::SpawnPane));
        assert!(allows(Scope::Respond, Action::RespondPrompt));
    }

    #[test]
    fn a_grant_allows_its_scope_until_it_expires() {
        let grant = scout([Scope::Read]).until(10);
        assert!(grant.allows(Action::ReadPane, 9));
        assert!(!grant.allows(Action::ReadPane, 10));
        assert!(!grant.allows(Action::KillPane, 5));
        assert!(!grant.expired(9));
        assert!(grant.expired(10));
    }

    #[test]
    fn a_grant_lists_its_scopes_once_in_order() {
        let grant = scout([Scope::Admin, Scope::Read, Scope::Admin]);
        assert_eq!(grant.scopes, vec![Scope::Read, Scope::Admin]);
        assert_eq!(grant.scope_words(), "read admin");
        assert_eq!(Grant::new("nobody", "main", "person").scope_words(), "none");
    }

    #[test]
    fn setting_a_grant_replaces_the_one_for_the_same_agent_and_session() {
        let mut table = GrantTable::new();
        table.set(scout([Scope::Read]));
        table.set(scout([Scope::Write]));
        assert_eq!(table.grants().len(), 1);
        let held = table.get("scout", "main").unwrap();
        assert!(held.holds(Scope::Write));
        assert!(!held.holds(Scope::Read));
        table.set(Grant::new("scout", "other", "person").holding([Scope::Read]));
        assert_eq!(table.grants().len(), 2);
        assert_eq!(table.grants()[0].session, "main");
        assert_eq!(table.grants()[1].session, "other");
    }

    #[test]
    fn a_request_is_decided_and_written_to_the_audit_log() {
        let mut table = GrantTable::new();
        table.set(scout([Scope::Read]));
        assert_eq!(table.request("scout", Action::ReadPane), Decision::Granted);
        assert_eq!(table.request("scout", Action::KillPane), Decision::Denied);
        let entries = table.log();
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].decision, Decision::Granted);
        assert_eq!(entries[1].decision, Decision::Denied);
        assert!(entries[1].reason.contains("admin"));
    }

    #[test]
    fn an_agent_with_no_grant_is_denied_with_a_reason() {
        let mut table = GrantTable::new();
        assert_eq!(table.request("scout", Action::ReadPane), Decision::Denied);
        assert!(table.log()[0].reason.contains("no grant"));
    }

    #[test]
    fn an_expired_grant_denies_and_says_so() {
        let mut table = GrantTable::new();
        table.set(scout([Scope::Read]).until(10));
        table.set_now(10);
        assert_eq!(table.request("scout", Action::ReadPane), Decision::Denied);
        assert!(table.log()[0].reason.contains("expired"));
    }

    #[test]
    fn a_pending_request_resolves_against_the_grants_as_they_stand() {
        let mut table = GrantTable::new();
        let index = table.ask("scout", Action::RespondPrompt);
        assert_eq!(table.log()[index].decision, Decision::Pending);
        assert_eq!(table.resolve(index), Some(Decision::Denied));
        table.set(scout([Scope::Respond]));
        let index = table.ask("scout", Action::RespondPrompt);
        assert_eq!(table.resolve(index), Some(Decision::Granted));
        assert_eq!(table.log()[index].decision, Decision::Granted);
    }

    #[test]
    fn revoking_a_grant_denies_the_next_request() {
        let mut table = GrantTable::new();
        table.set(scout([Scope::Read]));
        assert!(table.revoke("scout", "main"));
        assert!(!table.revoke("scout", "main"));
        assert!(table.get("scout", "main").is_none());
        assert_eq!(table.request("scout", Action::ReadPane), Decision::Denied);
    }

    #[test]
    fn the_audit_log_keeps_only_the_newest_entries() {
        let mut table = GrantTable::new().with_log_limit(2);
        table.request("scout", Action::ReadPane);
        table.request("scout", Action::WritePane);
        table.request("scout", Action::KillPane);
        let entries = table.log();
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].action, Action::WritePane);
        assert_eq!(entries[1].action, Action::KillPane);
    }

    #[test]
    fn the_box_is_closed_and_exactly_as_wide_and_tall_as_asked() {
        let mut table = GrantTable::new();
        table.set(scout([Scope::Read]));
        table.request("scout", Action::KillPane);
        let rows = table.rows(30, 8);
        assert_eq!(rows.len(), 8);
        assert!(rows[0].text.starts_with('╭'));
        assert_eq!(rows[0].role, RowRole::Border);
        assert!(rows[7].text.starts_with('╰'));
        assert!(rows[7].text.ends_with('╯'));
        assert_eq!(rows[7].role, RowRole::Border);
        for row in &rows {
            assert_eq!(mux_box::char_len(&row.text), 30, "{:?}", row.text);
        }
        assert!(rows[1].text.contains("scout"));
        assert!(rows[1].text.contains("read"));
    }

    #[test]
    fn decisions_map_to_roles_granted_text_denied_error_pending_dim() {
        let mut table = GrantTable::new();
        table.set(scout([Scope::Read]));
        table.request("scout", Action::ReadPane);
        table.request("scout", Action::KillPane);
        table.ask("scout", Action::RespondPrompt);
        let rows = table.rows(40, 12);
        let role_of = |needle: &str| {
            rows.iter()
                .find(|row| row.text.contains(needle))
                .map(|row| row.role)
        };
        assert_eq!(role_of("read pane granted"), Some(RowRole::Text));
        assert_eq!(role_of("kill pane denied"), Some(RowRole::Error));
        assert_eq!(role_of("respond pending"), Some(RowRole::Dim));
    }

    #[test]
    fn an_expired_grant_is_dim_in_the_box() {
        let mut table = GrantTable::new();
        table.set(scout([Scope::Read]).until(5));
        table.set_now(5);
        let rows = table.rows(40, 4);
        assert!(rows
            .iter()
            .any(|row| row.role == RowRole::Dim && row.text.contains("expired")));
    }

    #[test]
    fn a_one_row_box_is_one_closed_body_row() {
        let table = GrantTable::new();
        let rows = table.rows(24, 1);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].role, RowRole::Text);
        assert!(rows[0].text.starts_with('│'));
        assert!(rows[0].text.ends_with('│'));
        assert_eq!(mux_box::char_len(&rows[0].text), 24);
        assert!(rows[0].text.contains("grants 0"));
    }

    #[test]
    fn an_empty_table_says_so_and_a_tall_box_pads_with_blank_rows() {
        let table = GrantTable::new();
        let rows = table.rows(20, 5);
        assert_eq!(rows.len(), 5);
        assert!(rows[1].text.contains("no grants"));
        assert_eq!(rows[1].role, RowRole::Dim);
        assert_eq!(rows[3].text, mux_box::body_line("", 20));
        assert_eq!(rows[3].role, RowRole::Text);
    }
}
