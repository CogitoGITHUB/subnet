//! The `console-orchestrator` binary: the orchestrator's command line,
//! delivered under the name tools and the MCP registration call. It is a thin
//! wrapper over the same code `console orchestrator ...` reaches.

use std::process::ExitCode;

fn main() -> ExitCode {
    let argv: Vec<String> = std::env::args().skip(1).collect();
    match ::console_orchestrator::cli::run(&argv) {
        Ok(answer) => {
            print!("{answer}");
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("console-orchestrator: {error}");
            ExitCode::FAILURE
        }
    }
}
