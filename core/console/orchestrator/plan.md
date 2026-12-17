# console/orchestrator

Vendored Rust orchestration projects plus our own glue, so the console can
run and coordinate many agents across phones, computers and VMs.

## Tree

```
console/orchestrator/
  UPSTREAM.md        table: package, repo, commit, date, license
  update.sh          pull each upstream to its latest release, rewrite UPSTREAM.md
  hcom/              upstream clone (agent bus, opencode-aware)
  cccc/              upstream clone (group ledger coordination)
  ralph-orchestrator/  upstream clone (unattended loops)
  agent-of-empires/  upstream clone (persistent sessions, worktrees, dashboard)
  jcode/             upstream clone (Rust agent harness)
  Codewhale/         upstream clone (Rust coding agent)
  rivet/             upstream clone (agent workload orchestrator)
  nasiko/            upstream clone (agent runtime)
  windmill/          upstream clone (workflow platform)
  chidori/           upstream clone (durable agent runs)
  AutoAgents/        upstream clone (multi-agent framework)
  adk-rust/          upstream clone (agent dev kit)
  orc/               ours: the glue (bus, ledger, API, CLI)
```

`console/ai/opencode/` holds the OpenCode source (the agent running today),
kept so it is never lost. Upstream clones stay pristine; only `orc/` is ours.

## Layers

1. **Bus (per machine):** unix socket in `~/.local/state/console/orchestrator/`
   with `orc agent register|list|send|watch|spawn`, hcom-compatible, works
   offline inside zellij panes.
2. **Ledger:** append-only records of messages, tasks and agent state
   (cccc model), replayable and hash-chained.
3. **API:** console-server (127.0.0.1:8080) gains `/api/agents`, `/api/mail`,
   `/api/tasks` beside the existing terminal sessions + WS pty bridge.
4. **Views:** zellij session rail and inbox, shell boxes, web terminal.
5. **Mesh (when a second machine exists):** peer nodes over the LAN with the
   same API; tasks leased so any phone/VM/computer can claim work; ledger
   replicated. Coordinator on top only when needed (rivet/nasiko patterns).

## Update flow

`./update.sh` fetches each upstream, fast-forwards to the latest release tag,
rewrites UPSTREAM.md, and leaves our `orc/` untouched. Target dirs are
excluded from the console source export.

## Build policy

Nothing is built until the running pieces are done; then each upstream binary
enters `runpm/manifests/console.run` as one stage, built one at a time.
