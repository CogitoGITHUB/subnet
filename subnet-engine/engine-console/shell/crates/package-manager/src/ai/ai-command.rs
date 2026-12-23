//! ai-command.rs -- the two `runpm ai` jobs.
//!
//! `runpm ai <github-url>` makes a repository installable: clone it, draft
//! a manifest for what it builds, apply it through the engine, prove the
//! result, and -- when it fails -- hand the log and the manifest back to
//! the AI backend for a corrected manifest, at most three attempts.
//!
//! `runpm ai diagnose` reads the last failed apply and asks the backend
//! what failed, why, and how to fix it.
//!
//! Nothing here draws: both jobs return an [`AiReport`] and the CLI
//! decides what to print.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use super::ai_apply::{apply_manifest, prove};
use super::ai_backend::{AiBackend, default_backend};
use super::ai_draft::{draft, extract_manifest, manifest_deliveries, manifest_name, package_name};
use super::ai_github::GithubTarget;
use crate::install::apply::default_state_dir;

/// How many apply attempts one `runpm ai <url>` makes.
pub const MAX_ATTEMPTS: usize = 3;

/// What one ai job found, in the shape both the text and the json
/// renderer read.
#[derive(Debug, Clone)]
pub struct AiReport {
    pub ok: bool,
    pub package: String,
    pub manifest: String,
    pub proof: Vec<String>,
    pub lines: Vec<String>,
}

impl AiReport {
    fn failure(lines: Vec<String>) -> Self {
        AiReport {
            ok: false,
            package: String::new(),
            manifest: String::new(),
            proof: Vec::new(),
            lines,
        }
    }
}

// ---------------------------------------------------------------------------
// Where things live

/// The AI work area under the state dir: clones, apply specs and the last
/// failed log.
pub fn ai_state_dir() -> PathBuf {
    default_state_dir().join("ai")
}

fn last_log_path() -> PathBuf {
    ai_state_dir().join("last-apply.log")
}

fn last_manifest_path() -> PathBuf {
    ai_state_dir().join("last-manifest.run")
}

/// The saved AI session file, under the AI work area.
fn session_file(dir: &Path) -> PathBuf {
    dir.join("session")
}

/// The session saved in `dir`, trimmed; a blank file is no session.
fn read_session(dir: &Path) -> Option<String> {
    let text = fs::read_to_string(session_file(dir)).ok()?;
    let text = text.trim();
    (!text.is_empty()).then(|| text.to_string())
}

/// The session to use: `RUNPM_AI_SESSION` wins over the saved file.
fn resolve_session(dir: &Path, from_env: Option<String>) -> Option<String> {
    from_env
        .map(|id| id.trim().to_string())
        .filter(|id| !id.is_empty())
        .or_else(|| read_session(dir))
}

/// The session configured for this run, if any.
pub fn configured_session() -> Option<String> {
    resolve_session(&ai_state_dir(), std::env::var("RUNPM_AI_SESSION").ok())
}

/// The PM source root, the same resolution `pkgs::root` does in the UI.
fn source_root() -> Option<PathBuf> {
    if let Ok(root) = std::env::var("CONSOLE_SOURCE_ROOT") {
        if !root.is_empty() {
            return Some(PathBuf::from(root));
        }
    }
    let home = std::env::var_os("HOME")?;
    let text = fs::read_to_string(PathBuf::from(home).join(".config/run/pm-root")).ok()?;
    Some(PathBuf::from(text.trim()))
}

/// The ecosystem manifests directory, under the source root.
fn manifests_dir() -> Result<PathBuf, String> {
    let root = source_root().ok_or_else(|| {
        "the PM source root is unavailable; set CONSOLE_SOURCE_ROOT or ~/.config/run/pm-root"
            .to_string()
    })?;
    for candidate in [
        root.join("runpm/manifests/subnet-ecosystem"),
        root.join("state/manifests/subnet-ecosystem"),
    ] {
        if candidate.is_dir() {
            return Ok(candidate);
        }
    }
    Err(format!(
        "no manifests directory under {} (runpm/manifests/subnet-ecosystem)",
        root.display()
    ))
}

