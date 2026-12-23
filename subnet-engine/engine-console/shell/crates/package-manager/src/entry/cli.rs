//! cli.rs -- the public promise of the state command line: the command
//! types, the parser, the renderers and the helpers, re-exported with
//! their contracts.
//!
//! The jobs live in `dispatch` (commands, parsing, rendering,
//! command-json, run-cli) and `documents` (the result documents and the
//! help text). This facade adds no logic of its own, and [`main`] is the
//! executable door.

// The command types, the `command` predicate, `parse_args`,
// `command_to_sexp`, `command_to_json`, `run_check`, `command_json`,
// `json_text`, `display_help` and `run_cli`.
pub use crate::entry::dispatch::*;
// The result documents and the help text.
pub use crate::entry::documents::*;

/// The executable door.
///
/// The run, its handlers and the exit code live in `dispatch`'s
/// `run_cli`; this function only keeps the promise and the door.
pub fn main() -> ! {
    // The phone's cargo speed settings are part of the machine setup: put
    // them back whenever they are missing, before anything builds.
    crate::machine::cargo_config::ensure_cargo_config();
    let args: Vec<String> = std::env::args().skip(1).collect();
    std::process::exit(run_cli(&args))
}
