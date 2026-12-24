# Changelog

All notable changes to 0xTerm are documented here. Versions follow
`major.minor.patch` and release tags use `v<version>`.

## [1.0.13] - 2026-12-24 (stable)

- **Tab drag reordering**: mouse drag now reliably reorders tabs across multiple positions with a stable per-tab drag scope; active-tab selection is preserved through moves, and single click, middle-click close, double-click rename and the tab context menu keep working.
- **Wrap-around tab navigation**: Next on the last tab wraps to the first tab; Previous on the first tab wraps to the last tab.
- **Automatic close on shell exit**: natural shell/process completion (including typing `exit`) closes the pane or tab through the shared close/snapshot path, cleans up parked workspaces, and leaves offline spawn-error panes open for manual close.
- **Release status**: v1.0.13 is a stable non-pre-release Windows x64 release with a signed stable-channel update manifest. v1.0.11 and v1.0.12 pre-release tags, assets and manifests are preserved unchanged.

## [1.0.12] (pre-release — published 2026-12-24)

- **Sidebar scroll architecture**: fixed navigation rail now separates the fixed branding header, palette trigger and bottom Settings control from a single scrollable navigation region. Floating overlay scrollbar allocates zero width, hides when content fits and shows only during interaction/scrolling, so icons cannot shift and no gutter appears.
- **Collapsed sidebar layout**: every icon and selected pill shares the exact rail centerline at 100–200% DPI; hit targets span the row; group dividers are centered; final navigation item remains fully reachable above the fixed Settings button.
- **SFTP layout**: one compact connection toolbar (host selector, authentication state, connection status, Connect/Disconnect, overflow), adaptive single address bar per pane (breadcrumb navigation ↔ editable path mode), table headers and full-height scrollable file lists; secondary actions moved to overflow/context menus; advanced authentication moved to a dedicated dialog.
- **SFTP disconnected state**: concise empty remote browser matching the connected structure instead of a permanent connection form; transfer queue collapses automatically when idle.
- **Release status**: v1.0.11 tag/assets are unchanged; v1.0.12 requires a subsequent patch release after owner review and physical Windows 11 validation.

## [1.0.11] (pre-release — physical Windows 11 validation pending)

- **Sidebar**: corrected collapsed-rail icon centering, row/hit geometry, group dividers, mascot header, search and settings alignment; crisp pixel-snapped icon strokes; scrollbar gutters no longer overlap content.
- **Identity**: clean reprocessed mascot matte (no white/blue edge speckles, premultiplied downsizing, native-size textures at high DPI); left-head app logo and single-face 0xTerm wordmark preserved.
- **Liquid Glass**: accepted material system preserved (solid + glass, dark/light, theme galleries, live font preview).
- **SFTP**: compact two-row header, smaller pane chrome/rows, larger file display area, Terminal/Esc control moved to the left edge.
- **Containers**: separated card/header/row surfaces with clear borders and scrollbar gutter.
- **Windows updater reliability**: helper staged outside install directory, job-breakaway fallback, durable phase logs, rollback + reopen, pipe draining; installer relaunch fallback for legacy v1.0.10 helper silent upgrades; real-Inno Windows CI validation workflow.

## [1.0.10] (pre-release — physical Windows 11 validation pending)

- **NULL Identity & Crimson Edition**: original "Null Void" empty-set aperture logo and `NULL EXTERM` wordmark; crimson signal palette replaces orange/salmon accents while keeping semantic colours and existing themes/terminal palettes.
- **Windows 11 chrome**: DWM caption/text/border colours, dark mode and rounded corners with High Contrast respected; native title bar and Snap Layouts kept.
- **SFTP**: hydrates saved passwords/Keychain identities from the vault (fixing false "password not saved"), resizable persisted split, editable path bars with breadcrumbs/Home, persisted local/remote navigation, aligned sortable columns, Shift/Ctrl and keyboard selection, terminal-here/copy-path/properties actions, and Documents/Home local start.
- **Single version source**: `xterm_core::VERSION` drives every UI, CLI and updater version label; regression tests added.
- **Updater**: v1.0.9 Ed25519 manifest protocol, fail-closed verification, rollback and Windows updater E2E preserved.

## [1.0.9] (pre-release)

- Secure signed manifest updater, SFTP history/pause-resume and Junction workspace polish.

