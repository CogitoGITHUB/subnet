# console/orchestrator

Vendored orchestration projects plus our own glue, so the console can run and
coordinate many agents across phones, computers and VMs.

The rule for everything here: **Rust and JSON only.** Every system is either
already Rust or is reduced to its Rust core; every config file, state file and
interchange payload is JSON; no system keeps speaking its own config language at
runtime. `orc/` is the one layer that translates between runfile's JSON shape
and each system's JSON.

## Tree

```
console/orchestrator/
  plan.md            this file
  hcom/              upstream clone (agent bus, opencode-aware)
  chidori/           upstream clone (durable agent runs)
  cccc/              upstream clone (group ledger coordination)
  ralph-orchestrator/  upstream clone (unattended loops)
  agent-of-empires/  upstream clone (persistent sessions, worktrees, dashboard)
  rivet/             upstream clone (agent workload orchestrator)
  nasiko/            upstream clone (agent runtime)
  Codewhale/         upstream clone (Rust coding agent)
  jcode/             upstream clone (Rust agent harness)
  AutoAgents/        upstream clone (multi-agent framework)
  adk-rust/          upstream clone (agent dev kit)
  windmill/          upstream clone (workflow platform)
  orc/               ours: the glue (bus, ledger, API, CLI, adapters)
```

`console/ai/opencode/` holds the OpenCode source (the agent running today),
kept so it is never lost. Upstream clones stay pristine; only `orc/` is ours.
`UPSTREAM.md` and `update.sh` described below do not exist in the tree yet;
they are part of the work, not of the current state.

## The JSON contract

runfile (`console/runfile`) is the notation engine and the owner of the JSON
shape. Its machine surface is `data/json.rs` (`JsonValue`, `JsonObject` as an
ordered entry list, so key order is fixed and stable), exposed by
`entry/mcp.rs` as `runfile_parse`, `runfile_validate`, `runfile_query`,
`orchestration_read`, `orchestration_state` and `orchestration_render`.
`orchestration/` already holds the elements this whole tree is about:
`agent.rs`, `task.rs`, `session.rs`, `state.rs`, plus `document.rs` and
`field.rs`.

So the canonical model is not invented here: it is runfile's four
orchestration elements. An orchestrator system is integrated when it can

- be described as runfile `agent` / `task` / `session` / `state` elements,
- read its config as JSON produced from those elements, and
- write its state back as JSON that `orchestration_state` can report.

One JSON shape serves CLI, MCP, skills and plugins, with a fixed key order.

## The shared adapter layer

`orc/` is one Rust crate with a small library and a binary:

- `orc-contract`: the canonical types (`Agent`, `Task`, `Session`, `State`,
  `Event`) with serde, serialized in runfile's fixed key order.
- `orc-adapter`: one trait, one module per system.

```rust
pub trait Adapter {
    fn id(&self) -> &'static str;          // "hcom", "cccc", ...
    fn capabilities(&self) -> &'static [Capability];
    fn import(&self, input: JsonValue) -> Result<Document, AdapterError>;
    fn export(&self, document: &Document) -> Result<JsonValue, AdapterError>;
    fn state(&self, root: &Path) -> Result<State, AdapterError>;
}
```

Rules that keep it honest:

- Policy lives in one pure place (`orc-adapter/src/policy.rs`) as total
  predicates; the choke points (CLI dispatch, MCP dispatch, supervisor spawn)
  refuse with messages, never silently.
- Read is free; mutate needs a human. `orc read`, `orc state`, `orc list` never
  prompt. `orc start|stop|send|apply` ask, and the engine re-checks.
- No adapter holds its own config format. Each one has `to_system` and
  `from_system` functions over JSON only; YAML/TOML/SQLite readers exist only in
  the import path of a migration command, never at runtime.
- Every adapter has golden JSON fixtures: a sample of the system's own config
  and state, committed under `orc/fixtures/<system>/`, plus the expected
  canonical JSON.

CLI: `orc agent|task|session|state|adapter|mcp`. MCP: `orc mcp`, mirroring
runfile's tool names so an agent sees one vocabulary.

## Console integration

Each integrated system plugs in at four places:

