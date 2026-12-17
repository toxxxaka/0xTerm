# Release process

## Versioning

The single source of truth for the application version is
`[workspace.package].version` in the root `Cargo.toml`. All workspace crates
use `version.workspace = true`.

- Versions must be numeric `major.minor.patch` (for Windows version resources
  and package metadata).
- Release tags are `v<version>` (for example `v1.0.0`).
- `scripts/check-version.sh <tag>` fails if the tag differs from the workspace
  version or if a workspace crate hard-codes its own version.
- Package templates consume the version at build time: Inno Setup, macOS
  `Info.plist`, Linux AppStream metadata and RPM spec all receive it from the
  packaging scripts. No version is duplicated as a literal in packaging
  templates.

To prepare a release, update the version in `Cargo.toml`, run
`cargo check --workspace` to refresh `Cargo.lock`, update `Cargo.lock` package
versions for workspace crates, commit, tag `v<version>`, and push the tag.

## CI (`.github/workflows/ci.yml`)

Pull requests and pushes to `main` run:

1. **Version consistency** — `scripts/check-version.sh`.
2. **Lint** — `cargo fmt --all -- --check` and
   `cargo clippy --workspace --all-targets --locked -- -D warnings`.
3. **Tests** — `cargo test --workspace --locked -- --test-threads=1` on
   Ubuntu 22.04 (x86_64), Windows latest (x86_64 MSVC) and macOS 14 (arm64).
4. **Cross-checks** — `cargo check --workspace --all-targets --locked` for
   x86_64 Windows MSVC, x86_64 macOS, aarch64 macOS and aarch64 Linux.
5. **Linux package smoke test** — inside a `debian:bullseye` container with
   pinned Debian snapshot sources: validate the desktop entry, build release
   binaries, build `.deb`, `.rpm`,
   Arch `.pkg.tar.zst`, `.AppImage` and portable `.tar.gz`, verify package
   extraction/checksums and CLI execution, generate an SBOM and checksums, and
   upload artifacts for 7 days.

All third-party GitHub Actions are pinned to commit SHAs with version comments.
Workflow permissions are read-only except in the release publishing job.

## Release workflow (`.github/workflows/release.yml`)

Triggered by pushing a tag matching `v*`:

1. **validate** — verifies the tag matches the Cargo workspace version.
2. **linux** — matrix:
   - `ubuntu-22.04` → `amd64` artifacts
   - `ubuntu-24.04-arm` → `arm64` artifacts

   Both run in a `debian:bullseye` container with Debian snapshot sources
   pinned to `20260824T000000Z` (glibc 2.31 baseline), install Rust 1.100.1
   via checksum-verified `rustup-init` 1.29.3, build release binaries, build
   all five Linux formats, verify them, and upload artifacts.
3. **windows** — `windows-latest`: installs Inno Setup 6 (6.3+ for `x64compatible` mode) via Chocolatey,
   builds release binaries, builds installer + portable ZIP, then verifies:
   portable ZIP contents and `--version` output, silent install (per-user),
   installed `xterm --version`, Start Menu shortcut, no unconsented PATH
   change, daemon IPC `--list`/`--stop-daemon` lifecycle over the loopback
   token transport, silent in-place upgrade with config sentinel preserved,
   silent uninstall with config preserved, and opt-in PATH task
   add/remove behavior.
4. **macos** — `macos-14`: builds arm64 and x86_64 targets, packages universal
   `.app` and `.dmg`, mounts the DMG read-only, checks both binaries and
   universal architectures, runs CLI `--version`/`--help`, verifies the ad-hoc
   signature and the `Applications` symlink, runs a daemon IPC lifecycle smoke
   test with an isolated runtime directory, then uploads.
5. **publish-draft** — downloads all artifacts, generates the CycloneDX SBOM
   and `SHA256SUMS.txt`, creates GitHub build provenance attestations
   (`actions/attest-build-provenance` v2.4.0), and creates or updates a
   **draft** GitHub Release. A human must review checksums, installers, signing
   status and verification notes before publishing the draft.

Artifacts produced:

- `0xTerm-v<version>-linux-amd64.{deb,rpm,AppImage,tar.gz}`
- `0xTerm-v<version>-linux-amd64.pkg.tar.zst`
- `0xTerm-v<version>-linux-arm64.{deb,rpm,AppImage,tar.gz}`
- `0xTerm-v<version>-linux-arm64.pkg.tar.zst`
- `0xTerm-v<version>-windows-x86_64-setup.exe`
- `0xTerm-v<version>-windows-x86_64-portable.zip`
- `0xTerm-v<version>-macos-universal.dmg`
- `0xTerm-v<version>-sbom.cdx.json`
- `SHA256SUMS.txt`

## Manual triggers and checks

There is no automatic publish or update channel. Tags should be created only
from a reviewed, passing commit. To rebuild without creating a tag, the CI
workflow supports `workflow_dispatch` and keeps validation artifacts for 7
days.

## Signing secrets

The pipeline currently ships unsigned Windows and macOS artifacts and makes no
signing claims. To enable signing later, configure repository secrets and add
conditional signing steps; requirements are documented in
[signing.md](signing.md).
