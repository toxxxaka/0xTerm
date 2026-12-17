# 0xTerm v@VERSION@ — Terminal Selection Auto-Scroll Update

This hotfix adds edge auto-scroll while selecting terminal text with the mouse and preserves all v1.0.4 keyboard input fixes and v1.0.3 workspace features. Published as a **pre-release** pending physical Windows 11 acceptance; Windows artifacts are unsigned — verify SHA-256.

## What changed

- **Drag-selection auto-scroll (`src/mouse.rs`):** while holding the primary mouse button and dragging, moving the pointer into the top or bottom edge zone (1.5 rows, minimum 18 px) continuously scrolls scrollback toward older/newer history and extends the selection to the revealed edge row. Scroll speed increases with distance beyond the edge; it keeps repainting at 30 ms while active and stops immediately on button release. Works for local and SSH panes and preserves mouse-reporting/Shift overrides.
- Includes all **v1.0.4 keyboard hotfix** fixes: legacy modifier-only shortcut migration/sanitization, exact modifier matching, chronological modifier/focus tracking, AltGr suppression, terminal input consistency, capture/focus cleanup and shortcut diagnostics.
- Includes all v1.0.3 SSH workspace features and v1.0.2 startup hotfix. Installer upgrades previous versions per-user while preserving `%APPDATA%\0xTerm`.

## Download (Windows x64)

| File | Purpose |
| --- | --- |
| [`0xTerm-v@VERSION@-windows-x64-setup.exe`](https://github.com/toxxxaka/0xTerm/releases/download/v@VERSION@/0xTerm-v@VERSION@-windows-x64-setup.exe) | Offline per-user installer (recommended) |
| [`0xTerm-v@VERSION@-windows-x64-portable.zip`](https://github.com/toxxxaka/0xTerm/releases/download/v@VERSION@/0xTerm-v@VERSION@-windows-x64-portable.zip) | Portable ZIP (`0xTerm.exe`) |
| [`SHA256SUMS.txt`](https://github.com/toxxxaka/0xTerm/releases/download/v@VERSION@/SHA256SUMS.txt) | SHA-256 checksums |
| [`0xTerm-v@VERSION@-sbom.cdx.json`](https://github.com/toxxxaka/0xTerm/releases/download/v@VERSION@/0xTerm-v@VERSION@-sbom.cdx.json) | CycloneDX SBOM |

## Verification

- Local fmt, Clippy Linux/Windows targets with `-D warnings`, workspace tests including new `mouse::tests::edge_scroll_direction_and_thresholds` and all v1.0.4 keyboard/shortcut regressions.
- Windows release workflow runs release build, static-CRT/PE/import checks, installer/portable build, lifecycle/upgrade/uninstall/daemon smoke, real installed GUI startup and Win32 keyboard injection smoke (plain typing/modifier taps produce no shortcut dispatch; Alt+Left/Right dispatch Prev/Next).
- Physical Windows 11 desktop acceptance remains pending; macOS runner unsupported/cancelled is preserved non-blocking; Linux packages verified in CI but not attached to this Windows-focused pre-release.
