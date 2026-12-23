# console-orchestrator

One package that runs and coordinates the console's agents. plan.run is the
design (the harvest from twelve upstream systems and the milestones);
README.run says what the code does today.

## Shape

- Rust, JSON at every edge, fixed key order through runfile's
  `data::json` writer. Never hand-format JSON.
- `src/store.rs` is the only place that speaks the store's language: the
  `Store` trait, the `SurrealStore` (SurrealDB embedded, SurrealKV) and the
  `FileStore` fallback. Everything else takes `&mut dyn Store`.
- `src/supervisor.rs` is the only place that spawns or stops a process.
- `src/state_root.rs` is the only place that reads HOME; all state is under
  `~/.local/share/console-orchestrator` (or `$CONSOLE_ORCHESTRATOR_HOME`).
- One error type, `error::Error`, with a stable code per failure.
- Each module owns one record kind and its words in `cli.rs`; the MCP tools
  in `mcp.rs` are thin names over the same functions.

## Building and testing

- Build through the package manager, never with a bare install:
  `CONSOLE_SOURCE_ROOT=/root/subnet/subnet-engine runpm __apply console-orchestrator`,
  then `__record console-orchestrator` when it succeeds.
- `cargo test` in this folder runs the unit tests; the JSON file store is
  what most tests use, the Surreal store has its own round-trip tests.
- Keep README.run's table and command list in step with new modules and
  words, and keep `mcp::TOOLS` the full tool list the server answers.
