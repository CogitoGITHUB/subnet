pub mod action;
pub mod app;
pub mod cable;
pub mod channels;
pub mod cli;
pub mod config;
pub mod draw;
pub mod errors;
pub mod event;
pub mod frecency;
pub mod fzf_tui;
pub mod gh;
pub mod history;
pub mod input;
pub mod keymap;
pub mod logging;
pub mod matcher;
pub mod mouse;
pub mod picker;
pub mod previewer;
pub mod render;
pub mod screen;
pub mod tui;
pub mod utils;

pub mod cli_main;

/// Entry point of the `console pick` subcommand.
///
/// `args` is the argument list without the program name (what used to be
/// `std::env::args_os().skip(1)`); the console front-end leaves its own
/// subcommand name in front, so a leading `pick` is dropped too.
pub fn cli_main(mut args: Vec<std::ffi::OsString>) -> std::process::ExitCode {
    if args.first().and_then(|arg| arg.to_str()) == Some("pick") {
        args.remove(0);
    }

    let mut argv = Vec::with_capacity(args.len() + 1);
    argv.push(
        std::env::args_os()
            .next()
            .unwrap_or_else(|| std::ffi::OsString::from("fuzzy-finder")),
    );
    argv.extend(args);

    match crate::cli_main::run(argv) {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error:?}");
            std::process::ExitCode::FAILURE
        }
    }
}
