#!/bin/sh
SELF=$(cd "$(dirname "$0")" && pwd)
DIR=$(dirname "$SELF")
PREFIX=$(dirname "$(dirname "$DIR")")
CLI="$DIR/editor/editor/entry/cli.rkt"
RACKET="${CONSOLE_RACKET_BIN:-$HOME/opt/racket-full/bin/racket}"
RUNFILE="$PREFIX/runfile/current/bin/runfile"
if [ -z "$RUNFILE_BIN" ] && [ -x "$RUNFILE" ]; then RUNFILE_BIN="$RUNFILE"; export RUNFILE_BIN; fi
if [ -z "$CONSOLE_HOT_PATH_BIN" ]; then CONSOLE_HOT_PATH_BIN="$DIR/bin/hot-path"; export CONSOLE_HOT_PATH_BIN; fi
if [ -z "$CONSOLE_FACE" ]; then CONSOLE_FACE=1; export CONSOLE_FACE; fi
export PLTCOMPILEDROOTS="$HOME/run-compiled" CONSOLE_ROOT="$DIR" LANG=C.UTF-8 LC_ALL=C.UTF-8
case "$1" in
update|test|docs|trace|record|record-module) exec "$RACKET" "$CLI" "$@" ;;
esac
# No file named: open the folder's introduction, so `editor` alone shows
# where you are instead of an empty page.
if [ -z "$1" ]; then
  for f in README.run README.md; do
    if [ -f "$f" ]; then set -- "$f"; break; fi
  done
fi
if [ -z "$1" ]; then exec "$RACKET" "$CLI" edit; fi
exec "$RACKET" "$CLI" edit "$1"
