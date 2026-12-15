
## Todo / shared target cache
- Install and live mode must share one compile in state/cache/<name>/<target-dir>.
- The local export copies source target dirs (e.g. console/target-hot-path) into work/<name>. link-persist-target! now deletes such a real directory before creating the symlink, so cargo writes into the cache.
- Verified by: install editor, then live-style build (same argv, debug profile): no registry crate recompiles.
- Open idea: skip target dirs when exporting a local source (saves copy time).

## Todo / live and dev readiness
- After install, every package must be live/dev ready: source edits build through the shared cache (state/cache/<name>) without a second full compile.
- The install TUI gets live and dev columns per package, next to installed. console/entry/packages/packages-ready.rkt computes them; no TUI consumes it yet.
- Needs: definition of ready per package kind (cargo with --target-dir, racket exe), read from console.rkt do-live-one, do-live-racket, do-dev.

## Done / live and dev columns
- console/entry/packages/packages-ready.rkt computes per-package readiness, read-only: same manifest and shared cache (state/cache/<name>/<target-dir>) that console.rkt do-live-one uses.
- live column: on (current link points at live), ready (source folder exists and the built binary is in the cache, or racket package linkable), build (source ok, nothing compiled in the cache yet), no (no source folder or no cargo target dir), - (not installed).
- dev column: ready (installed and source folder exists), linked (listed in dev-links.rktd), no, -.
- Planned TUI: show both columns next to the install state, and the selected package's command (console-entry live NAME / dev NAME) on the detail line. packages-ready.rkt exists; nothing reads it yet.

## Clean start / column widths
- Clean start (planned; no script does this yet): wipes state/prefix, store, cache, work, journal, run-install-work, the packed subnet-pm and every cargo target dir inside console (found by CACHEDIR.TAG), keeping vault, manifest.rktd, events and run-compiled; install.sh then repacks subnet-pm and installs everything. Today install.sh only repacks subnet-pm and installs.
- The journal goes with work: a journal that says the export is done while work is gone skips the export and the build fails.
- TUI columns widened (state 11, live 7, dev 7, took 8) so values no longer run together.
- Todo: after the clean install every installed package must show live ready or on and dev ready. A package still on build means its compile missed the shared cache.

## Todo / real TUIs
- 1. Shell and multiplexer become real TUIs (raw mode, alternate screen, event loop, drawn cells), not rendered text.
- 2. The server must be up after install and shell start (console-entry serve, console-server ping).
- 3. The mindmap website must work through the server.
- 4. Opening a session must start the TUI apps (mux first).
- Needs read first: screen and console manifests, how both draw today, server log, mindmap site location.

## Real TUI definition (shell and multiplexer)
- Real TUI = raw mode, alternate screen, one cell grid per frame, diffed redraw, key and mouse events routed to widgets. Not text printed line by line.
- Order: 1. multiplexer (Racket, console/screen/multiplexer), 2. shell inside the multiplexer (console/console/crates/console-cli, console-tui crate). Server and website come after.
- Correction: the login shell is bash and it already starts the console shell and mux. No startup hook is needed.

## Decision / zellij fork or fix mux
- Question open: fork zellij and put our interface on it, or fix the Racket multiplexer (console/screen/multiplexer).
- mux already has PTY panes, a VT cell grid, frame compose and diffed redraw. Missing parts to be listed from mux.rkt 170-713 (input loop, mouse, alternate screen).
- Fork cost: our features (blocks, dev box, undo tree, projects, editor link) become zellij WASM plugins in Rust. Not decided yet.

## Real TUI gaps in the multiplexer
- No mouse: nothing sends ?1000/?1006, no click-to-focus, no wheel scroll, panes never get mouse events.
- Resize lags: terminal.rkt runs stty size and caches 2 s. Fix: ioctl TIOCGWINSZ through ffi, polled fast.
- Input is routed byte by byte (key-loop): arrows and mouse sequences need real event parsing.
- Bars are ANSI strings re-parsed into cells by compose-frame every refresh.
- Shell: repl.rs uses reedline read_line (a line editor); console-tui (ratatui) is only used by the tui run command.
- Decision: fix the Racket multiplexer first, shell second. Zellij fork rejected: bars, layers, blocks and navigation would be rewritten as Rust WASM plugins.

