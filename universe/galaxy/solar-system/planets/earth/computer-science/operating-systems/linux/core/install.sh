#!/bin/sh
ROOT=$(cd "$(dirname "$0")" && pwd)
CONSOLE="$ROOT/console"
WORK="${CONSOLE_WORK:-$HOME/run-install-work}"
LOGS="$WORK/logs"
BIN="${PREFIX:-$HOME/.local}/bin"
RACKET_DIR="${CONSOLE_RACKET_DIR:-$HOME/opt/racket-full}"
PMSRC="$CONSOLE/state/package-manager/src/entry/cli.rkt"
export RUSTC_WRAPPER=
export PLTCOMPILEDROOTS="$HOME/run-compiled"
export PATH="$RACKET_DIR/bin:$HOME/.cargo/bin:$PATH"
mkdir -p "$WORK" "$LOGS" "$BIN"

banner() {
  echo
  echo "##############################################"
  echo "#### $1"
  echo "##############################################"
}

banner "STEP 0: TOOLS"
echo "root: $ROOT"
echo "console: $CONSOLE"
if [ ! -x "$RACKET_DIR/bin/racket" ]; then
  echo "racket missing at $RACKET_DIR/bin/racket"
  exit 1
fi
echo "racket: $RACKET_DIR/bin/racket"
if ! command -v cargo > /dev/null 2>&1; then
  echo "cargo missing, installing with pkg"
  pkg install -y clang make binutils curl openssl zlib \
    libsqlite ncurses libffi rust
fi
echo "cargo: $(command -v cargo)"
cargo --version 2>&1

banner "STEP 1: PACKAGE MANAGER AS ONE BINARY"
echo "source: $PMSRC"
echo "running: raco exe -v"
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
echo "#### package manager answers ####"
"$BIN/subnet-pm" --help 2>&1 | head -n 12
if [ ! -x "$BIN/subnet-pm" ]; then
  echo "package manager not installed, stopping"
  exit 1
fi

banner "STEP 2: PACKAGE MANAGER INSTALLS EVERYTHING ELSE"
OK=""
BAD=""
for f in "$CONSOLE"/state/manifests/*.rktd; do
  N=$(basename "$f" .rktd)
  echo
  echo "################ START $N ################"
  D="$WORK/spec-$N"
  RCF="$WORK/rc-$N"
  rm -rf "$D" "$RCF"
  mkdir -p "$D"
  sed 's|(local "[^"]*"|(local "'"$CONSOLE"'"|' "$f" \
    > "$D/$N.rktd"
  echo "spec: $D/$N.rktd"
  {
    "$BIN/subnet-pm" apply "$D" --confirm 2>&1
    echo $? > "$RCF"
  } | tr '\r' '\n' | tee "$LOGS/$N.log" | fold -w 66
  RC=$(cat "$RCF" 2>/dev/null)
  echo "################ END $N, exit code: $RC ################"
  if [ "$RC" = "0" ]; then
    echo "$N: INSTALLED"
    OK="$OK $N"
  else
    echo "$N: FAILED (log $LOGS/$N.log)"
    BAD="$BAD $N"
  fi
done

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
echo "INSTALLED:$OK" | fold -w 66
echo "FAILED:$BAD" | fold -w 66
echo "logs: $LOGS"
echo
echo "######## END OF INSTALL ########"
exit 0
