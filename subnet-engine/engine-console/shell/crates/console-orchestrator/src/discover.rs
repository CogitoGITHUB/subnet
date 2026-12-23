//! Finding the tools: what this machine already has, and where to look for more.
//!
//! Why: the first question for any task should be what exists already - an
//! MCP, a plugin, a skill, a CLI tool - not what a person can be asked. This
//! reads the local places tools come from and answers one need over all of
//! them, so the answer is one command instead of a memory of the machine.
//! This is N9 of plan.run.
//! Called by: cli.rs (`tools find NEED`).

use std::path::{Path, PathBuf};

use runfile::data::json::{parse_json, JsonValue};

/// One thing found: where it came from, its name and what it does.
pub struct Found {
    pub from: &'static str,
    pub name: String,
    pub about: String,
}

/// Every tool matching `need` (case-insensitive; empty matches everything),
/// from the skills, the OpenCode config, the package manager's manifests and
/// PATH, in that order.
pub fn find(need: &str) -> Vec<Found> {
    let mut out: Vec<Found> = Vec::new();
    let home = home();
    skills(&home.join(".config/opencode/skills"), need, &mut out);
    mcp(&home.join(".config/opencode/opencode.json"), need, &mut out);
    plugins(&home.join(".config/opencode/opencode.json"), need, &mut out);
    manifests(&source_root(&home), need, &mut out);
    path(need, &mut out);
    out
}

/// Whether one tool matches a need: its name or what it does holds the words.
pub fn matches(need: &str, name: &str, about: &str) -> bool {
    let need = need.to_lowercase();
    need.is_empty()
        || name.to_lowercase().contains(&need)
        || about.to_lowercase().contains(&need)
}

fn home() -> PathBuf {
    PathBuf::from(std::env::var_os("HOME").unwrap_or_default())
}

/// The ecosystem source root: CONSOLE_SOURCE_ROOT, else what the package
/// manager wrote in ~/.config/run/pm-root.
fn source_root(home: &Path) -> PathBuf {
    if let Some(root) = std::env::var_os("CONSOLE_SOURCE_ROOT") {
        return PathBuf::from(root);
    }
    std::fs::read_to_string(home.join(".config/run/pm-root"))
        .map(|text| PathBuf::from(text.trim()))
        .unwrap_or_default()
}

/// Every skill folder with a SKILL.md: its name and description come from the
/// frontmatter lines `name:` and `description:`.
fn skills(dir: &Path, need: &str, out: &mut Vec<Found>) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for entry in entries.flatten() {
        let file = entry.path().join("SKILL.md");
        let Ok(text) = std::fs::read_to_string(&file) else { continue };
        let mut name = entry.file_name().to_string_lossy().to_string();
        let mut about = String::new();
        for line in text.lines().take(12) {
            if let Some(rest) = line.strip_prefix("name:") {
                name = rest.trim().to_string();
            } else if let Some(rest) = line.strip_prefix("description:") {
                about = rest.trim().to_string();
            }
        }
        if matches(need, &name, &about) {
            out.push(Found { from: "skill", name, about });
        }
    }
}

/// Every plugin in the OpenCode config: the `plugin` array, each entry a
/// package name of one installed plugin.
fn plugins(file: &Path, need: &str, out: &mut Vec<Found>) {
    let Ok(text) = std::fs::read_to_string(file) else {
        return;
    };
    let Ok(config) = runfile::data::json::parse_json(&text) else {
        return;
    };
    let Some(items) = config
        .as_object()
        .and_then(|o| o.get("plugin"))
        .and_then(|v| v.as_array())
    else {
        return;
    };
    for item in items {
        let Some(name) = item.as_str() else {
            continue;
        };
        if matches(need, name, "OpenCode plugin") {
            out.push(Found {
                from: "plugin",
                name: name.to_string(),
                about: String::from("OpenCode plugin"),
            });
        }
    }
}

/// Every MCP server in the OpenCode config: `mcp.<name>` and
/// `mcp.servers.<name>`, with its command or url as the description.
fn mcp(file: &Path, need: &str, out: &mut Vec<Found>) {
    let Ok(text) = std::fs::read_to_string(file) else { return };
    let Ok(config) = parse_json(&text) else { return };
    let Some(mcp) = config.as_object().and_then(|o| o.get("mcp")).and_then(|v| v.as_object()) else {
        return;
    };
    for (name, value) in mcp.entries() {
        if name == "servers" {
            if let Some(servers) = value.as_object() {
                for (name, value) in servers.entries() {
                    mcp_entry(name, value, need, out);
                }
            }
        } else {
            mcp_entry(name, value, need, out);
        }
    }
}

fn mcp_entry(name: &str, value: &JsonValue, need: &str, out: &mut Vec<Found>) {
    let object = value.as_object();
    let about = object
        .and_then(|o| o.get("command"))
        .map(|command| match command {
            JsonValue::Array(words) => words
                .iter()
                .filter_map(|w| w.as_str())
                .collect::<Vec<&str>>()
                .join(" "),
            other => other.as_str().unwrap_or("").to_string(),
        })
        .or_else(|| object.and_then(|o| o.get("url")).and_then(|u| u.as_str()).map(String::from))
        .unwrap_or_default();
    if matches(need, name, &about) {
        out.push(Found { from: "mcp", name: name.to_string(), about });
    }
}

/// Every package the package manager has a manifest for, named after its file.
fn manifests(root: &Path, need: &str, out: &mut Vec<Found>) {
    let dir = root.join("runpm/manifests");
    let mut queue = vec![dir];
    while let Some(dir) = queue.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else { continue };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                queue.push(path);
            } else if path.extension().and_then(|e| e.to_str()) == Some("run") {
                let name = path.file_stem().unwrap_or_default().to_string_lossy().to_string();
                if matches(need, &name, "") {
                    out.push(Found {
                        from: "package",
                        name,
                        about: path.display().to_string(),
                    });
                }
            }
        }
    }
}

/// Every executable on PATH whose name matches the need.
fn path(need: &str, out: &mut Vec<Found>) {
    let Some(dirs) = std::env::var_os("PATH") else { return };
    let mut seen: Vec<String> = Vec::new();
    for dir in std::env::split_paths(&dirs) {
        let Ok(entries) = std::fs::read_dir(&dir) else { continue };
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            if seen.contains(&name) || !matches(need, &name, "") {
                continue;
            }
            seen.push(name.clone());
            out.push(Found {
                from: "path",
                name,
                about: entry.path().display().to_string(),
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_need_matches_a_name_or_a_description_but_not_nothing() {
        assert!(matches("browser", "opencode-browser", "drives chrome"));
        assert!(matches("browser", "cool", "opens a browser"));
        assert!(!matches("browser", "rmp", "music player"));
        assert!(matches("", "anything", ""));
    }
}
