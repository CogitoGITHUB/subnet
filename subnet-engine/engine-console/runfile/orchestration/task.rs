//! One job: the task element: one unit of work, given to an agent and ordered
//! by what must come first.
//!
//! A task is named by its title, which is prose, not a handle: `name: write
//! the docs` is fine. `depends-on` holds names of other tasks, comma
//! separated, and the document checks that each one exists and that the
//! dependencies do not form a cycle.

use super::field::{self, Field, FieldError};

/// How soon a task matters when it names no priority.
pub const DEFAULT_PRIORITY: &str = "normal";

/// What a task is when it names no state.
pub const DEFAULT_STATE: &str = "open";

/// The priorities a task can have, from least to most urgent.
pub const PRIORITIES: [&str; 4] = ["low", "normal", "high", "urgent"];

/// The states a task can be in.
pub const STATES: [&str; 4] = ["open", "active", "blocked", "done"];

/// The fields a task owns, in the order it writes them.
pub const FIELDS: [&str; 6] = [
    "name",
    "assignee",
    "priority",
    "state",
    "note",
    "depends-on",
];

/// One task: its title, who has it, and what must come first.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Task {
    /// The title, also the handle `depends-on` uses.
    pub name: String,
    /// The agent it is given to, if any.
    pub assignee: Option<String>,
    /// How soon it matters.
    pub priority: String,
    /// What has happened to it.
    pub state: String,
    /// One short remark.
    pub note: Option<String>,
    /// Names of tasks that must finish first, in the order written.
    pub depends_on: Vec<String>,
}

impl Task {
    /// Reads a task from the fields of a `task` block.
    pub fn read(fields: &[Field]) -> Result<Task, FieldError> {
        field::only(fields, "task", &FIELDS)?;
        let name = field::required_word(fields, "task", "name")?;
        let assignee = field::optional_literal(fields, "task", "assignee")?;
        let priority = field::one_of(fields, "task", "priority", DEFAULT_PRIORITY, &PRIORITIES)?;
        let state = field::one_of(fields, "task", "state", DEFAULT_STATE, &STATES)?;
        let note = field::optional_word(fields, "task", "note")?;
        let depends_on = field::names(fields, "task", "depends-on")?;
        Ok(Task {
            name,
            assignee,
            priority,
            state,
            note,
            depends_on,
        })
    }

    /// Writes the task back as fields, in one fixed order, so a read after a
    /// write gives the same task.
    pub fn write(&self) -> Vec<Field> {
        let mut out = vec![Field::new("name", self.name.as_str())];
        if let Some(assignee) = &self.assignee {
            out.push(Field::new("assignee", assignee.as_str()));
        }
        out.push(Field::new("priority", self.priority.as_str()));
        out.push(Field::new("state", self.state.as_str()));
        if let Some(note) = &self.note {
            out.push(Field::new("note", note.as_str()));
        }
        if !self.depends_on.is_empty() {
            out.push(Field::new("depends-on", self.depends_on.join(", ")));
        }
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
    fn a_title_is_the_whole_required_part() {
        let task = Task::read(&fields(&[("name", "write the docs")])).unwrap();
        assert_eq!(task.assignee, None);
        assert_eq!(task.priority, "normal");
        assert_eq!(task.state, "open");
        assert_eq!(task.note, None);
        assert!(task.depends_on.is_empty());
    }

    #[test]
    fn depends_on_is_a_comma_separated_list() {
        let task = Task::read(&fields(&[
            ("name", "ship"),
            ("depends-on", "build it, test it"),
        ]))
        .unwrap();
        assert_eq!(task.depends_on, ["build it", "test it"]);
    }

    #[test]
    fn a_missing_title_is_refused() {
        let error = Task::read(&fields(&[("assignee", "writer")])).unwrap_err();
        assert_eq!(error.keyword, "name");
    }

    #[test]
    fn an_unknown_priority_is_refused() {
        let error = Task::read(&fields(&[("name", "t"), ("priority", "now")])).unwrap_err();
        assert_eq!(error.keyword, "priority");
        assert!(error.message.contains("urgent"));
    }

    #[test]
    fn an_assignee_must_be_a_name() {
        let error = Task::read(&fields(&[("name", "t"), ("assignee", "two words")])).unwrap_err();
        assert_eq!(error.keyword, "assignee");
    }

    #[test]
    fn read_write_read_is_the_same_task() {
        let task = Task::read(&fields(&[
            ("name", "build the parser"),
            ("assignee", "writer"),
            ("priority", "high"),
            ("state", "blocked"),
            ("note", "waits for the registry"),
            ("depends-on", "read the plan, write the plan"),
        ]))
        .unwrap();
        let again = Task::read(&task.write()).unwrap();
        assert_eq!(again, task);
    }
}
