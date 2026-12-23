# AI Architecture — core work fleet

This directory is the map for AI agents working in this repo. **Check here before
the normal AGENTS.md files**: it says who owns what, where each session works,
and how work is dispatched. Per-project descriptions live in `projects/<name>/README.md` —
each specialist session keeps its own file current.

## The fleet

Seven independent sessions (not subagents — the owner opens and talks to each one
directly), all titled `core work · …`. Six specialists each work in their own git
worktree + branch so they cannot fight over one checkout. The mastermind stays in
the main checkout and never edits or builds.

| session | session ID | owns | worktree | branch |
|---|---|---|---|---|
| `core work · mastermind` | `ses_d67b92a8affeeNxHksVsZbY1NV` | no code — dispatch + admin/feature talk with the owner | main checkout `/root/subnet` (read-only by role) | `main` |
| `core work · pm` | `ses_d67b96111ffeZ4JHrQFJ3eC7gY` | `subnet-engine/runpm` — package-manager engine (apply/plan/lock/journal/vault) | `/root/subnet-wt/pm` | `core-work/pm` |
| `core work · shell` | `ses_d67b96103ffeoY6eO9gDmLB15w` | `subnet-engine/engine-console/console` — shell + console-screen TUI (input, completion, rendering) | `/root/subnet-wt/shell` | `core-work/shell` |
| `core work · zellij` | `ses_d67b960f2ffepsYwOHzbbVgHcY` | `subnet-engine/engine-console/screen/zellij` — terminal multiplexer as ported here | `/root/subnet-wt/zellij` | `core-work/zellij` |
| `core work · style engine` | `ses_d67b960e3ffewJqZHw5XwKUEUR` | `subnet-engine/engine-console/styles` + the style tool (real path TBC — `subnet-engine/engine-console/style-tool` has no tracked files; specialist to locate and record it) — roles, active style, style-dir contract | `/root/subnet-wt/style-engine` | `core-work/style-engine` |
| `core work · editor` | `ses_d67b960d4ffetEGXdB7FPKtzhZ` | `subnet-engine/engine-console/editor` — editor / runtd | `/root/subnet-wt/editor` | `core-work/editor` |
| `core work · notation` | `ses_d67b960c0ffemLZbnctvPVhjAy` | PM spec/`.run` notation — format, parser, manifests (mission differs from `pm`: format/spec, not engine) | `/root/subnet-wt/notation` | `core-work/notation` |

Session IDs are recorded here and in each `projects/<name>/README.md`.
Note: `notation` and `pm` both touch `subnet-engine/runpm` — notation is
spec/format, pm is engine/build; keep briefs non-overlapping.

## Rules for every specialist session

1. Work **only inside your own worktree**. Other packages are read-only for you.
2. First job in a fresh session: read `HARD-RULES.org`, your area's `AGENT.md` /
   relevant skill, and your `projects/<name>/README.md` here. Then map how your
   package actually works end-to-end (what it is, how it is built/installed
   through the PM, where artifacts land, known traps) and post a short
   "how this package works / how to work on it" brief in chat. **No code edits
   and no builds until a task is assigned.**
3. Build/install through the package manager only — never `cargo` by hand.
4. **No builds unless the owner explicitly authorizes that specific build.**
   (Standing order from the owner; the mastermind repeats it in every dispatch.)
5. After any install, **verify the delivered binary actually contains the change**
   (e.g. `strings | grep …`, timestamps). A PM journal "already installed" skip
   silently kept a stale binary once — never trust the journal alone.
6. Keep your `projects/<name>/README.md` current: description of the project,
   how to work on it, traps, and what is done / not done.
7. No test files or test runs unless the owner says so.

## Mastermind rules

- Never edit or build anything itself. It talks features/admin with the owner and
  turns decisions into concrete tasks: goal, owning session, files/scope,
  acceptance check, and "build? only if I say so".
- Dispatch = send the exact task to the owning session (queued) or tell the owner
  which session to open — the owner must be able to watch/talk to each session.
- Owns merge-back planning across worktrees; surface conflicts, merge nothing
  silently.
- Holds the pending-threads list below and updates it as threads close.

## Pending threads (inherited, not yet done)

1. **PM install failsafe** — byte-verify delivered files after install so a
   stale/skipped install cannot stick (owner's U23 demand; code not yet written).
2. **PM self-update problems** — reported, investigated once, never concluded.
3. **`console-entry dev` manifest discovery** — doesn't read
   `runpm/manifests/subnet-ecosystem/`; currently worked around with a `/tmp`
   shim root. Fix in code.
4. **Console completion install** — completion-box code is in HEAD but the
   installed binary (Dec 20) predates it; journal-skip kept the old binary.
   Needs a journal-cleared reinstall + `strings` verification.
5. **Zellij style-engine install** — `style_engine_theme()` bridge is in HEAD
   and `zellij-utils` checked clean, but the installed zellij binary predates it.
6. **Shell subcommand completion** — commands/paths/`--help` flags complete;
   subcommands (`cargo bu<Tab>` → `build`) do not yet.
7. **`w` / console-server** — prefix exists but nothing listens on :8080;
   verify what is installed vs. what needs installing/starting.

Builds for 4–5 stay stopped until the owner authorizes them specifically.
