#!/bin/sh
# Build Linux x86_64 binaries against an explicit glibc sysroot.
# Usage: scripts/build-linux-compat.sh --sysroot <dir> [--target-dir <dir>] [--release] [--cargo-args ...]
set -eu
ROOT=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
SYSROOT=""
TARGET_DIR="${CARGO_TARGET_DIR:-$ROOT/target}"
PROFILE="debug"
while [ $# -gt 0 ]; do
  case "$1" in
    --sysroot) SYSROOT="${2:?missing value}"; shift 2 ;;
    --target-dir) TARGET_DIR="${2:?missing value}"; shift 2 ;;
    --release) PROFILE="release"; shift ;;
    *) echo "unknown argument: $1" >&2; exit 2 ;;
  esac
done
if [ -z "$SYSROOT" ] || [ ! -d "$SYSROOT/lib/x86_64-linux-gnu" ] || [ ! -f "$SYSROOT/usr/lib/x86_64-linux-gnu/libc.so" ]; then
  echo "usage: $0 --sysroot <glibc-sysroot> [--target-dir <dir>] [--release]" >&2
  exit 2
fi
SYSROOT=$(CDPATH= cd -- "$SYSROOT" && pwd)
export XTERM_GLIBC235_SYSROOT="$SYSROOT"
export CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_LINKER="$ROOT/scripts/link-glibc235.sh"
export CARGO_TARGET_DIR="$TARGET_DIR"
export CARGO_INCREMENTAL=0
export PATH="$HOME/.cargo/bin:$PATH"
case "$PROFILE" in
  release) cargo build --release --locked --offline -p xterm ;;
  *) cargo build --locked --offline -p xterm ;;
esac
BIN="$TARGET_DIR/$PROFILE/xterm"
"$ROOT/scripts/verify-glibc-compat.sh" "$BIN" 2.35
