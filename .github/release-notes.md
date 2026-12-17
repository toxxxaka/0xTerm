# 0xTerm v@VERSION@ — Stability, Usability & Performance Update

> **Version note:** tags `v1.0.4` and `v1.0.5` already exist (published earlier as the keyboard and selection auto-scroll hotfix pre-releases). This release is therefore published as **v1.0.6** and includes all fixes from v1.0.4/v1.0.5 plus the Snippets interface redesign. Pre-release pending physical Windows 11 acceptance; Windows artifacts unsigned — verify SHA-256.

## Critical fixes in @VERSION@

### Snippets interface redesign (fixes v1.0.3 broken panel)
- Snippets is now a **resizable integrated right-side panel** (`egui::Panel::right`, 260–560 px bounded to 55% window) rendered beside the live terminal — it no longer opens as an oversized modal covering the application and the terminal remains usable.
- Existing snippets load immediately (legacy `preferences.commands` migrated before load); load errors are shown in the panel instead of an empty pane.
- Obvious empty state with **+ Create snippet** action; Create/Edit/Duplicate/Delete, Copy/**Insert**/**Run** (terminal stays visible), folders, tags, favorites/pins, search, recent filter, multiline syntax-highlighted editor, `{{variable}}`/`${variable}` dialog, configurable Run confirmation, context menus, JSON import/export. Panel Close button/`Ctrl+Shift+K` toggles it.

### Keyboard input hotfix (from v1.0.4/v1.0.5)
- Exact root cause: legacy modifier-only chords captured by v1.0.2 recorder (`Alt+AltLeft`, `Ctrl+ControlLeft`, `Alt`) persisted into v1.0.3 and global dispatch processed pressed modifier-only key events without exact modifier validation; stale modifier snapshots/focus could fire Ctrl+Shift default shortcuts during typing.
- Fixed via legacy binding sanitization/migration (invalid/modifier-only/unknown/duplicate removed; defaults restored when only invalid entries), modifier-only key rejection, exact Ctrl/Alt/Shift matching, chronological `KeyboardState` tracker (physical modifier down/up + ModifiersChanged + focus reset + AltGr suppression), terminal input using tracked modifiers, capture/focus cleanup, and shortcut diagnostics (`shortcut.dispatch` INFO action/key/modifiers; `shortcut.blocked`/`binding.invalid`/`binding.duplicate` WARN; ordinary terminal text never logged).
- Alt+Left/Alt+Right switch tabs with wrapping; Ctrl+PageUp/PageDown remain secondary.
- Selection edge auto-scroll from v1.0.5 (drag to top/bottom edge scrolls scrollback/extends selection) preserved.

## Download (Windows x64)

| File | Purpose |
| --- | --- |
| [`0xTerm-v@VERSION@-windows-x64-setup.exe`](https://github.com/toxxxaka/0xTerm/releases/download/v@VERSION@/0xTerm-v@VERSION@-windows-x64-setup.exe) | Offline per-user installer (upgrades previous versions preserving `%APPDATA%\0xTerm`) |
| [`0xTerm-v@VERSION@-windows-x64-portable.zip`](https://github.com/toxxxaka/0xTerm/releases/download/v@VERSION@/0xTerm-v@VERSION@-windows-x64-portable.zip) | Portable ZIP (`0xTerm.exe`, legacy `xterm.exe`, `xtermd.exe`) |
| [`SHA256SUMS.txt`](https://github.com/toxxxaka/0xTerm/releases/download/v@VERSION@/SHA256SUMS.txt) | SHA-256 checksums |
| [`0xTerm-v@VERSION@-sbom.cdx.json`](https://github.com/toxxxaka/0xTerm/releases/download/v@VERSION@/0xTerm-v@VERSION@-sbom.cdx.json) | CycloneDX SBOM |
| [`0xTerm-v@VERSION@-benchmark-report.md`](https://github.com/toxxxaka/0xTerm/releases/download/v@VERSION@/0xTerm-v@VERSION@-benchmark-report.md) | Existing Linux-host benchmark report (no new Windows performance claim) |

## Verification

- Local: fmt, Clippy Linux + Windows targets `-D warnings`, workspace tests including new `app::tests::snippets_panel_toggles_without_replacing_terminal` and all keyboard/tracker/legacy-binding/mouse-scroll tests.
- Windows release workflow: static-CRT release build, PE/import checks, installer/portable build, installer lifecycle/upgrade/uninstall/daemon IPC smoke, installed `0xTerm.exe` GUI window + interactive shell pane smoke (wgpu fallback on headless runner) and Win32 keyboard injection smoke: extended plain typing + modifier taps produce no shortcut dispatch; Alt+Left/Right dispatch Prev/Next; Ctrl+Shift+K opens integrated Snippets panel (observable via `component=snippets event=panel.open`).
- **Physical Windows 11 acceptance remains pending**: visual snippets panel/layout on real display, real keyboard layouts (Russian/English + Alt+Shift), Alt+Tab/focus transitions, IME/clipboard/high-DPI, SSH/SFTP/tunnels against real servers. Pre-release, not Latest/stable.
- macOS runner is unsupported (`macos-14-arm64-us-default`) and non-blocking; Linux packages built/verified in CI but not attached to Windows-focused release.

## Known limitations / not implemented in this cycle

This update is a focused hotfix + Snippets redesign. The broader v1.0.4 wishlist items — native SFTP manager, bundling OpenSSH into the Windows distribution, automatic update checker, protected configuration backup/restore, full tab drag/reorder/pinning/reopen and advanced adaptive performance/energy modes — are **not implemented** here and remain documented limitations. SSH/key/tunnel/SFTP-related features still require user-installed OpenSSH `ssh`/`ssh-keygen`. No new Windows performance measurements are claimed. Logs: `%LOCALAPPDATA%\0xTerm\logs\application.log` and `startup.log`.
