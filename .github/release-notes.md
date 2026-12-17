# 0xTerm v@VERSION@ — Critical Keyboard Input Hotfix

0xTerm v@VERSION@ fixes the v1.0.3 keyboard regression where ordinary terminal typing or pressing modifiers could randomly trigger unrelated shortcuts, dialogs and panels. All v1.0.3 SSH workspace, snippets, keys, tunnels, logging and performance functionality is preserved.

> **Pre-release status:** automated Linux and Windows CI (including a real installed-GUI keyboard injection test on `windows-latest`) must pass before tagging; physical Windows 11 desktop acceptance remains pending your confirmation, so this release is published as a **pre-release** (not stable/Latest). Windows artifacts are **unsigned**; verify SHA-256 and report issues at <https://github.com/toxxxaka/0xTerm/issues>.

## Root cause (confirmed)

1. The v1.0.2 shortcut recorder accepted modifier key-down events as complete chords. Pressing Alt/Ctrl while recording could save a legacy modifier-only chord such as `Alt+AltLeft` / `Ctrl+ControlLeft` (or plain `Alt`) into `preferences.json`.
2. v1.0.3 migrated those raw strings without validation, and global shortcut dispatch processed pressed **modifier-only** key events and matched configured chords without requiring exact modifier state or validating the key. Pressing Alt (layout switching/focus), Ctrl/Shift, or stale modifier snapshots during normal typing could therefore fire the action bound to the bad chord or a Ctrl+Shift+letter default, opening unrelated dialogs/panels/commands.
3. Shortcut capture state was not cleared when the Settings dialog closed/saved, and focused egui buttons could retain keyboard focus after clicking.

## Fixes in @VERSION@ (full keyboard subsystem audit)

- **Legacy binding migration/sanitization (`src/shortcuts.rs`):** on load, every stored chord is parsed and canonicalized; modifier-only chords, unknown/duplicate modifiers, unknown actions and duplicate assignments across actions are dropped with WARN diagnostics. If a legacy entry contained only invalid captured modifier chords, the action falls back to defaults; explicitly cleared actions stay unbound. Sanitized preferences are written back atomically.
- **Exact modifier matching:** chords require exact Ctrl/Alt/Shift booleans and a non-modifier key with Ctrl or Alt; modifier keys (`AltLeft/Right`, `ControlLeft/Right`, `ShiftLeft/Right`, `SuperLeft/Right`, locks and virtual copy/cut/paste keys) never resolve an action. Empty/partial chords are rejected by capture, add and JSON import.
- **Deterministic modifier tracker (`src/keyboard.rs`):** tracks physical modifier press/release, `ModifiersChanged` and focus loss/gain in event order. Shortcuts dispatch only when event modifiers and tracked modifiers agree exactly; stale snapshots are blocked and logged (`shortcut.blocked`). Focus loss immediately clears all modifiers; AltGr (RightAlt+Ctrl) printable combos are never treated as application shortcuts.
- **Terminal input consistency:** terminal key/text processing uses the same tracked modifier state (Ctrl+C interrupt, Alt prefix, Shift, arrows), preventing stale modifiers from swallowing or altering local/SSH input.
- **Capture/focus:** shortcut capture ignores modifier-only keys, consumes completed chords, is cleared when Settings saves/closes, and clicking the terminal surrenders focused egui buttons so Space/Enter cannot reactivate a sidebar button.
- **Diagnostics:** shortcut dispatch logs `INFO shortcuts shortcut.dispatch` with action id, key name, Ctrl/Alt/Shift booleans, repeat=false and tracker sync state; rejected/invalid/duplicate bindings log warnings. Ordinary terminal characters are never logged.
- **No unrelated rewrites:** v1.0.3 features preserved (snippets, hosts, keys, tunnels, logs/activity/diagnostics, themes/density/performance modes, v1.0.2 startup hotfix, static-CRT offline installer, `0xTerm.exe`/legacy `xterm.exe`/`xtermd.exe`).

