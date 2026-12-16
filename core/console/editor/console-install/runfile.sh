#!/bin/sh
# runfile: open a .run file in the editor, or pass a subcommand to the engine.
# With no argument it opens the introduction of the folder you are in.
# A file argument (an existing path) opens the editor; anything else is the
# runfile command, so `runfile index .` still indexes and `runfile page.run`
# edits.
SELF=$(readlink -f "$0")
CONSOLE=$(dirname "$(dirname "$(dirname "$SELF")")")
EDITOR="$CONSOLE/editor/console-install/runtd-launcher.sh"
CLI="$CONSOLE/runfile/target/debug/runfile"
if [ ! -x "$CLI" ]; then
  CLI="$(dirname "$(dirname "$CONSOLE")")/runfile/current/bin/runfile"
fi

if [ $# -gt 0 ] && [ ! -f "$1" ]; then
  exec "$CLI" "$@"
fi

if [ -z "$RUNFILE_BIN" ] && [ -x "$CLI" ]; then
  RUNFILE_BIN="$CLI"; export RUNFILE_BIN
fi
if [ -z "$CONSOLE_HOT_PATH_BIN" ] && [ -x "$HOME/run-cargo-target/debug/hot-path" ]; then
  CONSOLE_HOT_PATH_BIN="$HOME/run-cargo-target/debug/hot-path"; export CONSOLE_HOT_PATH_BIN
fi
exec "$EDITOR" "$@"
