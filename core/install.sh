#!/bin/sh
set -eu

ROOT=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
BIN="${PREFIX:-$HOME/.local}/bin"
TARGET="${CARGO_TARGET_DIR:-$HOME/run-cargo-target}"
CONFIG="${XDG_CONFIG_HOME:-$HOME/.config}/run"
DATA="${XDG_DATA_HOME:-$HOME/.local/share}"

if ! command -v cargo >/dev/null 2>&1; then
  echo "cargo is required; install the Rust toolchain, then rerun install.sh" >&2
  exit 1
fi

mkdir -p "$BIN" "$CONFIG" "$TARGET"
export CARGO_TARGET_DIR="$TARGET"

echo "Building subnet-pm and runpm with cached Rust crates in $CARGO_TARGET_DIR"
cargo build --release \
  --manifest-path "$ROOT/runpm/package-manager/Cargo.toml" \
  --bin subnet-pm || {
  echo "subnet-pm build failed" >&2
  exit 1
}
cargo build --release \
  --manifest-path "$ROOT/runpm/Cargo.toml" \
  --bin runpm || {
  echo "runpm build failed" >&2
  exit 1
}

cp "$CARGO_TARGET_DIR/release/subnet-pm" "$BIN/subnet-pm"
cp "$CARGO_TARGET_DIR/release/runpm" "$BIN/runpm"
printf '%s\n' "$ROOT" > "$CONFIG/pm-root"

export CONSOLE_SOURCE_ROOT="$ROOT"
export PATH="$DATA/state/prefix/runpm/current/bin:$DATA/state/prefix/subnet-pm/current/bin:$BIN:$PATH"

"$BIN/runpm" __record runpm
"$BIN/runpm" __record subnet-pm

echo "Package manager installed in $BIN; opening SubNet Ecosystem."
exec "$BIN/runpm"
