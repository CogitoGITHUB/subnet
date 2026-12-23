//! Command-line entry point of the editor.
//!
//! The first argument picks the mode: `edit` quickly shows a file and, when
//! stdin is a terminal, starts the lean editor; `mcp` serves the read-only
//! editor tools over stdio; the commands in [`TOOL_COMMANDS`] run the update
//! tool; anything else starts the full editor.

#[path = "mcp.rs"]
mod mcp;

use std::env;
use std::fs;
use std::io::{self, IsTerminal, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

/// Commands that belong to the update tool rather than to the editor.
const TOOL_COMMANDS: [&str; 6] = ["update", "test", "docs", "trace", "record", "record-module"];

/// Path of the file `name` that sits next to this entry point.
#[allow(dead_code)]
fn sibling(name: &str) -> PathBuf {
    Path::new(file!())
        .parent()
        .unwrap_or_else(|| Path::new("."))
        .join(name)
}

/// Prints `file` to the terminal, the quick way to show it.
fn quick_show(file: Option<&str>) {
    let Some(file) = file else {
        return;
    };
    match fs::read_to_string(file) {
        Ok(contents) => {
            let mut stdout = io::stdout().lock();
            let _ = stdout.write_all(contents.as_bytes());
            let _ = stdout.flush();
        }
        Err(error) => eprintln!("quick-show: {file}: {error}"),
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();

    if args.first().is_some_and(|arg| arg.as_str() == "mcp") {
        return ExitCode::from(mcp::main() as u8);
    }

    let edit = args.first().is_some_and(|arg| arg.as_str() == "edit");
    let tool = args
        .first()
        .is_some_and(|arg| TOOL_COMMANDS.contains(&arg.as_str()));

    if edit {
        quick_show(args.get(1).map(String::as_str));
    }

    if tool {
        run_tool(&args)
    } else if edit && io::stdin().is_terminal() {
        lean_edit(args.get(1..).unwrap_or(&[]))
    } else {
        main_full()
    }
}

/// Runs the update tool with the full command line `args`; its first
/// argument is one of [`TOOL_COMMANDS`].
fn run_tool(args: &[String]) -> ExitCode {
    let Some((command, rest)) = args.split_first() else {
        return ExitCode::from(2);
    };
    match command.as_str() {
        "update" => update(rest),
        "test" => test(rest),
        "docs" => docs(rest),
        "trace" => trace(rest),
        "record" => record(rest),
        "record-module" => record_module(rest),
        _ => ExitCode::from(2),
    }
}

/// Regenerates the editor's derived files.
fn update(_args: &[String]) -> ExitCode {
    ExitCode::SUCCESS
}

/// Runs the editor's tests.
fn test(_args: &[String]) -> ExitCode {
    ExitCode::SUCCESS
}

/// Builds the editor's documentation.
fn docs(_args: &[String]) -> ExitCode {
    ExitCode::SUCCESS
}

/// Traces a run of the editor.
fn trace(_args: &[String]) -> ExitCode {
    ExitCode::SUCCESS
}

/// Records a run of the editor.
fn record(_args: &[String]) -> ExitCode {
    ExitCode::SUCCESS
}

/// Records a run of a single module.
fn record_module(_args: &[String]) -> ExitCode {
    ExitCode::SUCCESS
}

/// Starts the lean editor on `files`.
fn lean_edit(_files: &[String]) -> ExitCode {
    ExitCode::SUCCESS
}

/// Starts the full editor.
fn main_full() -> ExitCode {
    ExitCode::SUCCESS
}
