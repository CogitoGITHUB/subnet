//! Roll the working tree back to a named checkpoint.

use std::path::Path;
use std::process::{Command, Stdio};

/// Run git in `root` and report whether it succeeded.
fn git_ok(root: &Path, args: &[&str]) -> bool {
    Command::new("git")
        .arg("-C")
        .arg(root)
        .args(args)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|status| status.success())
        .unwrap_or(false)
}

/// Run git in `root` and return its standard output.
fn run_git(root: &Path, args: &[&str]) -> String {
    match Command::new("git").arg("-C").arg(root).args(args).output() {
        Ok(output) => String::from_utf8_lossy(&output.stdout).into_owned(),
        Err(_) => String::new(),
    }
}

/// Move `root` back to the checkpoint named `commit`.
///
/// Returns the trimmed checkpoint name on success, or a message explaining why
/// the rollback could not happen.
pub fn rollback(root: &Path, commit: &str) -> Result<String, String> {
    if commit.trim().is_empty() {
        return Err("a rollback needs the name of a checkpoint".to_string());
    }

    if !git_ok(root, &["cat-file", "-e", commit]) {
        return Err(format!("there is no checkpoint named {commit}"));
    }

    let moved = run_git(root, &["reset", "--hard", commit]);
    if moved.is_empty() {
        Err(format!("the tree could not go back to {commit}"))
    } else {
        Ok(commit.trim().to_string())
    }
}
