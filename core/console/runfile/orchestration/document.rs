//! One job: the orchestration elements of one file, read together and checked
//! against each other.
//!
//! Reading one element only checks that element. This module is where a file
//! becomes a plan: names must be unique, every `depends-on` must name a task,
//! and the dependencies must not form a cycle.

use super::agent::Agent;
use super::field::{Field, FieldError};
use super::session::Session;
use super::state::State;
use super::task::Task;

/// The block names this module reads.
pub const BLOCKS: [&str; 4] = ["agent", "task", "session", "state"];

/// One block of an orchestration file: its registered name and its fields.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Element {
    pub block: String,
    pub fields: Vec<Field>,
}

impl Element {
    /// Builds one element from its block name and the fields the parser found.
    pub fn new(block: impl Into<String>, fields: Vec<Field>) -> Self {
        Self {
            block: block.into(),
            fields,
        }
    }
}

/// Every orchestration element of one file, by kind.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Document {
    pub agents: Vec<Agent>,
    pub tasks: Vec<Task>,
    pub sessions: Vec<Session>,
    pub states: Vec<State>,
}

impl Document {
    /// Reads the elements of one file and checks them against each other.
    pub fn read(elements: &[Element]) -> Result<Document, FieldError> {
        let mut document = Document::default();
        for element in elements {
            match element.block.as_str() {
                "agent" => document.agents.push(Agent::read(&element.fields)?),
                "task" => document.tasks.push(Task::read(&element.fields)?),
                "session" => document.sessions.push(Session::read(&element.fields)?),
                "state" => document.states.push(State::read(&element.fields)?),
                other => {
                    return Err(FieldError::new(
                        "document",
                        "block",
                        format!(
                            "{other:?} is not an orchestration element; use one of ({})",
                            BLOCKS.join(" ")
                        ),
                    ))
                }
            }
        }
        document.check()?;
        Ok(document)
    }

    /// Writes the document back as elements, one kind after another, in the
    /// order each kind was read.
    pub fn write(&self) -> Vec<Element> {
        let mut out = Vec::new();
        for session in &self.sessions {
            out.push(Element::new("session", session.write()));
        }
        for agent in &self.agents {
            out.push(Element::new("agent", agent.write()));
        }
        for task in &self.tasks {
            out.push(Element::new("task", task.write()));
        }
        for state in &self.states {
            out.push(Element::new("state", state.write()));
        }
        out
    }

    /// The checks that need more than one element: unique handles, known
    /// dependencies, and no dependency cycle.
    fn check(&self) -> Result<(), FieldError> {
        let agents: Vec<String> = self.agents.iter().map(|agent| agent.name.clone()).collect();
        if let Some(name) = duplicate(&agents) {
            return Err(FieldError::new(
                "agent",
                "name",
                format!("{name:?} is declared twice; a name is the handle other elements use"),
            ));
        }
        let sessions: Vec<String> = self
            .sessions
            .iter()
            .map(|session| session.name.clone())
            .collect();
        if let Some(name) = duplicate(&sessions) {
            return Err(FieldError::new(
                "session",
                "name",
                format!("{name:?} is declared twice; a name is the handle agents use"),
            ));
        }
        let tasks: Vec<String> = self.tasks.iter().map(|task| task.name.clone()).collect();
        if let Some(name) = duplicate(&tasks) {
            return Err(FieldError::new(
                "task",
                "name",
                format!("{name:?} is declared twice; depends-on matches a task by its name"),
            ));
        }
        for task in &self.tasks {
            for dependency in &task.depends_on {
                if !self.tasks.iter().any(|other| &other.name == dependency) {
                    return Err(FieldError::new(
                        "task",
                        "depends-on",
                        format!("names {dependency:?}, but no task has that name"),
                    ));
                }
                if reaches(&self.tasks, dependency, &task.name) {
                    return Err(FieldError::new(
                        "task",
                        "depends-on",
                        format!(
                            "{dependency:?} leads back to {:?}; dependencies form a cycle",
                            task.name
                        ),
                    ));
                }
            }
        }
        Ok(())
    }
}

