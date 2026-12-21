#!/bin/sh
# Explicit glibc 2.35 compatibility linker for Linux x86_64 builds.
# Requires XTERM_GLIBC235_SYSROOT or --sysroot to be set via the wrapper
# scripts/build-linux-compat.sh. Fails loudly instead of silently producing
# a binary that requires the host glibc.
set -eu
S="${XTERM_GLIBC235_SYSROOT:-}"
if [ -z "$S" ]; then
  echo "error: XTERM_GLIBC235_SYSROOT is not set; use scripts/build-linux-compat.sh --sysroot <dir>" >&2
  exit 1
fi
if [ ! -d "$S/lib/x86_64-linux-gnu" ] || [ ! -f "$S/usr/lib/x86_64-linux-gnu/libc.so" ] || [ ! -f "$S/lib64/ld-linux-x86-64.so.2" ]; then
  echo "error: incomplete glibc sysroot at $S (expected libc.so, ld-linux and lib/x86_64-linux-gnu)" >&2
  exit 1
fi
exec gcc -B "$S/usr/lib/x86_64-linux-gnu" \
  -L"$S/usr/lib/x86_64-linux-gnu" \
  -L"$S/lib/x86_64-linux-gnu" \
  -Wl,--sysroot="$S" \
  -Wl,-rpath-link,"$S/lib/x86_64-linux-gnu" "$@"
