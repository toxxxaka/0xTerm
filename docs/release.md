# Release process

## Versioning

The single source of truth is `[workspace.package].version` in root
`Cargo.toml`. All workspace crates inherit it.

- Versions must be numeric `major.minor.patch`.
- Tags are `v<version>` (for v1.0.1: `v1.0.1`). Never overwrite an existing
  tag without explicit approval.
- `scripts/check-version.sh <tag>` fails if the tag differs from the workspace
  version, if a crate hard-codes a version, if packaging templates lack
  placeholders, or if `Cargo.lock` is stale.
- Package templates consume `@VERSION@`, `@VERSION_NUMERIC@` and Windows
  `@ARTIFACT_ARCH@`; update `Cargo.toml` and refresh `Cargo.lock`, then tag.

For v1.0.1 the workspace, `Cargo.lock`, docs, installer/portable names, SBOM
and changelog are synchronized to `1.0.1` / `v1.0.1` and Windows uses the
`x64` artifact label (`0xTerm-v1.0.1-windows-x64-setup.exe`,
`0xTerm-v1.0.1-windows-x64-portable.zip`).

## Mandatory clean Windows 11 release gate

Stable publication is blocked until a genuine clean Windows 11 x86_64
machine (no developer tools, offline after download) passes the checklist in
[verification.md](verification.md): install/wizard/silent/uninstall, upgrade
preserving settings, shells (PowerShell 7, Windows PowerShell, CMD, WSL, Git
Bash), Unicode/IME, clipboard, shortcuts, resize, tabs/panes, daemon restart,
persistence, optional PATH/Explorer context, and GPU/RDP where possible.
GitHub `windows-latest` runners are Windows Server and do **not** satisfy this
gate.

If clean Windows 11 validation is unavailable or fails: do not publish a
stable release; preserve the work on the release branch, prepare a draft only
if appropriate, and record the exact blocker in `docs/verification.md`.

## CI (`.github/workflows/ci.yml`)

Pull requests, pushes to `main`, and manual dispatch run:

1. **Version consistency** — `scripts/check-version.sh`.
2. **Lint** — `cargo fmt --all -- --check` and Clippy with `-D warnings`.
3. **Tests** — workspace tests on Ubuntu 22.04, Windows latest and macOS 14.
4. **Cross-checks** — Windows MSVC x64, macOS x86_64/aarch64, Linux aarch64.
5. **Linux packages** — Debian 11 container: desktop validation, release
   build, five package formats, extract/CLI verification, SBOM, checksums.
6. **Windows packages** — `windows-latest`: release build with static CRT,
   Inno Setup 6.3+, `package-windows.ps1` (includes PE architecture/version/
   import inspection rejecting dynamic VC++/UCRT imports), `verify-windows-
   artifacts.ps1`, SBOM, SHA256SUMS, and `smoke-windows.ps1` (portable,
   installer, daemon IPC, upgrade, uninstall, PATH and Explorer context-menu
   opt-in/removal).

All third-party actions are pinned to commit SHAs. Permissions are read-only
except release publishing.

## Release workflow (`.github/workflows/release.yml`)

Triggered by pushing `v*` tags, with release-job permissions constrained to
the publishing job:

1. **validate** — tag must match the Cargo workspace version.
2. **linux** — `amd64` (`ubuntu-22.04`) and `arm64` (`ubuntu-24.04-arm`)
   inside Debian 11 containers with pinned snapshot
   `20260824T000000Z`, checksum-verified Rust 1.100.1, all five formats and
   `verify-linux-artifacts.sh`.
3. **windows** — `windows-latest`: installs Inno Setup 6, builds release
   binaries, `package-windows.ps1`, then `smoke-windows.ps1`.
4. **macos** — universal app/DMG, CLI and daemon IPC smoke tests, ad-hoc
   signature check.
5. **publish-draft** — combines artifacts, generates CycloneDX SBOM and
   `SHA256SUMS.txt` after all packaging/signing steps, creates build provenance
   attestations, and creates/updates a **draft** GitHub Release titled
   `0xTerm v1.0.1 — Windows 11 Native Performance Update` with polished
   Windows-first notes. It refuses to overwrite an already-published release.
   A human reviews checksums, signing status and clean Windows 11 validation
   before publishing stable (`draft: false`, `prerelease: false`,
   `make_latest: true`).

Expected artifacts:

- `0xTerm-v1.0.1-windows-x64-setup.exe`
- `0xTerm-v1.0.1-windows-x64-portable.zip`
- `0xTerm-v1.0.1-linux-amd64.{deb,rpm,AppImage,tar.gz}` and
  `0xTerm-v1.0.1-linux-amd64.pkg.tar.zst`
- `0xTerm-v1.0.1-linux-arm64.{deb,rpm,AppImage,tar.gz}` and
  `0xTerm-v1.0.1-linux-arm64.pkg.tar.zst`
- `0xTerm-v1.0.1-macos-universal.dmg`
- `0xTerm-v1.0.1-sbom.cdx.json`
- `0xTerm-v1.0.1-benchmark-report.md`
- `SHA256SUMS.txt`

Do not attach outdated v1.0.0 binaries. Signing is optional; unsigned
artifacts must be clearly marked and checksums generated after final
packaging/signing. See [signing.md](signing.md).

## Current v1.0.1 status

The release branch `release/v1.0.1` is pushed. CI run `50035889092` on commit
`08340c1` passed the Linux package, Windows package/smoke, Ubuntu/Windows
tests, version/lint and cross-target checks; the macOS test matrix job was
cancelled. The mandatory clean Windows 11 validation gate is still unmet
(`windows-latest` is Windows Server), so no stable release has been published
and no `v1.0.1` tag/release is created until that gate passes. The requested
publication URL `https://github.com/LowderPlay/cheburcheck/releases` also does
not match the configured remote `git@github.com:toxxxaka/0xTerm.git`; access
to/ownership of the requested repository must be resolved before publishing.
