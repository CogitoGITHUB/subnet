#!/bin/sh
ROOT=$(cd "$(dirname "$0")" && pwd)
CONSOLE="$ROOT/console"
WORK="${CONSOLE_WORK:-$HOME/run-install-work}"
LOGS="$WORK/logs"
STATUS="$WORK/status"
BIN="${PREFIX:-$HOME/.local}/bin"
RACKET_DIR="${CONSOLE_RACKET_DIR:-$HOME/opt/racket-full}"
PMSRC="$ROOT/runpm/package-manager/src/entry/cli.rkt"
export RUSTC_WRAPPER=
export PLTCOMPILEDROOTS="$HOME/run-compiled"
export PATH="$RACKET_DIR/bin:$HOME/.cargo/bin:$PATH"
mkdir -p "$WORK" "$LOGS" "$BIN"
[ -e "$CONSOLE/state" ] || ln -s ../runpm "$CONSOLE/state"

banner() {
  echo
  echo "##############################################"
  echo "#### $1"
  echo "##############################################"
}

banner "STEP 0: TOOLS"
echo "root: $ROOT"
if [ ! -x "$RACKET_DIR/bin/racket" ]; then
  echo "racket missing at $RACKET_DIR/bin/racket"
  exit 1
fi
echo "racket: $RACKET_DIR/bin/racket"
if ! command -v cargo > /dev/null 2>&1; then
  echo "cargo missing, installing with system package manager"
  if command -v pacman > /dev/null 2>&1; then
    pacman -S --needed --noconfirm clang make binutils curl openssl zlib \
      sqlite ncurses libffi rust
  elif command -v pkg > /dev/null 2>&1; then
    pkg install -y clang make binutils curl openssl zlib \
      libsqlite ncurses libffi rust
  elif command -v apt-get > /dev/null 2>&1; then
    apt-get update && apt-get install -y clang make binutils curl \
      libssl-dev zlib1g-dev libsqlite3-dev libncurses-dev libffi-dev \
      rustc cargo
  else
    echo "install cargo/rust manually, then rerun"
    exit 1
  fi
fi
echo "cargo: $(command -v cargo)"
cargo --version 2>&1

banner "STEP 1: PACKAGE MANAGER AS ONE BINARY"
echo "source: $PMSRC"
if "$RACKET_DIR/bin/raco" exe -v -o "$WORK/subnet-pm" "$PMSRC"
then
  echo "raco exe: ok"
else
  echo "raco exe failed, writing a launcher instead"
fi
if [ -x "$WORK/subnet-pm" ]; then
  cp -v "$WORK/subnet-pm" "$BIN/subnet-pm"
else
  printf '%s\n' '#!/bin/sh' \
    'export PLTCOMPILEDROOTS="$HOME/run-compiled"' \
    "exec $RACKET_DIR/bin/racket $PMSRC \"\$@\"" \
    > "$BIN/subnet-pm"
fi
chmod +x "$BIN/subnet-pm"
ls -la "$BIN/subnet-pm"
if [ ! -x "$BIN/subnet-pm" ]; then
  echo "package manager not installed, stopping"
  exit 1
fi

D=${XDG_DATA_HOME:-$HOME/.local/share}
build_one() {
  N=$1
  case $N in runpm|console-entry) SR=$ROOT ;;
    *) SR=$CONSOLE ;; esac
  SD="$WORK/spec-$N"
  rm -rf "$SD"
  mkdir -p "$SD"
  SF="$ROOT/runpm/manifests/$N.run"
  [ -f "$SF" ] || SF="$ROOT/runpm/manifests/$N.rktd"
  sed 's|(local "[^"]*"|(local "'"$SR"'"|' "$SF" \
    > "$SD/${SF##*/}"
  S=$(date +%s)
  echo "building $S" > "$STATUS/$N"
  if "$BIN/subnet-pm" apply "$SD" --confirm \
    < /dev/null > "$LOGS/$N.log" 2>&1
  then R=ok
  else R=failed
  fi
  echo "$R $S $(date +%s)" > "$STATUS/$N"
}
install_rest() {
  for f in "$ROOT"/runpm/manifests/*.rktd \
    "$ROOT"/runpm/manifests/*.run; do
    [ -e "$f" ] || continue
    P=${f##*/}
    P=${P%.*}
    [ "$P" = runpm ] && continue
    # rmp is built at the end, after everything else.
    [ "$P" = rmp ] && continue
    echo "== $P"
    build_one "$P"
  done
  echo "done $T0 $(date +%s)" > "$STATUS/_all"
}

banner "STEP 2: PACKAGE MANAGER INSTALLS EVERYTHING ELSE"
rm -rf "$STATUS"
mkdir -p "$STATUS" "$HOME/.config/run"
echo "$CONSOLE" > "$HOME/.config/run/pm-root"
command -v termux-wake-lock > /dev/null 2>&1 && termux-wake-lock || true
T0=$(date +%s)
echo "running $T0" > "$STATUS/_all"
echo "building runpm first, it shows the rest"
build_one runpm
UI="$D/state/prefix/runpm/current/bin/runpm"
if [ -t 1 ] && [ -x "$UI" ] && grep -q '^ok' "$STATUS/runpm"; then
  install_rest > /dev/null 2>&1 &
  PID=$!
  CONSOLE_SOURCE_ROOT="$CONSOLE" "$UI" install "$WORK"
  if kill -0 "$PID" 2> /dev/null; then
    echo "install still running, waiting (Ctrl+C stops it)"
    trap 'trap - TERM; kill 0' INT
    wait "$PID"
    trap - INT
  fi
else
  install_rest
fi

# Last: the music player, from its own manifest.
echo "== rmp"
build_one rmp

banner "STEP 3: PATH"
PROF="$HOME/.profile"
if ! grep -q -F "# console" "$PROF" 2>/dev/null; then
  {
    echo "# console"
    echo "export PATH=\"$RACKET_DIR/bin:\$HOME/.cargo/bin:\$PATH\""
    echo "for d in \"\$HOME/.local/share/state/prefix\"/*/current/bin; do"
    echo "  [ -d \"\$d\" ] && PATH=\"\$d:\$PATH\""
    echo "done"
    echo "export PATH"
  } >> "$PROF"
  echo "PATH lines added to $PROF"
else
  echo "PATH lines already in $PROF"
fi

banner "RESULT"
OK=""
BAD=""
for f in "$STATUS"/*; do
  N=$(basename "$f")
  [ "$N" = "_all" ] && continue
  case "$(cut -d' ' -f1 "$f")" in
    ok) OK="$OK $N" ;;
    *) BAD="$BAD $N" ;;
  esac
done
echo "INSTALLED:$OK" | fold -w 66
echo "FAILED/UNFINISHED:$BAD" | fold -w 66
echo "logs: $LOGS"
echo "######## END OF INSTALL ########"
exit 0
