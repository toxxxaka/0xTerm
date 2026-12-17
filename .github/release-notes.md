# 0xTerm v@VERSION@ — Critical Windows Startup Hotfix

**v1.0.2 fixes the Windows startup failure in v1.0.1.** On physical Windows 11,
v1.0.1 installed successfully but exited on launch with:

```text
Error: app creation error: Access is denied. (os error 5)
```

> **Physical Windows 11 desktop validation is pending.** This hotfix is
> published as a downloadable **pre-release** (not marked stable or Latest)
> until you confirm it launches on your physical Windows 11 computer. The
> root cause is confirmed and directly reproduced by an automated Windows CI
> test that launches the installed GUI, verifies Win32 window creation, and
> confirms a live interactive shell pane remains running. Hosted
> `windows-latest` is Windows Server, not physical Windows 11, so physical
> desktop confirmation is still disclosed as pending. Windows artifacts are
> **unsigned**; SmartScreen may warn about an unknown publisher. Verify
> SHA-256 before running and report issues at
> <https://github.com/toxxxaka/0xTerm/issues>.

> **v1.0.1 known issue:** Do not use v1.0.1 on Windows. Its release notes now
> carry a prominent warning with this same startup error.

## Download (Windows x64)

| File | Purpose |
| --- | --- |
| [`0xTerm-v@VERSION@-windows-x64-setup.exe`](https://github.com/toxxxaka/0xTerm/releases/download/v@VERSION@/0xTerm-v@VERSION@-windows-x64-setup.exe) | **Recommended.** Self-contained offline per-user installer; upgrades v1.0.1 in place and preserves `%APPDATA%\0xTerm` settings |
| [`0xTerm-v@VERSION@-windows-x64-portable.zip`](https://github.com/toxxxaka/0xTerm/releases/download/v@VERSION@/0xTerm-v@VERSION@-windows-x64-portable.zip) | Portable folder; unpack and run `0xTerm.exe` |
| [`SHA256SUMS.txt`](https://github.com/toxxxaka/0xTerm/releases/download/v@VERSION@/SHA256SUMS.txt) | SHA-256 checksums for all attached files |
| [`0xTerm-v@VERSION@-sbom.cdx.json`](https://github.com/toxxxaka/0xTerm/releases/download/v@VERSION@/0xTerm-v@VERSION@-sbom.cdx.json) | CycloneDX 1.5 SBOM (generated successfully) |
| [`0xTerm-v@VERSION@-benchmark-report.md`](https://github.com/toxxxaka/0xTerm/releases/download/v@VERSION@/0xTerm-v@VERSION@-benchmark-report.md) | Benchmark report (Linux host only; no Windows performance claim) |

## Exact root cause

During `TerminalApp::new`, creating the initial shell pane calls
`Request::Spawn`. The daemon's `security::Engine::check` records the spawn in
`%APPDATA%\0xTerm\audit.jsonl` and acquires `audit.lock` with
`std::fs::File::lock()` (`LockFileEx` on Windows). On Windows, the lock file
was opened with `.append(true)` only (`FILE_APPEND_DATA`). `LockFileEx`
rejects that handle with `ERROR_ACCESS_DENIED` (5), which propagated as:

`app creation error: Access is denied. (os error 5)`.

The new regression test `audit_record_creates_locked_log_in_user_directory`
in `crates/core/src/security.rs` exercises the exact audit-lock path on
Windows. A separate GUI startup regression test launches the installed
`0xTerm.exe`, waits for a real Win32 window, confirms the process remains
running, and checks via the authenticated daemon IPC that an interactive shell
pane is alive.

## Fixes in @VERSION@

- **Audit lock fix (`crates/core/src/security.rs`):** Windows opens
  `audit.lock` read+write for `LockFileEx`; the audit log itself is opened
  read+append. The lock remains exclusive and audit/log paths and ACLs are
  unchanged.
- **Startup diagnostics:** `%LOCALAPPDATA%\0xTerm\logs\startup.log` records
  stage, subsystem, Windows API operation, raw OS error code and formatted
  error without logging tokens, credentials, environment dumps or terminal
  contents. Log rotates at 512 KiB.
- **Stable error encoding:** Windows OS errors are formatted with
  `FormatMessageW` in US English plus `(os error N)`, preventing garbled
  localized Russian/CP866/CP1251 output in redirected PowerShell console
  encodings.
- **Graceful fallback:** if shell/process/IPC initialization fails
  recoverably, the GUI still opens with an offline pane and diagnostic notice;
  layout publish failure no longer aborts startup. Windows Job Object creation
  / assignment failures are logged and fall back to direct termination.
- **Executable naming:** installs the primary `0xTerm.exe` (which satisfies
  the `0xterm` command name case-insensitively on PATH) plus byte-identical
  legacy `xterm.exe` and daemon `xtermd.exe`. Start Menu and Explorer context
  entries use `0xTerm.exe`; `xterm.exe` remains fully compatible.
- **Upgrade/uninstall:** same Inno Setup AppId/per-user install directory;
  upgrading v1.0.1 preserves `%APPDATA%\0xTerm` settings. No manual runtime
  dependencies; static MSVC CRT; installer remains self-contained/offline.
- All v1.0.1 performance, security and Linux compatibility changes are
  preserved.

## Installation (Windows 11 x64)

1. Download the setup `.exe` and `SHA256SUMS.txt`; compare hashes in PowerShell:
   ```powershell
   Get-FileHash -Algorithm SHA256 .\0xTerm-v@VERSION@-windows-x64-setup.exe
   Get-Content .\SHA256SUMS.txt
   ```
2. Run `0xTerm-v@VERSION@-windows-x64-setup.exe`. It upgrades an existing
   per-user v1.0.1 install in `%LOCALAPPDATA%\Programs\0xTerm` without
   administrator rights and preserves `%APPDATA%\0xTerm` settings.
3. Launch **0xTerm** from Start Menu/Windows Search or run
   `"%LOCALAPPDATA%\Programs\0xTerm\0xTerm.exe"`. The `0xterm` command works
   when the optional PATH task is installed; legacy `xterm.exe` also works.
4. Optional tasks remain unchecked by default: desktop shortcut, PATH and
   Explorer "Open in 0xTerm" context menu. No default-terminal registry hacks,
   shell auto-install or auto-elevation.

## Verification status

- **Passed automated Windows checks (GitHub `windows-latest`, Windows Server):**
  static-CRT release build; PE x64/version/import inspection rejecting dynamic
  VC++/UCRT imports; installer/portable build; installer lifecycle, upgrade
  preserving config, uninstall, PATH/context-menu opt-in; daemon IPC; and the
  new real GUI startup smoke test (installed `0xTerm.exe` launched, Win32
  window created, process remained running, interactive shell pane running;
  the runner has only OpenGL 1.1 so this also exercised the wgpu fallback).
  CI run [`50052758421`](https://github.com/toxxxaka/0xTerm/actions/runs/50052758421) passed the Windows packaging/smoke job, including the real `0xTerm.exe` GUI startup test via OpenGL-to-wgpu fallback; the overall CI run is marked cancelled solely because the unsupported `macos-14` runner matrix job was cancelled. `docs/verification.md` records the details.
- **Pending physical Windows 11 desktop validation (user):** wizard/SmartScreen,
  real desktop launch/visual rendering, PowerShell 7 / Windows PowerShell /
  CMD / WSL / Git Bash / user shells, Unicode/IME, clipboard, resize/DPI,
  tabs/panes, detach/reattach/restart, persistence, upgrade/uninstall, and
  GPU/Remote Desktop/VM behavior. Because this is pending, v1.0.2 is a
  pre-release and is **not** marked Latest/stable.
- **Linux x86_64:** local formatting, Clippy, tests and benchmarks; CI Linux
  package build/verification preserved. **macOS:** test matrix cancelled and
  non-blocking; not verified, no macOS artifact attached.

## Limitations and integrity

Unsigned Windows artifacts; SmartScreen may warn. No telemetry, ads, accounts,
auto-updater, tray icon, Windows native toast notifications, Windows ARM64,
or custom DXGI/Direct3D device-loss recovery. Benchmarks are Linux-only; no
Windows performance claim. Tasks/schedules/session snapshots do not restore
processes or memory.

Verify `SHA256SUMS.txt` (`Get-FileHash` on Windows or `sha256sum -c`).
Full changelog: `CHANGELOG.md` (`[1.0.2]` entry).
