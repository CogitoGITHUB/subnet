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
HOT_PATH="$HOME/.local/share/state/cache/editor/target/debug/hot-path"
if [ -z "$CONSOLE_HOT_PATH_BIN" ] && [ -x "$HOT_PATH" ]; then
  CONSOLE_HOT_PATH_BIN="$HOT_PATH"; export CONSOLE_HOT_PATH_BIN
fi
exec "$EDITOR" "$@"
