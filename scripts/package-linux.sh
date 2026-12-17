#!/usr/bin/env bash
# Build Linux distribution artifacts for 0xTerm.
# Usage:
#   scripts/package-linux.sh --version 1.0.0 --arch amd64 \
#     --bin-dir target/release --out-dir dist \
#     [--formats deb,rpm,arch,appimage,tar] [--appimagetool PATH]
set -euo pipefail

ROOT=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
VERSION=""
ARCH_LABEL=""
BIN_DIR=""
OUT_DIR=""
FORMATS="deb,rpm,arch,appimage,tar"
APPIMAGETOOL="${APPIMAGETOOL:-}"
APPIMAGE_RUNTIME="${APPIMAGE_RUNTIME:-}"

usage() {
  sed -n '2,7p' "$0" >&2
  exit 2
}

while [ $# -gt 0 ]; do
  case "$1" in
    --version) VERSION=${2:?}; shift 2 ;;
    --arch) ARCH_LABEL=${2:?}; shift 2 ;;
    --bin-dir) BIN_DIR=${2:?}; shift 2 ;;
    --out-dir) OUT_DIR=${2:?}; shift 2 ;;
    --formats) FORMATS=${2:?}; shift 2 ;;
    --appimagetool) APPIMAGETOOL=${2:?}; shift 2 ;;
    -h|--help) usage ;;
    *) echo "unknown argument: $1" >&2; usage ;;
  esac
done

[ -n "$VERSION" ] && [ -n "$ARCH_LABEL" ] && [ -n "$BIN_DIR" ] && [ -n "$OUT_DIR" ] || usage
case "$ARCH_LABEL" in
  amd64) DEB_ARCH=amd64; RPM_ARCH=x86_64; ARCH_PKG=x86_64; APPIMAGE_ARCH=x86_64 ;;
  arm64) DEB_ARCH=arm64; RPM_ARCH=aarch64; ARCH_PKG=aarch64; APPIMAGE_ARCH=aarch64 ;;
  *) echo "unsupported architecture label: $ARCH_LABEL (expected amd64 or arm64)" >&2; exit 2 ;;
esac

BIN_DIR=$(CDPATH= cd -- "$BIN_DIR" && pwd)
mkdir -p "$OUT_DIR"
OUT_DIR=$(CDPATH= cd -- "$OUT_DIR" && pwd)
[ -x "$BIN_DIR/xterm" ] || { echo "missing $BIN_DIR/xterm" >&2; exit 1; }
[ -x "$BIN_DIR/xtermd" ] || { echo "missing $BIN_DIR/xtermd" >&2; exit 1; }

WORK=$(mktemp -d)
trap 'rm -rf "$WORK"' EXIT

stage_root() {
  local root=$1
  mkdir -p "$root/usr/bin" "$root/usr/share/applications" \
    "$root/usr/share/metainfo" "$root/usr/share/doc/0xterm" \
    "$root/usr/share/icons/hicolor"
  install -m 0755 "$BIN_DIR/xterm" "$root/usr/bin/xterm"
  install -m 0755 "$BIN_DIR/xtermd" "$root/usr/bin/xtermd"
  install -m 0644 "$ROOT/packaging/linux/0xterm.desktop" \
    "$root/usr/share/applications/0xterm.desktop"
  local release_date
  release_date=${SOURCE_DATE_EPOCH:+$(date -u -d "@$SOURCE_DATE_EPOCH" +%F)}
  release_date=${release_date:-$(date -u +%F)}
  sed -e "s/@VERSION@/$VERSION/g" -e "s/@DATE@/$release_date/g" \
    "$ROOT/packaging/linux/tech.0x870x4k3r.xterm.metainfo.xml" \
    > "$root/usr/share/metainfo/tech.0x870x4k3r.xterm.metainfo.xml"
  chmod 0644 "$root/usr/share/metainfo/tech.0x870x4k3r.xterm.metainfo.xml"
  install -m 0644 "$ROOT/LICENSE" "$root/usr/share/doc/0xterm/LICENSE"
  install -m 0644 "$ROOT/README.md" "$root/usr/share/doc/0xterm/README.md"
  {
    printf 'Format: https://www.debian.org/doc/packaging-manuals/copyright-format/1.0/\n'
    printf 'Upstream-Name: 0xTerm\n'
    printf 'Source: https://github.com/toxxxaka/0xTerm\n\n'
    cat "$ROOT/LICENSE"
  } > "$root/usr/share/doc/0xterm/copyright"
  chmod 0644 "$root/usr/share/doc/0xterm/copyright"
  for size in 16 24 32 48 64 128 256 512 1024; do
    local icon="$ROOT/assets/icons/0xterm-$size.png"
    [ -f "$icon" ] || continue
    mkdir -p "$root/usr/share/icons/hicolor/${size}x${size}/apps"
    install -m 0644 "$icon" "$root/usr/share/icons/hicolor/${size}x${size}/apps/0xterm.png"
  done
}

STAGE="$WORK/root"
stage_root "$STAGE"

