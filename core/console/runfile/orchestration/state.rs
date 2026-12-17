//! One job: the state element: what the orchestrator last wrote about an
//! element, so the next read sees it.
//!
//! A state block is ordinary runfile text. A writer replaces the block whose
//! `of` matches, or adds one, and the file stays a readable runfile: the same
//! parser reads the state back as a declaration, never as special syntax.

use super::field::{self, Field, FieldError};

/// The fields a state owns, in the order it writes them.
pub const FIELDS: [&str; 6] = ["of", "state", "since", "note", "pane", "session"];

/// Every state a state element may carry: the agent states, the task states,
/// and `paused`, each once.
pub fn states() -> Vec<&'static str> {
    let mut all: Vec<&'static str> = Vec::new();
    let sources = super::agent::STATES
        .iter()
        .chain(super::task::STATES.iter())
        .copied()
        .chain(std::iter::once("paused"));
    for state in sources {
        if !all.contains(&state) {
            all.push(state);
        }
    }
    all
}

/// One state: what it describes and what it says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct State {
    /// The name of the agent or task it describes.
    pub of: String,
    /// The state it reports.
    pub state: String,
    /// When that state began, as written.
    pub since: Option<String>,
    /// One short remark.
    pub note: Option<String>,
    /// The pane it showed in, if it knows.
    pub pane: Option<String>,
    /// The session it ran in, if it knows.
    pub session: Option<String>,
}

impl State {
    /// Reads a state from the fields of a `state` block.
    pub fn read(fields: &[Field]) -> Result<State, FieldError> {
        field::only(fields, "state", &FIELDS)?;
        let of = field::required_word(fields, "state", "of")?;
        let state = field::required_one_of(fields, "state", "state", &states())?;
        let since = field::optional_word(fields, "state", "since")?;
        let note = field::optional_word(fields, "state", "note")?;
        let pane = field::optional_literal(fields, "state", "pane")?;
        let session = field::optional_literal(fields, "state", "session")?;
        Ok(State {
            of,
            state,
            since,
            note,
            pane,
            session,
        })
    }

    /// Writes the state back as fields, in one fixed order, so a read after a
    /// write gives the same state.
    pub fn write(&self) -> Vec<Field> {
        let mut out = vec![
            Field::new("of", self.of.as_str()),
            Field::new("state", self.state.as_str()),
        ];
        if let Some(since) = &self.since {
            out.push(Field::new("since", since.as_str()));
        }
        if let Some(note) = &self.note {
            out.push(Field::new("note", note.as_str()));
        }
        if let Some(pane) = &self.pane {
            out.push(Field::new("pane", pane.as_str()));
        }
        if let Some(session) = &self.session {
            out.push(Field::new("session", session.as_str()));
        }
        out
    }

    /// The block as file text: the opener, one line per field, the closer.
    /// Written into a runfile, it reads back as this state.
    pub fn render(&self) -> String {
        let mut out = String::from("state start\n");
        for field in self.write() {
            out.push_str(&field.keyword);
            out.push_str(": ");
            out.push_str(&field.value);
            out.push('\n');
        }
        out.push_str("state end\n");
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

    /// Reads the body lines of rendered block text back as fields.
    fn body_of(text: &str) -> Vec<Field> {
        text.lines()
            .filter(|line| *line != "state start" && *line != "state end")
            .filter_map(|line| line.split_once(':'))
            .map(|(keyword, value)| Field::new(keyword.trim(), value.trim()))
            .collect()
    }

    #[test]
    fn of_and_state_are_required() {
        let error = State::read(&fields(&[("state", "running")])).unwrap_err();
        assert_eq!(error.keyword, "of");
        let error = State::read(&fields(&[("of", "build")])).unwrap_err();
        assert_eq!(error.keyword, "state");
    }

    #[test]
    fn a_state_is_one_of_the_known_states() {
        let error = State::read(&fields(&[("of", "build"), ("state", "dancing")])).unwrap_err();
        assert_eq!(error.keyword, "state");
        assert!(error.message.contains("running"));
    }

    #[test]
    fn the_states_are_listed_once() {
        let states = states();
        let mut sorted = states.clone();
        sorted.sort_unstable();
        sorted.dedup();
        assert_eq!(states.len(), sorted.len());
        assert!(states.contains(&"paused"));
        assert!(states.contains(&"open"));
        assert!(states.contains(&"failed"));
    }

    #[test]
    fn render_is_a_readable_block_that_reads_back() {
        let state = State {
            of: String::from("writer"),
            state: String::from("running"),
            since: Some(String::from("2026-12-17T13:20:00")),
            note: Some(String::from("on the docs")),
            pane: Some(String::from("left")),
            session: Some(String::from("work")),
        };
        let text = state.render();
        assert!(text.starts_with("state start\n"));
        assert!(text.ends_with("state end\n"));
        assert_eq!(State::read(&body_of(&text)).unwrap(), state);
    }

    #[test]
    fn read_write_read_is_the_same_state() {
        let state = State::read(&fields(&[
            ("of", "build the parser"),
            ("state", "blocked"),
            ("since", "yesterday"),
        ]))
        .unwrap();
        let again = State::read(&state.write()).unwrap();
        assert_eq!(again, state);
    }
}
