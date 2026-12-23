---
name: editor
description: the RUN editor's own commands — read a file, see what changed, send the selection to an agent, and put the tree back
---

# The RUN editor

The editor opens a file, edits it, saves it, and never loses a change:
every edit is journalled as it happens, and the tree can be put back at
a checkpoint.

## What this surface is

- The **CLI** — one command per call; the same commands the keys run.
- The **MCP server** — a subset of the commands (19 tools), over
  JSON-RPC on stdio. The human's token is checked here only.
- The **feed** — the agent event stream: one record per line, flushed
  as it is written. The edit journal is a different stream.

## The commands

Reading is free. In the MCP server a change needs the human's token,
and the engine checks the token itself: a change without it is refused
by name. The CLI verbs run without a token check.

| command | what it does | changes the tree |
|---|---|---|
| `edit FILE` | the editing session; without a tty it reads commands from stdin | yes |
| `routes` | walk the routing of one layer (visual by default) | no |
| `keys` | list the keys by hex code and what each one means | no |
| `tasks` | list the task table | no |
| `task` | run one task of the task table | yes |
| `agent` | show the agent's state and its pins | no |
| `audit` | show what changed, and who changed it | no |
| `git`, `git-diff`, `git-history` | git verbs, CLI only | no |
| `bake` | bake the meaning side into the hot path | yes |
| `checkpoint ROOT WHY` | make a checkpoint of the tree | yes |
| `rollback ROOT COMMIT` | put the tree back at a checkpoint | yes |
| `send` | send the bundle to the agent | yes |
| `permit DECISION ASK` | answer a permission ask | yes |
| `audit-accept` | accept a change of the audit | yes |
| `audit-undo` | undo a change of the audit | yes |
| `stop START\|STOP` | throw or clear the stop switch | yes |
| `agent-end` | end the agent's session | yes |
| `plugin` | show the plugins the editor knows, and what state says | no |
| `plugin-register` | register a plugin from its manifest | yes |
| `plugin-install` | ask state to install a plugin | yes |
| `plugin-call` | call one seam call on one plugin | yes |

## The examples

These are runnable: they are the commands as they are typed, and each
one answers on its own.

```
racket editor/entry/cli.rkt routes
racket editor/entry/cli.rkt keys
racket editor/entry/cli.rkt audit
```

## The MCP calls

The server speaks JSON-RPC 2.0 on the standard input and the standard
output: one request per line, one answer per line. The answer carries
the one envelope — `program`, `version`, `kind`, `ok`, `data`,
`refusal`, `events` — and a refusal names the rule it refused by.

```
{"jsonrpc":"2.0","id":1,"method":"tools/list"}
{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"routes","arguments":{}}}
{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"checkpoint","arguments":{"args":["/path/to/root","why"],"confirm":"the human's token"}}}
```

## The screen

The TUI adds the screen on top of these commands: splits, tabs, floats,
pins, the finder, multi-cursor, the undo tree, the bar, the explorer,
the gutter and notifications. The keymaps are in
routes/keymaps-shared.rkt; `routes` and `keys` are how to read them.

## What is NOT here

- The TUI screen: it draws on the terminal, and the terminal is not
  in this conversation. The CLI keeps it; without a tty `edit` reads
  commands from stdin.
- The agent's own API: the editor talks to it through its own boundary,
  and an agent never sees the editor's inside.
