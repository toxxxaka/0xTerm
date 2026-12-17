# Verification status

This document distinguishes between compilation, package construction,
installation, runtime startup and full GUI verification. It records what was
actually executed and where. Do not treat unexecuted workflow definitions as
proof that a platform works.

## Local verification performed in this checkout

Environment:

- Linux x86_64 host (glibc 2.44), Rust 1.100.1 installed through `rustup` and
  selected by `rust-toolchain.toml`.
- Because Docker and `rpmbuild` were not available on the host, the glibc
  baseline build was performed in an x86_64 Debian 11 (`bullseye`, glibc
  2.31) root filesystem extracted from the official `debian:bullseye` image
  and executed with `proot`. Packages inside that rootfs were installed from
  the pinned Debian snapshot `20260824T000000Z`. This is a local user-space
  build, not a GitHub Actions run, VM or container-runtime isolation test.

| Check | Result | Notes |
| --- | --- | --- |
| `cargo fmt --all -- --check` | Passed | Workspace formatted |
| `cargo clippy --workspace --all-targets --locked -- -D warnings` | Passed | No warnings |
| `cargo test --workspace --locked -- --test-threads=1` | Passed | 36 `xterm` tests passed (1 ignored Linux perf probe), 3 `xterm-core` tests, 2 `xterm-daemon` tests, 2 Linux daemon lifecycle tests |
| `cargo check --workspace --all-targets --locked --target x86_64-pc-windows-msvc` | Passed | Compilation only; `build.rs` Windows resource generation is not exercised by a Linux host (`#[cfg(windows)]` is false), so `winresource`/icon/manifest embedding remains unverified |
| `cargo check --workspace --all-targets --locked --target x86_64-apple-darwin` | Passed | Compilation only |
| `cargo check --workspace --all-targets --locked --target aarch64-apple-darwin` | Passed | Compilation only |
| `cargo check --workspace --all-targets --locked --target aarch64-unknown-linux-gnu` | Passed | Compilation only; no aarch64 linker or runner was used |
| Debian 11 rootfs release build (`x86_64`) | Passed | `cargo build --workspace --release --locked` built with glibc 2.31; `objdump -T` shows the highest required symbol version is `GLIBC_2.30`, within the declared glibc 2.31 baseline (the earlier host build required `GLIBC_2.43` and was not used for distribution) |
| `desktop-file-validate packaging/linux/0xterm.desktop` | Passed | No warnings, on host and in Debian 11 rootfs |
| AppStream/metadata XML parse | Passed | `tech.0x870x4k3r.xterm.metainfo.xml`, `Info.plist.in` and `xterm.manifest.in` are well-formed XML; AppStream-specific validation and macOS `plutil` were not available locally |
| `.deb` construction and verification | Passed | Built in Debian 11 rootfs with `scripts/build_deb.py`; `ar` members, control metadata, md5sums and extracted `xterm`/`xtermd --help` verified; `dpkg -i` reported `install ok installed` with `Version: 1.0.0`, `Depends: libc6 (>= 2.31), libgcc-s1`, `Conflicts: xterm`; installed binaries printed `0xTerm 1.0.0` and `xtermd 1.0.0`; `dpkg -r` removed package files |
| RPM construction and verification | Passed | Built in Debian 11 rootfs with `rpmbuild`; `rpm -qp` showed `NAME=0xterm VERSION=1.0.0 ARCH=x86_64 LICENSE=LicenseRef-xTerm-Non-Commercial-1.0`, `Requires: libc.so.6()(64bit)`, `libgcc_s.so.1()(64bit)`, no `.build-id` files; `rpm2cpio` extraction and `xterm`/`xtermd --help` passed. Not installed in an RPM-based distribution |
| Arch `.pkg.tar.zst` construction and verification | Passed | Built in Debian 11 rootfs with `scripts/build_arch_pkg.py`; `.PKGINFO`/`.MTREE` present with `pkgname = 0xterm`, `pkgver = 1.0.0-1`, `arch = x86_64`; extraction and `xterm --help` passed. Not installed with `pacman` |
| AppImage construction and verification | Passed | Built in Debian 11 rootfs with pinned `appimagetool` 1.9.1 and pinned type2 runtime release `20251108` (both SHA-256 verified); `APPIMAGE_EXTRACT_AND_RUN=1 ... --help` passed. FUSE mount path not exercised |
| Portable `.tar.gz` construction and verification | Passed | Extracted and both `xterm --help` and `xtermd --help` passed |
| `scripts/verify-linux-artifacts.sh` (all five Linux formats) | Passed | Extracted/checked `.deb`, `.rpm`, Arch package, AppImage and tarball and ran bundled CLIs |
| SHA-256 checksum generation | Passed | Generated `SHA256SUMS.txt` with the same command used in workflows and verified all five artifacts with `sha256sum -c` |
| SBOM generation | Passed | `scripts/generate-sbom.py` produced CycloneDX 1.5 JSON with 356 components and 357 dependency nodes |
| `scripts/check-version.sh` | Passed | Accepts untagged `1.0.0` and tag `v1.0.0`, rejects `v1.0.1`; checks `Cargo.lock` and packaging placeholders |
| Icon assets | Passed | Generated PNG (16–1024), SVG, ICO (7 PNG entries) and ICNS; validated file signatures/structure |
| Windows installer/portable ZIP construction and smoke tests | Not run locally | Requires Windows and Inno Setup 6.3+; workflow defines portable ZIP, silent per-user install, Start Menu, PATH opt-in, daemon IPC, upgrade/uninstall checks |
| macOS app/DMG construction and smoke tests | Not run locally | Requires macOS `hdiutil`/`lipo`/`codesign`; workflow defines universal architecture, DMG mount, CLI, ad-hoc signature and daemon IPC checks |
| ARM64 Linux package construction/runtime | Not run locally | Cross-compilation check only; release workflow is configured to build ARM64 packages on `ubuntu-24.04-arm` inside Debian 11 |
| Interactive GUI end-to-end | Not verified headlessly | No interactive display session was used; unit/integration tests exercise PTY/daemon/terminal logic in-process |

