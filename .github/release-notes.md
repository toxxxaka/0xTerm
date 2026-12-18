# 0xTerm v@VERSION@ — Complete Administration Workspace & Performance Update

> **Release status:** downloadable **pre-release** pending physical Windows 11 desktop acceptance (GitHub Actions windows-latest compile + installer/portable smoke tests pass). Windows artifacts are **unsigned** — verify the published `SHA256SUMS.txt` before running. This release upgrades previous versions in place and preserves `%APPDATA%\0xTerm` settings, saved hosts, keys and snippets.

## Highlights

### Keyboard accessibility (hotfix)
- Enter confirms modal dialogs and activates the focused button; Escape closes/cancels; Tab / Shift+Tab follow widget order.
- Paste confirmation auto-focuses its primary button, so Enter confirms without risking a stray newline in the terminal; Escape cancels.
- Focus returns to the terminal when a dialog closes.
- Clear, theme-consistent focus outline on focused widgets.
- Destructive actions (container removal, SFTP local/remote deletes) now require an explicit confirmation dialog, with the safe "Cancel" button focused by default — accidental Enter cannot delete.

### Native SFTP file manager (no external OpenSSH required)
- Integrated two-pane local/remote browser built on native Rust SSH (russh + russh-sftp): password, private-key (including encrypted) and SSH-agent authentication; TOFU host-fingerprint store with hard rejection on changed keys.
- Uploads/downloads (files and recursive directories) with progress, speed, ETA, cancellation, retry and configurable parallelism (1–4); name-conflict resolution (overwrite all / skip existing); drag-and-drop uploads from Explorer; hidden files, filtering, Unix permissions, properties, remote path copy; create/rename/delete on both sides; "open terminal here"; one-click public-key deployment to `authorized_keys`.

### Container manager (Docker & Podman)
- Engine discovery with client/daemon/socket status and actionable errors, container and image listing, start/stop/restart/remove, logs, inspect with resource statistics, one-shot exec, image pull, and a full create form (ports, volumes, environment, network) alongside the hardened quick-isolation profile. All engine work runs on background threads — the UI stays responsive.

### Configuration backup and restore
- Versioned archive with SHA-256 integrity and optional password encryption (ChaCha20-Poly1305, PBKDF2-HMAC-SHA256 200k). Secrets are only written inside encrypted archives. Selective restore with preview; scheduled local backups with configurable retention.

### Update checker
- Official GitHub releases API with stable/pre-release channels, release notes, download links, manual check and optional automatic checks (configurable frequency). Handles offline operation, timeouts and rate limits without blocking startup.

### Advanced tabs & global palette
- Drag-and-drop tab reordering, pinned tabs (protected from mass close), tab colors, duplication, recently-closed history with reopen, close other/left/right, background activity indicator — all persisted in sessions.
- Command palette now fuzzy-searches actions, open tabs (direct switch), SSH hosts (quick connect), snippets (insert), workspaces and shell profiles, with recent items.

### Critical fixes
- **Docker "No such file or directory (os error 2)"**: executable resolution previously depended on the GUI process PATH, which desktop launchers strip. All executables (docker, podman, ssh, ssh-keygen) now resolve through a centralized subsystem with explicit error categories and bundled-tool priority.
- **Stale daemon lock** after a crashed session no longer permanently blocks startup (automatic recovery when the IPC socket does not answer).

### Performance
- Coalesced UI wakeups during heavy output (requests faster than 4 ms are merged with a trailing repaint); minimized windows wake at ~4 Hz while sessions keep running.
- Measured on the reference Linux host: empty-grid rebuild frame **61.9 µs → 47.3 µs (−23.6% time)**; no regressions in echo latency, flood throughput or memory. Full data: `0xTerm-v@VERSION@-benchmark-report.md`.

### Self-contained Windows SSH
- The installer and portable package bundle pinned Win32-OpenSSH **client** tools (`ssh.exe`, `ssh-keygen.exe`, `ssh-add.exe`, `ssh-agent.exe`; BSD license included under `OpenSSH\LICENSE.txt`) discovered automatically before the system PATH. No manual OpenSSH installation is required for interactive SSH, keys, tunnels and ProxyJump; SFTP is fully native and does not use these binaries.

## Download (Windows x64)

| File | Purpose |
| --- | --- |
| [`0xTerm-v@VERSION@-windows-x64-setup.exe`](https://github.com/toxxxaka/0xTerm/releases/download/v@VERSION@/0xTerm-v@VERSION@-windows-x64-setup.exe) | Offline per-user installer (upgrades previous versions preserving `%APPDATA%\0xTerm`) |
| [`0xTerm-v@VERSION@-windows-x64-portable.zip`](https://github.com/toxxxaka/0xTerm/releases/download/v@VERSION@/0xTerm-v@VERSION@-windows-x64-portable.zip) | Portable ZIP (`0xTerm.exe`, legacy `xterm.exe`, `xtermd.exe`, `OpenSSH\`) |
| [`SHA256SUMS.txt`](https://github.com/toxxxaka/0xTerm/releases/download/v@VERSION@/SHA256SUMS.txt) | SHA-256 checksums |
| [`0xTerm-v@VERSION@-sbom.cdx.json`](https://github.com/toxxxaka/0xTerm/releases/download/v@VERSION@/0xTerm-v@VERSION@-sbom.cdx.json) | CycloneDX SBOM |
| [`0xTerm-v@VERSION@-benchmark-report.md`](https://github.com/toxxxaka/0xTerm/releases/download/v@VERSION@/0xTerm-v@VERSION@-benchmark-report.md) | Linux-host benchmark report (no Windows performance claims) |

## Verification

- Local: fmt, Clippy `-D warnings`, workspace tests (87 client + daemon/core unit and integration tests), GUI keyboard/tracker regression tests, new regression tests for tabs, palette, backup, containers, SFTP fixtures and executable discovery.
- CI (windows-latest): release build with `--locked`, Inno Setup packaging, portable ZIP, installer install/uninstall lifecycle smoke test, bundled OpenSSH presence and `ssh -V` execution check, artifact checksum verification.
- Physical Windows 11 desktop acceptance remains pending — this is the reason the release is marked pre-release.

## Known limitations

- macOS build and validation are not part of this release (opt-in via repository variable).
- Container engine operations were not exercised against a live Docker/Podman in the development sandbox; error paths are covered by unit tests and verified behavior is limited to engine discovery logic.
- Windows artifacts are unsigned (no code-signing certificate).
