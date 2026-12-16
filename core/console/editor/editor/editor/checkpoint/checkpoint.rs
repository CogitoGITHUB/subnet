//! Port of checkpoint.rkt: git-based checkpoints of the editor's working tree.
//!
//! `state-dir` and `ensure-dir` come from ../machine/directories-shared.rkt;
//! they are reimplemented here with std only.

use std::fs;
use std::io::Write;
use std::path::{Component, Path, PathBuf};
use std::process::Command;
use std::sync::OnceLock;

const GIT: &str = "/usr/bin/git";
const SHELL: &str = "/bin/sh";

// `state-dir`: `(build-path (xdg-dir "state" '(".local" "share")) "editor")`.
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

// `ensure-dir`: `make-directory*` when the directory is missing.
fn ensure_dir(dir: &Path) {
    if dir.is_dir() {
        return;
    }
    let _ = fs::create_dir_all(dir);
}

pub fn checkpoints_dir() -> &'static Path {
    static CHECKPOINTS_DIR: OnceLock<PathBuf> = OnceLock::new();
    CHECKPOINTS_DIR.get_or_init(|| state_dir().join("checkpoints"))
}

pub fn checkpoints_file() -> &'static Path {
    static CHECKPOINTS_FILE: OnceLock<PathBuf> = OnceLock::new();
    CHECKPOINTS_FILE.get_or_init(|| checkpoints_dir().join("checkpoints"))
}

fn non_empty_lines(text: &str) -> Vec<String> {
    text.split('\n')
        .filter(|line| !line.is_empty())
        .map(str::to_string)
        .collect()
}

pub fn tracked_files(root: &Path) -> Vec<String> {
    non_empty_lines(&run_git(root, &["ls-files"]))
}

pub fn untracked_files(root: &Path) -> Vec<String> {
    non_empty_lines(&run_git(
        root,
        &["ls-files", "--others", "--exclude-standard"],
    ))
}

pub fn run_git(root: &Path, arguments: &[&str]) -> String {
    let out_file = state_dir().join("git-out");
    let status_file = state_dir().join("git-status");
    ensure_dir(&state_dir());
    let quoted = arguments
        .iter()
        .map(|argument| format!("'{argument}'"))
        .collect::<Vec<_>>()
        .join(" ");
    let root_text = root.display();
    let _ = Command::new(SHELL)
        .arg("-c")
        .arg(format!(
            "{GIT} -C '{root_text}' {quoted} > '{}' 2>/dev/null; echo -n $? > '{}'",
            out_file.display(),
            status_file.display()
        ))
        .status();
    if out_file.exists() {
        fs::read_to_string(&out_file).unwrap_or_default()
    } else {
        String::new()
    }
}

pub fn git_ok(root: &Path, arguments: &[&str]) -> bool {
    run_git(root, arguments);
    let status_file = state_dir().join("git-status");
    status_file.exists()
        && fs::read_to_string(&status_file)
            .map(|status| status.trim() == "0")
            .unwrap_or(false)
}

pub fn tree_root(file: &Path) -> PathBuf {
    let base = if file.is_dir() {
        file.to_path_buf()
    } else {
        file.parent()
            .map(Path::to_path_buf)
            .unwrap_or_else(|| PathBuf::from("."))
    };
    let directory = simplify_path(&complete_path(&base));
    let answer = run_git(&directory, &["rev-parse", "--show-toplevel"])
        .trim()
        .to_string();
    if answer.is_empty() {
        directory
    } else {
        PathBuf::from(answer)
    }
}

pub fn checkpoint(root: &Path, why: &str) -> Option<String> {
    if why.trim().is_empty() {
        return None;
    }
    let files = tracked_files(root);
    let loose = untracked_files(root);
    let note = format!(
        "the checkpoint before an agent acted: {why}{}",
        if loose.is_empty() {
            String::new()
        } else {
            format!("\nnot tracked, so not in this commit: {}", loose.join(" "))
        }
    );
    for file in &files {
        run_git(root, &["add", "--", file.as_str()]);
    }
    let note_file = state_dir().join("git-note");
    let note_file_text = note_file.to_string_lossy().into_owned();
    {
        let mut out = fs::File::create(&note_file).expect("create git-note");
        write!(out, "{note}").expect("write git-note");
    }
    let made = run_git(
        root,
        &["commit", "-F", note_file_text.as_str(), "--allow-empty"],
    );
    if made.is_empty() {
        None
    } else {
        let name = run_git(root, &["rev-parse", "--short", "HEAD"])
            .trim()
            .to_string();
        remember_checkpoint(&name);
        Some(name)
    }
}

pub fn checkpoints() -> Vec<String> {
    if checkpoints_file().exists() {
        non_empty_lines(&fs::read_to_string(checkpoints_file()).unwrap_or_default())
    } else {
        Vec::new()
    }
}

pub fn remember_checkpoint(name: &str) -> String {
    ensure_dir(checkpoints_dir());
    {
        let mut out = fs::File::create(checkpoints_file()).expect("create checkpoints file");
        for other in checkpoints() {
            writeln!(out, "{other}").expect("write checkpoint");
        }
        writeln!(out, "{name}").expect("write checkpoint");
    }
    name.to_string()
}

fn complete_path(path: &Path) -> PathBuf {
    if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir()
            .expect("current directory")
            .join(path)
    }
}

fn simplify_path(path: &Path) -> PathBuf {
    let mut simplified = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                simplified.pop();
            }
            other => simplified.push(other.as_os_str()),
        }
    }
    simplified
}
