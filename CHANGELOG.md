# Changelog

All notable changes to 0xTerm are documented here. Versions follow
`major.minor.patch` and release tags use `v<version>`.

## [1.0.0] - 2026-12-17

First cross-platform distribution release.

### Added

- Cross-platform platform abstraction (`xterm-core::platform`) for
  configuration/runtime paths, default and task shells, and Windows parent
  console attachment.
- Local IPC transport abstraction: Unix domain sockets with Linux peer UID
  validation, and loopback TCP with a random 256-bit handshake token on
  Windows.
- Native distribution assets and installers:
  - Linux `.deb` builder, RPM spec, Arch `.pkg.tar.zst` builder, AppImage
    recipe, portable `.tar.gz`, desktop entry, hicolor icons and AppStream
    metadata.
  - Windows Inno Setup installer (per-user, optional desktop/PATH tasks,
    silent modes) and portable ZIP, with embedded icon, manifest and version
    resources via `winresource`.
  - macOS universal `.app` bundle and compressed `.dmg` with ad-hoc signing.
- Deterministic icon generator producing PNG, SVG, ICO and ICNS assets.
- GitHub Actions CI for formatting, Clippy, cross-platform tests,
  cross-target checks and Linux package verification.
- Tag-driven release workflow producing Linux amd64/arm64 packages, Windows
  installer/ZIP and macOS DMG, plus `SHA256SUMS.txt`, CycloneDX SBOM,
  build provenance attestations and a reviewable draft GitHub release.
- Version consistency checker, SBOM generator, artifact verifier and English
  documentation (installation, compatibility, building, release, signing and
  verification status).

### Changed

- Workspace version set to `1.0.0`; crates inherit workspace metadata.
- Removed unused `sha2`, `wasmi` and `wat` dependencies and refreshed
  `Cargo.lock`.
- Window title, branding and CLI help/version output use the `0xTerm` name.
- Linux uses `eframe` X11/Wayland features only on Linux targets; the window
  embeds the 0xTerm icon at runtime.
- Windows default shell prefers PowerShell 7, then Windows PowerShell, then
  `cmd.exe`; background tasks use PowerShell scripts.
- Windows and macOS configuration locations follow native per-user
  conventions; Linux keeps `$XDG_CONFIG_HOME/xterm-rs` for upgrade
  compatibility.

### Fixed

- Security detector regexes now parse and match private keys and tokens
  correctly.
- Daemon accept loop tolerates malformed or unauthenticated local connection
  probes without exiting.
- Cross-platform IPC and process-stop paths (`taskkill` on Windows,
  `notify-send` on Linux, `osascript` on macOS).

### Known limitations

- Windows and macOS artifacts are unsigned (macOS ad-hoc signed only).
- No automatic updater, system tray, or Windows ARM64 packages.
- Some interactive GUI features and platform-specific installers require
  manual desktop verification; see `docs/verification.md`.
