# Orchestration elements

The runfile notation is a list of named blocks holding declaration lines.
Four block types let one file describe what an orchestrator should run and
what it has done:

| block     | one block is                                                       |
| --------- | ------------------------------------------------------------------ |
| `session` | a terminal session: its layout, its folder, whether it stays open   |
| `agent`   | one AI agent: its kind, command, session, pane, folder, model, state |
| `task`    | one unit of work: assignee, priority, state, note, dependencies     |
| `state`   | what the orchestrator last wrote about an agent or a task           |

They are ordinary blocks: the same `name start` / `name end` edges, the same
`keyword: value` declaration lines, read by the same parser. No new syntax was
added for them.

```run
title start
kind: default
A small orchestration file
title end

session start
name: work
layout: columns
cwd: ~/subnet/subnet-engine
keep: yes
session end

agent start
name: writer
kind: opencode
session: work
pane: left
workdir: ~/subnet/subnet-engine/engine-console/runfile
model: subq-savant
state: running
agent end

agent start
name: checker
kind: claude
command: claude --print
session: work
pane: right
state: waiting
agent end

task start
name: write the orchestration docs
assignee: writer
priority: high
state: active
note: one example per element
task end

state start
of: writer
state: running
since: 2026-12-17T13:20:00
state end
```

## Fields, defaults and validation

A field is read only from the declaration lines directly under the block's
start line. Every element refuses a field written twice, an unknown field, and
a known field with an empty value. `tags` and `todo` are allowed on any of them
and are ignored here.

### agent

| field     | default            | rule                                        |
| --------- | ------------------ | ------------------------------------------- |
| `name`    | required           | a handle: letters, digits, `-`, `_`, `.`     |
| `kind`    | `opencode`         | a handle; `claude`, `codex` and others fit   |
| `command` | the kind's own     | one line, non-empty when written             |
| `session` | the agent's name   | a handle                                    |
| `pane`    | `main`             | a handle                                    |
| `workdir` | `.`                | any non-empty word                          |
| `model`   | none               | one word, non-empty when written            |
| `state`   | `idle`             | `idle`, `running`, `waiting`, `done`, `failed` |

### task

| field        | default  | rule                                              |
| ------------ | -------- | ------------------------------------------------- |
| `name`       | required | the title; prose with spaces is fine               |
| `assignee`   | none     | an agent handle                                   |
| `priority`   | `normal` | `low`, `normal`, `high`, `urgent`                  |
| `state`      | `open`   | `open`, `active`, `blocked`, `done`                |
| `note`       | none     | one line                                          |
| `depends-on` | none     | task names, comma separated                       |

A name in `depends-on` may hold spaces, so the separator is a comma:
`depends-on: read the plan, write the plan`. In a file, every dependency must
name a task, and the dependencies must not form a cycle.

### session

| field    | default  | rule                                  |
| -------- | -------- | ------------------------------------- |
| `name`   | required | a handle                              |
| `layout` | `single` | `single`, `columns`, `rows`, `grid`    |
| `cwd`    | `.`      | any non-empty word                    |
| `keep`   | `no`     | a yes/no flag: `yes`, `no`, `true`, `false`, `on`, `off` |

### state

| field     | default  | rule                                                        |
| --------- | -------- | ----------------------------------------------------------- |
| `of`      | required | the agent or task it describes                              |
| `state`   | required | an agent state, a task state, or `paused`                    |
| `since`   | none     | when that state began, as written                            |
| `note`    | none     | one line                                                     |
| `pane`    | none     | a handle                                                     |
| `session` | none     | a handle                                                     |

## Writing state back

A running orchestrator keeps the file readable by writing an ordinary `state`
block: it replaces the block whose `of` matches, or appends one, and the next
read sees it as a declaration.

```text
state start
of: writer
state: done
since: 2026-12-17T14:05:00
state end
```

Nothing in the file has to change shape for that: `state` is a registered block
name and `of`, `state` and `since` are registered declaration keywords, so the
same parser reads the written file back.

## Where the code is

- `orchestration/field.rs` reads one field, its default and its refusal.
- `orchestration/agent.rs`, `task.rs`, `session.rs`, `state.rs` hold one element each.
- `orchestration/document.rs` reads a whole file's elements and checks them together.
- `model/orchestration.rs` bridges a parsed tree to those elements.
- `blocktypes/*.blocktype` register the four block names.
