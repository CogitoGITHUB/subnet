# AI starting point
Read this first, every session, before any other read. Never guess
a path or a command: they are written here.

## ACTIVE WORK
Area: one console binary and one manifest (full merge of every package into engine-console/).
Plan: engine-console/entry/settings/tui-plan.run

When the area changes, replace only the lines inside this block.
Never add steps, results or status here. Never write what was done.

## The person
Shape works on a phone (Termux, native). He is angry about wasted
tokens. Small moves, small reads. Ask for ALL the code you need in
ONE read. Short answers, answer first, no preamble, ONE code block
per answer, lines under 70 columns. Never make him paste many
times. He may hand you only this file.

## Paths
- Folder: /root/subnet/subnet-engine, the one this file is in. Start every
  script with cd to its absolute path, one line. Relative after.
- Termux (bionic, pkg): no /tmp, /usr/local, /usr/bin or /root; use
  TMPDIR, PREFIX/bin, HOME. PREFIX is /data/data/com.termux/files/usr.
- Linux/Arch (pacman, e.g. omalauncher proot): real paths (/tmp,
  /usr/bin) and HOME; PREFIX may be unset. Prefer TMPDIR/HOME when
  portable. Never Alpine, never shroot.
- cargo/rustup may live in HOME/.cargo/bin, not on PATH in bash -c;
  on this Arch the system cargo in /usr/bin is used.
- READ ROOT-WARNING.md before touching file locks, permissions, the
  server write path or tree-file-manager: no real root here.

## Rules
- NEVER LEAVE OPEN HOLES: close a hole or side effect of your own
  work in the same script. Never leave it as a note to him.
- Read first, then patch: grep -c every anchor, abort if the count is
  not the expected one, before every edit. The build is the check.
- ALL CHANGES IN TMP FIRST: copy each file to TMPDIR, edit only the
  copies, validate them, and cp them over together only if every
  step passed. Any failure: delete the copies, touch no real file,
  print what failed. A failed build restores the saved originals.
- No git for your own work, no backups, no guessed paths, no find
  over home, no comments in code. The product uses local git always
  (commits, no remote).
- Never cat big files: tr -d "\033\r" | fold -w 70 | head -c N.
  Output shown in a terminal must wrap to the screen width.
- Script temp files go in their own folder under $TMPDIR, never
  loose names like $TMPDIR/b2: those can already be folders.
- Say what you started only when it is new: one short line, never
  recapped later. Never write a done todo line before he confirms
  on screen; delete a finished item.
- Keep plan, todo and this file compact: delete done lines at once,
  and write every decision into the plan or todo at once, so
  nothing depends on the chat. Short lines, never long prose.
- When you learn a better way to work here (a command, a path, a
  rule), write it into this file at once, as a rule. Never a log.

## Output back by clipboard
He never selects text by hand. Tee every needed output to a tmp file
and copy it:

    T=$(mktemp -d "$TMPDIR/job.XXXXXX") || exit
    trap 'rm -rf "$T"' EXIT
    ( echo "the work goes here" ) 2>&1 | tee "$T/out"
    if command -v termux-clipboard-set >/dev/null 2>&1; then
      termux-clipboard-set <"$T/out"
    else wl-copy <"$T/out" 2>/dev/null || xclip -selection clipboard <"$T/out"; fi

Quick commands (reads, small edits): copy at once, no Enter. Slow
ones (builds, installs): he leaves Termux and the copy can fail, so
before the copy line add:

    command -v termux-notification >/dev/null 2>&1 && termux-notification --title "job finished" || true
    read -r -p "press enter to copy " </dev/tty

## The system
- Shell: console, a Nushell fork in engine-console/console (workspace at
  engine-console/console/Cargo.toml). Wrap bash in bash -c "...".
- PM: subnet-pm in runpm/package-manager (moving under engine-console/).
  Manifests: runpm/manifests/*.run, now one console.run.
- install.sh bootstraps subnet-pm; the PM installs the manifest and
  adds a ~/.bashrc block so bash opens the console shell.
- Editor: engine-console/editor/editor/editor (hot-path, face, widgets,
  git-inspection); runtd is its launcher script, delivered as bin/runtd.
- Style: engine-console/style-tool/run-style plus engine-console/styles/*.style
  (the active file names the theme). Rust reads the dir from
  CONSOLE_STYLE_DIR or ~/.config/run/style-dir. Never configure a
  theme elsewhere: one edit must recolor everything.
- Settings TUI: Rust console-settings
  (engine-console/console/crates/console-settings), tabs Styles and Settings;
  console-entry runs it as `console-entry settings`, and
  engine-console/entry/settings/settings-pane.sh launches it.
  settings-catalog.toml catalogues the config surfaces.
- Server: console-server in engine-console/server, HTTP 127.0.0.1:8080.
- Screen: zellij is engine-console/screen/zellij; the shell TUI is
  engine-console/console/crates/console-screen.
- Target: ONE umbrella binary with every package linked in (in
  progress), one manifest.
- Racket is gone: no racket, raco or PLTCOMPILEDROOTS. .rkt remains
  only in engine-console/screen/multiplexer as an interface reference, to
  be deleted.

## Build
- Only through the PM. From the root, ./install.sh bootstraps
  subnet-pm and installs everything from the manifest.
- console-entry: status, live NAME, dev NAME, update [--dry], apply,
  serve/stop, devmode on|off, screen, edit, editor, state, settings.
- subnet-pm: apply, plan, lock, fetch, status, verify, update,
  activate, rollback, remove, hold, why, owner, held, outdated.
- NEVER cargo by hand. Run from the console root or set
  CONSOLE_SOURCE_ROOT=engine-console. engine-console/state links to ../runpm.

## PM work — how not to break it
- Read the manifest, `subnet-pm status`, `subnet-pm plan`, and the
  actual process/log before changing PM behavior. Never guess which
  binary or package state is active.
- Use one package manager: inspect with `status`/`plan`, apply with
  `subnet-pm apply` or the `runpm` TUI, then verify. Do not add a
  second updater or bypass the manifest.
- Never run Cargo by hand to test a PM update. Test self-update through
  the PM's own update flow. On this phone run it asynchronously with an
  `echo` completion marker; do not synchronously wait or poll.
- PATH can select stale console-prefix binaries. For self-update and
  relaunch, use the standalone
  `~/.local/share/state/prefix/subnet-pm/current/bin/subnet-pm` and
  `~/.local/share/state/prefix/runpm/current/bin/runpm` explicitly.
- The build log follows the selected package. Select the PM package
  before opening its log and retarget it when the update queue advances.
- `building`/`0 crates` does not mean Cargo ran. Check the package
  log; scan, cleanup and export happen first. Local pinning and export
  must share exclusions, including generated `target-*` folders.
- Installed packages can deliver into `engine-console/current`; check manifest
  delivery targets. A missing fingerprint is `untracked`, not `changed`.
- In the update popup, Enter updates now, Space cancels, and no input
  updates after five seconds while opening the PM package log.

## Tests
- Recorded test files are never hand-edited: delete and re-record
  with runtd record NAME KEYS.
- One test, from engine-console/editor/editor: runtd test --level N
  --only FILEBASE (FILEBASE = test file name without .run). Never
  the full level 2 or 3 suite unless he asks.

## Making a package
One file per package: runpm/manifests/NAME.run, boxes "X start" to
"X end": title, summary, description, identity, origin, forge
(stages of cargo commands), deliver (FROM -> TO or tree), proof,
notes. Build one: console-entry dev NAME.