## Download (Windows x64)

| File | Purpose |
| --- | --- |
| [`0xTerm-v@VERSION@-windows-x64-setup.exe`](https://github.com/toxxxaka/0xTerm/releases/download/v@VERSION@/0xTerm-v@VERSION@-windows-x64-setup.exe) | **Recommended.** Offline per-user installer; upgrades v1.0.1/v1.0.2/v1.0.3 preserving `%APPDATA%\0xTerm` |
| [`0xTerm-v@VERSION@-windows-x64-portable.zip`](https://github.com/toxxxaka/0xTerm/releases/download/v@VERSION@/0xTerm-v@VERSION@-windows-x64-portable.zip) | Portable ZIP; run `0xTerm.exe` |
| [`SHA256SUMS.txt`](https://github.com/toxxxaka/0xTerm/releases/download/v@VERSION@/SHA256SUMS.txt) | SHA-256 checksums |
| [`0xTerm-v@VERSION@-sbom.cdx.json`](https://github.com/toxxxaka/0xTerm/releases/download/v@VERSION@/0xTerm-v@VERSION@-sbom.cdx.json) | CycloneDX SBOM |
| [`0xTerm-v@VERSION@-benchmark-report.md`](https://github.com/toxxxaka/0xTerm/releases/download/v@VERSION@/0xTerm-v@VERSION@-benchmark-report.md) | Benchmark report (Linux host only) |

## Installation

1. Download setup `.exe` + `SHA256SUMS.txt`; verify with `Get-FileHash -Algorithm SHA256 .\0xTerm-v@VERSION@-windows-x64-setup.exe`.
2. Run the installer; per-user `%LOCALAPPDATA%\Programs\0xTerm`, no admin rights, no manual Rust/VS/SDK/VC++/WebView2/.NET/Python/Node/network requirements.
3. Launch **0xTerm** from Start Menu/Windows Search or `%LOCALAPPDATA%\Programs\0xTerm\0xTerm.exe`; legacy `xterm.exe`, `0xterm` CLI and `xtermd.exe` remain.

## Verification

- Local Linux: fmt, Clippy (Linux + Windows targets with `-D warnings`), full workspace tests, including new regressions: legacy modifier-only/duplicate/unknown binding migration; every ordinary key (letters, digits, punctuation, arrows, F6–F8) with NONE/Shift never dispatches; exact Ctrl/Shift matching; stale event snapshot vetoed by tracker; modifier release and focus clear; AltGr suppression; real app RawInput typing and stale Ctrl+Shift+T blocked; Alt+Left/Right tab switching with wrap; repeated Alt+Right.
- Windows CI: unit/integration tests + installer/portable packaging/PE/import checks and real installed GUI startup smoke including the new `smoke-windows-keyboard.ps1` Win32 input injection test: extended plain typing and individual modifier taps produce **zero** `shortcut.dispatch` log entries; Alt+Left -> `action=Prev`; Alt+Right twice -> `action=Next` twice; GUI remains alive.
- **Physical Windows 11 acceptance pending you:** Russian/English layout switching (Alt+Shift), Alt+Tab/focus transitions, real IME, clipboard, high-DPI and session persistence on your desktop. Hence pre-release, not Latest/stable.
- Logs: `%LOCALAPPDATA%\0xTerm\logs\application.log` (look for `component=shortcuts event=shortcut.dispatch|shortcut.blocked|binding.invalid|binding.migrated`); `startup.log`; optional activity `activity.jsonl` (off by default).

## Known limitations

Unsigned Windows artifacts (SmartScreen possible); no Windows performance claim; no updater/tray/toasts/ARM64; OpenSSH `ssh`/`ssh-keygen` must already be installed for SSH/key/tunnel features; macOS runner unsupported/cancelled and non-blocking; Linux/macOS artifacts not attached to this Windows-focused hotfix.