1. **CLI** - `orc <system> ...` subcommands, JSON out.
2. **MCP** - `orc mcp` exposes the same operations as runfile tool names.
3. **Boxes** - console-screen boxes read state through `orc state --json`;
   one box per view (agents, tasks, inbox), no direct file reads.
4. **PM manifest** - one stage per delivered binary in
   `runpm/manifests/console.run`, built one at a time, never `cargo` by hand.

Layers (kept from the earlier plan, still the target shape):

1. **Bus (per machine):** unix socket in `~/.local/state/console/orchestrator/`
   with `orc agent register|list|send|watch|spawn`, hcom-compatible, works
   offline inside zellij panes.
2. **Ledger:** append-only JSON records of messages, tasks and agent state
   (cccc model), replayable and hash-chained.
3. **API:** console-server (127.0.0.1:8080) gains `/api/agents`, `/api/mail`,
   `/api/tasks` beside the existing terminal sessions and WS pty bridge.
4. **Views:** zellij session rail and inbox, shell boxes, web terminal.
5. **Mesh (when a second machine exists):** peer nodes over the LAN with the
   same API; tasks leased so any phone/VM/computer can claim work; ledger
   replicated. Coordinator on top only when needed.

## Adoption order

Most value for least work first, roughly by build weight (Cargo.lock package
count) corrected for how directly a system already matches the target shape.

| # | System | Lock pkgs | Effort | Verdict |
|---|--------|-----------|--------|---------|
| 1 | hcom | 333 | small | keep |
| 2 | chidori | 444 | medium | adapt |
| 3 | cccc | 719 | medium | keep |
| 4 | ralph-orchestrator | 540 | medium | adapt |
| 5 | agent-of-empires | 650 | medium | adapt |
| 6 | rivet | 684 | large | adapt |
| 7 | nasiko | 691 | large | adapt |
| 8 | Codewhale | 907 | large | keep |
| 9 | jcode | 1032 | large | adapt |
| 10 | AutoAgents | 1173 | medium | keep |
| 11 | adk-rust | 1771 | large | adapt |
| 12 | windmill | none (78 backend crates) | large | drop |

Adjustments to pure size order: cccc moves ahead of ralph and aoe because its
daemon, MCP server and JSON state already match the console shape; AutoAgents
moves past jcode and Codewhale because it is a library with no runtime to port;
windmill goes last and is dropped from the runtime set.

---

## 1. hcom

**What it is.** An agent bus: independent coding agents in different terminals
and machines message each other, watch activity, react to events and launch
more agents. One Rust binary (`hcom/src/main.rs`), one crate.

**Config and state today.** `config.toml` (40 refs) plus `hcom.toml` and
`cli-config.json`; state in SQLite through `rusqlite` (`src/db/`), with
`launched_pids.json` beside it; per-agent integration files (`settings.json`,
`hooks.json`, `plugin.json`) written into Claude, Copilot, Hermes and opencode
plugin dirs. Non-Rust: `package.json`, `pyproject.toml`, shell scripts under
`scripts/`, a few TS files, `justfile`, `rust-toolchain.toml`.

**What must change.**

- Config: `config.toml` -> `config.json` read by one serde struct; the TOML
  reader stays only in `orc hcom import`.
- State: SQLite -> append-only JSON ledger files (or a JSON Lines log plus a
  rebuilt index in memory). Messages are the ledger; the index is derived.
- Hooks: one JSON file per agent integration, generated from the canonical
  document, not hand-written TOML/JSON fragments.
- Non-Rust: delete the npm and Python packaging (`package.json`,
  `pyproject.toml`) and the shell installers once the console ships it; keep
  the plugin manifests as JSON data.
- Integration: hcom is the bus adapter, so `orc` speaks hcom's protocol
  directly (socket + JSON messages) and `orc agent register|list|send|watch`
  are thin wrappers. Register `agent`/`session` elements in runfile; each
  message is a `state` event.

**Effort:** small. **Risk:** low - it is the already-proven build on this phone
(`RUSTC_WRAPPER=sccache`, `mold`), and its protocol is the bus we want.
**Verdict:** keep, and make it the first integrated adapter.

**Build/test.** `cargo nextest` with sccache and mold on a fresh target dir;
fixtures: a real `config.toml` + a SQLite snapshot converted to the expected
ledger JSON, replayed as a test.

