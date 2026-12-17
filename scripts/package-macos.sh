#!/usr/bin/env bash
# Build a macOS .app bundle and DMG for 0xTerm.
# Usage:
#   scripts/package-macos.sh --version 1.0.0 --arch-label universal \
#     --arm-bin-dir target/aarch64-apple-darwin/release \
#     --x86-bin-dir target/x86_64-apple-darwin/release --out-dir dist
# or --bin-dir target/release for a single-architecture bundle.
set -euo pipefail

ROOT=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
VERSION=""
ARCH_LABEL=""
BIN_DIR=""
ARM_BIN_DIR=""
X86_BIN_DIR=""
OUT_DIR=""

usage() {
  sed -n '2,8p' "$0" >&2
  exit 2
}

while [ $# -gt 0 ]; do
  case "$1" in
    --version) VERSION=${2:?}; shift 2 ;;
    --arch-label) ARCH_LABEL=${2:?}; shift 2 ;;
    --bin-dir) BIN_DIR=${2:?}; shift 2 ;;
    --arm-bin-dir) ARM_BIN_DIR=${2:?}; shift 2 ;;
    --x86-bin-dir) X86_BIN_DIR=${2:?}; shift 2 ;;
    --out-dir) OUT_DIR=${2:?}; shift 2 ;;
    -h|--help) usage ;;
    *) echo "unknown argument: $1" >&2; usage ;;
  esac
done

[ -n "$VERSION" ] && [ -n "$ARCH_LABEL" ] && [ -n "$OUT_DIR" ] || usage
if ! command -v hdiutil >/dev/null 2>&1 || ! command -v lipo >/dev/null 2>&1; then
  echo "package-macos.sh must run on macOS (hdiutil and lipo are required)" >&2
  exit 1
fi
mkdir -p "$OUT_DIR"
OUT_DIR=$(CDPATH= cd -- "$OUT_DIR" && pwd)

WORK=$(mktemp -d)
trap 'rm -rf "$WORK"' EXIT

place_binary() {
  local name=$1 dest=$2
  if [ -n "$ARM_BIN_DIR" ] && [ -n "$X86_BIN_DIR" ]; then
    lipo -create "$ARM_BIN_DIR/$name" "$X86_BIN_DIR/$name" -output "$dest"
  elif [ -n "$BIN_DIR" ]; then
    cp "$BIN_DIR/$name" "$dest"
  else
    echo "provide either --bin-dir or both --arm-bin-dir and --x86-bin-dir" >&2
    exit 2
  fi
  chmod 0755 "$dest"
}

DMG_ROOT="$WORK/dmg"
APP="$DMG_ROOT/0xTerm.app"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
place_binary xterm "$APP/Contents/MacOS/xterm"
place_binary xtermd "$APP/Contents/MacOS/xtermd"
install -m 0644 "$ROOT/assets/icons/0xterm.icns" "$APP/Contents/Resources/0xterm.icns"
install -m 0644 "$ROOT/LICENSE" "$APP/Contents/Resources/LICENSE"
install -m 0644 "$ROOT/README.md" "$APP/Contents/Resources/README.md"
printf 'APPL????' > "$APP/Contents/PkgInfo"

sed -e "s/@VERSION@/$VERSION/g" \
  "$ROOT/packaging/macos/Info.plist.in" > "$APP/Contents/Info.plist"
plutil -lint "$APP/Contents/Info.plist" >/dev/null

# Ad-hoc signature only. This is not Developer ID signing or notarization.
codesign --force --sign - "$APP/Contents/MacOS/xtermd" >/dev/null
codesign --force --sign - "$APP/Contents/MacOS/xterm" >/dev/null
codesign --force --sign - "$APP" >/dev/null

install -m 0644 "$ROOT/LICENSE" "$DMG_ROOT/LICENSE"
cp "$APP/Contents/Resources/README.md" "$DMG_ROOT/README.md"
ln -s /Applications "$DMG_ROOT/Applications"

OUT="$OUT_DIR/0xTerm-v${VERSION}-macos-${ARCH_LABEL}.dmg"
rm -f "$OUT"
hdiutil create -quiet -volname "0xTerm $VERSION" -srcfolder "$DMG_ROOT" -ov -format UDZO "$OUT"
echo "Built $OUT"