## [1.0.8] (pre-release)

- Route terminal and dialog input separately and decouple terminal zoom from UI scale.
- Default to literal snippets and offer explicit parameters with a preview.
- Repair saved SSH credential lookup and expose dedicated administration pages.
- Use kernel locking for daemon startup and offer explicit full exit.
- Exercise GUI keyboard input and full shutdown in both Windows packages.

## [1.0.7] - 2026-12-18 (pre-release — physical Windows 11 validation pending)

Complete administration workspace update: native SFTP, container manager, backup/restore, update checker, advanced tabs, global palette and self-contained Windows SSH.

### Added

- **Keyboard accessibility hotfix**: Enter confirms modal dialogs (paste confirmation auto-focuses its primary button, so Enter cannot inject a stray newline into the terminal); Escape closes/cancels; focus returns to the terminal when a dialog closes; theme-consistent focus outline; destructive actions (container removal, SFTP local/remote deletes) require an explicit confirmation dialog with the safe "Cancel" button focused by default. Covered by new regression tests.
- **Native SFTP file manager** (`src/sftpnet.rs`, `src/app/sftp.rs`): integrated two-pane local/remote browser on russh + russh-sftp (no external OpenSSH binaries). Password/key/agent authentication, encrypted private keys, TOFU host-fingerprint store with changed-key rejection, recursive uploads/downloads with progress/speed/ETA, transfer queue with configurable parallelism (1–4), cancellation, retry, conflict resolution, drag-and-drop uploads, hidden files, filtering, Unix permissions, properties, remote path copy, "open terminal here", public-key deployment to `authorized_keys`.
- **Container manager** (`src/containers.rs`, `src/app/containers_ui.rs`): Docker and Podman discovery with daemon/socket status, container/image listing, start/stop/restart/remove, logs, inspect with resource statistics, one-shot exec, image pull, full create form (ports, volumes, env, network) and the previous hardened quick-create isolation profile. All engine operations run on background threads — the UI never blocks.
- **Configuration backup and restore** (`src/backup.rs`, `src/app/backup_ui.rs`): versioned JSON archive with SHA-256 integrity, optional password encryption (ChaCha20-Poly1305 + PBKDF2-HMAC-SHA256, 200 000 iterations); secrets are only stored inside encrypted archives; selective restore with preview; scheduled local backups with retention.
- **Update availability checker** (`src/updates.rs`, `src/app/updates_ui.rs`): official GitHub releases API, stable/pre-release channels, release notes and download links, manual check, optional automatic checks with configurable frequency, offline/rate-limit/timeout handling, never blocks startup.
- **Advanced tab management**: drag-and-drop reordering, pinned tabs (protected from mass close), tab colors, duplication, recently-closed history with reopen, close other/left/right, background activity indicator, pin/color persisted in sessions.
- **Global command palette** (`src/app/palette.rs`): fuzzy search across actions, open tabs (direct switching), SSH hosts (quick connect), snippets (insertion), workspaces, shell profiles; recent items and keyboard navigation.
- **Centralized executable discovery** (`src/exec.rs`): bundled-tools-first resolution (installer `OpenSSH\` directory), then PATH, then platform system directories; categorized, actionable launch-failure diagnostics. Container engines, `ssh` and `ssh-keygen` all resolve through it, and the daemon receives absolute paths.
- **Self-contained Windows SSH**: the Windows package now bundles pinned Win32-OpenSSH client tools (`ssh.exe`, `ssh-keygen.exe`, `ssh-add.exe`, `ssh-agent.exe`, BSD license included) under `OpenSSH\` — no manual OpenSSH installation required for interactive SSH, keys, tunnels and ProxyJump; SFTP is fully native.
- **Daemon stale-lock recovery** (`src/ipc.rs`): a daemon lock orphaned by a crashed session no longer permanently blocks startup; recovery only fires when the IPC socket does not answer after retries.

### Fixed

- **Docker "No such file or directory (os error 2)"**: the container dialog resolved `docker` only against the GUI process PATH, which desktop launchers strip. All executable resolution now goes through the centralized discovery with explicit error categories (not found / permission denied / invalid path / socket unavailable).
- **Stale daemon lock** could permanently block startup after a crashed session.

### Performance

- Output wakeup coalescing in terminal reader threads (repaint requests faster than 4 ms are merged with a trailing repaint); minimized windows limit themselves to ~4 wakeups/s while sessions keep running.
- Measured on the reference Linux host: empty-grid rebuild frame 61.9 µs → 47.3 µs (−23.6% time); no regressions in echo latency, flood throughput or memory. Full data in `docs/performance.md`.
- Battery Saver history limit for new panes is now an explicit opt-in setting; existing scrollback is never truncated silently.

### Security

- Backup secrets exist only inside password-encrypted archives; SSH host fingerprints are verified TOFU with hard failure on mismatch; container image/port/volume/name inputs are validated and never passed through a shell; configuration writes remain 0600 atomic.

### Known limitations

- Published as a downloadable pre-release pending physical Windows 11 desktop acceptance.
- macOS build is opt-in (repository variable) and is not part of this release's validation claims.
- Docker/Podman functionality was not exercised against a live engine in the development sandbox; verification on the owner's Kali installation is required.

## [1.0.6] - 2026-12-17 (pre-release — physical Windows 11 validation pending)

Stability & usability update: Snippets interface redesign + v1.0.4/v1.0.5 keyboard/scroll fixes.

### Fixed

- **Broken Snippets UI:** replaced oversized modal with resizable integrated right-side panel (260–560 px, terminal remains visible/usable); existing/migrated snippets load immediately with visible errors; empty state shows Create Snippet; list/editor modes with search, favorites, recent, folders, tags, Copy/Insert/Run, context menu duplicate/delete, multiline syntax-highlighted editor, variables dialog, JSON import/export; panel toggle Ctrl+Shift+K.
- Includes v1.0.4 keyboard hotfix (legacy modifier-only binding sanitization, modifier-only key rejection, exact modifier matching, chronological KeyboardState tracker/focus/AltGr handling, capture/focus cleanup, shortcut diagnostics, installed GUI Win32 keyboard test) and v1.0.5 selection edge auto-scroll.
- Note: tags v1.0.4/v1.0.5 already existed as earlier pre-releases; this update uses v1.0.6 to avoid overwriting published tags.

### Not implemented (documented limitations)

- Native SFTP manager, bundled OpenSSH distribution, automatic update checker, configuration backup/restore, advanced tab reorder/pin/reopen and deeper adaptive performance modes remain future work; existing SSH/key/tunnel features still rely on installed OpenSSH.

## [1.0.5] - 2026-12-17 (pre-release — physical Windows 11 validation pending)

Terminal mouse selection auto-scroll update; includes v1.0.4 keyboard hotfix.

### Added / Fixed

- **Terminal drag-selection edge auto-scroll (`src/mouse.rs`):** dragging with primary button into top/bottom 1.5-row edge zones continuously scrolls scrollback toward older/live content and extends selection to the revealed edge row; speed scales with distance, request_repaint_after(30 ms) keeps it smooth, release stops immediately. Works in local and SSH panes; Shift/mouse-reporting behavior preserved.
- Preserves v1.0.4 key fixes (legacy binding sanitization, modifier-only event rejection, exact modifier matching, chronological modifier/focus tracker, AltGr suppression, terminal input consistency, capture/focus cleanup, shortcut diagnostics and installed GUI keyboard smoke test).
- Preserves v1.0.3 workspace and v1.0.2 startup hotfix features.

## [1.0.4] - 2026-12-17 (pre-release — physical Windows 11 validation pending)

Critical keyboard input hotfix.

### Fixed

- **False shortcut dispatch during normal typing / modifier presses:** v1.0.2-era preferences could contain modifier-only chords (`Alt+AltLeft`, `Ctrl+ControlLeft`, `Alt`, etc.) captured by the old shortcut recorder; v1.0.3 preserved them and global dispatch also processed modifier-only key events and did not require exact modifier agreement. Legacy bindings are now sanitized/migrated on load (invalid, modifier-only, unknown-action and duplicate chords removed; defaults restored when an entry held only invalid chords), modifier-only key events never resolve actions, and shortcut dispatch requires exact Ctrl/Alt/Shift booleans plus a non-modifier key with Ctrl or Alt.
- Added `keyboard::KeyboardState` tracking physical modifier down/up, ModifiersChanged, and focus loss/gain in chronological order; stale event snapshots are rejected and logged, focus changes clear all modifiers immediately, and AltGr printable combos are never dispatched as shortcuts.
- Terminal input (local and SSH) now uses the same tracked modifier state for text and key interpretation.
- Shortcut capture ignores modifier-only keys, clears on Settings save/close, validates/normalizes chords, and terminal clicks surrender focused egui buttons so Space/Enter cannot activate a previously clicked UI button.
- Added local shortcut diagnostics: `shortcut.dispatch` INFO (action id, key, Ctrl/Alt/Shift, repeat=false, sync state), `shortcut.blocked` / `binding.invalid` / `binding.duplicate` / `binding.migrated` WARN; ordinary terminal text is never logged.
- Added unit and app-level regressions plus installed-GUI Win32 keyboard injection smoke (`scripts/smoke-windows-keyboard.ps1`) invoked by `smoke-windows-gui.ps1`.

### Preserved

- All v1.0.3 SSH workspace, snippets, keys, tunnels, logging/activity/diagnostics, themes/density/performance modes and v1.0.2 Windows startup hotfix behavior.

## [1.0.3] - 2026-12-17 (pre-release — physical Windows 11 validation pending)

Advanced SSH workspace, native UX, logging and performance update.

### Added

- **Native snippets manager** (`src/snippets.rs`, `src/app/ops.rs`): folders, tags, favorites/pins, recent, instant search, duplicate/delete, context menus, JSON import/export, multiline syntax-highlighted editor, `{{var}}`/`${var}` parameter dialog, configurable multiline Run confirmation, Copy/Insert/Run actions for local and SSH panes, migration of legacy saved commands.
- **Advanced SSH host manager**: ProxyJump, auth method (key/agent/password), DPAPI vault credentials, timeout/keepalive, startup directory/commands, SetEnv variables, tags/folders/notes/favorites, search/sort/recent, duplicate, connection test, split/right/down launch, known-host fingerprint display, OpenSSH config import, secret-free JSON export, SSH_ASKPASS password/passphrase injection.
- **SSH key manager** (`src/sshkeys.rs`): import OpenSSH keys, generate Ed25519/RSA-3072 (optional passphrase), fingerprints/public key/associated hosts, copy/export public key, confirmed private export, graphical ssh-copy-id deployment preserving authorized_keys entries and avoiding duplicates with safe permissions, verification pass.
- **Port forwarding manager** (`src/tunnels.rs`): local/remote/SOCKS5 rules, bind address, groups, favorites, auto-reconnect, port conflict detection, daemon-owned `Request::RunTunnel` background processes, status/uptime/errors, start/stop individual and group rules.
- **Shortcuts**: Alt+Left/Alt+Right default tab navigation with wrap, Ctrl+PageUp/Down secondary; multiple bindings per action, conflict detection, search editor, JSON import/export, backward-compatible preference deserialization, per-binding remove, per-action reset, restore defaults.
- **Secure local vault** (`src/vault.rs`): Windows per-user DPAPI encryption for passwords/passphrases; 0600 fallback on Unix (documented).
- **System logging, activity history and diagnostic center** (`src/logging.rs`, Logs section): always-on redacted application/startup logs with rotation and severity/component/event fields; optional local activity history disabled by default with category controls, delete/clear/export; searchable log viewer; one-click sanitized diagnostic report.
- **UI**: Dark/Light/System themes, Compact/Comfortable density, performance modes Automatic/Maximum/Balanced/Battery Saver/Compatibility, new sidebar sections, settings controls, Windows power/remote-session detection.
- **Tunnels/daemon IPC**: `Request::RunTunnel` starts arbitrary external processes (OpenSSH) without shell wrapping; tunnel lifecycle remains daemon-owned.

### Changed

- Workspace version bumped to `1.0.3`; Windows artifacts `0xTerm-v1.0.3-windows-x64-setup.exe` / portable ZIP with static CRT, `0xTerm.exe` + legacy `xterm.exe` + `xtermd.exe`.
- Preference schema extended with defaults preserving existing settings (theme mode dark, comfortable density, automatic performance, activity logging off, snippet confirm on).
- Log/redaction messages switched to English stable text; Windows OS errors remain stable English + raw code.

### Fixed / hardened

- Shortcut capture now ignores modifier-only key events (`AltLeft/Right`, `ControlLeft/Right`, `ShiftLeft/Right`, `SuperLeft/Right`, locks and virtual copy/cut/paste keys), so pressing Alt or Ctrl no longer completes a chord halfway; full combos such as Alt+Right, Ctrl+Alt+Shift+K, Alt+Left and Ctrl+PageUp/Down resolve and round-trip correctly. Default bindings are verified unique.
- Preserved v1.0.2 Windows startup hotfix (DPAPI-safe style audit lock read+write fix, startup diagnostics, wgpu graphics fallback).
- SSH argument construction validates ProxyJump, env var names, startup paths/commands, bind addresses and forwards; no shell evaluation for local SSH args.
- Tunnels validate bind/destination and reject local port conflicts before spawning.
- Snippet imports bounded to 4 MiB and validated; public key deployment validates single-line OpenSSH key and quotes remote safely.
- Activity history and system logs independent; credentials/tokens never logged and report output sanitized.

### Release status

Automated local and CI checks (including real installed GUI startup smoke on `windows-latest`) must pass before tagging; physical Windows 11 desktop validation is pending user acceptance, so v1.0.3 is published as a **pre-release** (not stable/Latest). No Windows performance claim; benchmarks remain Linux-host measurements.

## [1.0.2] - 2026-12-17 (pre-release — physical Windows 11 validation pending)

Critical Windows startup hotfix.

### Fixed

- **Windows GUI startup Access Denied (os error 5):** `security::Engine::record`
  opened `audit.lock` with `.append(true)` only on Windows
  (`FILE_APPEND_DATA`), so `LockFileEx` rejected the handle with
  `ERROR_ACCESS_DENIED` during the first shell spawn and eframe reported
  `app creation error: Access is denied. (os error 5)`. Windows now opens the
  lock read+write and the audit log read+append; lock semantics, paths and
  ACLs are unchanged. Linux/macOS behavior is preserved.
- Windows OS errors are formatted with `FormatMessageW` in US English plus
  `(os error N)`, preventing garbled Cyrillic/Russian messages in redirected
  PowerShell output; diagnostics log UTF-8 entries.
- Startup diagnostics now record stage/subsystem/operation/raw OS code in
  `%LOCALAPPDATA%\0xTerm\logs\startup.log` (UTF-8, rotated at 512 KiB; no
  tokens, credentials, environment dumps or terminal content).
- Recoverable shell/process/IPC failures open the GUI with an offline pane and
  visible notice instead of aborting app creation; layout publish failure no
  longer aborts startup. Windows Job Object failures are logged and fall back
  to direct termination.
- Graphics fallback: eframe now includes the wgpu renderer. If OpenGL/Glutin
  initialization fails (for example a VM/Remote Desktop or headless renderer
  with only OpenGL 1.1), the client logs the failure and retries with wgpu
  (preferring hardware, then software CPU adapter) instead of exiting.
- Executable naming: installer/portable now ship primary `0xTerm.exe` plus
  byte-identical legacy `xterm.exe` and `xtermd.exe`; `0xterm` CLI resolves
  case-insensitively to `0xTerm.exe` on PATH. Start Menu/Explorer entries and
  installer upgrade identity preserve settings.

### Added

- `audit_record_creates_locked_log_in_user_directory` regression test covers
  the exact Windows lock path.
- `scripts/smoke-windows-gui.ps1` launches installed `0xTerm.exe`, verifies a
  real Win32 window is created, confirms the process remains running, and
  verifies via authenticated daemon IPC that an interactive shell pane is
  alive. Called by Windows CI and release smoke tests.
- `scripts/verify-windows-artifacts.ps1` validates `0xTerm.exe`, legacy
  `xterm.exe` byte equality, imports and version metadata.

### Release status

- v1.0.2 is published as a downloadable pre-release (not stable/Latest) until
  physical Windows 11 user validation passes:
  <https://github.com/toxxxaka/0xTerm/releases/tag/v1.0.2>. v1.0.1 release
  notes carry a prominent known-issue warning. No Windows performance claim is
  made.

## [1.0.1] - 2026-12-17 (released — physical Windows 11 validation pending)

Windows 11 x86_64 native performance and reliability update. Linux and macOS
functionality is preserved; Linux code paths were regression-tested locally
and all non-Windows cross-targets still compile.

### Added

- Retained per-pane render cache (`RenderCache`): reuses styled-cell buffers
  and emitted egui shapes for unchanged frames; separate view revision
  invalidates scroll/selection/search without marking new PTY output.
- Native Windows client integration (`src/windows.rs`): DWM dark title bar,
  Windows 11 rounded corners, and AppUserModelID `toxxxaka.0xTerm` for
  Start/taskbar grouping.
- Windows kill-on-close Job Objects for ConPTY panes/tasks; no `taskkill.exe`
  helper in the normal stop path. Process exit detection uses blocking
  `wait()` instead of 30 ms polling.
- `xterm --cwd PATH` CLI option and optional per-user Explorer folder context
  menu installer task (`Open in 0xTerm`, unchecked by default, HKCU only).
- Windows shell profiles for CMD and WSL, and Git Bash resolution from `PATH`
  or standard Git for Windows directories (never auto-installed).
- `scripts/verify-windows-artifacts.ps1` (dependency-free PE x64 parser and
  static-CRT import rejection, version/ZIP checks, optional SHA-256/SBOM
  checks) and shared `scripts/smoke-windows.ps1` for CI and release.
- Windows CI packaging job with release build, dependency inspection,
  artifact validation, checksums, SBOM and smoke tests.
- Reproducible v1.0.1 benchmark report with v1.0.0 baseline worktree
  measurements in `docs/performance.md`.

### Changed

- Workspace version, Cargo.lock, packaging, docs, SBOM/checksum workflow and
  release notes synchronized to `1.0.1` / `v1.0.1`.
- Windows artifact architecture label standardized to `x64`:
  `0xTerm-v1.0.1-windows-x64-setup.exe` and
  `0xTerm-v1.0.1-windows-x64-portable.zip`.
- Windows release builds use `.cargo/config.toml` static MSVC CRT
  (`+crt-static`), making the offline installer self-contained without the
  VC++ Redistributable.
- Daemon accept loop blocks in a dedicated accept thread; scheduler wakes
  only at real task/schedule deadlines instead of polling every 20–50 ms.
- Installer allows optional desktop, PATH and Explorer context-menu tasks;
  none is enabled by default; no default-terminal registry changes.
- Compatible Linux/macOS workflows retained; release publishing refuses to
  overwrite published releases.

### Fixed

- Windows configuration/session writes and Windows runtime endpoint writes
  no longer remove the destination before renaming; replacement is atomic and
  temp files use unique names (a crash could previously lose settings).
- Daemon idle loop no longer continuously wakes; active tasks/schedules still
  report and repeat without overlap.
- Windows-only Clippy findings in the hex token parser fixed while preserving
  the token format.
- Windows stop task termination status races resolved (explicit stop status
  wins over the child's natural termination string).

### Security

- Continue to reject OSC 52 clipboard operations, sanitize paste with
  confirmation rules, validate Linux peer UID and Windows 256-bit loopback
  token, write private Unix files with `0600`/no-follow checks, and avoid
  logging raw PTY bytes. Windows release packaging rejects dynamic CRT/VC++
  imports.
- No telemetry, ads, accounts, automatic updater, shell auto-installation or
  automatic elevation were added.

### Verification status

- Local Linux v1.0.1 validation: formatting, Clippy (Linux + Windows target),
  unit/integration tests, cross-target checks, and Linux baseline/candidate
  benchmarks passed; see `docs/verification.md`.
- GitHub Actions run `50035889092` (commit `08340c1`): Linux package job,
  Windows package/smoke job, Ubuntu/Windows tests, version/lint and
  cross-target checks passed. macOS runtime test matrix job was cancelled and
  did not pass.
- **Published stable under revised authorization:** automated Windows
  packaging/dependency/import/smoke/security checks passed on
  `windows-latest`; release workflow run
  [`50045180052`](https://github.com/toxxxaka/0xTerm/actions/runs/50045180052)
  published `v1.0.1` with the Latest badge and physical Windows 11 desktop
  validation explicitly pending user acceptance.
- **Not verified:** physical Windows 11 x64 desktop installation/offline/GPU/
  RDP/manual shell acceptance (the successful `windows-latest` job is Windows
  Server, not physical Windows 11), macOS runtime (CI macOS test job was
  cancelled and is non-blocking for this Windows-focused release).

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
