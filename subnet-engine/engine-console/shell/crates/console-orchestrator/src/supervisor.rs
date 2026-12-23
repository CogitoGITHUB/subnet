//! The supervisor: the one place an agent process starts and stops.
//!
//! Why: a session is a plan until something runs in it, and a process that
//! outlives the command that started it must be findable again - so every
//! start records its pid and every stop kills that pid, and nothing else in
//! this package spawns an agent. The records are the same store as the rest,
//! so a restart still knows what is running. This is the control half of N1
//! (spawn, kill) and N4 (sessions) of plan.run.
//! Called by: cli.rs.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{SystemTime, UNIX_EPOCH};

use runfile::data::json::{json_object, JsonNumber, JsonValue};

use crate::backend;
use crate::error::{Error, Result};
use crate::session;
use crate::store::Store;

/// The record kind of one supervised process.
pub const PROCESS: &str = "process";

/// One process as the store keeps it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Process {
    pub handle: String,
    pub pid: u32,
    pub session: String,
    pub backend: String,
    pub command: String,
    pub status: String,
    pub started: u64,
}

impl Process {
    fn json(&self) -> JsonValue {
        JsonValue::Object(json_object(vec![
            (String::from("handle"), string(&self.handle)),
            (String::from("pid"), number(self.pid as u64)),
            (String::from("session"), string(&self.session)),
            (String::from("backend"), string(&self.backend)),
            (String::from("command"), string(&self.command)),
            (String::from("status"), string(&self.status)),
            (String::from("started"), number(self.started)),
        ]))
    }

    fn read(value: &JsonValue) -> Option<Process> {
        Some(Process {
            handle: field(value, "handle")?.to_string(),
            pid: count(value, "pid")? as u32,
            session: field(value, "session")?.to_string(),
            backend: field(value, "backend")?.to_string(),
            command: field(value, "command")?.to_string(),
            status: field(value, "status")?.to_string(),
            started: count(value, "started").unwrap_or(0),
        })
    }
}

/// Starts one agent in a session and gives back its pid.
///
/// The backend decides the command and whether the prompt is the last
/// argument or arrives on standard input. Output goes to two log files in the
/// state root, so nothing is lost while nobody reads it.
pub fn spawn(
    store: &mut dyn Store,
    root: &Path,
    handle: &str,
    session: &str,
    backend: &str,
    prompt: &str,
) -> Result<u32> {
    if let Some(reason) = crate::kill::is_set(root) {
        return Err(Error::new(
            "orchestrator.stopped",
            format!("the kill switch is set: {reason}"),
        ));
    }
    let words = backend::argv(store, backend, prompt).ok_or_else(|| {
        Error::new(
            "orchestrator.not-found",
            format!("no backend {backend}; define it first"),
        )
    })?;
    let mode = backend::prompt_mode(store, backend).unwrap_or("arg");
    let folder = session::folder(store, session).unwrap_or(".");
    let (out, err) = log_paths(root, handle);
    if let Some(parent) = out.parent() {
        std::fs::create_dir_all(parent).map_err(|e| {
            Error::new(
                "orchestrator.supervisor",
                format!("cannot make {}: {e}", parent.display()),
            )
        })?;
    }
    let append = |path: &Path| {
        std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)
    };
    let stdout = append(&out).map_err(|e| {
        Error::new("orchestrator.supervisor", format!("cannot open {}: {e}", out.display()))
    })?;
    let stderr = append(&err).map_err(|e| {
        Error::new("orchestrator.supervisor", format!("cannot open {}: {e}", err.display()))
    })?;
    let mut command = Command::new(&words[0]);
    command
        .args(&words[1..])
        .current_dir(folder)
        .stdout(Stdio::from(stdout))
        .stderr(Stdio::from(stderr))
        .stdin(if mode == "stdin" {
            Stdio::piped()
        } else {
            Stdio::null()
        });
    let mut child = command.spawn().map_err(|e| {
        Error::new(
            "orchestrator.supervisor",
            format!("cannot start {}: {e}", words.join(" ")),
        )
    })?;
    if let Some(mut stdin) = child.stdin.take() {
        use std::io::Write;
        let _ = stdin.write_all(prompt.as_bytes());
        let _ = stdin.write_all(b"\n");
    }
    let process = Process {
        handle: handle.to_string(),
        pid: child.id(),
        session: session.to_string(),
        backend: backend.to_string(),
        command: words.join(" "),
        status: String::from("running"),
        started: now(),
    };
    store.put(PROCESS, handle, process.json())?;
    crate::audit::append(store, "spawn", handle, &process.command)?;
    Ok(process.pid)
}

