//! The profile picker: fzf-tui over a list of names.
//!
//! `fzf-tui` is a binary at runtime, never a crate dependency. Inside zellij
//! it opens as a floating, blocking pane so it can draw over the shell;
//! anywhere else it runs as an overlay in the terminal. Either way the chosen
//! line comes back on stdout, so the shell only has to read it.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// The picker binary, by name: it is installed beside profiles.
pub const PICKER: &str = "fzf-tui";

/// What a picker run did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Pick {
    /// The user chose this line.
    Chosen(String),
    /// The picker ran and was closed without a choice.
    Cancelled,
    /// The picker could not run, and why.
    Unavailable(String),
}

/// Whether this shell runs inside zellij, where a floating pane is possible.
pub fn in_zellij() -> bool {
    std::env::var_os("ZELLIJ").is_some()
}

/// Quote `text` for a POSIX shell.
pub fn shell_quote(text: &str) -> String {
    let safe = !text.is_empty()
        && text
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "_-./:@%+".contains(c));
    if safe {
        return text.to_string();
    }
    format!("'{}'", text.replace('\'', "'\\''"))
}

/// The `sh` script the floating pane runs: the list in, the choice out.
pub fn pane_script(list: &Path, result: &Path, prompt: &str) -> String {
    format!(
        "{} --input-prompt {} --no-preview < {} > {}",
        PICKER,
        shell_quote(prompt),
        shell_quote(&list.to_string_lossy()),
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
        "profile",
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
    .map(|arg| arg.to_string())
    .collect()
}

/// The chosen line from the picker's stdout, if it chose one.
pub fn parse_choice(stdout: &[u8]) -> Pick {
    let text = String::from_utf8_lossy(stdout);
    match text.lines().map(str::trim).find(|line| !line.is_empty()) {
        Some(line) => Pick::Chosen(line.to_string()),
        None => Pick::Cancelled,
    }
}

fn nanos() -> u128 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|spent| spent.as_nanos())
        .unwrap_or(0)
}

/// A fresh list/result pair under the temporary directory.
fn scratch_files() -> (PathBuf, PathBuf) {
    let dir = std::env::temp_dir().join("profiles-pick");
    let stamp = format!("{}-{}", std::process::id(), nanos());
    (
        dir.join(format!("{stamp}.list")),
        dir.join(format!("{stamp}.pick")),
    )
}

/// Run the picker in the terminal itself, its UI on stderr and its choice on
/// stdout.
fn overlay(list: &Path, prompt: &str) -> Pick {
    let Ok(input) = fs::File::open(list) else {
        return Pick::Unavailable(format!("cannot read {}", list.display()));
    };
    match Command::new(PICKER)
        .args(["--input-prompt", prompt, "--no-preview"])
        .stdin(Stdio::from(input))
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit())
        .output()
    {
        Ok(output) if output.status.success() => parse_choice(&output.stdout),
        Ok(_) => Pick::Cancelled,
        Err(error) => Pick::Unavailable(format!("cannot run {PICKER}: {error}")),
    }
}

/// Run the picker in a floating zellij pane and read the choice it wrote.
fn floating(list: &Path, result: &Path, prompt: &str) -> Pick {
    let script = pane_script(list, result, prompt);
    match Command::new("zellij").args(zellij_args(&script)).output() {
        Ok(output) if output.status.success() => match fs::read(result) {
            Ok(stdout) => parse_choice(&stdout),
            Err(_) => Pick::Cancelled,
        },
        Ok(_) => Pick::Cancelled,
        Err(error) => Pick::Unavailable(format!("cannot run zellij: {error}")),
    }
}

/// Let the user choose one of `items`.
pub fn choose(items: &[String], prompt: &str) -> Pick {
    if items.is_empty() {
        return Pick::Cancelled;
    }
    let (list, result) = scratch_files();
    let Some(dir) = list.parent() else {
        return Pick::Unavailable(String::from("no temporary directory"));
    };
    if let Err(error) =
        fs::create_dir_all(dir).and_then(|()| fs::write(&list, items.join("\n") + "\n"))
    {
        return Pick::Unavailable(format!("cannot write {}: {error}", list.display()));
    }
    let _ = fs::remove_file(&result);
    let picked = if in_zellij() {
        floating(&list, &result, prompt)
    } else {
        overlay(&list, prompt)
    };
    let _ = fs::remove_file(&list);
    let _ = fs::remove_file(&result);
    picked
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quoting_survives_spaces_and_quotes() {
        assert_eq!(shell_quote("plain-name"), "plain-name");
        assert_eq!(shell_quote("two words"), "'two words'");
        assert_eq!(shell_quote("it's"), "'it'\\''s'");
        assert_eq!(shell_quote(""), "''");
    }

    #[test]
    fn the_pane_script_feeds_the_list_and_writes_the_choice() {
        let script = pane_script(
            Path::new("/tmp/pick one.list"),
            Path::new("/tmp/pick.pick"),
            "profile > ",
        );
        assert!(script.starts_with("fzf-tui --input-prompt "));
        assert!(script.contains("'profile > '"));
        assert!(script.contains("--no-preview"));
        assert!(script.contains("< '/tmp/pick one.list'"));
        assert!(script.ends_with("> /tmp/pick.pick"));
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
    fn the_first_non_empty_line_is_the_choice() {
        assert_eq!(
            parse_choice(b"\nwork\nhome\n"),
            Pick::Chosen(String::from("work"))
        );
        assert_eq!(
            parse_choice(b"  home  \n"),
            Pick::Chosen(String::from("home"))
        );
        assert_eq!(parse_choice(b""), Pick::Cancelled);
        assert_eq!(parse_choice(b"\n \n"), Pick::Cancelled);
    }

    #[test]
    fn nothing_to_choose_opens_nothing() {
        assert_eq!(choose(&[], "profile > "), Pick::Cancelled);
    }
}
