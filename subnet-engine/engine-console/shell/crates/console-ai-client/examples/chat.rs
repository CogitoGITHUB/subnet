//! One prompt through an ACP agent, printed as it streams.
//!
//! ```text
//! cargo run --example chat -- "Say hello in one sentence." [working-dir]
//! ```
//!
//! It spawns `opencode acp`, initializes the protocol, opens a session in the
//! working directory, sends the prompt, prints every streamed update, allows
//! any permission ask once, and exits when the turn ends. Use it to prove the
//! client works against the real agent.

use std::env;
use std::io::{self, Write};
use std::path::PathBuf;

use console_ai_client::{AcpClient, AgentCommand, ClientOptions, Event, SessionUpdate};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = env::args().skip(1);
    let prompt = args
        .next()
        .unwrap_or_else(|| "Say hello in one sentence.".to_string());
    let cwd = match args.next() {
        Some(dir) => PathBuf::from(dir),
        None => env::current_dir()?,
    };

    let mut client = AcpClient::spawn(AgentCommand::opencode(), ClientOptions::new(&cwd))?;
    let handle = client.handle();
    handle.initialize()?;

    while let Some(event) = client.next_event() {
        match event {
            Event::Initialized(info) => {
                let agent = info.agent_info.map(|info| info.name).unwrap_or_else(|| "agent".to_string());
                eprintln!("[{agent}] protocol v{}, session in {}", info.protocol_version, cwd.display());
                handle.new_session(&cwd, Vec::new())?;
            }
            Event::SessionCreated(session) => {
                eprintln!("[session] {}", session.session_id);
                handle.prompt(&session.session_id, &prompt)?;
            }
            Event::SessionLoaded { config_options } => {
                eprintln!("[session loaded] {} config option(s)", config_options.len());
            }
            Event::Update { update, .. } => match &update {
                SessionUpdate::MessageChunk(chunk) => {
                    if let Some(text) = &chunk.text {
                        print!("{text}");
                        io::stdout().flush()?;
                    }
                }
                SessionUpdate::ThoughtChunk(chunk) => {
                    if let Some(text) = &chunk.text {
                        eprint!("{text}");
                    }
                }
                SessionUpdate::ToolCall(tool) => {
                    eprintln!("\n[tool {}] {}", tool.status, tool.title)
                }
                SessionUpdate::ToolCallUpdate(update) => {
                    if let Some(status) = &update.status {
                        eprintln!("[tool {status}] {}", update.id);
                    }
                }
                other => eprintln!("\n[{}]", other.kind()),
            },
            Event::PermissionRequest {
                request,
                mut responder,
            } => {
                let title = request.tool_call.title.clone().unwrap_or_default();
                eprintln!("\n[permission] {title}");
                responder.allow(&request)?;
            }
            Event::FsRequest(fs) => eprintln!(
                "\n[fs {:?}] {} (allowed: {})",
                fs.kind, fs.request.path, fs.allowed
            ),
            Event::TerminalRequest { method, .. } => {
                eprintln!("\n[terminal] {method} refused")
            }
            Event::PromptFinished(result) => {
                let tokens = result.usage.map(|usage| usage.total_tokens).unwrap_or(0);
                println!();
                eprintln!("[done] {} after {tokens} tokens", result.stop_reason);
                break;
            }
            Event::RequestFailed { id, error } => {
                let detail = error.data.map(|data| data.to_string()).unwrap_or_default();
                eprintln!(
                    "\n[request {id} failed] {} ({}): {detail}",
                    error.code, error.message
                );
            }
            Event::Notification { method, .. } => eprintln!("\n[{method}]"),
            Event::Stderr(line) => eprintln!("[agent stderr] {line}"),
            Event::AgentExited => {
                eprintln!("\n[agent exited]");
                break;
            }
            Event::RequestAnswered { id, result } => {
                if let Err(error) = result {
                    eprintln!("\n[request {id} failed] {}", error.message);
                }
            }
        }
    }

    client.shutdown()?;
    Ok(())
}
