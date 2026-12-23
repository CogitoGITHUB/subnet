//! Backends: how one agent harness is started, written as data.
//!
//! Why: the same console runs opencode today and other harnesses later
//! (ralph-orchestrator lists a dozen, hcom spawns each in its own terminal),
//! and the difference between them is only the command that starts one and
//! whether the prompt is an argument or arrives on standard input. Keeping it
//! as a record means a new harness is a line of data, not a branch in code.
//! This is N8 of plan.run.
//! Called by: cli.rs, and the supervisor later.

use runfile::data::json::{json_object, JsonValue};

use crate::error::{Error, Result};
use crate::store::Store;

/// The record kind of one backend.
pub const BACKEND: &str = "backend";

/// Describes one harness: the command that starts it and how it takes a
/// prompt, "arg" (appended as the last argument) or "stdin".
pub fn define(store: &mut dyn Store, name: &str, command: &str, prompt: &str) -> Result<()> {
    if prompt != "arg" && prompt != "stdin" {
        return Err(Error::new(
            "orchestrator.bad-argument",
            format!("prompt is arg or stdin, not {prompt}"),
        ));
    }
    store.put(
        BACKEND,
        name,
        JsonValue::Object(json_object(vec![
            (String::from("command"), string(command)),
            (String::from("prompt"), string(prompt)),
        ])),
    )
}

/// The command of one backend, or None when it was never defined.
pub fn command<'a>(store: &'a dyn Store, name: &str) -> Option<&'a str> {
    field(store.get(BACKEND, name)?, "command")
}

/// How one backend takes its prompt: "arg" (the default) or "stdin".
pub fn prompt_mode<'a>(store: &'a dyn Store, name: &str) -> Option<&'a str> {
    match field(store.get(BACKEND, name)?, "prompt") {
        Some("stdin") => Some("stdin"),
        _ => Some("arg"),
    }
}

/// Every backend name, sorted.
pub fn names(store: &dyn Store) -> Vec<String> {
    let mut out: Vec<String> = store
        .all(BACKEND)
        .into_iter()
        .map(|(name, _)| name.to_string())
        .collect();
    out.sort();
    out
}

/// The words a supervisor would run for one turn: the command's own words,
/// then the prompt when the backend takes it as an argument. None when the
/// backend was never defined.
pub fn argv(store: &dyn Store, name: &str, prompt: &str) -> Option<Vec<String>> {
    let command = command(store, name)?;
    let mut out: Vec<String> = command.split_whitespace().map(String::from).collect();
    match field(store.get(BACKEND, name)?, "prompt")? {
        "arg" => out.push(prompt.to_string()),
        _ => {}
    }
    Some(out)
}

fn field<'a>(value: &'a JsonValue, name: &str) -> Option<&'a str> {
    value
        .as_object()
        .and_then(|o| o.get(name))
        .and_then(|v| v.as_str())
}

fn string(value: &str) -> JsonValue {
    JsonValue::String(value.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::FileStore;

    fn temp_store() -> FileStore {
        FileStore::open(crate::store::temp_root("backend")).unwrap()
    }

    #[test]
    fn a_backend_says_its_command_and_how_it_takes_a_prompt() {
        let mut store = temp_store();
        define(&mut store, "opencode", "opencode run", "arg").unwrap();
        define(&mut store, "jcode", "jcode", "stdin").unwrap();
        assert_eq!(names(&store), vec!["jcode", "opencode"]);
        assert_eq!(
            argv(&store, "opencode", "hello"),
            Some(vec![
                String::from("opencode"),
                String::from("run"),
                String::from("hello")
            ])
        );
        assert_eq!(
            argv(&store, "jcode", "hello"),
            Some(vec![String::from("jcode")])
        );
        assert_eq!(argv(&store, "missing", "hello"), None);
    }
}
