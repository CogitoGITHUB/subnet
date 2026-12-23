//! The keys menu as a floating picker.
//!
//! Inside zellij the shell opens its menu in a floating pane running the
//! `fzf-tui` binary instead of drawing the overlay in its own screen. The
//! picker's source is one line per [`MenuEntry`] - key chord, label, command -
//! and its stdout is redirected to a result file, so the TUI keeps the pane's
//! terminal (fzf-tui renders on stderr when stdout is not a tty) and the shell
//! reads the chosen line back. The command it names then runs through the same
//! path as a keymap command.
//!
//! Without zellij nothing is launched and the shell keeps its in-shell overlay.

use crate::menu::MenuEntry;
use std::path::{Path, PathBuf};

/// The picker binary: fzf-tui, built and installed on its own.
pub const PICKER: &str = "fzf-tui";

/// The field separator in a picker line: keys, label, then the command.
pub const FIELD: char = '\t';

/// What a picker run did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Pick {
    /// The user chose an entry: run this command.
    Chosen(String),
    /// The picker ran and was closed without a choice.
    Cancelled,
    /// No floating picker could run; keep the in-shell menu.
    Unavailable,
}

/// Whether the shell runs inside zellij, where a floating pane is possible.
pub fn in_zellij() -> bool {
    std::env::var_os("ZELLIJ").is_some()
}

/// One entry as the picker shows and returns it.
pub fn entry_line(entry: &MenuEntry) -> String {
    let mut line = entry.keys.clone();
    line.push(FIELD);
    line.push_str(&entry.label);
    line.push(FIELD);
    line.push_str(&entry.command);
    line
}

/// Every entry, one line each, as the picker's source.
pub fn source_text(entries: &[MenuEntry]) -> String {
    let mut out = entries
        .iter()
        .map(entry_line)
        .collect::<Vec<String>>()
        .join("\n");
    if !out.is_empty() {
        out.push('\n');
    }
    out
}

/// The entry a picker line names, if it is one.
pub fn parse_entry_line(line: &str) -> Option<MenuEntry> {
    let line = line.trim_end_matches(['\r', '\n']);
    let mut parts = line.splitn(3, FIELD);
    let keys = parts.next()?.trim().to_string();
    let label = parts.next()?.trim().to_string();
    let command = parts.next()?.trim().to_string();
    if command.is_empty() {
        return None;
    }
    Some(MenuEntry {
        keys,
        label,
        command,
    })
}

/// The command chosen in a finished picker run, from its result file.
pub fn result_command(path: &Path) -> Option<String> {
    let text = std::fs::read_to_string(path).ok()?;
    text.lines()
        .find_map(|line| parse_entry_line(line).map(|entry| entry.command))
}

/// Quote `text` for a POSIX shell.
pub fn shell_quote(text: &str) -> String {
    let safe = !text.is_empty()
        && text
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "_-./:@%+".contains(c));
    if safe {
        return String::from(text);
    }
    format!("'{}'", text.replace('\'', "'\\''"))
}

/// The script the floating pane runs: fzf-tui reads the list, its choice goes
/// to the result file.
pub fn picker_script(list: &Path, result: &Path) -> String {
    format!(
        "{} --source-command {} --no-preview > {}",
        PICKER,
        shell_quote(&format!("cat {}", shell_quote(&list.to_string_lossy()))),
        shell_quote(&result.to_string_lossy()),
    )
}

/// The zellij arguments that open the picker as a floating, blocking pane.
pub fn zellij_args(script: &str) -> Vec<String> {
    [
        "action",
        "new-pane",
        "--floating",
        "--blocking",
        "--close-on-exit",
        "--name",
        "menu",
        "--width",
        "70%",
        "--height",
        "70%",
        "--",
        "sh",
        "-c",
        script,
    ]
    .iter()
    .map(|arg| String::from(*arg))
    .collect()
}

/// A fresh list/result pair under the temporary directory.
fn scratch_files() -> (PathBuf, PathBuf) {
    let dir = std::env::temp_dir().join("console-menu");
    let stamp = format!("{}-{}", std::process::id(), nanos());
    (
        dir.join(format!("{stamp}.list")),
        dir.join(format!("{stamp}.pick")),
    )
}

fn nanos() -> u128 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|spent| spent.as_nanos())
        .unwrap_or(0)
}