/// Stops one agent: asks its pid to end, then insists. A pid that is already
/// gone is not an error, so stopping twice is harmless.
pub fn stop(store: &mut dyn Store, handle: &str) -> Result<()> {
    let mut process = find(store, handle)?;
    if alive(process.pid) {
        signal(process.pid, "-TERM");
        for _ in 0..50 {
            if !alive(process.pid) {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        if alive(process.pid) {
            signal(process.pid, "-KILL");
        }
    }
    process.status = String::from("stopped");
    store.put(PROCESS, handle, process.json())?;
    crate::audit::append(store, "stop", handle, &process.command)?;
    Ok(())
}

/// Every process, by handle, with whether it is still alive right now.
pub fn statuses(store: &dyn Store) -> Vec<(Process, bool)> {
    let mut out: Vec<(Process, bool)> = store
        .all(PROCESS)
        .into_iter()
        .filter_map(|(_, value)| Process::read(value))
        .map(|process| {
            let alive = process.status == "running" && alive(process.pid);
            (process, alive)
        })
        .collect();
    out.sort_by(|(a, _), (b, _)| a.handle.cmp(&b.handle));
    out
}

/// Turns "running" records whose pid is gone into "exited", and says which
/// ones changed. A process killed outside the orchestrator is found here.
pub fn reap(store: &mut dyn Store) -> Result<Vec<String>> {
    let mut changed = Vec::new();
    for (mut process, alive) in statuses(store) {
        if process.status == "running" && !alive {
            process.status = String::from("exited");
            store.put(PROCESS, &process.handle, process.json())?;
            changed.push(process.handle);
        }
    }
    Ok(changed)
}

/// One process by handle.
pub fn find(store: &dyn Store, handle: &str) -> Result<Process> {
    store
        .get(PROCESS, handle)
        .and_then(Process::read)
        .ok_or_else(|| {
            Error::new(
                "orchestrator.not-found",
                format!("no process {handle}; spawn it first"),
            )
        })
}

/// Where one process's output goes: standard output and standard error.
pub fn log_paths(root: &Path, handle: &str) -> (PathBuf, PathBuf) {
    let dir = root.join("logs");
    (dir.join(format!("{handle}.out")), dir.join(format!("{handle}.err")))
}

/// Whether a pid is still a live process.
///
/// A process that has exited but not been waited on is a zombie: `kill -0`
/// still finds it, but it is not running anything, so /proc says its state
/// and a zombie counts as gone.
pub fn alive(pid: u32) -> bool {
    let found = Command::new("kill")
        .arg("-0")
        .arg(pid.to_string())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|status| status.success())
        .unwrap_or(false);
    if !found {
        return false;
    }
    match std::fs::read_to_string(format!("/proc/{pid}/stat")) {
        Ok(stat) => stat
            .rsplit_once(')')
            .and_then(|(_, rest)| rest.trim_start().chars().next())
            .map(|state| state != 'Z')
            .unwrap_or(true),
        Err(_) => true,
    }
}

fn signal(pid: u32, signal: &str) {
    let _ = Command::new("kill")
        .arg(signal)
        .arg(pid.to_string())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|since| since.as_secs())
        .unwrap_or(0)
}

fn field<'a>(value: &'a JsonValue, name: &str) -> Option<&'a str> {
    value
        .as_object()
        .and_then(|o| o.get(name))
        .and_then(|v| v.as_str())
}

fn count(value: &JsonValue, name: &str) -> Option<u64> {
    match value.as_object()?.get(name)? {
        JsonValue::Number(JsonNumber::Integer(n)) if *n >= 0 => Some(*n as u64),
        _ => None,
    }
}

fn string(value: &str) -> JsonValue {
    JsonValue::String(value.to_string())
}

fn number(value: u64) -> JsonValue {
    JsonValue::Number(JsonNumber::Integer(value as i128))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::FileStore;

    fn temp_root() -> PathBuf {
        let root = crate::store::temp_root("supervisor");
        std::fs::create_dir_all(&root).unwrap();
        root
    }

    #[test]
    fn a_spawned_process_is_alive_until_it_is_stopped() {
        let root = temp_root();
        let mut store = FileStore::open(root.join("store")).unwrap();
        backend::define(&mut store, "sleeper", "sleep 30", "stdin").unwrap();
        let pid = spawn(&mut store, &root, "w1", "main", "sleeper", "wait").unwrap();
        assert!(alive(pid));
        assert_eq!(find(&store, "w1").unwrap().status, "running");
        stop(&mut store, "w1").unwrap();
        assert!(!alive(pid));
        assert_eq!(find(&store, "w1").unwrap().status, "stopped");
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn the_kill_switch_refuses_to_start_anything() {
        let root = temp_root();
        let mut store = FileStore::open(root.join("store")).unwrap();
        backend::define(&mut store, "sleeper", "sleep 30", "stdin").unwrap();
        crate::kill::set(&root, "stopping").unwrap();
        let error = spawn(&mut store, &root, "w1", "main", "sleeper", "wait").unwrap_err();
        assert_eq!(error.code, "orchestrator.stopped");
        crate::kill::clear(&root).unwrap();
        std::fs::remove_dir_all(&root).ok();
    }
}
