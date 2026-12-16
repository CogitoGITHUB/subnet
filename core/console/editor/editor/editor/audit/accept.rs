//! Accepting an audit mark, and undoing the change it recorded.
//!
//! Translated from `accept.rkt`. The editor's other modules (checkpoint,
//! directories, narration, security, audit) are not translated here: what
//! this file borrows from them is reimplemented below with std only, so
//! nothing is left as a placeholder.

use std::collections::HashMap;
use std::fs;
use std::io::Write;
use std::path::{Component, Path, PathBuf};
use std::sync::LazyLock;
use std::time::{SystemTime, UNIX_EPOCH};

/// A mark, as `audit.rkt` keeps it: a Racket hash from keys to values.
///
/// The nearest Rust type is an open map. This file reads text under `path`,
/// `checkpoint`, `hash-before` and `hash-after`, and writes `accepted`.
pub type Mark = HashMap<String, String>;

/// What an undo reports: in Racket a two-element list, a message or `#f` and
/// a reason or `#f`; `Result` keeps the same two cases.
pub type Undo = Result<String, String>;

/// `kept-dir`: `(build-path (state-dir) "audit" "kept")`.
///
/// It is a top-level constant in Racket too; `LazyLock` keeps it computed
/// once, while the state directory is only known at run time.
pub static KEPT_DIR: LazyLock<PathBuf> = LazyLock::new(|| state_dir().join("audit").join("kept"));

// The editor's other modules supply these; accept.rkt requires them from
// checkpoint, directories-shared, events-shared, security and audit.

/// `state-dir`: `(build-path (xdg-dir "state" '(".local" "share")) "editor")`.
///
/// `XDG_STATE_HOME` wins when it is set and not empty; otherwise the state
/// lives under `$HOME/.local/share`, and finally under the current directory.
fn state_dir() -> PathBuf {
    let base = if let Some(dir) = std::env::var_os("XDG_STATE_HOME").filter(|dir| !dir.is_empty()) {
        PathBuf::from(dir)
    } else if let Some(home) = std::env::var_os("HOME").filter(|home| !home.is_empty()) {
        PathBuf::from(home).join(".local").join("share")
    } else {
        PathBuf::from(".")
    };
    base.join("editor")
}

/// `write-mark`: append the mark, as one JSON line, to the audit log.
fn write_mark(mark: Mark) -> Mark {
    let audit_dir = state_dir().join("audit");
    let _ = fs::create_dir_all(&audit_dir);
    let audit_log = audit_dir.join("marks.jsonl");

    let mut line = json_object(&mark);
    line.push('\n');
    if let Ok(mut log) = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&audit_log)
    {
        let _ = log.write_all(line.as_bytes());
    }
    mark
}

/// One string as JSON: quotes, backslashes and control characters escaped.
fn json_string(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 2);
    out.push('"');
    for ch in text.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            ch if (ch as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", ch as u32)),
            ch => out.push(ch),
        }
    }
    out.push('"');
    out
}

/// A mark as a JSON object. Keys are sorted so the same mark writes the same
/// line every time.
fn json_object(mark: &Mark) -> String {
    let mut keys: Vec<&String> = mark.keys().collect();
    keys.sort();
    let fields: Vec<String> = keys
        .iter()
        .map(|key| format!("{}:{}", json_string(key), json_string(&mark[*key])))
        .collect();
    format!("{{{}}}", fields.join(","))
}

/// `utc-now`: the current UTC time as `YYYY-MM-DDTHH:MM:SSZ`.
fn utc_now() -> String {
    let seconds = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_secs())
        .unwrap_or(0);
    format_utc(seconds)
}

fn format_utc(seconds: u64) -> String {
    let days = (seconds / 86_400) as i64;
    let rest = seconds % 86_400;
    let (year, month, day) = civil_from_days(days);
    let hour = rest / 3_600;
    let minute = (rest % 3_600) / 60;
    let second = rest % 60;
    format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}Z",
        year, month, day, hour, minute, second
    )
}

/// Days since the Unix epoch to a civil date (Howard Hinnant's algorithm).
fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let year = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if month <= 2 { year + 1 } else { year };
    (year, month as u32, day as u32)
}

/// Actions that only read: they never change a file. The same list lives in
/// `security.rkt`'s Rust side.
const READING_ACTIONS: &[&str] = &[
    "list", "show", "read", "open", "find", "where", "git", "journal", "help", "routes", "keys",
    "tasks", "agent", "audit", "plugin",
];

/// The changing actions that can be undone.
const REVERSIBLE_ACTIONS: &[&str] = &[
    "new",
    "new-directory",
    "rename",
    "move",
    "copy",
    "paste",
    "undo",
];

/// `state-changing?`: an action changes the tree unless it only reads.
fn state_changing(action: &str) -> bool {
    !READING_ACTIONS.contains(&action)
}

/// `reversible?`: whether the action can be taken back.
fn reversible(action: &str) -> bool {
    REVERSIBLE_ACTIONS.contains(&action)
}