## 2. chidori

**What it is.** Durable agent runs: checkpoint, replay, resume. Agents are
written as async TypeScript, every side effect recorded, running on a Rust core
(`crates/chidori`, `crates/chidori-js` - a pure-Rust JS engine with
deterministic replay, `crates/chidori-wasm`, `crates/test262-runner`).

**Config and state today.** JSON already: `manifest.json`, `checkpoint.json`,
`lease.json`, `cas.json`, `input.json`/`output.json`, `runtime.snapshot.json`,
`signals/inbox.json`, stored under `.chidori/` with a `cellstore`;
`chidori.app.yml` is the YAML entry config. Non-Rust: the TS DSL and SDK
(`sdk/`, 169 js + 80 ts), a Python set, `mise.toml`, `hk.pkl`, the website.

**What must change.**

- Config: `chidori.app.yml` -> `chidori.app.json`, same fields.
- Agents: TS agent sources -> Rust agent crates using the existing core API.
  The pure-Rust JS engine stays as a sandbox for untrusted tool snippets, but
  it is no longer the way an agent is written.
- State: already JSON; move the root to
  `~/.local/state/console/orchestrator/chidori/` and add a schema version.
- Integration: a run maps to a runfile `session`, its steps to `task`, its
  checkpoint to `state`. `orc chidori run|resume|replay|state`.

**Effort:** medium. **Risk:** medium - porting the TS DSL surface is the work;
the durable core is Rust and JSON already. **Verdict:** adapt.

**Build/test.** nextest on `chidori` + `chidori-js` (test262 runner excluded
from the default stage); replay fixtures: recorded runs replayed to the same
JSON output.

## 3. cccc

**What it is.** Group coordination for coding agents - "coordinate your coding
agents like a group chat": agents in one Group split work, review each other,
every message stays on the record.

**Config and state today.** `group.yaml` (59 refs) for group config;
JSON state already everywhere: `state.json`, `owned.json`,
`state/capabilities/runtime.json`, `ccccd.addr.json`,
`owned-process-groups.json`, `settings.json`. Rust workspace with
`cccc-contracts`, `cccc-core`, `cccc-runtime`, `cccc-client`, `cccc-daemon`,
`cccc-mcp`, `cccc-web`, `cccc-notebooklm`, `cccc-cli`. Non-Rust: TS/TSX web
frontend (949 ts + 809 tsx), 45 Python files (the `cccc-pair` PyPI package and
tests), `docker/`, `pyproject.toml`.

**What must change.**

- Config: `group.yaml` -> `group.json`.
- Frontend: the TS/TSX web UI is replaced by console-server views (or kept
  only as a static asset until the console views exist). No JS runtime in the
  delivered path.
- Python: drop `cccc-pair`; it duplicates what `cccc-cli` + `cccc-mcp` do.
- State: already JSON; point it at
  `~/.local/state/console/orchestrator/cccc/` and version it.
- Integration: `cccc-daemon` is a natural fit beside console-server; its MCP
  tool list (`resources/mcp_tools.json`) is merged into `orc mcp`. Group
  members are `agent` elements, group messages are ledger events.

**Effort:** medium. **Risk:** low-medium - the hard part (daemon, MCP, state)
is Rust and JSON; only the web UI and the PyPI package are foreign.
**Verdict:** keep the daemon/MCP/runtime, adapt by dropping the UI and Python.

**Build/test.** nextest per crate (`cccc-core`, `cccc-runtime`,
`cccc-contracts` first); golden fixtures for `group.yaml` -> `group.json` and
for a state snapshot.

## 4. ralph-orchestrator

**What it is.** Unattended agent loops: a hat-based prompt loop that drives
different agent CLIs (claude, codex, gemini, opencode and more) until a task is
done, with a TUI, a web server and a Telegram bridge.