## Real TUI = widgets in a cell buffer (multiplexer)
- Problem: the chrome is text. The quit box is string rows, the bars are ANSI lines from a subprocess (bar-lines-server-shared.rkt) re-parsed into cells every refresh, pane edge labels are strings with a \u0001 separator.
- Target: one cell buffer per frame, widgets (box, label, bar, tabs, menu, dialog) draw straight into it with a rect and a style, then the existing diffed redraw (frame-diff.rkt) writes only changed cells.
- Order: 1. widget module (cells, rect, box, label, row), 2. quit dialog on it, 3. bars on it (no subprocess, no ANSI round trip), 4. pane edge labels and floats, 5. shell.
- Keep: PTY panes, pane-grid VT parser, frame-diff, key layers, layout tree.

## Widgets / step 1 (multiplexer)
- tui/widgets/widgets.rkt: widgets that draw straight into the frame cell buffer (fill, dim, text, frame, button, dialog, edge). frame-diff.rkt still sends only changed cells.
- Done: quit box is a modal dialog (dimmed backdrop, Quit/Stay buttons, tab or h t switch focus, enter chooses, n or escape stays). Pane edge labels are styled chips (server and dev markers, error count in the error colour).
- Next (step 2): bars. bar-lines-server-shared.rkt must return structured data instead of ANSI lines, and the bars, key menu, name prompt and tab boxes are drawn with widgets in the main process (no subprocess text, no re-parse in bar-cell-rows).
- Next (step 3): shell inside the multiplexer: command blocks and info boxes drawn as widgets.
- Finding: mux.rkt looks for console-server and orbit under ~/.local/share/pm/prefix, but the package manager installs under ~/.local/share/state/prefix. console.rkt prefix-dir is (data-home)/state/prefix and data-home reads XDG_DATA_HOME (console.rkt 34-41); the mux path is the stale one. This explains server shown as not installed and no orbit float at start.

## Widgets / step 2 (bars)
- The bar server (tui/bar/bar-lines-server-shared.rkt) sends data, not text rows: boxes with tabs, input, line, table and group children. bar-menu-shared.rkt gets menu-data (same choices as menu-text, as data).
- tui/widgets/bars-draw.rkt draws that data into cell rows in the main process. frame-bars.rkt returns those cell rows, compose-frame copies them. No ANSI parse of bar text, no bar-cell-rows.
- Look: current tab is a reversed chip, boxes and tables are real frames, table header bold, input shows a caret.
- Next (step 3): shell blocks and info boxes as widgets. Then the pm prefix path fix (mux looks in share/pm/prefix, pm installs in share/state/prefix).
- Done step 2: bars are widgets (data from the bar server, drawn by bars-draw.rkt).

## Plan / zellij fork
- Decision: fork zellij (v0.46.1) instead of fixing the Racket multiplexer. Edit the source directly: rebrand, style system, our UI (frames, bars), direct shell integration.
- Order: 1. clone and measure (size, toolchain, rebrand scope), 2. first build on the phone, 3. rename and theme, 4. replace bars and frame drawing, 5. shell hooks (the OSC 7701 to 7704 messages the console shell sends), 6. shell as a proper TUI, 7. bring back Racket features only if still wanted.
- Keep the Racket multiplexer in console/screen/multiplexer until the fork replaces it.

## Facts / zellij fork
- Cloned v0.46.1 into console/screen/zellij (licence MIT, keep LICENSE.md). About 500k lines of Rust; edit only: frame drawing (zellij-server/src/panes, ui), bars plugin (default-plugins/bars), escape sequence handling (panes/grid.rs, for the OSC 7701 to 7704 shell hooks).
- Rebrand: 952 files and 16253 lines mention zellij. Rename user-facing only (binary, config dir, strings, themes), keep internal crate names.
- Repo pins rust 1.95.0 and the target wasm32-wasip1 (plugins). Here: rustc 1.100.1, no rustup. First check: is the wasip1 target installed.
- First build expected about an hour (console took 69 min, orbit 52 min).

## TODO: Zellij replaces the Racket mux

He confirms each step. Keep the Racket mux until he says.
Code is under console/console (crates/console-screen, src).

1. Confirm zellij (spec zellij.rktd): shell starts, resize
   instant, orbit smooth.
2. Box view: real ratatui widgets, same look and keys, runs
   in a Zellij pane. No builds or installs on the AI side.
   a. box_frame.rs becomes a Block widget; screen_draw.rs
      (command, output, info, input, search) and the full
      input and splash in bar_view.rs use it.
   b. bars, menu (bar_view.rs), notify.rs, pair_screen.rs,
      status_bar.rs.
   Check: console pane dump looks the same before and after.
