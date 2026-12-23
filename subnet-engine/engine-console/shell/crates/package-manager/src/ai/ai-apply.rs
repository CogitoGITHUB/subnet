//! ai-apply.rs -- apply a drafted manifest through the PM engine and
//! prove the result.
//!
//! Applying is the same path `__apply` uses: the manifest goes in a
//! one-file specs directory and the engine's `apply ... --confirm` runs in
//! a child process, so its whole log is captured instead of scrolling
//! past. The log is kept on disk for `runpm ai diagnose`.
//!
//! After a successful apply the delivered binaries must exist under the
//! package prefix and actually run; a build that installs nothing is not a
//! success.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use super::ai_draft::Deliver;
use crate::machine::directories::{Scope, roots_data, scope_roots};

// ---------------------------------------------------------------------------
// Applying

/// One apply's result: whether it succeeded and the captured log.
#[derive(Debug, Clone)]
pub struct ApplyOutcome {
    pub success: bool,
    pub log: String,
}

/// Write `manifest` as the only spec in `specs_dir`, apply it in a child
/// process, save the log to `log_path` and return the outcome.
pub fn apply_manifest(
    manifest: &str,
    name: &str,
    specs_dir: &Path,
    log_path: &Path,
) -> Result<ApplyOutcome, String> {
    if specs_dir.exists() {
        fs::remove_dir_all(specs_dir)
            .map_err(|error| format!("cannot clear {}: {error}", specs_dir.display()))?;
    }
    fs::create_dir_all(specs_dir)
        .map_err(|error| format!("cannot create {}: {error}", specs_dir.display()))?;
    let manifest_path = specs_dir.join(format!("{name}.run"));
    fs::write(&manifest_path, manifest)
        .map_err(|error| format!("cannot write {}: {error}", manifest_path.display()))?;

    let exe = std::env::current_exe()
        .map_err(|error| format!("cannot locate the runpm executable: {error}"))?;
    let mut command = Command::new(exe);
    let specs_text = specs_dir.to_string_lossy().into_owned();
    command.args(["apply", specs_text.as_str(), "--confirm"]);
    // The build pins CARGO_TARGET_DIR itself (build-env), inside the work
    // dir: nothing is handed in from here.
    command.stdin(Stdio::null());
    let output = command
        .output()
        .map_err(|error| format!("cannot run the package manager: {error}"))?;

    let mut log = String::from_utf8_lossy(&output.stdout).into_owned();
    log.push_str(&String::from_utf8_lossy(&output.stderr));
    if let Some(parent) = log_path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let _ = fs::write(log_path, &log);
    Ok(ApplyOutcome {
        success: output.status.success(),
        log,
    })
}

// ---------------------------------------------------------------------------
// Proving

/// One delivered thing, checked: the path under the prefix and what running
/// it printed.
#[derive(Debug, Clone)]
pub struct Proof {
    pub path: String,
    pub ran: String,
    pub output: String,
}

/// The package prefix's current generation.
pub fn prefix_current(name: &str) -> PathBuf {
    roots_data(scope_roots(Scope::User))
        .join("state")
        .join("prefix")
        .join(name)
        .join("current")
}

/// Check every delivery under the prefix: files must exist and run
/// (`--version`, else `--help`, with a hard timeout); trees must exist.
pub fn prove(name: &str, delivered: &[Deliver]) -> Result<Vec<Proof>, String> {
    let current = prefix_current(name);
    if !current.exists() {
        return Err(format!(
            "the package prefix has no current generation: {}",
            current.display()
        ));
    }
    let mut proofs = Vec::new();
    for item in delivered {
        let path = current.join(item.to.as_str());
        if item.tree {
            if !path.exists() {
                return Err(format!("delivered tree is missing: {}", path.display()));
            }
            proofs.push(Proof {
                path: path.display().to_string(),
                ran: "exists".to_string(),
                output: String::new(),
            });
            continue;
        }
        if !path.is_file() {
            return Err(format!("delivered binary is missing: {}", path.display()));
        }
        let (ran, output) = run_bounded(&path)?;
        proofs.push(Proof {
            path: path.display().to_string(),
            ran,
            output,
        });
    }
    Ok(proofs)
}

/// Run a binary with `--version`, falling back to `--help`, under a hard
/// timeout so a program that waits for input cannot hang the PM.
fn run_bounded(path: &Path) -> Result<(String, String), String> {
    for arg in ["--version", "--help"] {
        let output = Command::new("timeout")
            .arg("15")
            .arg(path)
            .arg(arg)
            .stdin(Stdio::null())
            .output()
            .map_err(|error| format!("cannot run {}: {error}", path.display()))?;
        let mut text = String::from_utf8_lossy(&output.stdout).into_owned();
        text.push_str(&String::from_utf8_lossy(&output.stderr));
        let text = text.trim();
        let first = text.lines().next().unwrap_or("").trim().to_string();
        // 124 is the timeout exit code; anything with output is a run.
        if output.status.code() != Some(124) && !first.is_empty() {
            return Ok((arg.to_string(), first));
        }
    }
    Err(format!(
        "{} ran but printed nothing for --version or --help",
        path.display()
    ))
}
