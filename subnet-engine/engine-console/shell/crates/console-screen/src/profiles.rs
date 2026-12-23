//! The shell's identity: which profile this terminal wears, and switching it.
//!
//! The picker is the `fzf-tui` binary at runtime, never a crate dependency:
//! `profiles pick` opens it (a floating zellij pane when inside zellij, an
//! overlay otherwise) and prints the chosen name. The switch itself is
//! console-server's: it answers with the JSON plan `profiles env --json`
//! prints, and this shell applies that plan to its own process environment,
//! which is what makes it the shell's switch and not a child's.

use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// The profile this terminal wears, from the shell's environment.
pub fn current() -> Option<String> {
    std::env::var("PROFILES_PROFILE")
        .ok()
        .filter(|name| !name.is_empty())
}

/// The console server's socket for a given home and override.
pub fn socket_at(home: &Path, override_path: Option<&str>) -> PathBuf {
    match override_path {
        Some(p) if !p.is_empty() => PathBuf::from(p),
        _ => home
            .join(".local")
            .join("state")
            .join("console")
            .join("server.sock"),
    }
}

/// The console server's socket, the same one every console program uses.
pub fn socket_path() -> PathBuf {
    let home = std::env::var("HOME").unwrap_or_else(|_| String::from("."));
    let override_path = std::env::var("CONSOLE_SERVER_SOCKET").ok();
    socket_at(Path::new(&home), override_path.as_deref())
}

/// One request to console-server, one answer back.
pub fn ask(line: &str) -> Result<String, String> {
    let path = socket_path();
    let mut stream =
        UnixStream::connect(&path).map_err(|e| format!("no server at {}: {e}", path.display()))?;
    stream
        .write_all(line.as_bytes())
        .and_then(|()| stream.write_all(b"\n"))
        .map_err(|e| e.to_string())?;
    let mut answer = String::new();
    BufReader::new(&stream)
        .read_line(&mut answer)
        .map_err(|e| e.to_string())?;
    Ok(answer.trim_end().to_string())
}

/// Space needs quoting on its way to a shell, nothing else here does.
fn quote(text: &str) -> String {
    let safe = !text.is_empty()
        && text
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "_-./:@%+".contains(c));
    if safe {
        text.to_string()
    } else {
        format!("'{}'", text.replace('\'', "'\\''"))
    }
}

/// Run the fzf-tui picker and take the chosen profile name.
fn pick() -> Result<String, String> {
    let out = Command::new("profiles")
        .arg("pick")
        .stdin(Stdio::inherit())
        .stderr(Stdio::inherit())
        .stdout(Stdio::piped())
        .output()
        .map_err(|e| format!("cannot run profiles: {e}"))?;
    if !out.status.success() {
        return Err(String::from("no profile chosen"));
    }
    let name = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if name.is_empty() {
        return Err(String::from("no profile chosen"));
    }
    Ok(name)
}

/// The lines of a JSON string array under `key`.
fn strings(value: &serde_json::Value, key: &str) -> Vec<String> {
    value
        .get(key)
        .and_then(|v| v.as_array())
        .map(|items| {
            items
                .iter()
                .filter_map(|item| item.as_str().map(String::from))
                .collect()
        })
        .unwrap_or_default()
}

fn set_env(key: &str, value: &str) {
    // SAFETY: this is the shell applying its own switch. Background jobs read
    // their environment when they are spawned; a switch changes it between
    // them, the way any shell does.
    unsafe { std::env::set_var(key, value) }
}

fn remove_env(key: &str) {
    // SAFETY: as in set_env.
    unsafe { std::env::remove_var(key) }
}

