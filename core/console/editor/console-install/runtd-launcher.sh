#!/bin/sh
# runtd: open a file in the Rust editor.
# The editor binary sits at bin/runtd under this launcher's prefix; this
# script is only the path to it, so nothing here is written in Racket.
SELF=$(cd "$(dirname "$0")" && pwd)
DIR=$(dirname "$SELF")
RUNTD="$DIR/bin/runtd"
if [ ! -x "$RUNTD" ] || [ "$RUNTD" = "$SELF" ]; then
  echo "runtd: the editor binary is not at $RUNTD" >&2
  exit 127
fi
export CONSOLE_ROOT="$DIR" LANG=C.UTF-8 LC_ALL=C.UTF-8
# No file named: open the folder's introduction, so `editor` alone shows
# where you are. With none there, start one.
if [ -z "$1" ]; then
  for f in README.run README.md; do
    if [ -f "$f" ]; then set -- "$f"; break; fi
  done
fi
if [ -z "$1" ]; then set -- README.run; fi
exec "$RUNTD" "$@"
