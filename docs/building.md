# Building from source

## Prerequisites

- Rust **1.100.1** with `rustfmt` and `clippy` (channel pinned in
  `rust-toolchain.toml`). Install with `rustup`:

  ```sh
  rustup toolchain install 1.100.1 --component rustfmt,clippy
  ```

- A C linker/toolchain. On Debian/Ubuntu: `build-essential pkg-config`. On
  Windows, MSVC Build Tools are required for `winresource` (resource compiler
  `rc.exe` from the Windows SDK). On macOS, Xcode command-line tools.
- Linux packaging tools are optional depending on the formats you build:
  `rpm` (for `rpmbuild`), `zstd`, `cpio`, `libarchive-tools`,
  `desktop-file-utils`, `python3`, `curl`.
- Windows installer builds require Inno Setup 6.3+ (`ISCC.exe`;
  `x64compatible` architecture mode is used).
- macOS DMG builds require macOS with `hdiutil`, `lipo` and `codesign`.

## Standard build and checks

```sh
cargo build --workspace --release --locked
cargo test --workspace --locked -- --test-threads=1
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo fmt --all -- --check
```

The workspace contains three packages:

- `xterm` — GUI client and CLI entry point (`target/release/xterm`).
- `xterm-core` — shared protocol, platform helpers, transport and security.
- `xterm-daemon` — daemon library and `xtermd` binary.

## Linux packaging

The helper stages `/usr` files, desktop entry, AppStream metadata, hicolor
icons and documentation, then builds the requested formats:

```sh
scripts/package-linux.sh \
  --version 1.0.0 \
  --arch amd64 \
  --bin-dir target/release \
  --out-dir dist \
  --formats deb,rpm,arch,appimage,tar
```

- Use `--arch arm64` on ARM64.
- `.deb` and Arch packages are built by dependency-free Python scripts
  (`scripts/build_deb.py`, `scripts/build_arch_pkg.py`), so they also work on
  systems without `dpkg`/`makepkg`.
- `.rpm` requires `rpmbuild`; the binary spec is
  `packaging/linux/xterm.spec`. The spec copies the staged root passed through
  `--define "xterm_stage ..."` and declares explicit glibc/libgcc library
  requirements.
- `.AppImage` downloads the pinned `appimagetool` 1.9.1 AppImage (x86_64 or
  aarch64) and the pinned type2 runtime release `20251108`, verifies both
  SHA-256 checksums before use, and passes the runtime explicitly with
  `--runtime-file`. Set `--appimagetool PATH` / `APPIMAGETOOL=...` or
  `APPIMAGE_RUNTIME=...` to use pre-downloaded files.
- Ensure the binaries were built against a glibc at least as old as your
  minimum target. CI builds inside Debian 11 (bullseye) containers with
  Debian snapshot sources pinned to `20260824T000000Z` for a reproducible
  glibc 2.31 baseline.

Verify built packages by extracting and smoke-running the bundled CLI:

```sh
scripts/verify-linux-artifacts.sh \
  --version 1.0.0 --arch amd64 --dist dist \
  --formats deb,rpm,arch,appimage,tar
```

## Windows packaging

Build on Windows:

```powershell
cargo build --workspace --release --locked
pwsh ./scripts/package-windows.ps1 -Version 1.0.0 -Arch x86_64 -BinDir target\release -OutDir dist
```

The script creates `0xTerm-v1.0.0-windows-x86_64-portable.zip`, renders
`packaging/windows/0xterm.iss.in` into a temporary Inno Setup script, runs
`ISCC.exe`, and produces
`0xTerm-v1.0.0-windows-x86_64-setup.exe`.

`build.rs` embeds the icon, version metadata and a PerMonitorV2 DPI-aware
application manifest into `xterm.exe` using `winresource`. `xtermd.exe` does
not embed resources.

## macOS packaging

Build both architectures on macOS:

```sh
rustup target add x86_64-apple-darwin aarch64-apple-darwin
cargo build --workspace --release --locked --target aarch64-apple-darwin
cargo build --workspace --release --locked --target x86_64-apple-darwin
scripts/package-macos.sh --version 1.0.0 --arch-label universal \
  --arm-bin-dir target/aarch64-apple-darwin/release \
  --x86-bin-dir target/x86_64-apple-darwin/release \
  --out-dir dist
```

The script lipos `xterm` and `xtermd`, assembles `0xTerm.app`, inserts the
version and icon into `Info.plist`/`Resources`, ad-hoc signs the bundle, and
creates a compressed DMG with an `Applications` symlink.

## Regenerating icons

Icons are generated deterministically without external Python packages:

```sh
python3 scripts/generate-icons.py
```

This writes PNGs (16–1024), `0xterm.svg`, `0xterm.ico` (Windows) and
`0xterm.icns` (macOS) into `assets/icons/`.

## SBOM

Generate a CycloneDX 1.5 SBOM from Cargo metadata:

```sh
python3 scripts/generate-sbom.py --root . --output dist/0xTerm-v1.0.0-sbom.cdx.json
```