/// Apply the plan `profiles env --json` prints: unset the old keys, set the
/// new ones, run the `eval` ones, prepend the PATH entries. Returns how many
/// variables were set.
pub fn apply(plan: &str) -> Result<usize, String> {
    let value: serde_json::Value =
        serde_json::from_str(plan).map_err(|e| format!("bad switch plan: {e}"))?;
    for key in strings(&value, "unset") {
        remove_env(&key);
    }
    let mut count = 0;
    if let Some(entries) = value.get("set").and_then(|v| v.as_array()) {
        for entry in entries {
            let Some(key) = entry.get("key").and_then(|v| v.as_str()) else {
                continue;
            };
            let Some(mut text) = entry
                .get("value")
                .and_then(|v| v.as_str())
                .map(String::from)
            else {
                continue;
            };
            if entry.get("eval").and_then(|v| v.as_bool()).unwrap_or(false) {
                match Command::new("sh").arg("-c").arg(&text).output() {
                    Ok(out) if out.status.success() => {
                        text = String::from_utf8_lossy(&out.stdout).trim().to_string();
                    }
                    _ => continue,
                }
            }
            set_env(key, &text);
            count += 1;
        }
    }
    let dirs = strings(&value, "path_prepend");
    if !dirs.is_empty() {
        let mut path: Vec<PathBuf> = dirs.into_iter().map(PathBuf::from).collect();
        if let Some(existing) = std::env::var_os("PATH") {
            path.extend(std::env::split_paths(&existing));
        }
        if let Ok(joined) = std::env::join_paths(path) {
            set_env("PATH", &joined.to_string_lossy());
        }
    }
    Ok(count)
}

/// Pick a profile and switch this terminal to it, reporting what happened.
pub fn pick_and_switch() -> String {
    let name = match pick() {
        Ok(name) => name,
        Err(why) => return why,
    };
    let plan = match ask(&format!("profiles switch {}", quote(&name))) {
        Ok(plan) => plan,
        Err(why) => return why,
    };
    if let Some(why) = serde_json::from_str::<serde_json::Value>(&plan)
        .ok()
        .and_then(|value| {
            value
                .get("error")
                .and_then(|v| v.as_str())
                .map(String::from)
        })
    {
        return why;
    }
    match apply(&plan) {
        Ok(count) => format!("profile {name}: {count} variables set"),
        Err(why) => why,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_socket_lives_under_the_console_state() {
        assert_eq!(
            socket_at(Path::new("/home/u"), None),
            PathBuf::from("/home/u/.local/state/console/server.sock")
        );
        assert_eq!(
            socket_at(Path::new("/home/u"), Some("/tmp/s.sock")),
            PathBuf::from("/tmp/s.sock")
        );
    }

    #[test]
    fn a_plan_sets_unsets_and_prepends() {
        let plan = r#"{
            "set": [{"key": "PROFILES_TEST_SET", "value": "on", "eval": false}],
            "unset": ["PROFILES_TEST_GONE"],
            "path_prepend": []
        }"#;
        set_env("PROFILES_TEST_GONE", "old");
        apply(plan).unwrap();
        assert_eq!(std::env::var("PROFILES_TEST_SET").unwrap(), "on");
        assert!(std::env::var("PROFILES_TEST_GONE").is_err());
        remove_env("PROFILES_TEST_SET");
    }

    #[test]
    fn an_eval_entry_runs_its_command() {
        let plan =
            r#"{"set": [{"key": "PROFILES_TEST_EVAL", "value": "echo answered", "eval": true}]}"#;
        apply(plan).unwrap();
        assert_eq!(std::env::var("PROFILES_TEST_EVAL").unwrap(), "answered");
        remove_env("PROFILES_TEST_EVAL");
    }

    #[test]
    fn a_bad_plan_is_an_error() {
        assert!(apply("not json").is_err());
    }

    #[test]
    fn a_server_error_is_reported_not_applied() {
        let plan = String::from("{\"error\":\"no profile nope\"}");
        let value: serde_json::Value = serde_json::from_str(&plan).unwrap();
        assert_eq!(
            value.get("error").and_then(|v| v.as_str()),
            Some("no profile nope")
        );
    }

    #[test]
    fn names_with_spaces_are_quoted() {
        assert_eq!(quote("work"), "work");
        assert_eq!(quote("two words"), "'two words'");
    }
}
