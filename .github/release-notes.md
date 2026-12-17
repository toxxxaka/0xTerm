# 0xTerm v@VERSION@ — Advanced SSH Workspace & Native Performance Update

0xTerm v@VERSION@ turns the terminal into a native SSH and infrastructure workspace while keeping the single-binary Rust architecture, fast terminal engine and daemon-owned sessions.

> **Pre-release status:** automated Linux and Windows CI (including real installed GUI startup/smoke tests on `windows-latest`) must pass before tagging; physical Windows 11 desktop acceptance remains pending your confirmation, so this release is published as a **pre-release** (not stable/Latest) until you verify it. Windows artifacts are **unsigned**; SmartScreen may warn. Verify SHA-256 before running and report issues at <https://github.com/toxxxaka/0xTerm/issues>. v1.0.2's Windows startup hotfix (audit lock, diagnostics, wgpu fallback, `0xTerm.exe`) is preserved.

## Download (Windows x64)

| File | Purpose |
| --- | --- |
| [`0xTerm-v@VERSION@-windows-x64-setup.exe`](https://github.com/toxxxaka/0xTerm/releases/download/v@VERSION@/0xTerm-v@VERSION@-windows-x64-setup.exe) | **Recommended.** Self-contained offline per-user installer; upgrades v1.0.1/v1.0.2 preserving `%APPDATA%\0xTerm` settings, snippets, hosts, keys, tunnels, workspaces and prefs |
| [`0xTerm-v@VERSION@-windows-x64-portable.zip`](https://github.com/toxxxaka/0xTerm/releases/download/v@VERSION@/0xTerm-v@VERSION@-windows-x64-portable.zip) | Portable folder; run `0xTerm.exe` (legacy `xterm.exe` + `xtermd.exe` included) |
| [`SHA256SUMS.txt`](https://github.com/toxxxaka/0xTerm/releases/download/v@VERSION@/SHA256SUMS.txt) | SHA-256 checksums for all attached files |
| [`0xTerm-v@VERSION@-sbom.cdx.json`](https://github.com/toxxxaka/0xTerm/releases/download/v@VERSION@/0xTerm-v@VERSION@-sbom.cdx.json) | CycloneDX 1.5 SBOM |
| [`0xTerm-v@VERSION@-benchmark-report.md`](https://github.com/toxxxaka/0xTerm/releases/download/v@VERSION@/0xTerm-v@VERSION@-benchmark-report.md) | Measured benchmark report (Linux host; no Windows performance claim) |

## Highlights

### Advanced native snippets manager
- Create, edit, duplicate, delete snippets with names, descriptions, nested folders, tags, favorites and pins; instant search, recent usage and context menus.
- Copy, Insert (bracketed paste, no execution) and Run actions for active local or SSH pane; `{{variable}}` / `${variable}` placeholders with input dialog; configurable confirmation for multiline Run.
- Multiline shell syntax-highlighted editor; JSON import/export; legacy saved commands migrate automatically to `snippets.json`.
- Quick access: `Ctrl+Shift+K` / sidebar Snippets / command palette / per-row buttons.

### Advanced SSH host manager
- Saved name, host/IP, port, user, auth method (key / agent / password), encrypted vault credentials, ProxyJump, timeout, keepalive, startup directory/commands, SetEnv variables, forwards, tags, folders, notes, favorites, recent sorting.
- Create/edit/duplicate/delete, search/sort/filter, connection test, one-click new tab or split-right/split-down, reconnect, known-host fingerprint display, OpenSSH config import, JSON export (secrets excluded), detailed errors, host-key verification via OpenSSH `StrictHostKeyChecking=ask` (changed keys rejected).
- SSH password/passphrase input is supplied through `SSH_ASKPASS` from the local vault, never on the command line or logs.

### Native SSH key manager & ssh-copy-id
- Import existing OpenSSH keys, generate Ed25519 or RSA-3072 via `ssh-keygen` (optional passphrase, stored in DPAPI vault on Windows), view type/fingerprint/public key/associated hosts, copy/export public key, confirmed private-key export, delete records.
- Graphical public-key deployment: select key + saved host, append to `~/.ssh/authorized_keys` preserving existing entries and avoiding duplicates with `umask 077`/`chmod 600`, then verify authentication with the deployed key and report result.

### Port forwarding manager
- Local `-L`, remote `-R` and SOCKS5 `-D` rules with name, bind address (safe default `127.0.0.1`), listen/destination ports, groups, favorites and auto-reconnect.
- Daemon-owned background tunnels via new `RunTunnel` IPC: persist after closing the GUI, show status/uptime/errors, start/stop individual rules or groups, detect local port conflicts with actionable errors, exponential reconnect delay.

### Keyboard navigation
- **Alt+Left / Alt+Right** previous/next tab by default, wrapping first↔last, with **Ctrl+PageUp / Ctrl+PageDown** preserved as secondary bindings.
- Searchable shortcut editor with multiple bindings per action, conflict detection, per-binding remove, per-action reset, restore defaults, JSON import/export; existing custom bindings preserved via backward-compatible deserialization. Modifier-only key events (Alt/Ctrl/Shift/Super presses) are ignored during capture so the full chord such as Alt+Right or Ctrl+Alt+Shift+K is recorded. App shortcuts are intercepted before shell forwarding.

### Native Windows 11 UX, themes and performance modes
- Sidebar sections for SSH Hosts, Snippets, SSH Keys, Port Forwarding, Background Tasks, Workspaces, Logs & Diagnostics, Settings.
- Dark / Light / System theme selection, compact vs comfortable density, consistent dialogs/tooltips/context menus/empty states, responsive modal sizing, DPI-aware native window and existing DWM dark chrome.
- Performance modes: Automatic (adapts alert polling to AC/battery and Remote Desktop), Maximum (500 ms), Balanced (2 s), Battery Saver (5 s), Compatibility (wgpu renderer preferred). Primary renderer remains OpenGL/glow with automatic wgpu fallback and CPU adapter support; minimized/inactive windows do not busy-repaint.

### Secure local storage
- Windows credentials (SSH passwords, key passphrases, generated-key passphrases) encrypted with per-user **Windows DPAPI** (`CryptProtectData`) in `secrets.dat`; non-Windows fallback is a documented 0600 user-only file. No accounts, cloud sync or telemetry.
- Hosts, snippets, keys, tunnels and preferences are atomic JSON files in `%APPDATA%\0xTerm`; imports validate size/fields; export excludes secrets. Private key files remain OpenSSH-formatted (passphrase-protected recommended) in user-scoped paths.

### Permanent logging, optional activity history & diagnostic center
- Always-on system logs in `%LOCALAPPDATA%\0xTerm\logs\application.log` and `startup.log` (severity, timestamp, component, event, detail, pid/version; UTF-8; 2 MiB/512 KiB rotation with `.previous` backup; redaction of token-like substrings).
- Optional local activity history (disabled by default) with per-category toggles, searchable viewer, delete/clear/export, retention/storage bounds; independent from system logs.
- Logs & Diagnostics section: live system logs with search/severity/component filters, copy entry, open log folder, clear, activity controls, and one-click sanitized diagnostic report export (`diagnostic-<timestamp>.txt`) containing version/OS/CPU/settings summary/daemon status/recent redacted logs.

## Installation (Windows 11 x64)

1. Download setup `.exe` and `SHA256SUMS.txt`; verify in PowerShell:
   ```powershell
   Get-FileHash -Algorithm SHA256 .\0xTerm-v@VERSION@-windows-x64-setup.exe
   Get-Content .\SHA256SUMS.txt
   ```
2. Run the installer. It upgrades v1.0.1/v1.0.2 per-user in `%LOCALAPPDATA%\Programs\0xTerm` without admin rights and preserves `%APPDATA%\0xTerm` data. No Rust/VS/SDK/VC++/WebView2/.NET/Python/Node/network prerequisite (static MSVC CRT, bundled wgpu fallback).
3. Launch **0xTerm** from Start Menu/Search or run `%LOCALAPPDATA%\Programs\0xTerm\0xTerm.exe`; legacy `xterm.exe`, `0xterm` CLI and `xtermd.exe` remain compatible.
4. Optional tasks remain unchecked: desktop shortcut, PATH, Explorer “Open in 0xTerm”. No default-terminal registry hack, shell auto-install or auto-elevation.

## Verification and limitations

- Automated Windows CI (`windows-latest`, Windows Server): release build, static-CRT PE/import inspection, installer + portable build, smoke lifecycle/upgrade/uninstall/IPC and **real installed GUI startup test** (window creation, process alive, live interactive shell pane) via wgpu fallback when OpenGL 1.1 is unavailable. Linux CI builds/packages preserve compatibility; macOS test matrix is preserved but cancelled upstream runner config and non-blocking.
- **Pending physical Windows 11 desktop acceptance by the user**: visual layout/density/themes, real OpenGL/wgpu rendering, PowerShell/CMD/WSL/Git Bash sessions, SSH to real servers, key generation/deployment, tunnels against real infrastructure, clipboard/IME/high-DPI/multi-monitor/RDP/power behavior. This release is therefore a pre-release, not Latest/stable.
- Windows artifacts unsigned. No Windows performance numbers claimed; benchmark report is Linux-host measurements. No automatic updater, tray icon, Windows toast notifications or ARM64 builds. System logs are local only; activity history is off by default. No SSH config evaluation (`-F none`); ProxyJump/agent/auth depend on installed OpenSSH; saved password askpass behavior depends on OpenSSH client. Container profiles Linux-host only. OpenSSH `ssh-keygen`/`ssh` must exist for key/tunnel/deploy features (not auto-installed).

## Integrity

Verify `SHA256SUMS.txt` (`sha256sum -c` or `Get-FileHash`). SBOM `0xTerm-v@VERSION@-sbom.cdx.json`; changelog in `CHANGELOG.md` (`[1.0.3]`). Logs locations: `%LOCALAPPDATA%\0xTerm\logs\{application,startup}.log`; diagnostic reports saved there too.