3. Redraw on events only. cli_main.rs draws every 50 ms;
   the pulse at the end of draw_screen recolors every cell.
   Pulse only the running box border.
4. Shell opens Zellij. console/src/main.rs "screen" looks in
   .local/share/pm/prefix (wrong, use state/prefix).
   enter_multiplexer in command_runner.rs is true even when
   the child fails. Keep NOCONSOLE, no nesting.
5. Restyle Zellij panes, tabs, bars like the old mux (bars
   plugin needs wasm32-wasip1).
6. Website button opens Zellij, local only. Needs feature
   web_server_capability; iframes are refused, use new tab.

## TODO: runpm (PM interface)

He confirms each step. Colors only from the style engine.
Code: console/runpm. Spec: console/state/manifests/runpm.rktd.

1. Build view: runpm dev|live NAME runs console-entry and shows
   the command box, the error box and the output box. Notifies
   at the end. Full log in TMPDIR/runpm-NAME.log.
runpm is the PM name: no argument opens the TUI (the Packages screen; the journal is one screen among packages, builds, journal, dev).
runpm screens, notation box style: packages, builds,
journal, dev. Root path file: ~/.config/run/pm-root.
Not done: apply key, verbs not verified. Update keys exist: a (update one) and u (update all) in runpm/src/main.rs.

PM fact: package-state and package-healthy? only look at
prefix-dir/NAME/current (no state/prefix fallback).
Open: dev prints FAILED on exit 0.

PM open: before and flip-link! use prefix-dir, so rollback
on a real failure is unverified.

## TODO: package definitions in .run
- New file type: literate package definition in runfile.
- The PM reads .run directly, no generated rktd.
- install.sh builds the runfile parser first.
- runpm preview renders it in the notation box view.
- runpm: open a package in the editor.
- runpm: add a package from a template, in the editor.
- Later: git repos as sources.
- Declarations stay as code, inside code blocks.
- Goal: .run replaces every .rktd package file. Today install.sh still installs both *.rktd and *.run.

## runpm
- `runpm dev NAME` builds and shows progress.
- s or / search, enter opens a box, e edit, o open, ? keys, a and u update.

## TODO: Build and History
- Parked: runpm log shows a cadr crash in console.rkt
  current-fingerprint (git-commit). Read call-with-spec
  and spec-path first.
- Replace the four tabs with two: Build and History.
- Build: the package's own stage names, each waiting, running,
  done, reused or failed. A failed stage shows its error on top.
  Crates only for Cargo.
- History: one line per past build of this package: when,
  result, duration. Raw engine log behind a key.
- Build Zellij and the shell. The shell must start Zellij, and
  Zellij must use the shell.

## Build and History views
- Tabs of an open package: definition (f), build (l),
  history (j). The old log, errors and journal tabs are gone:
  they showed the engine talking to itself.
- Build: the package own stage names (from its forge box), each
  waiting, running, done, reused or failed. A failed stage shows
  its error first. Crates appear only for cargo stages.
- History: one line per past build of this package: age,
  result, time, built or reused, or the first error. Key e
  shows the raw engine log, e again goes back.
- Code: runpm/src/views.rs. Past builds are read from
  state/events, one file per run.

## Facts / package manager CLI (state)
- Verbs (runpm/package-manager/src/entry/dispatch.rkt
  command-table): plan, lock, fetch, apply, update, activate,
  rollback, remove, hold, why, owner, verify, status, held,
  outdated; plus check and help.
- Flags: --format sexp|json, --lock, --confirm; activate
  takes --lock too.
- JSON envelope: {"name", "format", "operands", ...}
  (dispatch.rkt command-envelope).
- Env: XDG_CONFIG_HOME, XDG_CACHE_HOME, XDG_DATA_HOME, HOME
  (machine/directories.rkt); PM_TRACE=0 (narration/event-text.rkt);
  RUNPM_LIVE (process/run.rkt, process/drain.rkt);
  CONSOLE_SOURCE_ROOT, CONSOLE_RACKET_BIN, CONSOLE_PM_CLI,
  RUNFILE_BIN, PREFIX (runpm/entry/console.rkt).
- Files: <state>/events/<run-id>.jsonl, holds.rktd,
  manifest.rktd, the lockfile.
- Exit codes (errors/error-type.rkt): spec 3, resolve 4,
  fetch 5, verify 6, build 7, install 8, activate 9,
  config 78, cancelled 130, internal 70; check returns 3.
- More surfaces: MCP tools (entry/mcp-tools.rkt) and the
  doctor report (entry/doctor-report.rkt).