**Config and state today.** YAML is the whole config surface - `ralph.yml`
(223 refs) plus many variants (`ralph.bot.yml`, `ralph.qa.yml`,
`ralph.reviewer.yml`, `hats.yml`, `topology.toml`, `autoloops.toml`,
`devenv.yaml`, `mkdocs.yml`). Runtime state in `.ralph/` as a mix of markdown
(`agent/*.md`, `memories.md`, `handoff.md`, `decisions.md`) and JSON
(`urgent-steer.json`, `telegram-state.json`, `api/robot-question.json`).
Workspace: `ralph-proto`, `ralph-core`, `ralph-adapters`, `ralph-tui`,
`ralph-cli`, `ralph-bench`, `ralph-e2e`, `ralph-telegram`, `ralph-api`.
Non-Rust: `Dockerfile`, `docker-compose.yml`, `package.json`, TS for docs/site,
`backend/ralph-web-server`.

**What must change.**

- Config: every `ralph*.yml` and `*.toml` -> one `ralph.json` with a schema;
  a `orc ralph import` converts old files. Hats become JSON objects.
- State: `.ralph/agent/*.md` -> structured JSON records (`decisions`,
  `memories`, `handoff`), so a session can be replayed and queried.
- Backends: each agent CLI adapter launches an external binary; in the console
  they launch through `orc` (hcom bus), not by shelling to arbitrary CLIs.
- Non-Rust: drop docker/compose and the TS site; keep `ralph-web-server` only
  if it is Rust (verify before keeping), else drop it in favour of console-server.
- Integration: a loop is a runfile `task` with a `session` per iteration;
  hat transitions are `state` events. `orc ralph run|status|halt`.

**Effort:** medium. **Risk:** medium - the config surface is huge and every
YAML variant must be converted without losing behavior. **Verdict:** adapt.

**Build/test.** nextest on `ralph-core` and `ralph-proto` first, `ralph-e2e`
behind a feature; cassette-based tests (`cassettes/`) stay for network calls.

## 5. agent-of-empires

**What it is.** A terminal session manager for AI coding agents: persistent
sessions (tmux), git worktrees, groups, a TUI dashboard, a daemon and a plugin
API (`aoe` binary, `agent-of-empires` crate, workspace with `aoe-plugin-api`,
`aoe-daemon-client`, `aoe-settings-derive`, `xtask`, `aoe-featured-pins`).

**Config and state today.** `config.toml` (399 refs), `aoe-plugin.toml`,
`state.toml`, `sessions.json`, `groups.json`, `settings.json`, `auth.json`,
`mcp.json`; root `.agent-of-empires/` (`config.toml`). Non-Rust: TS/TSX (869 ts
+ 614 tsx) web dashboard, `assets/`.

**What must change.**

- Config: `config.toml` + `aoe-plugin.toml` + `state.toml` -> JSON
  (`config.json`, `plugins.json`, `state.json`); settings derive macro reads
  JSON.
- Session backend: tmux is an external binary; in the console, sessions become
  zellij/console-screen panes, with tmux kept only as an optional external.
- Frontend: TS dashboard -> console-screen boxes over `orc state --json`.
- Integration: each managed agent is an `agent` element, each worktree session
  a `session`, the dashboard reads `state`. `orc aoe add|list|attach|kill`.

**Effort:** medium. **Risk:** medium - tmux coupling and the large settings
surface. **Verdict:** adapt.

**Build/test.** nextest on the root crate and `aoe-plugin-api`; fixture: the
shipped `config.toml` -> expected `config.json`.

## 6. rivet

**What it is.** A workload/actor orchestrator: a Rust engine (api, cluster,
sqlite/postgres storage, workflow, actors) with SDKs for defining and running
durable actors, plus a cloud/self-host control plane.

**Config and state today.** Engine config through its own TOML/env schemas
(`engine/packages/config`, `cluster-config`), deployment via Terraform JSON
(`terraform.tfvars.json`), YAML helm values, `cluster.json`; state in the
engine's database. Rust workspace of ~dozens of packages
(`auth-jwt`, `auth-policy`, `api-peer`, `api-public-shim`, `cli`, `config`,
`cluster-config`, `depot-worker`, ...). Non-Rust: pnpm workspace
(`package.json`, `pnpm-lock.yaml`, `pnpm-workspace.yaml`), TS SDK
(`rivetkit-*`), `docker/`, docs.

**What must change.**

- Config: engine TOML/env -> `rivet.json` per node; cluster topology in JSON.
- SDKs: TS/Python SDKs are not shipped; the Rust SDK (`rivetkit-rust`) is the
  one interface. Actors are Rust crates.
