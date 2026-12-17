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
and changelog are synchronized to `1.0.1` / `v1.0.1`; Windows uses the `x64`
artifact label (`0xTerm-v1.0.1-windows-x64-setup.exe`,
`0xTerm-v1.0.1-windows-x64-portable.zip`).

## Release authorization and Windows 11 validation

The v1.0.1 release is authorized as a stable Windows-focused release provided
all available automated Windows compilation, packaging, dependency inspection,
runtime/smoke tests and security checks pass. Physical Windows 11 desktop
acceptance validation is explicitly **pending** and will be performed by the
user after download; this is disclosed in the release notes and
[verification.md](verification.md). CI `windows-latest` is Windows Server and
is supplementary automated coverage, not physical Windows 11 validation.

The cancelled macOS test matrix is preserved in CI but is not a dependency of
the v1.0.1 publish job. Linux and macOS builds remain configured for separate
platform validation; this Windows-focused release attaches validated Windows
x64 artifacts plus checksums, SBOM and benchmark report.

## CI (`.github/workflows/ci.yml`)

Pull requests, pushes to `main` and `release/**`, and manual dispatch run:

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

Triggered by pushing `v*` tags:

1. **validate** — tag matches the Cargo workspace version.
2. **windows** — `windows-latest`: Inno Setup 6, release build with static CRT,
   `package-windows.ps1` (PE/version/import/ZIP verification), `smoke-windows.
   ps1`, artifact upload `windows-x64`.
3. **linux** / **macos** — preserved platform build/verification jobs. They
   are intentionally not dependencies of the publish job so unavailable or
   cancelled macOS runners do not block the Windows-focused release.
4. **publish** — depends on `validate` and `windows` only. Downloads the
   validated Windows artifact, copies the benchmark report, generates the
   CycloneDX SBOM and `SHA256SUMS.txt` after packaging, verifies checksums,
   attests build provenance, creates the GitHub Release with title
   `0xTerm v1.0.1 — Windows 11 Native Performance Update`, and explicitly
   patches release metadata to `draft: false`, `prerelease: false`,
   `make_latest: true`. It refuses to overwrite an already-published release.
   A final job step downloads the published installer and checksum file and
   verifies the published hash matches the installer.

Artifacts attached to the v1.0.2 hotfix release:

- `0xTerm-v1.0.3-windows-x64-setup.exe`
- `0xTerm-v1.0.3-windows-x64-portable.zip`
- `0xTerm-v1.0.2-sbom.cdx.json`
- `0xTerm-v1.0.2-benchmark-report.md`
- `SHA256SUMS.txt`

Do not attach outdated v1.0.0 binaries. Signing is optional; unsigned
artifacts are clearly marked in the release notes. See [signing.md](signing.md).

## Current v1.0.2 hotfix status

`v1.0.2` was tagged on commit `e0d5053ba173560cddb894766b10e0939806c434`
(main). Release workflow run
[`50054505187`](https://github.com/toxxxaka/0xTerm/actions/runs/50054505187)
passed validate, Windows x86_64 build/package/smoke (including real GUI startup
via wgpu fallback) and Linux amd64/arm64 jobs; macOS was cancelled because the
`macos-14-arm64-us-default` runner configuration is unsupported and is
non-blocking. The publish job created the release and all assets, then exited
on an invalid PATCH endpoint used to add the v1.0.1 warning; commit `80e14a8`
fixed the endpoint and added the idempotent maintenance workflow. Maintenance
run [`50056639960`](https://github.com/toxxxaka/0xTerm/actions/runs/50056639960)
passed: v1.0.1 now carries the prominent known-issue warning, v1.0.2 metadata
is `draft: false`, `prerelease: true`, `make_latest: false`, and the published
installer download checksum matched `SHA256SUMS.txt`.

Published pre-release: <https://github.com/toxxxaka/0xTerm/releases/tag/v1.0.2>
Installer size 7,591,267 bytes; SHA-256
`9b31b0ae145aa3ebe3b27fe8d5b654ef71393908992cb7eb2f7fd1d2a22c9d1e`.
Physical Windows 11 desktop validation is pending user confirmation; promote
to stable/Latest only after that validation passes.


## v1.0.3 release plan

`feat/v1.0.3` implements the advanced SSH workspace, snippets, keys, tunnels, logging/activity, diagnostics, themes and performance modes while preserving the v1.0.2 Windows startup hotfix. After local and CI validation (Windows package/GUI smoke included), the branch is integrated into `main`, tagged `v1.0.3`, and published as a **pre-release** (`draft: false`, `prerelease: true`, `make_latest: false`) until physical Windows 11 user acceptance passes. Title: `0xTerm v1.0.3 — Advanced SSH Workspace & Native Performance Update`.


## v1.0.4 keyboard hotfix status

`hotfix/v1.0.4` fixes the v1.0.3 keyboard regression through legacy shortcut preference sanitization, modifier-only key filtering, exact modifier matching, chronological `KeyboardState` modifier/focus tracking, terminal input consistency, capture/focus cleanup and shortcut diagnostics. CI and Windows installed-GUI keyboard smoke must pass before merge/tag; the release workflow publishes v1.0.4 as a pre-release (`draft: false`, `prerelease: true`, `make_latest: false`) pending physical Windows 11 acceptance. Title: `0xTerm v1.0.4 — Critical Keyboard Input Hotfix`.
