//! runtd: open a file in the editor's live session.
//!
//! The live session is the terminal loop from `entry/live/live.rs`: it takes
//! the terminal, draws the page and reads the keys. The face and the hot path
//! are separate programs built next to this one, so this entry point finds
//! them before handing the file and its journal to the session.

#[path = "../ai/ai.rs"]
mod ai;

#[path = "../entry/live/live.rs"]
mod live;

#[path = "../entry/mcp.rs"]
mod mcp;

use std::path::{absolute, PathBuf};

/// A program built next to this executable, if it is there.
fn sibling(name: &str) -> Option<PathBuf> {
    let executable = std::env::current_exe().ok()?;
    let directory = executable.parent()?;
    let candidate = directory.join(name);
    candidate.is_file().then_some(candidate)
}

/// Name the programs the live session starts, unless the environment already
/// does: the hot path for file requests, and the face for terminal drawing.
fn name_siblings() {
    if std::env::var_os("HOT_PATH_BIN").is_none() {
        if let Some(path) = sibling("hot-path") {
            std::env::set_var("HOT_PATH_BIN", path);
        }
    }
    if std::env::var_os("CONSOLE_FACE").is_none() && sibling("face").is_some() {
        std::env::set_var("CONSOLE_FACE", "1");
    }
}

fn main() {
    if std::env::args().nth(1).as_deref() == Some("mcp") {
        std::process::exit(mcp::main());
    }
    if std::env::args().nth(1).as_deref() == Some("ai") {
        let args: Vec<String> = std::env::args().skip(2).collect();
        std::process::exit(ai::main(&args));
    }
    name_siblings();
    let Some(given) = std::env::args().nth(1).or_else(|| {
        ["README.run", "README.md"]
            .into_iter()
            .find(|name| std::path::Path::new(name).is_file())
            .map(str::to_string)
    }) else {
        eprintln!("runtd needs a file: runtd FILE");
        std::process::exit(2);
    };

    let file = PathBuf::from(given);
    let file = match absolute(&file) {
        Ok(path) => path,
        Err(_) => file,
    };
    let journal = live::journal_path_for(&file);
    if let Some(dir) = journal.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    live::live_session(&file, &journal);
}