- State: engine DB is fine internally, but every state the console reads or
  writes is exported as JSON (`orc rivet state`), and the ledger mirrors task
  leases as JSON.
- Deployment: Terraform/helm YAML are dropped; local single-node JSON config
  only. No docker in the delivered path.
- Integration: a workflow is a runfile `task`, an actor run a `session`, a
  lease a `state`. `orc rivet up|status|submit`.

**Effort:** large. **Risk:** high - a real distributed engine with a big
config surface; prune to single-node first. **Verdict:** adapt (engine only,
single node).

**Build/test.** nextest on `config`, `cluster-config`, `workflow` before the
whole engine; use sccache+mold on the fresh target dir; keep upstream
`Cargo.lock`.

## 7. nasiko

**What it is.** An agent runtime ("Nasiko Runtime"): hosts agents, serves them through a
server, manages secrets, sessions, pricing and an event store; ships a set of
ready-made agents and an ACP client/proxy.

**Config and state today.** `AgentCard.json`, `session.json`, `run.json`,
`.nasiko/agent.json`, `config.toml`, `hooks.json`, `settings.json`; SQL
migrations (138 sql files) for the store; `docker-compose.yml`,
`docker-compose.infra.yml`, `docker-compose.desktop.yml` for postgres and
friends. Rust workspace (`auth`, `compress`, `config`, `secrets`,
`observability`, `pricing`, `event-store`, `runtime`, `react-agent`, ..., plus
`server/`, `cli/`). Non-Rust: TSX/TS UI (`ui/`), 112 Python files, Go agent
files (`agents/*/mcp.go`), SQL.

**What must change.**

- Config: TOML -> JSON (`nasiko.json`); secrets stay out of the file (env or the
  console vault).
- Infra: docker-compose is dropped; the event store runs on SQLite (JSON
  export) for single-node, postgres optional. No container in the delivered path.
- Agents: Python and Go agents are ported to Rust agents or dropped; the Rust
  `react-agent` is the template.
- UI: TSX -> console boxes.
- State: SQL -> JSON export per table the console reads (`orc nasiko state`).
- Integration: agents are `agent` elements, runs are `session`/`task`, the
  AgentCard is the `agent` element's fields.

**Effort:** large. **Risk:** high - the docker+SQL+multi-language mix is the
biggest foreign surface after windmill. **Verdict:** adapt the runtime and
server, drop the compose infra and non-Rust agents.

**Build/test.** nextest on `config`, `event-store`, `runtime` first; SQL
migrations become a JSON seed fixture for tests.

## 8. Codewhale

**What it is.** An open-source coding agent written in Rust, usable in a
desktop app or a terminal; works with any model, splits work across agents, has
extensions.

**Config and state today.** `config.toml` (756 refs), `settings.toml`,
`plugin.toml`, `mcp.json`, `plugin.json`, `secrets.json`, `custom-config.toml`,
state under `.codewhale/`. Workspace with `cli`, `tui`, `engine`, `core`,
`config`, `commands`, `app-server`, `app-server-protocol`, `mcp`, `memory`, ...
Non-Rust: TS extensions (559 ts + 222 mjs), `Dockerfile`, `package.json`,
`action.yml`, `config.example.toml`, docs.

**What must change.**

- Config: all TOML -> JSON, one `codewhale.json` with a schema and a migration
  command.
- Extensions: the TS extension runtime is removed or reduced to JSON-declared
  extensions executed by built-in Rust extension points.
- State: `.codewhale/` (some JSONL like recordings) -> JSON files with a
  version; keep the recording format as JSON Lines where it is a stream.
- Integration: it is a harness, so it plugs in as an agent backend behind
  `orc` (like jcode), not as another bus. Sessions map to runfile `session`,
  tool calls to `task`, config to `agent`/`state` fields. `orc codewhale run`.

**Effort:** large. **Risk:** medium-high - a full agent with a TOML config
surface and a TS extension system. **Verdict:** keep (it is Rust and useful),
adapt config and extensions.

**Build/test.** nextest on `config` and `core`; cucumber/integration tests in
`tui` behind a feature; one golden `config.toml` -> `config.json` fixture.

## 9. jcode

