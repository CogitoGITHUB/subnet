# console-ai-client

One ACP client for every console UI. It spawns an AI agent, speaks the
[Agent Client Protocol](https://agentclientprotocol.com) (JSON-RPC 2.0 over
stdio) to it, and hands the messages back as typed events. It draws nothing:
the shell, the editor, a zellij pane and the dashboard link it instead of each
writing their own protocol code.

`opencode acp` is the reference agent. The protocol shapes here were checked
against it on this phone, not guessed: initialize, session/new, the
session/update stream (message chunks, thought chunks, tool calls and their
updates, plans, usage) and the prompt answer.

## What it is made of

| module | job |
|---|---|
| `rpc` | the JSON-RPC 2.0 envelopes, one JSON object per line |
| `acp` | the ACP payloads: initialize, session, prompt, permission, fs, and the typed `SessionUpdate` |
| `client` | the agent process, the reader threads, the event channel, the permission responder |
| `server` | the running opencode server's HTTP API: find its port, pair, list and refresh sessions |
| `ollama` | the local model daemon: port check, one detached `ollama serve`, wait |
| `transcript` | turns of pieces, rendered as runfile `prompt`/`answer`/`thought`/`tool`/`permission` blocks |

## The event flow

```
AcpClient::spawn(AgentCommand::opencode(), ClientOptions::new(cwd))
  handle.initialize()            -> Event::Initialized
  handle.new_session(cwd, [])    -> Event::SessionCreated
  handle.load_session(id, cwd, []) -> Event::SessionLoaded      (history replays first)
  handle.prompt(session, text)   -> Event::Update { .. }        (streamed)
                                   Event::PermissionRequest    (answer it)
                                   Event::PromptFinished
```

`AcpHandle` only writes a request and returns its id; it never waits. The
answer arrives on the same event stream. That is why one prompt can stream for
a minute without blocking the UI that sent it.

When the agent asks for a file (`fs/read_text_file`, `fs/write_text_file`), the
client answers by policy: only inside the session root, reading by default,
writing only with `ClientOptions::allow_writes`. Every such request is also
reported as `Event::FsRequest`. A `terminal/*` call is always refused
explicitly (the client never advertises a terminal), and reported as
`Event::TerminalRequest`. Nothing is left hanging.

## How a UI uses it

```rust
let mut client = AcpClient::spawn(AgentCommand::opencode(), ClientOptions::new(cwd))?;
let handle = client.handle();
handle.initialize()?;

while let Some(event) = client.next_event() {
    match event {
        Event::Initialized(_) => { handle.new_session(&cwd, Vec::new())?; }
        Event::SessionCreated(session) => { handle.prompt(&session.session_id, "hello")?; }
        Event::Update { update, .. } => { /* append to the output box */ }
        Event::PermissionRequest { request, mut responder } => {
            /* show a permission box, then: */
            responder.allow(&request)?;
        }
        Event::PromptFinished(_) => break,
        _ => {}
    }
}
```

A TUI runs the client on its own thread and polls `try_next_event` from its
draw loop; a script blocks on `next_event`. `Transcript::apply` folds the same
events into turns and `Transcript::render_run` writes a saved conversation as a
runfile `ai` page.

## Sessions and the running server

`session/new` makes a conversation and `session/load` continues one the
opencode server already holds. To know which ones exist, use the `server`
module instead of inventing an address:

```rust
let console = ConsoleServer::from_env();        // CONSOLE_SERVER_ADDR, 127.0.0.1:8080
match server::startup(&console, &cwd_string) {
    Startup::Sessions { server, sessions } => { /* show the picker */ }
    Startup::Acp(why) => { /* server down: plain ACP, and say why */ }
}
```

The console server is the same door the shell uses: `GET /api/opencode`
answers `{ "port": 4096, "up": true }` and `GET /api/opencode/pair` a fresh
`/auth/connect/<code>` link. `OpencodeServer` reads `GET /api/session` (root
sessions of one directory, newest first) and `GET /api/session/active` (the
ones running), redeems a pairing link into a token when the server answers
401, and sends `Authorization: Basic opencode:<password or token>`. The
listing is scoped to the shell's directory because ACP `session/load` only
attaches to a session of the same folder.

## The local model daemon

A local model is useless when nothing serves it. `ollama` handles that:
`OllamaDaemon::ensure()` checks `127.0.0.1:11434` first and reuses a daemon
that already answers. Only when nothing listens does it start `ollama serve`
once - stdin closed, stdout and stderr appended to
`$XDG_STATE_HOME/console/ollama.log` - and wait a few seconds for the port.
A second call never starts another process: it waits on, or reports, the
first. The answer is `Daemon::{Running, Started, Failed(reason)}`, and
`Daemon::message()` is the line a status box shows.

## Threads and blocking

Everything is blocking, on the standard library only:

- `spawn` starts the agent and two reader threads (stdout, stderr).
- the stdout thread answers the agent's own requests and sends one event per
  message on an `mpsc` channel;
- `next_event` blocks for the next event, `try_next_event` does not;
- a `PermissionResponder` writes its answer straight to the agent from the
  thread that owns it, and cancels the request if dropped unanswered;
- `shutdown` kills the agent, reaps it and joins the threads; `Drop` does the
  same.

## Running the example

```
cargo run --example chat -- "Say hello in one sentence." /tmp
```

It spawns `opencode acp`, opens a session in the given directory, sends one
prompt, prints the streamed events and exits when the turn ends.

On a machine where another opencode instance is already running, give the
child its own XDG folders so the two do not share a database:

```
XDG_CONFIG_HOME=/tmp/acp/config XDG_DATA_HOME=/tmp/acp/data \
XDG_STATE_HOME=/tmp/acp/state XDG_CACHE_HOME=/tmp/acp/cache \
cargo run --example chat -- "Say hello in one sentence." /tmp
```

## What it does not do

- No terminal support: the capability is not advertised and terminal calls are
  refused.
- No UI: no boxes, no markdown, no keys. That belongs to the UIs.
- No session persistence of its own: the agent owns the session; the
  transcript is the client's record, and it is a runfile document.
