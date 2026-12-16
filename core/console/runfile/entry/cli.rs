//! One job: argv to a command — one parser, one dispatch.
//!
//! This is the only place that reads argv and the only place that reads a file
//! for the commands. It parses the argv list, hands it to [`dispatch`], and
//! turns the returned exit code into the process exit code. It decides nothing
//! about what a command means.

use super::dispatch::run;

/// Turns the process arguments into one list: the command name and its
/// arguments, in that order. Nothing is dropped.
///
/// Rust hands a program the arguments after the program name, so
/// `cli check page` arrives as `["check", "page"]` — the command is already
/// first.
pub fn cli_args(argv: Vec<String>) -> Vec<String> {
    argv
}

/// The whole program: parse, dispatch, exit with the code that came back.
///
/// A code of 0 means the command found nothing wrong; anything else is a
/// refusal or a failure and must not be reported as success.
pub fn cli_main(argv: Vec<String>) -> ! {
    std::process::exit(run(&cli_args(argv)))
}

/// The main part: it reads the command line and hands the command and
/// its file to the dispatcher.
///
/// The program entry point: running this file as a binary turns the process
/// arguments into the command call and exits with whatever it answers.
pub fn main() {
    cli_main(std::env::args().skip(1).collect());
}
