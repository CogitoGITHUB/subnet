//! Accepting an audit mark, and undoing the change it recorded.
//!
//! Translated from `accept.rkt`. The editor's other modules (checkpoint,
//! directories, narration, security, audit) are not translated here: what
//! this file borrows from them is declared below as placeholders, so nothing
//! is reimplemented or invented.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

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
pub static KEPT_DIR: LazyLock<PathBuf> =
    LazyLock::new(|| state_dir().join("audit").join("kept"));

// The editor's other modules supply these; accept.rkt requires them from
// checkpoint, directories-shared, events-shared, security and audit.

fn state_dir() -> PathBuf {
    todo!("state-dir")
}

fn write_mark(mark: Mark) -> Mark {
    todo!("write-mark")
}

fn utc_now() -> String {
    todo!("utc-now")
}

fn state_changing(_action: &str) -> bool {
    todo!("state-changing?")
}

fn reversible(_action: &str) -> bool {
    todo!("reversible?")
}

fn file_hash(_path: &Path) -> String {
    todo!("file-hash")
}

fn path_relative(_path: &Path) -> String {
    todo!("path-relative")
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
        Err(format!("the file could not be put back: {}", path.display()))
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
    Ok(format!("the file was taken away and kept: {}", kept.display()))
}