IFS=',' read -r -a FORMAT_LIST <<< "$FORMATS"
for format in "${FORMAT_LIST[@]}"; do
  case "$format" in
    deb)
      python3 "$ROOT/scripts/build_deb.py" --root "$STAGE" --version "$VERSION" \
        --arch "$DEB_ARCH" --output "$OUT_DIR/0xTerm-v${VERSION}-linux-${ARCH_LABEL}.deb"
      ;;
    arch)
      python3 "$ROOT/scripts/build_arch_pkg.py" --root "$STAGE" --version "$VERSION" \
        --arch "$ARCH_PKG" --output "$OUT_DIR/0xTerm-v${VERSION}-linux-${ARCH_LABEL}.pkg.tar.zst"
      ;;
    rpm)
      if ! command -v rpmbuild >/dev/null 2>&1; then
        echo "rpmbuild is required for the rpm format" >&2
        exit 1
      fi
      top="$WORK/rpmbuild"
      mkdir -p "$top/BUILD" "$top/RPMS" "$top/SOURCES" "$top/SPECS" "$top/SRPMS"
      rpmbuild -bb \
        --define "xterm_version $VERSION" \
        --define "xterm_stage $STAGE" \
        --define "_topdir $top" \
        --target "$RPM_ARCH" \
        "$ROOT/packaging/linux/xterm.spec" >/dev/null
      rpm_file=$(find "$top/RPMS" -type f -name "0xterm-${VERSION}-1*.rpm" | head -n 1)
      [ -n "$rpm_file" ] || { echo "rpmbuild did not produce an rpm" >&2; exit 1; }
      cp "$rpm_file" "$OUT_DIR/0xTerm-v${VERSION}-linux-${ARCH_LABEL}.rpm"
      ;;
    tar)
      name="0xTerm-v${VERSION}-linux-${ARCH_LABEL}"
      tar_root="$WORK/$name"
      mkdir -p "$tar_root/bin" "$tar_root/share"
      install -m 0755 "$BIN_DIR/xterm" "$tar_root/bin/xterm"
      install -m 0755 "$BIN_DIR/xtermd" "$tar_root/bin/xtermd"
      cp -a "$STAGE/usr/share/applications" "$tar_root/share/"
      cp -a "$STAGE/usr/share/icons" "$tar_root/share/"
      cp -a "$STAGE/usr/share/metainfo" "$tar_root/share/"
      cp -a "$STAGE/usr/share/doc" "$tar_root/share/"
      cp "$ROOT/LICENSE" "$tar_root/LICENSE"
      cp "$ROOT/README.md" "$tar_root/README.md"
      tar --sort=name --mtime='UTC 2026-01-01' --owner=0 --group=0 --numeric-owner \
        -C "$WORK" -czf "$OUT_DIR/${name}.tar.gz" "$name"
      ;;
    appimage)
      appdir="$WORK/AppDir"
      cp -a "$STAGE" "$appdir"
      install -m 0755 "$ROOT/packaging/linux/AppRun" "$appdir/AppRun"
      install -m 0644 "$ROOT/packaging/linux/0xterm.desktop" "$appdir/0xterm.desktop"
      install -m 0644 "$ROOT/assets/icons/0xterm-512.png" "$appdir/0xterm.png"
      tool_dir="$ROOT/target/tools"
      mkdir -p "$tool_dir"
      if [ -z "$APPIMAGETOOL" ]; then
        tool="$tool_dir/appimagetool-${APPIMAGE_ARCH}.AppImage"
        case "$APPIMAGE_ARCH" in
          x86_64)
            url="https://github.com/AppImage/appimagetool/releases/download/1.9.1/appimagetool-x86_64.AppImage"
            sha="ed4ce84f0d9caff66f50bcca6ff6f35aae54ce8135408b3fa33abfc3cb384eb0"
            ;;
          aarch64)
            url="https://github.com/AppImage/appimagetool/releases/download/1.9.1/appimagetool-aarch64.AppImage"
            sha="f0837e7448a0c1e4e650a93bb3e85802546e60654ef287576f46c71c126a9158"
            ;;
        esac
        if [ ! -f "$tool" ]; then
          curl -fsSL --retry 3 -o "$tool" "$url"
        fi
        actual=$(sha256sum "$tool" | awk '{print $1}')
        [ "$actual" = "$sha" ] || {
          echo "appimagetool checksum mismatch: $actual" >&2
          exit 1
        }
        chmod +x "$tool"
        APPIMAGETOOL="$tool"
      fi
      if [ -z "$APPIMAGE_RUNTIME" ]; then
        runtime="$tool_dir/type2-runtime-${APPIMAGE_ARCH}-20251108"
        case "$APPIMAGE_ARCH" in
          x86_64)
            runtime_url="https://github.com/AppImage/type2-runtime/releases/download/20251108/runtime-x86_64"
            runtime_sha="2fca8b443c92510f1483a883f60061ad09b46b978b2631c807cd873a47ec260d"
            ;;
          aarch64)
            runtime_url="https://github.com/AppImage/type2-runtime/releases/download/20251108/runtime-aarch64"
            runtime_sha="00cbdfcf917cc6c0ff6d3347d59e0ca1f7f45a6df1a428a0d6d8a78664d87444"
            ;;
        esac
        if [ ! -f "$runtime" ]; then
          curl -fsSL --retry 3 -o "$runtime" "$runtime_url"
        fi
        actual=$(sha256sum "$runtime" | awk '{print $1}')
        [ "$actual" = "$runtime_sha" ] || {
          echo "AppImage runtime checksum mismatch: $actual" >&2
          exit 1
        }
        APPIMAGE_RUNTIME="$runtime"
      fi
      [ -f "$APPIMAGE_RUNTIME" ] || {
        echo "AppImage runtime file not found: $APPIMAGE_RUNTIME" >&2
        exit 1
      }
      out_appimage="$OUT_DIR/0xTerm-v${VERSION}-linux-${ARCH_LABEL}.AppImage"
      rm -f "$out_appimage"
      ARCH="$APPIMAGE_ARCH" VERSION="$VERSION" APPIMAGE_EXTRACT_AND_RUN=1 \
        "$APPIMAGETOOL" --no-appstream --runtime-file "$APPIMAGE_RUNTIME" "$appdir" "$out_appimage"
      chmod +x "$out_appimage"
      ;;
    *)
      echo "unsupported format: $format" >&2
      exit 2
      ;;
  esac
done

echo "Linux artifacts written to $OUT_DIR"