/// Run the picker in a floating zellij pane and report what it chose.
pub fn pick(entries: &[MenuEntry]) -> Pick {
    if entries.is_empty() || !in_zellij() {
        return Pick::Unavailable;
    }
    let (list, result) = scratch_files();
    let Some(dir) = list.parent() else {
        return Pick::Unavailable;
    };
    let written =
        std::fs::create_dir_all(dir).and_then(|()| std::fs::write(&list, source_text(entries)));
    if written.is_err() {
        return Pick::Unavailable;
    }
    let _ = std::fs::remove_file(&result);
    let script = picker_script(&list, &result);
    let ran = std::process::Command::new("zellij")
        .args(zellij_args(&script))
        .output();
    let picked = result_command(&result);
    let _ = std::fs::remove_file(&list);
    let _ = std::fs::remove_file(&result);
    match ran {
        Ok(output) if output.status.success() => match picked {
            Some(command) => Pick::Chosen(command),
            None => Pick::Cancelled,
        },
        _ => Pick::Unavailable,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(keys: &str, label: &str, command: &str) -> MenuEntry {
        MenuEntry::new(keys, label, command)
    }

    #[test]
    fn an_entry_line_keeps_its_keys_label_and_command() {
        let line = entry_line(&entry("SPC f", "focus", "float-toggle"));
        assert_eq!(line, "SPC f\tfocus\tfloat-toggle");
    }

    #[test]
    fn a_picked_line_parses_back_to_its_command() {
        let line = entry_line(&entry("SPC m", "next model", "ai-model-cycle"));
        let parsed = parse_entry_line(&line).expect("a full line is an entry");
        assert_eq!(parsed.keys, "SPC m");
        assert_eq!(parsed.label, "next model");
        assert_eq!(parsed.command, "ai-model-cycle");
    }

    #[test]
    fn a_line_without_a_command_is_not_an_entry() {
        assert_eq!(parse_entry_line(""), None);
        assert_eq!(parse_entry_line("only one field"), None);
        assert_eq!(parse_entry_line("SPC f\tfocus\t"), None);
        assert_eq!(
            parse_entry_line("SPC f\tfocus\tfloat-toggle\n"),
            Some(entry("SPC f", "focus", "float-toggle"))
        );
    }

    #[test]
    fn the_source_is_one_line_per_entry() {
        let text = source_text(&[entry("a", "one", "cmd-a"), entry("b", "two", "cmd-b")]);
        assert_eq!(text, "a\tone\tcmd-a\nb\ttwo\tcmd-b\n");
        assert_eq!(text.lines().count(), 2);
        assert_eq!(source_text(&[]), "");
    }

    #[test]
    fn the_result_file_yields_the_chosen_command() {
        let path = std::env::temp_dir().join(format!("console-menu-test-{}", nanos()));
        std::fs::write(&path, "SPC s\tsend\tai-send\n").expect("temp file writes");
        assert_eq!(result_command(&path).as_deref(), Some("ai-send"));
        std::fs::remove_file(&path).ok();
        assert_eq!(result_command(&path), None);
    }

    #[test]
    fn the_picker_script_reads_the_list_and_writes_the_result() {
        let script = picker_script(Path::new("/tmp/menu.list"), Path::new("/tmp/menu.pick"));
        assert!(script.starts_with("fzf-tui --source-command "));
        assert!(script.contains("--no-preview"));
        assert!(script.contains("'cat /tmp/menu.list'"));
        assert!(script.ends_with("> /tmp/menu.pick"));
    }

    #[test]
    fn the_zellij_pane_is_floating_and_blocks() {
        let args = zellij_args("fzf-tui > /tmp/pick");
        assert_eq!(args[0], "action");
        assert_eq!(args[1], "new-pane");
        assert!(args.contains(&String::from("--floating")));
        assert!(args.contains(&String::from("--blocking")));
        assert!(args.contains(&String::from("--close-on-exit")));
        assert_eq!(args[args.len() - 3], "sh");
        assert_eq!(args[args.len() - 2], "-c");
        assert_eq!(args[args.len() - 1], "fzf-tui > /tmp/pick");
    }

    #[test]
    fn quoting_survives_spaces_and_quotes() {
        assert_eq!(shell_quote("plain-name"), "plain-name");
        assert_eq!(shell_quote("two words"), "'two words'");
        assert_eq!(shell_quote("it's"), "'it'\\''s'");
        assert_eq!(shell_quote(""), "''");
    }
}
