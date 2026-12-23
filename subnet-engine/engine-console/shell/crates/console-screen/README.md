# console-screen

The console shell's own screen: the boxed input, the command/output pairs and
the key layers drawn with the shell's box chrome. The `console-screen` binary
also renders headless dumps (`dump`, `app`, `ai`, `run`, `search`, …) for tests
and screenshots.

## The keys menu

The menu opens on a pending chord (or a pinned menu) and lists the commands
reachable from the current layer with the keys that run each. Inside
zellij (when `ZELLIJ` is set) it opens as a floating pane running the
`fzf-tui` binary instead of drawing in the shell: type to narrow, `enter` runs
the entry, `esc` closes it. The chosen line is read back from a result file and
its command goes through the same path as the key itself. Without zellij the
in-shell overlay is unchanged. AI mode's leader menu (`space` in AI mode) uses
the same floating picker.

## Profiles

The shell wears one identity profile per terminal, and the footer shows it
beside the server (`⛭ <name>`). `space i` opens the `profiles pick` picker -
`fzf-tui` in a floating zellij pane, or the overlay - and the chosen profile is
switched in this shell: the shell asks console-server for the switch plan
(`profiles switch <name>` on its socket) and applies it to its own environment,
so the commands it starts run as that profile. A child process could not do
that, which is why the profiles entry does not open as a plain TUI package.

## AI mode

`a` (from visual mode) opens AI mode: the shell talks to an AI agent
without leaving the screen. It opens in **VISUAL** mode, like the shell's
normal mode: keys move and act, and `i` enters **INSERT** to type the prompt
(`esc` goes back to VISUAL). `space` is the leader, as in the shell's visual
menu: it opens the AI menu and the next key picks a command.

The screen is five boxes, stacked from the answer at the top to the prompt at
the bottom:

- **answer** - the conversation, streamed: prompts, the answer, collapsed
  thoughts and tool calls. It follows the stream until you scroll up; `pgdn`
  from the bottom follows again. While you are choosing a session, the
  **sessions** picker takes its place (running sessions first, then the most
  recently updated, with title and age).
- **permission** - only when the agent asks for approval before an action,
  with the question and its options.
- **error** - the last errors, in the error colour, when something failed.
- **status** - agent, model, mode, where the conversation comes from, the
  local model daemon, tokens, cost and the state of the turn.
- **ai** - the prompt, multiline.

On the first `a`, AI mode first makes sure the local model daemon answers:
if nothing listens on `127.0.0.1:11434` it starts `ollama serve` once,
detached, logging under the state directory, and waits a few seconds for the
port (a running daemon is reused, never started twice). A failure is a line in
the status box - `ollama is not running and could not be started: ...` - and
AI mode carries on.

Then it asks the opencode server (through the console server) for its
sessions and shows the picker: `enter` attaches one, `alt-n` starts a new
one. Attaching loads that session into the agent, so the conversation
continues where it left off. When the server does not answer, AI mode says so
in the status box (`ACP · server unavailable (...) · ctrl-r retries`) and
goes straight to a plain ACP session; `ctrl-r` probes it again.

Sending a prompt is never a dead end: if no session is attached yet, AI mode
starts one and sends the prompt as soon as the agent says it is ready. The
status box shows the model and mode, and `alt-l` / `alt-m` (or `space m` /
`space b`) switch to the next model or mode the agent offers, including the
local Ollama models.

The agent never draws: it speaks ACP (JSON-RPC over stdio, `opencode acp`) and
this screen owns the terminal. The boxes use the same `BoxFrame` chrome as the
rest of the shell: rounded when idle, thick when focused, with titles in the
top edge and keys in the bottom one.

### Keys

VISUAL (the `ai` layer; the default):