**What it is.** A high-performance coding-agent harness in Rust: a TUI agent
runtime with many crates (`jcode-agent-runtime`, `jcode-app-core`,
`jcode-tui`, `jcode-harness-api`, `jcode-harness-api-server`,
`jcode-serverless`, ...).

**Config and state today.** `config.toml` (57 refs), `auth.json`,
`mcp.json`, `.mcp.json`, `sessions-index.json`, `manifest.json`, `.jcode/`
(`auth/`, release metadata, command output logs). Non-Rust: 194 Python files
(scripts/repro), 99 shell scripts, `flake.nix`, packaging.

**What must change.**

- Config: TOML -> JSON (`jcode.json`), auth stays in the console vault
  (`auth.json` is already JSON but must not hold plaintext secrets).
- Sessions: `sessions-index.json` plus session files -> one JSON index with
  versioned session records under the orchestrator state root.
- Scripts: python/shell tooling is dev-only; remove from the delivered tree.
- Integration: harness backend behind `orc` next to Codewhale; the harness API
  server's protocol is JSON already, so the adapter is mostly type mapping
  (`agent`, `session`, `task`, `state`).

**Effort:** large. **Risk:** medium - many crates, but JSON and Rust throughout.
**Verdict:** adapt.

**Build/test.** nextest per crate starting with `jcode-base` and
`jcode-agent-runtime`; no full-workspace test run.

## 10. AutoAgents

**What it is.** A multi-agent framework library in Rust: agents, LLM
providers, tools, guardrails, memory, telemetry, derive macros
(`autoagents-core`, `autoagents-llm`, `autoagents-protocol`,
`autoagents-guardrails`, `autoagents-telemetry`, `autoagents-toolkit`,
`autoagents-qdrant`, ...).

**Config and state today.** Almost no config files: a library with
`secrets.json`, `memory.json` and example JSON. Non-Rust: Python bindings
(`bindings/`, 51 py), a Makefile, `lefthook.yml`, a test Dockerfile.

**What must change.**

- It is a library: no runtime config to convert. Any builder config it gains
  in `orc` is JSON.
- Python bindings are dropped (Rust-only).
- Integration: `orc` may use its agent/tool abstractions internally behind the
  adapter trait, but it must not define the wire format - runfile's JSON does.

**Effort:** medium (integration only). **Risk:** low - nothing to port.
**Verdict:** keep as a library dependency.

**Build/test.** nextest on `autoagents-core` and the derive compile-fail
tests; it is pulled in as a dependency, not built as a stage of its own unless
a binary appears.

## 11. adk-rust

**What it is.** An agent development kit for Rust: core, agent, model, tool,
runner, server, session, artifact, memory, auth, A2A/ACP protocol crates,
sandbox, payments, browser, audio, a site generator and a Tauri desktop tray
(`adk-desktop`). The largest tree here.

**Config and state today.** TOML config: `.adk/harness.toml`, `harness.toml`,
`site.toml`, `adk-deploy.toml`; JSON: agent cards (`agent-card.json`,
`awp.json`), `charter.draft.json`, `config.json`, tokenizer files; HTML site
output; many PNGs. Rust workspace with ~dozens of `adk-*` members.

**What must change.**

- Config: harness/site/deploy TOML -> JSON.
- Desktop: `adk-desktop` (Tauri 2 over a web home) is dropped or reduced to a
  Rust-only tray; no webview shell in the delivered path.
- Site: HTML generation stays as output data, but the template input is JSON.
- Integration: cherry-pick the crates the console needs (`adk-core`,
  `adk-session`, `adk-artifact`, `adk-runner`, `adk-server`) as library
  dependencies; its server is not deployed beside console-server. Session
  state maps to runfile `session`/`state`.

**Effort:** large. **Risk:** medium - mostly selection, not porting.
**Verdict:** adapt selectively (do not build the whole workspace).

**Build/test.** nextest only on the selected crates; never the full workspace.

## 12. windmill

**What it is.** A self-hostable workflow platform: scripts become UIs, APIs and
cron jobs, composed into flows, data pipelines and AI agents.

