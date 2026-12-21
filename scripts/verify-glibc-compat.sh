#!/bin/sh
# Verify that an ELF binary requires no GLIBC symbol version above MAX (default 2.35).
set -eu
BIN="${1:?usage: verify-glibc-compat.sh <binary> [max-version]}"
MAX="${2:-2.35}"
if [ ! -f "$BIN" ]; then echo "error: missing binary $BIN" >&2; exit 2; fi
versions=$(objdump -T "$BIN" | grep -o 'GLIBC_[0-9][0-9.]*' | sed 's/GLIBC_//' | sort -Vu)
[ -n "$versions" ] || { echo "error: no dynamic GLIBC symbols found in $BIN" >&2; exit 2; }
bad=$(printf '%s\n' "$versions" | awk -v max="$MAX" '
  function cmp(a,b,  A,B,i,n){ n=split(a,A,"."); split(b,B,"."); for(i=1;i<=3;i++){ if((A[i]+0)>(B[i]+0)) return 1; if((A[i]+0)<(B[i]+0)) return 0 } return 0 }
  cmp($0,max){ print $0 }')
maxfound=$(printf '%s\n' "$versions" | tail -n 1)
if [ -n "$bad" ]; then
  echo "error: $BIN requires GLIBC $bad (maximum allowed $MAX)" >&2
  exit 1
fi
echo "glibc-compat ok: max GLIBC_$maxfound <= GLIBC_$MAX ($BIN)"
