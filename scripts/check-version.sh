#!/usr/bin/env bash
# Check that the workspace version is consistent and (optionally) matches a tag.
set -euo pipefail

ROOT=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
TAG="${1:-}"

VERSION=$(python3 - "$ROOT/Cargo.toml" <<'PY'
import re, sys
text = open(sys.argv[1], encoding="utf-8").read()
section = text.split("[workspace.package]", 1)[1]
section = section.split("\n[", 1)[0]
match = re.search(r'^version\s*=\s*"([^"]+)"', section, re.M)
if not match:
    raise SystemExit("workspace.package version not found")
print(match.group(1))
PY
)

if ! printf '%s' "$VERSION" | grep -Eq '^[0-9]+\.[0-9]+\.[0-9]+$'; then
  echo "Version must be numeric major.minor.patch, got: $VERSION" >&2
  exit 1
fi

python3 - "$ROOT" <<'PY'
import re, sys
from pathlib import Path
root = Path(sys.argv[1])
for rel in ("Cargo.toml", "crates/core/Cargo.toml", "crates/daemon/Cargo.toml"):
    text = (root / rel).read_text(encoding="utf-8")
    package = text.split("[package]", 1)[1].split("\n[", 1)[0]
    if re.search(r'^version\s*=\s*"', package, re.M):
        raise SystemExit(f"Hard-coded package version found in {rel}; use version.workspace = true")
PY

if grep -n '<release version="[0-9]' "$ROOT/packaging/linux/tech.0x870x4k3r.xterm.metainfo.xml" >/dev/null; then
  echo "Metainfo release version must use @VERSION@" >&2
  exit 1
fi

for template in packaging/windows/0xterm.iss.in packaging/macos/Info.plist.in; do
  grep -q '@VERSION@' "$ROOT/$template" || {
    echo "$template must contain the @VERSION@ placeholder" >&2
    exit 1
  }
done
grep -q '@ARTIFACT_ARCH@' "$ROOT/packaging/windows/0xterm.iss.in" || {
  echo "packaging/windows/0xterm.iss.in must contain the @ARTIFACT_ARCH@ placeholder" >&2
  exit 1
}

python3 - "$ROOT/Cargo.lock" "$VERSION" <<'PY'
import re, sys
from pathlib import Path

version = sys.argv[2]
text = Path(sys.argv[1]).read_text(encoding="utf-8")
for name in ("xterm", "xterm-core", "xterm-daemon"):
    match = re.search(
        r'\[\[package\]\]\s*\nname = "' + re.escape(name) + r'"\s*\nversion = "([^"]+)"',
        text,
    )
    if not match:
        raise SystemExit(f"Cargo.lock is missing workspace package {name}")
    if match.group(1) != version:
        raise SystemExit(
            f"Cargo.lock has {name} {match.group(1)}, expected {version}; refresh Cargo.lock"
        )
PY

if [ -n "$TAG" ]; then
  expected="v$VERSION"
  if [ "$TAG" != "$expected" ]; then
    echo "Tag $TAG does not match workspace version $VERSION (expected $expected)" >&2
    exit 1
  fi
fi

echo "$VERSION"