**Config and state today.** A Rust backend with a 78-member workspace
(`backend/`, `windmill-api-*`, `windmill-worker-*`, ...), a Svelte frontend
(2214 svelte + 1739 ts), 1594 SQL files, 3613 JSON files (generated OpenAPI and
assets), `Dockerfile`, `docker-compose.yml`, Caddyfile, plus a `debugger`, a
`cli`, a `chat-sdk` and examples. No root Cargo.lock.

**What must change to meet the rule.** Essentially everything outside the
backend: the Svelte UI, the docker deployment, the SQL schema, the multi-language
script workers. Keeping it would mean rewriting its UI and its execution model,
and its value (a general workflow platform) overlaps with what `orc` + runfile
already do for this console.

**Effort:** large. **Risk:** high. **Verdict:** drop from the runtime set.
Keep the clone as a reference for workflow/worker patterns only; do not build
it, do not add it to the manifest.

**Build/test.** none. If ever revisited, `backend` nextest on `windmill-common`
and `windmill-queue` only.

---

## Shared adapter layer: orc/

```
orc/
  Cargo.toml
  src/
    main.rs            CLI entry (orc ...)
    cli.rs             subcommands, JSON out, fixed key order
    mcp.rs             MCP server mirroring runfile tool names
    contract/
      mod.rs           Agent, Task, Session, State, Event
      json.rs          fixed-key-order object builder (same shape as runfile)
      error.rs         AdapterError with codes, not prose
    policy.rs          pure total predicates: can_read, can_mutate, needs_human
    supervisor.rs      spawn/stop children, one choke point, refuses with a message
    state_root.rs      ~/.local/state/console/orchestrator/ (ONLY place that reads HOME)
    adapters/
      mod.rs           the Adapter trait + registry
      hcom.rs
      chidori.rs
      cccc.rs
      ralph.rs
      aoe.rs
      rivet.rs
      nasiko.rs
      codewhale.rs
      jcode.rs
      autoagents.rs
      adk.rs
  fixtures/<system>/   input config/state samples + expected canonical JSON
  patches/             per-upstream Rust patches (config -> JSON), applied by update.sh
```

- One scope seam for environment: `state_root.rs` is the only module reading
  `HOME`; everything else takes a `&Path`.
- Upstream patches live in `orc/patches/<system>/` and are applied by
  `update.sh` after fast-forwarding a clone; clones stay pristine in git terms
  (patched, never edited by hand).
- Adapter tests are pure: JSON in, canonical JSON out, no processes, no
  network. Process tests live behind `--features process`.
- The MCP surface is the runfile surface: `orchestration_read`,
  `orchestration_state`, `orchestration_render` plus per-system tools named
  `orc_<system>_<verb>`, all with the same JSON envelope.

## Build and test strategy

- One shared target dir (`/root/run-cargo-target`) where a build is warm;
  `sccache` as `RUSTC_WRAPPER` and `mold` as linker only for fresh target dirs,
  because the wrapper and linker flags are part of cargo's fingerprint and
  would invalidate warm artifacts.
- `cargo nextest` for tests, `bacon` for watch loops, `just` for task lines.
- Debug shell builds are ~53 minutes on this phone: run long builds in the
  background, never poll them.
- Keep every upstream `Cargo.lock`; the console manifest pins each stage.
- Build order follows the adoption order; a stage is merged into
  `runpm/manifests/console.run` only after its adapter fixtures pass.

## Package-manager manifest

Each delivered binary is one stage in `runpm/manifests/console.run`, built one
at a time: `orc` first, then `hcom`, `chidori`, `cccc`, `ralph`, `aoe`, and so
on. Libraries (AutoAgents, selected adk crates) are dependencies of `orc`, not
stages. windmill is absent.

## Update flow

`./update.sh` fetches each upstream, fast-forwards to the latest release tag,
re-applies `orc/patches/<system>/`, rewrites `UPSTREAM.md`, and leaves our
`orc/` untouched. Target dirs are excluded from the console source export.
(Both files are still to be written; see the Tree note.)

## Open questions

- Whether Codewhale and jcode both stay as harness backends or one is picked
  once `orc` runs them side by side.
- Whether rivet is pruned to single-node JSON or replaced entirely by the
  `orc` ledger once the mesh layer exists.
- Whether cccc's web UI is dropped immediately or kept as a static fallback
  until console-screen boxes cover it.