/// `file-hash`: the Git object name of the file, or "" when it is gone.
fn file_hash(path: &Path) -> String {
    if !path.exists() {
        return String::new();
    }
    let root = tree_root(path);
    let path_text = path.to_string_lossy();
    run_git(&root, &["hash-object", path_text.as_ref()])
        .trim()
        .to_string()
}

/// `path-relative`: the path below its tree root, or the whole path.
fn path_relative(path: &Path) -> String {
    let root = normalize(&tree_root(path));
    let full = normalize(&absolute(path));
    let root_text = format!("{}/", root.display());
    let full_text = full.display().to_string();
    match full_text.strip_prefix(&root_text) {
        Some(relative) => relative.to_string(),
        None => full_text,
    }
}

/// `tree-root`: the top of the Git tree holding the file, or its directory.
fn tree_root(file: &Path) -> PathBuf {
    let directory = if file.is_dir() {
        file.to_path_buf()
    } else {
        file.parent().unwrap_or(Path::new(".")).to_path_buf()
    };
    let answer = run_git(&directory, &["rev-parse", "--show-toplevel"])
        .trim()
        .to_string();
    if answer.is_empty() {
        directory
    } else {
        PathBuf::from(answer)
    }
}

/// The standard output of `git args` in `root`, or "" when git fails.
fn run_git(root: &Path, args: &[&str]) -> String {
    std::process::Command::new("git")
        .arg("-C")
        .arg(root)
        .args(args)
        .output()
        .map(|output| String::from_utf8_lossy(&output.stdout).into_owned())
        .unwrap_or_default()
}

/// `path->complete-path`: the path made absolute against the current
/// directory, without resolving symlinks.
fn absolute(path: &Path) -> PathBuf {
    std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf())
}

/// `simplify-path`: the path with `.` dropped and `..` folded lexically.
fn normalize(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            other => out.push(other.as_os_str()),
        }
    }
    out
}

fn git_ok(root: &Path, args: &[&str]) -> bool {
    std::process::Command::new("git")
        .arg("-C")
        .arg(root)
        .args(args)
        .output()
        .map(|output| output.status.success())
        .unwrap_or(false)
}

/// `(hash-ref mark key "")`: the text under `key`, or the empty string.
fn mark_ref<'a>(mark: &'a Mark, key: &str) -> &'a str {
    mark.get(key).map(String::as_str).unwrap_or("")
}

/// `accept-mark`: record that the mark was accepted, now.
pub fn accept_mark(mark: &Mark) -> Mark {
    let mut accepted = mark.clone();
    accepted.insert("accepted".to_string(), utc_now());
    write_mark(accepted)
}

/// `undo-mark`: put the file a mark recorded back the way it was.
pub fn undo_mark(root: &Path, mark: &Mark) -> Undo {
    let path_text = mark_ref(mark, "path");
    let path = match std::path::absolute(path_text) {
        Ok(path) => path,
        Err(error) => return Err(format!("{path_text}: {error}")),
    };
    let checkpoint = mark_ref(mark, "checkpoint");

    if path_text.is_empty() {
        Err("a mark without a path cannot be undone".to_string())
    } else if !state_changing("undo") {
        Err("the undo is not a change of the tree, and it is refused".to_string())
    } else if !reversible("undo") {
        Err("the undo cannot be taken back, and it is refused".to_string())
    } else if !path.exists() {
        Err(format!(
            "there is nothing to undo: {} is not there",
            path.display()
        ))
    } else if file_hash(&path) != mark_ref(mark, "hash-after") {
        Err(format!(
            "the undo was refused: {} changed again since the mark, so it is not the change that was marked",
            path.display()
        ))
    } else if mark_ref(mark, "hash-before").is_empty() {
        undo_new_file(root, &path)
    } else {
        undo_known_file(root, &path, checkpoint)
    }
}

/// `undo-known-file`: put the file back at its checkpoint.
fn undo_known_file(root: &Path, path: &Path, checkpoint: &str) -> Undo {
    let relative = path_relative(path);
    if git_ok(root, &["checkout", checkpoint, "--", &relative]) {
        Ok(format!(
            "the file is back at the checkpoint: {}",
            path.display()
        ))
    } else {
        Err(format!(
            "the file could not be put back: {}",
            path.display()
        ))
    }
}

/// `undo-new-file`: the file did not exist before the mark, so take it away
/// and keep a copy.
fn undo_new_file(_root: &Path, path: &Path) -> Undo {
    if let Err(error) = fs::create_dir_all(&*KEPT_DIR) {
        return Err(format!(
            "the kept files cannot be kept: {}: {error}",
            KEPT_DIR.as_path().display()
        ));
    }
    let Some(name) = path.file_name() else {
        return Err(format!(
            "there is nothing to keep: {} has no file name",
            path.display()
        ));
    };
    let kept = KEPT_DIR.join(name);
    if let Err(error) = fs::copy(path, &kept) {
        return Err(format!(
            "the file could not be kept: {}: {error}",
            kept.display()
        ));
    }
    if let Err(error) = fs::remove_file(path) {
        return Err(format!(
            "the file could not be taken away: {}: {error}",
            path.display()
        ));
    }
    Ok(format!(
        "the file was taken away and kept: {}",
        kept.display()
    ))
}