/// The first name written twice, if any.
fn duplicate(names: &[String]) -> Option<String> {
    for (index, name) in names.iter().enumerate() {
        if names[..index].contains(name) {
            return Some(name.clone());
        }
    }
    None
}

/// Whether following `depends-on` from `from` reaches `to`.
fn reaches(tasks: &[Task], from: &str, to: &str) -> bool {
    let mut stack = vec![from.to_string()];
    let mut seen: Vec<String> = Vec::new();
    while let Some(name) = stack.pop() {
        if seen.contains(&name) {
            continue;
        }
        if name == to {
            return true;
        }
        seen.push(name.clone());
        if let Some(task) = tasks.iter().find(|task| task.name == name) {
            for dependency in &task.depends_on {
                stack.push(dependency.clone());
            }
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    fn element(block: &str, pairs: &[(&str, &str)]) -> Element {
        Element::new(
            block,
            pairs
                .iter()
                .map(|(keyword, value)| Field::new(*keyword, *value))
                .collect(),
        )
    }

    fn one_file() -> Vec<Element> {
        vec![
            element("session", &[("name", "work"), ("layout", "columns")]),
            element(
                "agent",
                &[
                    ("name", "writer"),
                    ("session", "work"),
                    ("kind", "opencode"),
                ],
            ),
            element(
                "task",
                &[
                    ("name", "build it"),
                    ("assignee", "writer"),
                    ("priority", "high"),
                ],
            ),
            element("state", &[("of", "writer"), ("state", "running")]),
        ]
    }

    #[test]
    fn one_file_reads_every_kind() {
        let document = Document::read(&one_file()).unwrap();
        assert_eq!(document.sessions.len(), 1);
        assert_eq!(document.agents.len(), 1);
        assert_eq!(document.tasks.len(), 1);
        assert_eq!(document.states.len(), 1);
        assert_eq!(document.agents[0].session, "work");
        assert_eq!(document.tasks[0].assignee.as_deref(), Some("writer"));
    }

    #[test]
    fn a_name_declared_twice_is_refused() {
        let elements = vec![
            element("agent", &[("name", "writer")]),
            element("agent", &[("name", "writer")]),
        ];
        let error = Document::read(&elements).unwrap_err();
        assert_eq!(error.keyword, "name");
        assert!(error.message.contains("twice"));
    }

    #[test]
    fn an_unknown_dependency_is_refused() {
        let elements = vec![element(
            "task",
            &[("name", "ship"), ("depends-on", "build")],
        )];
        let error = Document::read(&elements).unwrap_err();
        assert_eq!(error.keyword, "depends-on");
        assert!(error.message.contains("no task has that name"));
    }

    #[test]
    fn a_dependency_cycle_is_refused() {
        let elements = vec![
            element("task", &[("name", "a"), ("depends-on", "b")]),
            element("task", &[("name", "b"), ("depends-on", "a")]),
        ];
        let error = Document::read(&elements).unwrap_err();
        assert!(error.message.contains("cycle"));
    }

    #[test]
    fn a_task_depending_on_itself_is_refused() {
        let elements = vec![element("task", &[("name", "a"), ("depends-on", "a")])];
        let error = Document::read(&elements).unwrap_err();
        assert!(error.message.contains("cycle"));
    }

    #[test]
    fn a_block_that_is_not_an_element_is_refused() {
        let error = Document::read(&[element("paragraph", &[])]).unwrap_err();
        assert_eq!(error.keyword, "block");
        assert!(error.message.contains("agent"));
    }

    #[test]
    fn read_write_read_is_the_same_document() {
        let document = Document::read(&one_file()).unwrap();
        let again = Document::read(&document.write()).unwrap();
        assert_eq!(again, document);
    }
}
