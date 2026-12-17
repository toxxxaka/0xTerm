# Building from source

This document is for developers. End users should follow
[installation.md](installation.md) and use the prebuilt offline Windows
installer; no Rust or Visual Studio toolchain is required on the target
machine.

## Prerequisites

- Rust **1.100.1** with `rustfmt` and `clippy` (pinned in
  `rust-toolchain.toml`):

  ```sh
  rustup toolchain install 1.100.1 --component rustfmt,clippy
  ```

- A C linker/toolchain. On Debian/Ubuntu: `build-essential pkg-config`.
  On Windows: MSVC Build Tools with the Windows SDK resource compiler
  (`rc.exe`) for `winresource` icon/manifest/version embedding. On macOS:
  Xcode command-line tools.
- Optional packaging tools: Linux package helpers (`rpmbuild`, `zstd`, `cpio`,
  `libarchive-tools`, `desktop-file-utils`, `python3`, `curl`); Windows
  installer builds require Inno Setup 6.3+ (`ISCC.exe`); macOS DMG builds
  require `hdiutil`, `lipo` and `codesign`.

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

The root `src/perf.rs` manual benchmark is ignored by default. It runs on
Linux, Windows and macOS for frame/parser measurements; PTY echo/flood probes
run on Unix:

```sh
cargo test --release --offline -p xterm perf::workload -- --ignored --nocapture
```

## Windows packaging (developer instructions)

`Cargo.toml` and `.cargo/config.toml` configure the MSVC x64 target with
`+crt-static`. The resulting `xterm.exe`/`xtermd.exe` statically link the C
runtime and must not import `vcruntime*.dll`, `msvcp*.dll`, `ucrtbase.dll` or
API-set CRT DLLs. That is what makes the installer self-contained and offline
without bundling or installing the VC++ Redistributable.

Build on Windows with Rust 1.100.1, Inno Setup 6.3+ and PowerShell:

```powershell
cargo build --workspace --release --locked
pwsh ./scripts/package-windows.ps1 -Version 1.0.2 -Arch x86_64 -BinDir target\release -OutDir dist
```

The script:

1. Stages `xterm.exe`, `xtermd.exe`, `LICENSE` and `README.md`.
2. Builds `0xTerm-v1.0.2-windows-x64-portable.zip` (folder
   `0xTerm-v1.0.2-windows-x64-portable`).
3. Renders `packaging/windows/0xterm.iss.in`, runs `ISCC.exe`, and builds the
   per-user, no-admin Inno Setup installer
   `0xTerm-v1.0.2-windows-x64-setup.exe`.
4. Calls `scripts/verify-windows-artifacts.ps1`, which parses the PE headers
   itself (no `dumpbin` needed), checks x64 PE32+, rejects dynamic CRT/VC++
   runtime imports, checks embedded version metadata and validates the ZIP
   contents. The installer uses the static CRT, so no Microsoft
   redistributable is bundled or downloaded at install time.

Additional verification:

```powershell
python scripts/generate-sbom.py --root . --output dist/0xTerm-v1.0.2-sbom.cdx.json
# generate SHA256SUMS.txt for all files in dist/ (see release workflow)
pwsh ./scripts/verify-windows-artifacts.ps1 -Version 1.0.2 -Dist dist -ArtifactArch x64 -RequireChecksums -RequireSbom
pwsh ./scripts/smoke-windows.ps1 -Version 1.0.2
```

`smoke-windows.ps1` exercises the portable ZIP, `--version`, silent per-user
install, Start Menu shortcut, daemon IPC over the authenticated loopback
transport, upgrade with configuration preservation, silent uninstall,
optional PATH and Explorer context-menu opt-in/removal, and no unconsented
PATH change. It is designed for a real Windows host; GitHub's
`windows-latest` runner is useful CI coverage but does not replace the
mandatory clean Windows 11 manual validation gate.

The primary executable is `0xTerm.exe`; packaging also stages a
byte-identical legacy `xterm.exe` (so `0xterm` resolves case-insensitively via
PATHEXT on Windows) and `xtermd.exe`. `build.rs` embeds the icon, version
metadata and a PerMonitorV2 DPI-aware application manifest using `winresource`.
The client prefers OpenGL/glow and falls back to the bundled wgpu renderer if
OpenGL initialization fails. `smoke-windows.ps1` now also calls
`smoke-windows-gui.ps1`, which launches the installed GUI, waits for a real
Win32 window, confirms the app stays alive and checks an interactive shell
pane through daemon IPC. `xtermd.exe` does not embed resources.

## Linux packaging

```sh
scripts/package-linux.sh \
  --version 1.0.2 \
  --arch amd64 \
  --bin-dir target/release \
  --out-dir dist \
  --formats deb,rpm,arch,appimage,tar
```

- Use `--arch arm64` on ARM64.
- `.deb` and Arch packages are built by dependency-free Python scripts
  (`scripts/build_deb.py`, `scripts/build_arch_pkg.py`).
- `.rpm` requires `rpmbuild`; the binary spec is
  `packaging/linux/xterm.spec`.
- `.AppImage` downloads pinned `appimagetool` 1.9.1 and type2 runtime release
  `20251108` with SHA-256 verification; use `--appimagetool PATH` /
  `APPIMAGETOOL=...` or `APPIMAGE_RUNTIME=...` for pre-downloaded files.
- CI builds inside Debian 11 (`bullseye`) containers with Debian snapshot
  sources pinned to `20260824T000000Z` for a glibc 2.31 baseline.

```sh
scripts/verify-linux-artifacts.sh \
  --version 1.0.2 --arch amd64 --dist dist \
  --formats deb,rpm,arch,appimage,tar
```

## macOS packaging

```sh
rustup target add x86_64-apple-darwin aarch64-apple-darwin
cargo build --workspace --release --locked --target aarch64-apple-darwin
cargo build --workspace --release --locked --target x86_64-apple-darwin
scripts/package-macos.sh --version 1.0.2 --arch-label universal \
  --arm-bin-dir target/aarch64-apple-darwin/release \
  --x86-bin-dir target/x86_64-apple-darwin/release \
  --out-dir dist
```

The script lipos `xterm` and `xtermd`, assembles `0xTerm.app`, inserts the
version and icon into `Info.plist`/`Resources`, ad-hoc signs the bundle, and
creates a compressed DMG with an `Applications` symlink.

## Regenerating icons and SBOM

```sh
python3 scripts/generate-icons.py
python3 scripts/generate-sbom.py --root . --output dist/0xTerm-v1.0.2-sbom.cdx.json
```

Icons are generated deterministically (PNG 16–1024, SVG, ICO, ICNS). The SBOM
is CycloneDX 1.5 JSON generated from `Cargo.lock`/`cargo metadata`.
