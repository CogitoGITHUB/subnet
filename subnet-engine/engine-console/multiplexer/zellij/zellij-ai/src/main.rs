//! zellij-ai: the AI pane for zellij.
//!
//! Runs inside a terminal pane: it draws the prompt, the streamed answer, the
//! permission box and the status line, and reads one-line messages from its
//! stdin (see `input::parse_message`). `zellij-ai pipe` sends the focused
//! pane's content to it; the keybinding lives in zellij's shipped default
//! keybinds.

mod agent;
mod app;
mod input;
mod pipe;
mod style;
mod terminal;
mod ui;

use agent::{Agent, AgentEvent, EchoAgent};
use app::App;
use clap::{Parser, Subcommand};
use input::{parse_message, Message, Parser as KeyParser};
use std::io::{BufRead, Write};
use std::time::{Duration, Instant};

#[derive(Parser)]
#[command(
    name = "zellij-ai",
    version,
    about = "The AI pane for zellij: a box UI over ACP"
)]
struct Args {
    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Subcommand)]
enum Command {
    /// Send the focused pane's content to the AI pane as context.
    Pipe {
        /// Include the whole scrollback, not just what is visible.
        #[arg(long)]
        full: bool,
        /// Do not focus the AI pane after sending.
        #[arg(long)]
        no_focus: bool,
    },
}

fn main() -> anyhow::Result<()> {
    let args = Args::parse();
    match args.command {
        Some(Command::Pipe { full, no_focus }) => pipe::run(full, !no_focus),
        None => run_pane(),
    }
}

fn run_pane() -> anyhow::Result<()> {
    if terminal::is_tty() {
        let pane = pipe::current_pane();
        if let Some(pane) = pane.as_deref() {
            let _ = pipe::register(pane);
        }
        let result = run_tui();
        if pane.is_some() {
            pipe::unregister();
        }
        result
    } else {
        run_headless()
    }
}

struct Screen {
    _raw: terminal::RawGuard,
}

impl Screen {
    fn enter() -> anyhow::Result<Self> {
        let raw = terminal::RawGuard::enter()?;
        print!("{}", terminal::ENTER_SCREEN);
        std::io::stdout().flush()?;
        Ok(Screen { _raw: raw })
    }
}

impl Drop for Screen {
    fn drop(&mut self) {
        print!("{}", terminal::LEAVE_SCREEN);
        let _ = std::io::stdout().flush();
    }
}

fn run_tui() -> anyhow::Result<()> {
    let _screen = Screen::enter()?;
    let mut app = App::new(Box::new(EchoAgent::new()));
    let mut parser = KeyParser::new();
    let mut stdout = std::io::stdout();
    let mut last_draw = Instant::now() - Duration::from_secs(1);
    while !app.quit {
        let mut dirty = false;
        if terminal::wait_for_input(100) {
            let mut buf = [0u8; 4096];
            let n = terminal::read_input(&mut buf)?;
            if n == 0 {
                break;
            }
            for key in parser.feed(&buf[..n]) {
                dirty |= app.handle_key(key);
            }
        } else {
            for key in parser.flush() {
                dirty |= app.handle_key(key);
            }
        }
        dirty |= app.pump();
        if dirty || last_draw.elapsed() >= Duration::from_millis(250) {
            draw(&mut stdout, &app)?;
            last_draw = Instant::now();
        }
    }
    Ok(())
}

fn draw(out: &mut impl Write, app: &App) -> std::io::Result<()> {
    let (width, height) = terminal::size();
    let lines = ui::render(app, width, height);
    let mut frame = String::from("\x1b[H");
    for (i, line) in lines.iter().enumerate() {
        if i > 0 {
            frame.push_str("\r\n");
        }
        frame.push_str(line);
        frame.push_str("\x1b[K");
    }
    frame.push_str("\x1b[J");
    out.write_all(frame.as_bytes())?;
    out.flush()
}

/// No terminal (a real pipe or a redirected file): one message per line on
/// stdin, plain text out, no boxes.
fn run_headless() -> anyhow::Result<()> {
    let mut agent = EchoAgent::new();
    let mut context = Vec::new();
    for line in std::io::stdin().lock().lines() {
        let line = line?;
        match parse_message(&line) {
            Some(Message::File(path)) => match std::fs::read_to_string(&path) {
                Ok(body) => context.push(agent::ContextItem {
                    title: path.display().to_string(),
                    body,
                }),
                Err(e) => eprintln!("zellij-ai: cannot read {}: {}", path.display(), e),
            },
            Some(Message::Text(text)) => context.push(agent::ContextItem {
                title: "text".to_string(),
                body: text,
            }),
            Some(Message::Prompt(prompt)) => {
                if prompt.trim().is_empty() {
                    continue;
                }
                agent.prompt(&prompt, &context)?;
                context.clear();
                drain(&mut agent)?;
            },
            None => eprintln!("zellij-ai: unknown message: {}", line.trim()),
        }
    }
    Ok(())
}

fn drain(agent: &mut impl Agent) -> anyhow::Result<()> {
    loop {
        let mut done = false;
        for event in agent.poll() {
            match event {
                AgentEvent::Chunk(chunk) => {
                    print!("{}", chunk);
                    let _ = std::io::stdout().flush();
                },
                AgentEvent::Thought(thought) => eprintln!("[thought] {}", thought),
                AgentEvent::ToolCall { name, detail } => eprintln!("[tool] {}: {}", name, detail),
                AgentEvent::Permission(request) => {
                    eprintln!(
                        "[permission] {}: {}",
                        request.question,
                        request.options.join(" / ")
                    );
                    let deny = request
                        .options
                        .last()
                        .cloned()
                        .unwrap_or_else(|| "deny".to_string());
                    agent.answer(&request.id, &deny);
                },
                AgentEvent::Done(_) => done = true,
                AgentEvent::Error(e) => {
                    eprintln!("zellij-ai: {}", e);
                    done = true;
                },
            }
        }
        if done {
            println!();
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}
