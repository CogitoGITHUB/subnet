//! Tab completion for the input box.
//!
//! The box runs a fresh shell per line (`shell -c line`), so there is no
//! interactive completer to borrow: the first word completes against the
//! executables on PATH, later words against the file system.

use std::collections::{BTreeSet, HashMap};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Mutex, OnceLock};

/// The word being completed: everything after the last whitespace.
pub fn token(line: &str) -> &str {
    match line.char_indices().rev().find(|(_, c)| c.is_whitespace()) {
        Some((at, c)) => &line[at + c.len_utf8()..],
        None => line,
    }
}

/// Every replacement for the token, sorted and deduplicated: command
/// names for the first word, paths after it, and paths anywhere the
/// token already looks like one.
pub fn candidates(line: &str) -> Vec<String> {
    let word = token(line);
    if word.starts_with('-') {
        let before = &line[..line.len() - word.len()];
        if let Some(cmd) = before.split_whitespace().next() {
            return flags_for(cmd)
                .into_iter()
                .filter(|f| f.starts_with(word))
                .collect();
        }
    }
    let first = word.len() == line.len();
    let path_like = word.contains('/') || word.starts_with('.') || word.starts_with('~');
    if first && !path_like {
        commands(word)
    } else {
        paths(word)
    }
}

/// The longest common prefix, by whole characters.
pub fn common_prefix(words: &[String]) -> String {
    let mut first = match words.first() {
        Some(first) => first.chars(),
        None => return String::new(),
    };
    let mut prefix = String::new();
    loop {
        let c = match first.next() {
            Some(c) => c,
            None => return prefix,
        };
        if words.iter().all(|w| w.starts_with(&format!("{prefix}{c}"))) {
            prefix.push(c);
        } else {
            return prefix;
        }
    }
}

fn shell_bin() -> PathBuf {
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            let sibling = dir.join("console");
            if sibling.is_file() {
                return sibling;
            }
        }
    }
    PathBuf::from("console")
}

/// Shell builtin names (`cd`, `ls`, ...), asked of the shell itself
/// once per process; empty when the shell cannot answer.
fn builtins() -> &'static Vec<String> {
    static BUILTINS: OnceLock<Vec<String>> = OnceLock::new();
    BUILTINS.get_or_init(|| {
        let out = Command::new(shell_bin())
            .arg("-c")
            .arg("scope commands | get name | to nuon")
            .stdin(Stdio::null())
            .output();
        let Ok(out) = out else { return Vec::new() };
        if !out.status.success() {
            return Vec::new();
        }
        let text = String::from_utf8_lossy(&out.stdout);
        text.trim()
            .trim_start_matches('[')
            .trim_end_matches(']')
            .split(',')
            .map(|part| part.trim().trim_matches('"').to_string())
            .filter(|name| !name.is_empty() && !name.contains(' '))
            .collect()
    })
}

static FLAG_CACHE: OnceLock<Mutex<HashMap<String, Vec<String>>>> = OnceLock::new();

/// `--long` and `-s` flags of a command, parsed once from its
/// `--help` output and cached for the process.
fn flags_for(cmd: &str) -> Vec<String> {
    let cache = FLAG_CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    if let Ok(guard) = cache.lock() {
        if let Some(hit) = guard.get(cmd) {
            return hit.clone();
        }
    }
    let mut found = BTreeSet::new();
    let out = Command::new(cmd)
        .arg("--help")
        .stdin(Stdio::null())
        .output();
    if let Ok(out) = out {
        let text = String::from_utf8_lossy(&out.stdout);
        for word in text.split_whitespace() {
            let word = word.trim_matches(|c: char| !c.is_ascii_alphanumeric() && c != '-');
            let flag: String = word
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric() || *c == '-')
                .collect();
            if flag.starts_with("--") && flag.len() > 2 {
                found.insert(format!("--{}", flag.trim_start_matches('-')));
            } else if flag.len() == 2
                && flag.starts_with('-')
                && flag.chars().nth(1).is_some_and(|c| c.is_ascii_alphabetic())
            {
                found.insert(flag);
            }
        }
    }
    let flags: Vec<String> = found.into_iter().collect();
    if let Ok(mut guard) = cache.lock() {
        guard.insert(cmd.to_string(), flags.clone());
    }
    flags
}

fn commands(prefix: &str) -> Vec<String> {
    let mut found: BTreeSet<String> = builtins()
        .iter()
        .filter(|name| name.starts_with(prefix))
        .cloned()
        .collect();
    let dirs = std::env::var_os("PATH").unwrap_or_default();
    for dir in std::env::split_paths(&dirs) {
        let entries = match fs::read_dir(&dir) {
            Ok(entries) => entries,
            Err(_) => continue,
        };
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            let executable = fs::metadata(entry.path()).map(|m| m.is_file()).unwrap_or(false);
            if executable && name.starts_with(prefix) {
                found.insert(name);
            }
        }
    }
    found.into_iter().collect()
}

fn paths(token: &str) -> Vec<String> {
    let (shown, prefix) = match token.rfind('/') {
        Some(at) => (&token[..=at], &token[at + 1..]),
        None => ("", token),
    };
    let base = if shown.is_empty() {
        String::from(".")
    } else if let Some(rest) = shown.strip_prefix("~/") {
        format!("{}/{}", std::env::var("HOME").unwrap_or_default(), rest)
    } else if shown == "~/" {
        std::env::var("HOME").unwrap_or_default()
    } else {
        shown.to_string()
    };
    let hidden = prefix.starts_with('.');
    let entries = match fs::read_dir(&base) {
        Ok(entries) => entries,
        Err(_) => return Vec::new(),
    };
    let mut found = BTreeSet::new();
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        if !name.starts_with(prefix) || (!hidden && name.starts_with('.')) {
            continue;
        }
        let is_dir = entry.file_type().map(|t| t.is_dir()).unwrap_or(false)
            || fs::metadata(entry.path()).map(|m| m.is_dir()).unwrap_or(false);
        let tail = if is_dir { format!("{name}/") } else { name };
        found.insert(format!("{shown}{tail}"));
    }
    found.into_iter().collect()
}

/// Whether the token names a directory, so completion should not add a
/// space after it.
pub fn is_dir(token: &str) -> bool {
    Path::new(token).is_dir()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn token_is_the_last_word() {
        assert_eq!(token("ls -l /tmp"), "/tmp");
        assert_eq!(token("cargo"), "cargo");
        assert_eq!(token("echo  "), "");
    }

    #[test]
    fn common_prefix_stops_at_a_whole_char() {
        let words = vec![String::from("src/main.rs"), String::from("src/lib.rs")];
        assert_eq!(common_prefix(&words), "src/");
    }
}
