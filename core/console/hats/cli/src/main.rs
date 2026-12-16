//! profiles — one laptop, many profiles.

use std::process::ExitCode;

use clap::Parser;

use profiles::app::App;
use profiles::cli::Cli;

fn main() -> ExitCode {
    let cli = Cli::parse();

    let mut app = match App::new(&cli.global) {
        Ok(app) => app,
        Err(e) => {
            eprintln!("profiles: {e:#}");
            return ExitCode::FAILURE;
        }
    };

    match profiles::commands::dispatch(&mut app, &cli.command) {
        Ok(code) => ExitCode::from(u8::try_from(code).unwrap_or(1)),
        Err(e) => {
            // `{:#}` prints the whole anyhow context chain, which is where the
            // "run this instead" hints live.
            eprintln!("profiles: {e:#}");
            ExitCode::FAILURE
        }
    }
}