## GitHub Actions workflows

Workflows are defined in `.github/workflows/ci.yml` and
`.github/workflows/release.yml` and are configured for pull requests, pushes
to `main`, manual dispatch and `v*` tag releases. In this local session they
have **not executed on GitHub**. In particular, `ubuntu-24.04-arm` runner
availability, container action setup, Inno Setup installation and macOS
signing/DMG checks in the configured workflows remain unverified until the
first CI run. Update this document with actual run URLs/results before
publishing a draft release.

## Local preparation history

An earlier host-only release build on this machine linked against host glibc
2.44 (requiring `GLIBC_2.43`) and was used only for early packaging script
debugging. The verified artifacts described above were rebuilt in the Debian 11
rootfs and link no symbols newer than `GLIBC_2.30`.

## What each verification level means

- **Compilation**: `cargo check` / `cargo build` succeeds; no runtime claim.
- **Tests**: Rust unit/integration tests pass on the target runner (Linux
  daemon lifecycle tests are Linux-only; Windows/macOS tests cover
  platform-independent logic).
- **Package construction**: archive structure, checksums and metadata
  validated.
- **Installation**: platform package manager or installer executes
  install/remove (verified for `.deb` via `dpkg` in the Debian 11 rootfs;
  Windows installer installation is defined in the release workflow but has
  not run yet).
- **Runtime startup**: packaged binary starts and prints `--help`/`--version`;
  in CI the daemon/client core tests also run.
- **Full verification**: interactive GUI, shell integration, SSH, containers,
  notifications, clipboard, IME/DPI and GPU rendering exercised on real
  desktops. This remains manual and must be recorded per release.
