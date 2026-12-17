//! One job: the agent element: one AI agent the orchestrator can run.
//!
//! An agent is a named handle, a kind, and where it runs. Every field has a
//! default except its name, so `agent start / name: build / agent end` is a
//! whole agent: an opencode agent in pane `main`, in the current folder, idle.

use super::field::{self, Field, FieldError};

/// The kind used when an agent names none.
pub const DEFAULT_KIND: &str = "opencode";

/// The pane used when an agent names none.
pub const DEFAULT_PANE: &str = "main";

/// The folder used when an agent names none.
pub const DEFAULT_WORKDIR: &str = ".";

/// The state used when an agent names none.
pub const DEFAULT_STATE: &str = "idle";

/// The states an agent can be in.
pub const STATES: [&str; 5] = ["idle", "running", "waiting", "done", "failed"];

/// The fields an agent owns, in the order it writes them.
pub const FIELDS: [&str; 8] = [
    "name", "kind", "command", "session", "pane", "workdir", "model", "state",
];

/// One agent: who it is, what to run, and where.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Agent {
    /// The handle other elements use to name this agent.
    pub name: String,
    /// The program family: opencode, claude, codex, or another.
    pub kind: String,
    /// The command to run; `None` means the kind's own command.
    pub command: Option<String>,
    /// The session it runs in; defaults to its own name.
    pub session: String,
    /// The pane of that session it shows in.
    pub pane: String,
    /// The folder it starts in.
    pub workdir: String,
    /// The model it asks for, if any.
    pub model: Option<String>,
    /// What it is doing now.
    pub state: String,
}

impl Agent {
    /// Reads an agent from the fields of an `agent` block.
    pub fn read(fields: &[Field]) -> Result<Agent, FieldError> {
        field::only(fields, "agent", &FIELDS)?;
        let name = field::required_literal(fields, "agent", "name")?;
        let kind = field::literal(fields, "agent", "kind", DEFAULT_KIND)?;
        let command = field::optional_word(fields, "agent", "command")?;
        let session = field::literal(fields, "agent", "session", &name)?;
        let pane = field::literal(fields, "agent", "pane", DEFAULT_PANE)?;
        let workdir = field::word(fields, "agent", "workdir", DEFAULT_WORKDIR)?;
        let model = field::optional_word(fields, "agent", "model")?;
        let state = field::one_of(fields, "agent", "state", DEFAULT_STATE, &STATES)?;
        Ok(Agent {
            name,
            kind,
            command,
            session,
            pane,
            workdir,
            model,
            state,
        })
    }

    /// Writes the agent back as fields, in one fixed order, so a read after a
    /// write gives the same agent.
    pub fn write(&self) -> Vec<Field> {
        let mut out = vec![
            Field::new("name", self.name.as_str()),
            Field::new("kind", self.kind.as_str()),
        ];
        if let Some(command) = &self.command {
            out.push(Field::new("command", command.as_str()));
        }
        out.push(Field::new("session", self.session.as_str()));
        out.push(Field::new("pane", self.pane.as_str()));
        out.push(Field::new("workdir", self.workdir.as_str()));
        if let Some(model) = &self.model {
            out.push(Field::new("model", model.as_str()));
        }
        out.push(Field::new("state", self.state.as_str()));
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fields(pairs: &[(&str, &str)]) -> Vec<Field> {
        pairs
            .iter()
            .map(|(keyword, value)| Field::new(*keyword, *value))
            .collect()
    }

    #[test]
    fn a_name_is_the_whole_required_part() {
        let agent = Agent::read(&fields(&[("name", "build")])).unwrap();
        assert_eq!(agent.kind, "opencode");
        assert_eq!(agent.session, "build");
        assert_eq!(agent.pane, "main");
        assert_eq!(agent.workdir, ".");
        assert_eq!(agent.state, "idle");
        assert_eq!(agent.command, None);
    }

    #[test]
    fn every_field_is_read() {
        let agent = Agent::read(&fields(&[
            ("name", "writer"),
            ("kind", "claude"),
            ("command", "claude --print"),
            ("session", "work"),
            ("pane", "left"),
            ("workdir", "/root/subnet"),
            ("model", "sonnet"),
            ("state", "running"),
        ]))
        .unwrap();
        assert_eq!(agent.kind, "claude");
        assert_eq!(agent.command.as_deref(), Some("claude --print"));
        assert_eq!(agent.session, "work");
        assert_eq!(agent.pane, "left");
        assert_eq!(agent.workdir, "/root/subnet");
        assert_eq!(agent.model.as_deref(), Some("sonnet"));
        assert_eq!(agent.state, "running");
    }

    #[test]
    fn a_missing_name_is_refused() {
        let error = Agent::read(&fields(&[("kind", "claude")])).unwrap_err();
        assert_eq!(error.keyword, "name");
        assert!(error.message.contains("missing"));
    }

    #[test]
    fn an_unknown_state_is_refused() {
        let error = Agent::read(&fields(&[("name", "a"), ("state", "sleeping")])).unwrap_err();
        assert_eq!(error.keyword, "state");
        assert!(error.message.contains("running"));
    }

    #[test]
    fn an_unknown_field_is_refused() {
        let error = Agent::read(&fields(&[("name", "a"), ("workdr", "b")])).unwrap_err();
        assert_eq!(error.keyword, "workdr");
    }

    #[test]
    fn a_session_must_be_a_name() {
        let error = Agent::read(&fields(&[("name", "a"), ("session", "two words")])).unwrap_err();
        assert_eq!(error.keyword, "session");
    }

    #[test]
    fn read_write_read_is_the_same_agent() {
        let agent = Agent::read(&fields(&[
            ("name", "writer"),
            ("kind", "codex"),
            ("command", "codex run"),
            ("session", "work"),
            ("pane", "right"),
            ("workdir", "~/subnet"),
            ("model", "o4"),
            ("state", "waiting"),
        ]))
        .unwrap();
        let again = Agent::read(&agent.write()).unwrap();
        assert_eq!(again, agent);
    }
}