| key | what it does |
| --- | --- |
| `i` | enter INSERT |
| `space` | leader: open the AI menu (next key picks a command) |
| `enter` | send the prompt, or attach the picked session |
| `esc` | cancel the running turn, deny a permission, close the picker or menu |
| `pgup` / `pgdn`, `up` / `down` | scroll the answer |
| `tab` / `shift-tab` | select the next / previous thought or tool call |
| `alt-e` | expand or collapse the selected one |
| `y` / `n` | approve / deny while the permission box is open |
| `ctrl-p` / `ctrl-n` | walk the prompt history |
| `alt-y` | copy the last answer to the clipboard |
| `alt-m` / `alt-l` | switch to the next session mode / model |
| `alt-p` | open or close the session picker |
| `ctrl-r` | refresh the session list (or probe the server again) |
| `alt-s` | save the transcript now |
| `alt-n` | new session (clears the transcript) |
| `alt-q` | leave AI mode |

INSERT (the `ai-write` layer):

| key | what it does |
| --- | --- |
| `enter` | send the prompt |
| `shift-enter`, `alt-enter`, `ctrl-j` | insert a newline |
| `ctrl-p` / `ctrl-n` | walk the prompt history |
| `esc` | return to VISUAL |

The leader menu, `space` then:

| key | command |
| --- | --- |
| `space space` | keep the menu open |
| `s` | send the prompt |
| `n` | new session |
| `p` | session picker |
| `m` | next model |
| `b` | next mode |
| `y` | copy last answer |
| `w` | save transcript |
| `e` | expand / collapse block |
| `c` | cancel / deny |
| `i` | insert mode |
| `q` | leave AI mode |

While the session picker is open, the same bindings mean: `enter` attach,
`up` / `down` (`pgup` / `pgdn`) move, `alt-n` new, `ctrl-r` refresh, `esc`
close the picker, `alt-q` leave AI mode.

Every key is a binding in the `ai` (VISUAL) or `ai-write` (INSERT) layer of
`keymap.rs`; in INSERT, text that is not a binding goes into the prompt. The
key that opens the mode, `a`, is a binding in the `visual` layer (`ai-mode`),
not a hardcoded key.

### How it talks to the agent

`ai.rs` keeps a thin boundary, the `AiSession` trait:

```rust
fn send(&mut self, prompt: &str) -> Result<(), String>;
fn cancel(&mut self) -> Result<(), String>;
fn next_event(&mut self) -> Option<AiEvent>;
fn respond_permission(&mut self, id: &str, allow: bool) -> Result<(), String>;
fn new_session(&mut self) -> Result<(), String>;
fn load_session(&mut self, id: &str) -> Result<(), String>;
fn has_session(&self) -> bool;
fn transcript(&self) -> Option<String>;
fn cycle_mode(&mut self) -> Result<(), String>;
fn cycle_model(&mut self) -> Result<(), String>;
```

`AcpSession` in the same file implements it with the `console-ai-client`
crate: on the first `a` it spawns `opencode acp` in the shell's folder and
calls `initialize`, then turns every protocol event (`Event::Update`,
`PermissionRequest`, `PromptFinished`, …) into the `AiEvent`s the screen
draws (`Chunk`, `Thought`, `ToolStart`, `ToolUpdate`, `Permission`, `Status`,
`Done`, `Error`). Picking a session sends ACP `session/load`; starting one
sends `session/new`. The session list itself comes from the opencode server's
HTTP API (`console_ai_client::server`), scoped to the shell's folder, because
that is where the history lives and ACP can only attach to a session of the
same folder. Permission asks keep their `PermissionResponder` until `y` or
`n` answers them. The client serves the agent's file reads and writes itself,
inside the session folder; terminal requests are refused. `EchoSession` is
the stand-in the headless `ai` dump and the tests use.

The `AcpSession` also keeps a `Transcript`, so a conversation is a runfile AI
document: `alt-s`, and leaving the mode with `alt-q`, write it to
`$XDG_DATA_HOME/console/ai/ai-<stamp>.run` (`~/.local/share/console/ai` by
default).

Answers render markdown-ish: headings bold, bullets, block quotes, fences and
inline code dimmed, with colours from the style engine (`theme.rs`). Streaming
appends chunks to the last row of the answer; it never rebuilds the document.
