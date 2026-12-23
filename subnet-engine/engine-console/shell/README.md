# console

The console shell: a Nushell fork. Structured data in, structured data out -
every command speaks typed values (tables, records, lists), and the same data
can be piped, filtered or turned into JSON.

One binary, `console`, with a few built-in tools named by its first argument:
`console` runs the shell, `console pane` the screen, `console jump` the folder
jump, `console screen` the multiplexer and `console prompt` the prompt.

## Run it

```sh
console                  # the shell
console pane             # the screen (the console's own TUI)
console-entry status     # what is installed
console-entry settings   # the settings interface
console-entry screen     # the multiplexer (zellij) around it
```

## The workspace

The package is a workspace of crates under `crates/`, each named after what it
does:

- `console-screen` - the shell's screen: boxed command/output pairs (rounded
  when idle, thick when focused), the visual/write/find/ai key layers, the
  `space` leader menu (a floating `fzf-tui` picker inside zellij, the in-shell
  overlay without it), the floating panes (todo, journal, notes, splash) and
  AI mode; `u` hands the settings TUI to `console-entry`. Its reference is
  `crates/console-screen/README.md`.
- `console-entry` - the front door for builds and services: `status`,
  `update [--dry]`, `apply`, `serve`/`stop`, `dev [NAME]`, `devmode on|off|
  toggle|status`, `devwatch`, `deverrors [clear]`, `screen`, `edit`/`editor`,
  `settings`, `state`.
- `fzf-tui` - the fuzzy finder behind the menus, the jump and the directory
  jump (a fork of television); see `crates/fzf-tui/README.md`.
- `console-ai-client` - the ACP client AI mode and the editor share: it spawns
  the agent, frames JSON-RPC, answers permissions and keeps the runfile
  transcript; see `crates/console-ai-client/README.md`.
- the rest - the engine, parser, commands, table, plugins and configuration
  crates (`console-command`, `console-engine`, `console-parser`,
  `console-table`, `console-plugin`, ...).

## Where the data comes from

The console reaches `console-server` (its own package, `subnet-engine/engine-console/server`)
over the unix socket at `~/.local/state/console/server.sock`: it answers the
index of a folder, links and backlinks, the dashboard and the terminal
sessions. The AI session list comes through it from the running opencode
server, and the web interface is served by the same server at
`127.0.0.1:8080`.

## Keys

`space` is the leader; a pending chord opens the keys menu, built from the
keymap so it only lists what can run here. `i` enters write mode and `esc`
returns to visual; `/` searches; `a` opens AI mode. The full list is in
`crates/console-screen/README.md`.
