#!/usr/bin/env bash
# Verify Linux artifacts by extracting each package and running the bundled CLI.
set -euo pipefail

ROOT=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
VERSION=""
ARCH=""
DIST=""
FORMATS="deb,rpm,arch,appimage,tar"

while [ $# -gt 0 ]; do
  case "$1" in
    --version) VERSION=${2:?}; shift 2 ;;
    --arch) ARCH=${2:?}; shift 2 ;;
    --dist) DIST=${2:?}; shift 2 ;;
    --formats) FORMATS=${2:?}; shift 2 ;;
    *) echo "unknown argument: $1" >&2; exit 2 ;;
  esac
done
[ -n "$VERSION" ] && [ -n "$ARCH" ] && [ -n "$DIST" ] || {
  sed -n '2,3p' "$0" >&2
  exit 2
}
DIST=$(CDPATH= cd -- "$DIST" && pwd)
WORK=$(mktemp -d)
trap 'rm -rf "$WORK"' EXIT

smoke() {
  local binary=$1 label=$2
  local output
  output=$("$binary" --help 2>&1)
  printf '%s' "$output" | grep -q -- '--daemon' || {
    echo "$label: unexpected --help output: $output" >&2
    exit 1
  }
  echo "  ok: $label --help"
}

IFS=',' read -r -a LIST <<< "$FORMATS"
for format in "${LIST[@]}"; do
  case "$format" in
    deb)
      file="$DIST/0xTerm-v${VERSION}-linux-${ARCH}.deb"
      echo "Verifying deb: $file"
      [ -f "$file" ] || { echo "missing $file" >&2; exit 1; }
      mkdir -p "$WORK/deb"
      (cd "$WORK/deb" && ar x "$file")
      for member in debian-binary control.tar.gz data.tar.gz; do
        [ -f "$WORK/deb/$member" ] || { echo "deb missing $member" >&2; exit 1; }
      done
      [ "$(cat "$WORK/deb/debian-binary")" = "2.0" ]
      mkdir -p "$WORK/deb/root" "$WORK/deb/control"
      tar -xzf "$WORK/deb/data.tar.gz" -C "$WORK/deb/root"
      tar -xzf "$WORK/deb/control.tar.gz" -C "$WORK/deb/control"
      grep -q "^Package: 0xterm$" "$WORK/deb/control/control"
      grep -q "^Version: ${VERSION}$" "$WORK/deb/control/control"
      (cd "$WORK/deb/root" && md5sum -c "$WORK/deb/control/md5sums" --quiet)
      smoke "$WORK/deb/root/usr/bin/xterm" "deb xterm"
      smoke "$WORK/deb/root/usr/bin/xtermd" "deb xtermd"
      ;;
    rpm)
      file="$DIST/0xTerm-v${VERSION}-linux-${ARCH}.rpm"
      echo "Verifying rpm: $file"
      [ -f "$file" ] || { echo "missing $file" >&2; exit 1; }
      mkdir -p "$WORK/rpm"
      (cd "$WORK/rpm" && rpm2cpio "$file" | cpio -idm --quiet)
      smoke "$WORK/rpm/usr/bin/xterm" "rpm xterm"
      smoke "$WORK/rpm/usr/bin/xtermd" "rpm xtermd"
      ;;
    arch)
      file="$DIST/0xTerm-v${VERSION}-linux-${ARCH}.pkg.tar.zst"
      echo "Verifying Arch package: $file"
      [ -f "$file" ] || { echo "missing $file" >&2; exit 1; }
      mkdir -p "$WORK/arch"
      tar --zstd -xf "$file" -C "$WORK/arch"
      [ -f "$WORK/arch/.PKGINFO" ]
      grep -q "^pkgname = 0xterm$" "$WORK/arch/.PKGINFO"
      grep -q "^pkgver = ${VERSION}-1$" "$WORK/arch/.PKGINFO"
      smoke "$WORK/arch/usr/bin/xterm" "arch xterm"
      ;;
    appimage)
      file="$DIST/0xTerm-v${VERSION}-linux-${ARCH}.AppImage"
      echo "Verifying AppImage: $file"
      [ -f "$file" ] || { echo "missing $file" >&2; exit 1; }
      chmod +x "$file"
      output=$(APPIMAGE_EXTRACT_AND_RUN=1 "$file" --help 2>&1)
      printf '%s' "$output" | grep -q -- '--daemon' || {
        echo "AppImage --help failed: $output" >&2
        exit 1
      }
      echo "  ok: AppImage --help"
      ;;
    tar)
      file="$DIST/0xTerm-v${VERSION}-linux-${ARCH}.tar.gz"
      echo "Verifying portable tarball: $file"
      [ -f "$file" ] || { echo "missing $file" >&2; exit 1; }
      mkdir -p "$WORK/tar"
      tar -xzf "$file" -C "$WORK/tar"
      smoke "$WORK/tar/0xTerm-v${VERSION}-linux-${ARCH}/bin/xterm" "portable xterm"
      smoke "$WORK/tar/0xTerm-v${VERSION}-linux-${ARCH}/bin/xtermd" "portable xtermd"
      ;;
  esac
done
echo "All requested Linux artifacts verified"
