//! Harnesses: one real turn of an agent backend, started with a prompt and
//! waited on for its answer.
//!
//! Why: a backend record only says how a harness starts; this actually
//! starts it, feeds it the prompt (as the last argument or on standard
//! input), reads what it prints and keeps the turn - so the next reader can
//! see what was asked and what came back, even after the process is gone.
//! Codewhale and jcode are two harnesses behind this one interface: start a
//! turn, stream events, stop. This is N8 of plan.run.
//! Called by: cli.rs.

use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};

use runfile::data::json::{json_object, JsonNumber, JsonValue};

use crate::backend;
use crate::error::{Error, Result};
use crate::store::Store;

/// The record kind of one finished harness turn.
pub const TURN: &str = "turn";

/// What one turn asked, and what it answered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Turn {
    pub backend: String,
    pub prompt: String,
    pub exit: i32,
    pub out: String,
    pub err: String,
}

impl Turn {
    fn json(&self) -> JsonValue {
        JsonValue::Object(json_object(vec![
            (String::from("backend"), string(&self.backend)),
            (String::from("prompt"), string(&self.prompt)),
            (
                String::from("exit"),
                JsonValue::Number(JsonNumber::Integer(self.exit as i128)),
            ),
            (String::from("out"), string(&self.out)),
            (String::from("err"), string(&self.err)),
        ]))
    }

    /// Whether the harness said its turn worked.
    pub fn ok(&self) -> bool {
        self.exit == 0
    }
}

/// Runs one turn of a backend and waits for it, keeping the turn as a record.
///
/// The kill switch stops it before it starts, and a backend that cannot start
/// is an error, not an empty turn.
pub fn run(
    store: &mut dyn Store,
    root: &Path,
    name: &str,
    prompt: &str,
) -> Result<(String, Turn)> {
    if let Some(reason) = crate::kill::is_set(root) {
        return Err(Error::new(
            "orchestrator.stopped",
            format!("the kill switch is set: {reason}"),
        ));
    }
    let words = backend::argv(store, name, prompt).ok_or_else(|| {
        Error::new(
            "orchestrator.not-found",
            format!("no backend {name}; define it first"),
        )
    })?;
    let mode = backend::prompt_mode(store, name).unwrap_or("arg");
    let mut command = Command::new(&words[0]);
    command
        .args(&words[1..])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .stdin(if mode == "stdin" {
            Stdio::piped()
        } else {
            Stdio::null()
        });
    let mut child = command.spawn().map_err(|e| {
        Error::new(
            "orchestrator.harness",
            format!("cannot start {}: {e}", words.join(" ")),
        )
    })?;
    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(prompt.as_bytes());
        let _ = stdin.write_all(b"\n");
    }
    let output = child.wait_with_output().map_err(|e| {
        Error::new("orchestrator.harness", format!("cannot wait for {name}: {e}"))
    })?;
    let turn = Turn {
        backend: name.to_string(),
        prompt: prompt.to_string(),
        exit: output.status.code().unwrap_or(-1),
        out: String::from_utf8_lossy(&output.stdout).to_string(),
        err: String::from_utf8_lossy(&output.stderr).to_string(),
    };
    let key = (store.all(TURN).len() + 1).to_string();
    store.put(TURN, &key, turn.json())?;
    crate::audit::append(store, "harness", name, &format!("turn {key} exit {}", turn.exit))?;
    Ok((key, turn))
}

/// One recorded turn as JSON, or None when the key is unknown.
pub fn turn<'a>(store: &'a dyn Store, key: &str) -> Option<&'a JsonValue> {
    store.get(TURN, key)
}

/// Every recorded turn key, oldest first.
pub fn turns(store: &dyn Store) -> Vec<String> {
    let mut out: Vec<String> = store
        .all(TURN)
        .into_iter()
        .map(|(key, _)| key.to_string())
        .collect();
    out.sort_by_key(|key| key.parse::<usize>().unwrap_or(0));
    out
}

fn string(value: &str) -> JsonValue {
    JsonValue::String(value.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::FileStore;

    fn temp_root() -> std::path::PathBuf {
        let root = crate::store::temp_root("harness");
        std::fs::create_dir_all(&root).unwrap();
        root
    }

    #[test]
    fn a_turn_feeds_the_prompt_and_keeps_the_answer() {
        let root = temp_root();
        let mut store = FileStore::open(root.join("store")).unwrap();
        backend::define(&mut store, "echo", "cat", "stdin").unwrap();
        let (key, done) = run(&mut store, &root, "echo", "hello harness").unwrap();
        assert!(done.ok());
        assert_eq!(done.out.trim(), "hello harness");
        assert_eq!(turns(&store), vec![key.clone()]);
        assert!(turn(&store, &key).is_some());
        assert!(turn(&store, "missing").is_none());
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn a_backend_that_is_not_defined_is_named() {
        let root = temp_root();
        let mut store = FileStore::open(root.join("store")).unwrap();
        let error = run(&mut store, &root, "missing", "hi").unwrap_err();
        assert_eq!(error.code, "orchestrator.not-found");
        std::fs::remove_dir_all(&root).ok();
    }
}
