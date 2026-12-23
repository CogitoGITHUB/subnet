//! Where the AI pane registers itself, and how other panes feed it.
//!
//! zellij's pipe action delivers messages to WASM plugins, not to a terminal
//! pane, so the AI pane is fed through its stdin the way any program in a pane
//! is: `zellij action paste --pane-id <ai>` types a one-line message into it.
//! The AI pane writes its pane id to `$TMPDIR/zellij-ai/<session>.pane` on
//! startup so the sender can find it without guessing.

use anyhow::{bail, Context, Result};
use std::fs;
use std::path::PathBuf;
use std::process::Command;

fn session_name() -> String {
    std::env::var("ZELLIJ_SESSION_NAME").unwrap_or_else(|_| "default".to_string())
}

fn safe(name: &str) -> String {
    name.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect()
}

pub fn registry_dir() -> PathBuf {
    std::env::temp_dir().join("zellij-ai")
}

pub fn registry_file() -> PathBuf {
    registry_dir().join(format!("{}.pane", safe(&session_name())))
}

pub fn current_pane() -> Option<String> {
    std::env::var("ZELLIJ_PANE_ID")
        .ok()
        .filter(|pane| !pane.is_empty())
}

pub fn registered_pane() -> Option<String> {
    fs::read_to_string(registry_file())
        .ok()
        .map(|pane| pane.trim().to_string())
        .filter(|pane| !pane.is_empty())
}

pub fn register(pane: &str) -> std::io::Result<()> {
    fs::create_dir_all(registry_dir())?;
    fs::write(registry_file(), pane)
}

/// Remove the registration, but only if it still names this pane.
pub fn unregister() {
    let Some(pane) = current_pane() else {
        return;
    };
    if registered_pane().as_deref() == Some(pane.as_str()) {
        let _ = fs::remove_file(registry_file());
    }
}

fn zellij(args: &[&str]) -> Result<()> {
    let bin = std::env::var_os("ZELLIJ_BIN").unwrap_or_else(|| "zellij".into());
    let output = Command::new(&bin)
        .args(args)
        .output()
        .with_context(|| format!("failed to run {}", bin.to_string_lossy()))?;
    if !output.status.success() {
        bail!(
            "zellij {} failed: {}",
            args.join(" "),
            String::from_utf8_lossy(&output.stderr).trim()
        );
    }
    Ok(())
}

/// Send the focused pane's content to the AI pane and focus it.
pub fn run(full: bool, focus: bool) -> Result<()> {
    let source =
        current_pane().context("ZELLIJ_PANE_ID is not set: run this from a zellij pane")?;
    let ai = registered_pane().context(
        "no zellij-ai pane is running in this session (start one with `zellij run --name ai -- zellij-ai`)",
    )?;
    if source == ai {
        bail!("this is the AI pane");
    }

    fs::create_dir_all(registry_dir())?;
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    let dump = registry_dir().join(format!("pipe-{}-{}.txt", std::process::id(), stamp));
    let dump_str = dump.to_string_lossy().into_owned();

    let mut dump_args = vec![
        "action",
        "dump-screen",
        "--pane-id",
        source.as_str(),
        "--path",
        dump_str.as_str(),
    ];
    if full {
        dump_args.push("--full");
    }
    zellij(&dump_args)?;

    let message = format!("zai:file:{}", dump.display());
    zellij(&[
        "action",
        "paste",
        "--pane-id",
        ai.as_str(),
        message.as_str(),
    ])?;
    if focus {
        zellij(&["action", "focus-pane-id", ai.as_str()])?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registry_file_is_per_session() {
        let file = registry_file();
        assert!(file.starts_with(registry_dir()));
        assert_eq!(file.extension().and_then(|e| e.to_str()), Some("pane"));
    }

    #[test]
    fn unsafe_session_names_are_folded_to_one_path_component() {
        assert_eq!(safe("my/session name"), "my_session_name");
        assert_eq!(safe("work-1_2"), "work-1_2");
    }
}