/// Keep `base`, unless a manifest of that name already exists for another
/// origin: then try `base-2`, `base-3` and so on.
fn unique_name(dir: &Path, base: &str, origin: &str) -> String {
    let mut name = base.to_string();
    let mut counter = 1;
    loop {
        let path = dir.join(format!("{name}.run"));
        match fs::read_to_string(&path) {
            Err(_) => return name,
            Ok(text) if text.contains(origin) => return name,
            Ok(_) => {
                counter += 1;
                name = format!("{base}-{counter}");
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Install

/// `runpm ai <github-url>`.
pub fn run_install(url: &str) -> AiReport {
    let target = match GithubTarget::parse(url) {
        Ok(target) => target,
        Err(error) => return AiReport::failure(vec![error]),
    };
    let ai_dir = ai_state_dir();
    let work = ai_dir.join("work").join(target.directory_name());
    let mut lines = vec![format!(
        "cloning {} into {}",
        target.clone_url(),
        work.display()
    )];
    if let Err(error) = target.clone_into(&work) {
        lines.push(error);
        return AiReport::failure(lines);
    }
    let source = target.source_dir(&work);
    if !source.is_dir() {
        lines.push(format!(
            "the link names a subdirectory that the clone does not have: {}",
            source.display()
        ));
        return AiReport::failure(lines);
    }

    let manifests = match manifests_dir() {
        Ok(dir) => dir,
        Err(error) => {
            lines.push(error);
            return AiReport::failure(lines);
        }
    };
    let origin = source.to_string_lossy().into_owned();
    let name = unique_name(&manifests, &package_name(&target.repo), &origin);
    let mut draft = match draft(&source, &target.owner, &target.repo, url, &name) {
        Ok(draft) => draft,
        Err(error) => {
            lines.push(error);
            return AiReport::failure(lines);
        }
    };
    let manifest_path = manifests.join(format!("{name}.run"));
    let specs = ai_dir.join("apply-specs");
    let log_path = last_log_path();
    let backend = default_backend();
    let mut log = String::new();

    for attempt in 1..=MAX_ATTEMPTS {
        if let Some(parent) = manifest_path.parent() {
            if let Err(error) = fs::create_dir_all(parent) {
                lines.push(format!("cannot create {}: {error}", parent.display()));
                return AiReport::failure(lines);
            }
        }
        if let Err(error) = fs::write(&manifest_path, &draft.manifest) {
            lines.push(format!("cannot write {}: {error}", manifest_path.display()));
            return AiReport::failure(lines);
        }
        let _ = fs::write(last_manifest_path(), &draft.manifest);
        lines.push(format!(
            "attempt {attempt}/{MAX_ATTEMPTS}: applying {}",
            manifest_path.display()
        ));

        let outcome = match apply_manifest(&draft.manifest, &name, &specs, &log_path) {
            Ok(outcome) => outcome,
            Err(error) => {
                lines.push(error);
                return AiReport::failure(lines);
            }
        };
        log = outcome.log;

        let current_name = manifest_name(&draft.manifest).unwrap_or_else(|| name.clone());
        let failure = if outcome.success {
            match prove(&current_name, &manifest_deliveries(&draft.manifest)) {
                Ok(proofs) => {
                    let mut proof = Vec::new();
                    for item in &proofs {
                        proof.push(
                            format!("{} {}: {}", item.ran, item.path, item.output)
                                .trim_end()
                                .to_string(),
                        );
                    }
                    lines.push(format!("installed as {current_name}"));
                    lines.extend(proof.iter().cloned());
                    return AiReport {
                        ok: true,
                        package: current_name,
                        manifest: manifest_path.display().to_string(),
                        proof,
                        lines,
                    };
                }
                Err(error) => format!("the apply succeeded but the proof failed: {error}"),
            }
        } else {
            "the apply failed".to_string()
        };
        lines.push(failure.clone());
        log.push_str(&format!(
            "\n[runpm ai] {failure}\n[runpm ai] delivered: {:?}\n",
            manifest_deliveries(&draft.manifest)
        ));

        if attempt == MAX_ATTEMPTS {
            break;
        }
        lines.push("asking the AI backend (opencode run) for a corrected manifest".to_string());
        let answer = match backend.ask(&correction_prompt(&draft.manifest, &log)) {
            Ok(answer) => answer,
            Err(error) => {
                lines.push(format!("the AI backend failed: {error}"));
                break;
            }
        };
        match extract_manifest(&answer) {
            Some(manifest) => draft.manifest = manifest,
            None => {
                lines.push("the AI answer held no manifest".to_string());
                break;
            }
        }
    }

    lines.push("giving up: the package could not be installed".to_string());
    lines.push(format!("the manifest is at {}", manifest_path.display()));
    lines.push(format!("the last log is at {}", log_path.display()));
    report_error(&log_path, &last_manifest_path());
    AiReport {
        ok: false,
        package: name,
        manifest: manifest_path.display().to_string(),
        proof: Vec::new(),
        lines,
    }
}

// ---------------------------------------------------------------------------
// Diagnose

/// `runpm ai diagnose`.
pub fn run_diagnose() -> AiReport {
    let log_path = last_log_path();
    let log = match fs::read_to_string(&log_path) {
        Ok(log) => log,
        Err(_) => {
            return AiReport::failure(vec![format!(
                "no failed apply log at {}; run `runpm ai <github-url>` first",
                log_path.display()
            )]);
        }
    };
    let manifest = fs::read_to_string(last_manifest_path()).unwrap_or_default();
    let mut lines = vec![format!("last failed apply: {}", log_path.display())];

    lines.push("what failed:".to_string());
    let errors: Vec<&str> = log
        .lines()
        .map(str::trim)
        .filter(|line| {
            line.starts_with("error")
                || line.contains("error:")
                || line.contains("failed")
                || line.contains("cannot ")
        })
        .collect();
    if errors.is_empty() {
        for line in tail_lines(&log, 12) {
            lines.push(format!("  {line}"));
        }
    } else {
        for line in errors.iter().take(20) {
            lines.push(format!("  {line}"));
        }
    }

    lines.push(String::new());
    match default_backend().ask(&diagnose_prompt(&log, &manifest)) {
        Ok(answer) => {
            lines.push("why and the suggested fix:".to_string());
            lines.extend(answer.lines().map(|line| line.to_string()));
            AiReport {
                ok: true,
                package: manifest_name(&manifest).unwrap_or_default(),
                manifest: last_manifest_path().display().to_string(),
                proof: Vec::new(),
                lines,
            }
        }
        Err(error) => {
            lines.push(format!("the AI backend failed: {error}"));
            lines.push("the log tail:".to_string());
            for line in tail_lines(&log, 20) {
                lines.push(format!("  {line}"));
            }
            AiReport {
                ok: false,
                package: manifest_name(&manifest).unwrap_or_default(),
                manifest: last_manifest_path().display().to_string(),
                proof: Vec::new(),
                lines,
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Errors and session

/// A report with no package or proof, just text.
fn text_report(ok: bool, lines: Vec<String>) -> AiReport {
    AiReport {
        ok,
        package: String::new(),
        manifest: String::new(),
        proof: Vec::new(),
        lines,
    }
}

/// The first line of `log` that looks like an error, as (line number, text).
fn first_error_line(log: &str) -> Option<(usize, &str)> {
    log.lines().enumerate().find_map(|(index, line)| {
        let text = line.trim();
        let is_error = text.starts_with("error")
            || text.contains("error:")
            || text.contains("failed")
            || text.contains("cannot ");
        is_error.then_some((index + 1, text))
    })
}

/// The compact message handed back to the AI: what failed, where to read it
/// (file:line), the manifest, and how to retry.
fn error_message(log_path: &Path, manifest_path: &Path, log: &str) -> String {
    let (line, failure) = match first_error_line(log) {
        Some((line, failure)) => (line, failure.to_string()),
        None => (1, "the apply failed (no error line in the log)".to_string()),
    };
    format!(
        "runpm: a package build/install failed: {failure}\n\
         log: {log}:{line}\n\
         manifest: {manifest}\n\
         Read the log at that line, fix the cause, then run `runpm errors resume`.",
        log = log_path.display(),
        manifest = manifest_path.display(),
    )
}

/// Tell the configured AI session that an apply failed, without waiting:
/// when no session is set this does nothing and prints nothing.
pub fn report_error(log_path: &Path, manifest_path: &Path) {
    let Some(session) = configured_session() else {
        return;
    };
    let log = fs::read_to_string(log_path).unwrap_or_default();
    let message = error_message(log_path, manifest_path, &log);
    let _ = Command::new("opencode")
        .args(["run", "--session", session.as_str(), message.as_str()])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
}

/// `runpm errors`: the last failed apply, its first error and the session.
pub fn run_errors_last() -> AiReport {
    let log_path = last_log_path();
    let mut lines = vec![format!("last failed apply log: {}", log_path.display())];
    match fs::read_to_string(&log_path) {
        Ok(log) => match first_error_line(&log) {
            Some((line, text)) => {
                lines.push(format!("first error: {}:{line}: {text}", log_path.display()))
            }
            None => lines.push("the log holds no error line".to_string()),
        },
        Err(_) => lines.push("no failed apply log; run `runpm ai <github-url>` first".to_string()),
    }
    lines.push(match configured_session() {
        Some(session) => format!("ai session: {session}"),
        None => "ai session: none (`runpm ai session <id>` sets one)".to_string(),
    });
    text_report(true, lines)
}

/// `runpm errors resume`: re-apply the recorded manifest and report it.
pub fn run_errors_resume() -> AiReport {
    let manifest_path = last_manifest_path();
    let manifest = match fs::read_to_string(&manifest_path) {
        Ok(manifest) => manifest,
        Err(_) => {
            return AiReport::failure(vec![format!(
                "no recorded manifest at {}; run `runpm ai <github-url>` first",
                manifest_path.display()
            )])
        }
    };
    let name = manifest_name(&manifest).unwrap_or_else(|| "package".to_string());
    let specs = ai_state_dir().join("apply-specs");
    let log_path = last_log_path();
    let outcome = match apply_manifest(&manifest, &name, &specs, &log_path) {
        Ok(outcome) => outcome,
        Err(error) => return AiReport::failure(vec![error]),
    };
    let mut lines = vec![format!("re-applied {}", manifest_path.display())];
    if outcome.success {
        lines.push(format!("the apply succeeded for {name}"));
    } else {
        lines.push("the apply failed again".to_string());
        if let Some((line, text)) = first_error_line(&outcome.log) {
            lines.push(format!("first error: {}:{line}: {text}", log_path.display()));
        }
        report_error(&log_path, &manifest_path);
    }
    AiReport {
        ok: outcome.success,
        package: name,
        manifest: manifest_path.display().to_string(),
        proof: Vec::new(),
        lines,
    }
}

/// `runpm ai session [ID | --clear]`: show, set or clear the session.
pub fn run_session(id: Option<&str>) -> AiReport {
    let dir = ai_state_dir();
    let path = session_file(&dir);
    match id.map(str::trim) {
        Some("--clear") => match fs::remove_file(&path) {
            Ok(()) => text_report(true, vec![format!("cleared the ai session ({})", path.display())]),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                text_report(true, vec!["no ai session is set".to_string()])
            }
            Err(error) => AiReport::failure(vec![format!(
                "cannot remove {}: {error}",
                path.display()
            )]),
        },
        Some(id) if !id.is_empty() => {
            if let Err(error) = fs::create_dir_all(&dir)
                .and_then(|_| fs::write(&path, format!("{id}\n")))
            {
                return AiReport::failure(vec![format!(
                    "cannot write {}: {error}",
                    path.display()
                )]);
            }
            text_report(true, vec![id.to_string()])
        }
        _ => text_report(
            true,
            vec![match configured_session() {
                Some(session) => session,
                None => "no ai session is set; `runpm ai session <id>` sets one".to_string(),
            }],
        ),
    }
}

// ---------------------------------------------------------------------------
// Prompts

/// The manifest language, short enough to quote in a prompt.
const FORMAT: &str = r#"title start
kind: package
NAME
title end

summary start
One sentence.
summary end

description start
One paragraph.
description end

identity start
  version 0.1.0
  license mit
  home github.com/OWNER/REPO
identity end

origin start
  local /absolute/path/to/source
origin end

forge start
  stage start
  build
    cargo build
      --release
      --target-dir target
      --manifest-path Cargo.toml
  stage end
forge end

deliver start
  target/release/NAME
    -> bin/NAME
deliver end

proof start
  true
proof end

notes start
Anything worth knowing.
notes end"#;

fn correction_prompt(manifest: &str, log: &str) -> String {
    format!(
        "You are fixing a SubNet package manager manifest. A `.run` manifest is applied by runpm; \
its forge stages are shell commands run in the source directory and its deliver lines copy files \
into the package prefix.\n\nHere is the manifest language:\n\n{language}\n\n\
The manifest below was applied and failed. Read the log, then reply with ONLY a corrected \
manifest (no prose, no explanation). Keep the same package name. Make the forge commands and the \
deliver paths match what the repository actually builds.\n\nMANIFEST:\n{manifest}\n\nLOG:\n{log}",
        language = FORMAT,
        manifest = manifest,
        log = clip_log(log, 12_000)
    )
}

fn diagnose_prompt(log: &str, manifest: &str) -> String {
    format!(
        "A SubNet package manager apply failed. Read the log and the manifest and answer in exactly \
three short sections:\nWHAT FAILED: the command or step that broke.\nWHY: the cause, named concretely \
(a missing file, a wrong path, a compiler error).\nFIX: the change to make, concretely.\n\n\
MANIFEST:\n{manifest}\n\nLOG:\n{log}",
        manifest = manifest,
        log = clip_log(log, 12_000)
    )
}

/// The last `max` characters of a log, with a marker when it was cut.
fn clip_log(log: &str, max: usize) -> String {
    if log.len() <= max {
        return log.to_string();
    }
    let mut start = log.len() - max;
    while !log.is_char_boundary(start) {
        start += 1;
    }
    format!("[... first {} bytes cut ...]\n{}", start, &log[start..])
}

fn tail_lines(text: &str, count: usize) -> Vec<String> {
    let lines: Vec<&str> = text.lines().collect();
    let start = lines.len().saturating_sub(count);
    lines[start..].iter().map(|line| line.to_string()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("runpm-ai-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn the_session_file_round_trips_and_the_env_wins() {
        let dir = temp_dir("session");
        assert_eq!(resolve_session(&dir, None), None);

        fs::write(session_file(&dir), "  ses_saved\n").unwrap();
        assert_eq!(resolve_session(&dir, None), Some("ses_saved".to_string()));

        // A set environment variable wins; a blank one falls through.
        assert_eq!(
            resolve_session(&dir, Some("ses_env".to_string())),
            Some("ses_env".to_string())
        );
        assert_eq!(
            resolve_session(&dir, Some("  ".to_string())),
            Some("ses_saved".to_string())
        );

        fs::remove_file(session_file(&dir)).unwrap();
        assert_eq!(resolve_session(&dir, None), None);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn the_error_message_names_the_first_error_line_and_resume() {
        let log = "step one\n  boom: error: missing foo\nlater failed\n";
        let message = error_message(
            Path::new("/tmp/x/last-apply.log"),
            Path::new("/tmp/x/last-manifest.run"),
            log,
        );
        assert!(message.contains("error: missing foo"));
        assert!(message.contains("/tmp/x/last-apply.log:2"));
        assert!(message.contains("/tmp/x/last-manifest.run"));
        assert!(message.contains("runpm errors resume"));
        // The failure summary stays on one line.
        assert!(message.lines().next().unwrap().contains("missing foo"));
    }

    #[test]
    fn a_log_without_an_error_line_still_gets_a_message() {
        let message = error_message(Path::new("log"), Path::new("manifest"), "all quiet\n");
        assert!(message.contains("log:1"));
        assert!(message.contains("manifest"));
        assert!(message.contains("runpm errors resume"));
    }
}

