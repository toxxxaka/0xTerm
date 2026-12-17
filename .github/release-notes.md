# 0xTerm v@VERSION@ — Windows 11 Native Performance Update

0xTerm v@VERSION@ is a Windows 11 x86_64 focused update: native Windows
process/window integration, a retained render cache, atomic configuration
writes, and a self-contained offline installer. Linux and macOS builds remain
configured separately in CI; this release attaches validated Windows x64
artifacts plus integrity metadata.

> **Physical Windows 11 desktop validation is pending.** The user will
> personally install and test this build on a physical Windows 11 computer.
> Automated gates that did pass on GitHub `windows-latest` (Windows Server,
> **not** clean Windows 11) are listed below. No physical Windows 11 desktop
> result is claimed; please report any issue at
> <https://github.com/toxxxaka/0xTerm/issues>. Windows artifacts are
> **unsigned**; SmartScreen may warn about an unknown publisher. Verify the
> SHA-256 checksum before running.

## Download (Windows x64)

| File | Purpose |
| --- | --- |
| [`0xTerm-v@VERSION@-windows-x64-setup.exe`](https://github.com/toxxxaka/0xTerm/releases/download/v@VERSION@/0xTerm-v@VERSION@-windows-x64-setup.exe) | **Recommended.** Self-contained offline per-user installer (no administrator rights required) |
| [`0xTerm-v@VERSION@-windows-x64-portable.zip`](https://github.com/toxxxaka/0xTerm/releases/download/v@VERSION@/0xTerm-v@VERSION@-windows-x64-portable.zip) | Portable folder; unpack and run `xterm.exe` |
| [`SHA256SUMS.txt`](https://github.com/toxxxaka/0xTerm/releases/download/v@VERSION@/SHA256SUMS.txt) | SHA-256 checksums for all attached files |
| [`0xTerm-v@VERSION@-sbom.cdx.json`](https://github.com/toxxxaka/0xTerm/releases/download/v@VERSION@/0xTerm-v@VERSION@-sbom.cdx.json) | CycloneDX 1.5 software bill of materials |
| [`0xTerm-v@VERSION@-benchmark-report.md`](https://github.com/toxxxaka/0xTerm/releases/download/v@VERSION@/0xTerm-v@VERSION@-benchmark-report.md) | Measured v1.0.0 vs v1.0.1 benchmark report (Linux host only) |

## Installation on Windows 11 (x64)

1. Download `0xTerm-v@VERSION@-windows-x64-setup.exe` and `SHA256SUMS.txt`.
   In PowerShell compare the installer hash with the published checksum:
   ```powershell
   Get-FileHash -Algorithm SHA256 .\0xTerm-v@VERSION@-windows-x64-setup.exe
   Get-Content .\SHA256SUMS.txt
   ```
2. Run `0xTerm-v@VERSION@-windows-x64-setup.exe` and follow the wizard. The
   default install is per-user in `%LOCALAPPDATA%\Programs\0xTerm` and does
   **not** require administrator rights.
3. **No manual prerequisites:** the installer embeds `xterm.exe` and
   `xtermd.exe` linked with the static MSVC C runtime. Rust, Cargo, Git,
   Visual Studio/SDK, CMake, Python, Node.js, .NET, WebView2, the VC++
   Redistributable and network access during installation are not required.
4. Launch **0xTerm** from the Start Menu or Windows Search. Optional installer
   tasks are unchecked by default: desktop shortcut, adding 0xTerm to the
   current user's PATH, and Explorer "Open in 0xTerm" folder context menu
   (`HKCU` only). 0xTerm does not change default-terminal registry settings,
   does not auto-install shells and never auto-elevates.
5. Default shell order is PowerShell 7 (`pwsh.exe`) if already installed, else
   Windows PowerShell, else CMD. CMD, WSL and Git Bash profiles use existing
   executables; shells are never downloaded or installed by 0xTerm.
6. To upgrade later, run `xterm --stop-daemon` or close sessions first (Windows
   locks running executables). Settings in `%APPDATA%\0xTerm` survive upgrade
   and uninstall.
7. Uninstall from Settings → Apps or:
   ```powershell
   "$env:LOCALAPPDATA\Programs\0xTerm\unins000.exe" /VERYSILENT /SUPPRESSMSGBOXES /NORESTART
   ```

Portable ZIP: unpack `0xTerm-v@VERSION@-windows-x64-portable.zip` and run
`xterm.exe` from the unpacked `0xTerm-v@VERSION@-windows-x64-portable` folder.
It uses `%APPDATA%\0xTerm` for configuration and does not modify PATH or
create shortcuts.

## Verified compatibility and status

- **Windows x64 packaging/CI (passed on hosted `windows-latest`, Windows
  Server):** release build with static CRT, `package-windows.ps1`, PE x64 /
  version / import inspection (rejects dynamic VC++/UCRT imports), portable
  ZIP verification, `smoke-windows.ps1`:
  portable `--version`, silent per-user install, Start Menu shortcut, no
  unconsented PATH change, authenticated loopback daemon IPC
  (`--list`/`--stop-daemon`), silent in-place upgrade preserving user config,
  uninstall preserving config, and opt-in PATH + Explorer context-menu
  add/remove.
- **Windows 11 physical desktop:** **pending** — user acceptance validation.
  Not yet manually verified: wizard/SmartScreen presentation, PowerShell 7 /
  Windows PowerShell / CMD / WSL / Git Bash / user shell sessions, Unicode/IME,
  clipboard copy/paste and confirmation, optional desktop/PATH/context-menu
  installation, resize/DPI, tabs/splits/panes, detach/reattach and restart,
  persistence, upgrade/uninstall behavior in Explorer, GPU rendering fallback,
  Remote Desktop/VM/device-loss behavior.
- **Linux x86_64:** local formatting, Clippy, tests, baseline/candidate
  benchmarks passed; CI Linux package build/extract/CLI verification passed in
  Debian 11. Linux packages are not attached to this Windows-focused release.
- **macOS:** CI macOS test matrix was cancelled in the observed CI run and is
  non-blocking for this Windows-focused release; macOS runtime remains
  unverified and no macOS artifact is attached. Ad-hoc signed only, not
  Developer ID/notarized.

## Measured benchmarks (Linux host only)

Hardware: Intel Core i7-3630QM, 15 GiB RAM, Linux x86_64 (kernel 7.1.5),
Rust 1.100.1. Median of five runs, 120×40 grid, frame construction +
tessellation (µs), default scrollback:

| Measurement | v1.0.0 baseline | v1.0.1 steady cached | v1.0.1 forced rebuild |
| --- | ---: | ---: | ---: |
| Empty grid | 55.4 | 12.2 | 61.7 |
| 33-character rows | 125.7 | 53.0 | 131.7 |
| 108-character rows | 266.9 | 110.9 | 252.4 |

PTY echo/flood/RSS values were within run-to-run noise of baseline; full
tables, 2,000-line scrollback results and methodology are in the attached
`0xTerm-v@VERSION@-benchmark-report.md`. **No Windows performance numbers are
claimed.**

## What changed in @VERSION@

- **Rendering:** retained per-pane render cache reuses styled-cell buffers and
  egui shapes; static repaints (hover/dialogs/focus) replay cached shapes, and
  streaming rebuilds reuse buffers. Scroll/selection/search invalidate view
  state separately from PTY output.
- **Daemon performance:** accept loop blocks in an accept thread and sleeps
  until real schedule/task deadlines instead of polling every 20–50 ms; child
  exit uses blocking `wait()` instead of 30 ms `try_wait` polling.
- **Windows integration:** ConPTY children belong to a kill-on-close Job Object
  (no `taskkill.exe` helper in the normal stop path); DWM dark title bar and
  Windows 11 rounded corners; AppUserModelID `toxxxaka.0xTerm`; `xterm --cwd
  PATH`; CMD, WSL and Git Bash profiles; optional Explorer context menu;
  offline static-CRT binaries and installer.
- **Reliability/security:** Windows config and endpoint writes use atomic
  rename replacement without deleting the old file first; unique temp names;
  Windows packaging rejects dynamic VC++/UCRT imports. OSC 52 clipboard
  operations remain refused, paste is sanitized/confirmed, Linux peer UID and
  Windows 256-bit loopback token authentication remain in place. No telemetry,
  ads, accounts, auto-updater, shell auto-install or auto-elevation.
- **Version/artifacts:** synchronized `1.0.1` workspace/Cargo.lock/docs;
  Windows artifact architecture label is `x64`.

## Limitations and signing

- **Unsigned:** Windows binaries and installer are not Authenticode signed;
  SmartScreen may warn about an unknown publisher. No fake certificate or
  bypass is included. Verify `SHA256SUMS.txt`; see `docs/signing.md`.
- **Physical Windows 11 validation pending** (see above). No GPU/Remote
  Desktop/VM/device-loss or Windows performance claim is made.
- No automatic updater, tray icon, Windows native toast notifications, or
  Windows ARM64 packages. Windows working-directory tracking falls back to the
  startup directory (use `xterm --cwd PATH`).
- Rendering uses `eframe`/`egui` OpenGL; no AVX requirement. No custom
  Direct3D/DXGI device-loss recovery is implemented or claimed.
- Tasks/schedules/session snapshots restore layout/cwd/profiles, not processes
  or memory. Container profiles are Linux-host only. Linux packages target
  glibc 2.31+ and conflict with classic X11 `xterm`.

## Integrity and changelog

Full changelog: `CHANGELOG.md` (`[1.0.1]` entry). Verify downloads with
`SHA256SUMS.txt` (`sha256sum -c` on Linux/macOS; `Get-FileHash` on Windows).
SBOM: `0xTerm-v@VERSION@-sbom.cdx.json`. Optional provenance verification:
`gh attestation verify <file> --repo toxxxaka/0xTerm`.
