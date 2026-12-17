# 0xTerm v@VERSION@ — Windows 11 Native Performance Update

Windows 11 x86_64 is the primary target of this update. It keeps the existing
Linux and macOS functionality and adds native Windows process/window
integration, a retained render cache, a self-contained offline installer, and
honest verification status.

> **Draft / gate notice:** clean Windows 11 x64 offline validation is required
> before this release may be published stable. Replace this notice with the
> recorded Windows 11 validation results (Windows build, hardware, installer
> size/SHA-256 and checks) only after that gate actually passes. Do not
> publish unsigned artifacts as verified without it.

## Download

| Platform | Architecture | Package |
| --- | --- | --- |
| **Windows 11 / Windows 10 22H2** | **x64** | [`0xTerm-v@VERSION@-windows-x64-setup.exe`](https://github.com/toxxxaka/0xTerm/releases/download/v@VERSION@/0xTerm-v@VERSION@-windows-x64-setup.exe) (offline per-user installer, no admin) |
| **Windows 11 / Windows 10 22H2** | **x64** | [`0xTerm-v@VERSION@-windows-x64-portable.zip`](https://github.com/toxxxaka/0xTerm/releases/download/v@VERSION@/0xTerm-v@VERSION@-windows-x64-portable.zip) |
| Linux | amd64 / arm64 | `.deb`, `.rpm`, Arch `.pkg.tar.zst`, `.AppImage`, portable `.tar.gz` |
| macOS 11+ | universal (arm64 + x86_64) | `0xTerm-v@VERSION@-macos-universal.dmg` |
| All | — | `0xTerm-v@VERSION@-sbom.cdx.json`, `0xTerm-v@VERSION@-benchmark-report.md`, `SHA256SUMS.txt` |

## Install on Windows 11 (simple end-user steps)

1. Download the setup `.exe` and `SHA256SUMS.txt`. In PowerShell compare:
   ```powershell
   Get-FileHash -Algorithm SHA256 .\0xTerm-v@VERSION@-windows-x64-setup.exe
   Get-Content .\SHA256SUMS.txt
   ```
2. Run `0xTerm-v@VERSION@-windows-x64-setup.exe`. It is a per-user install in
   `%LOCALAPPDATA%\Programs\0xTerm` and requires no administrator rights.
   The installer is self-contained and offline: no Rust, Visual Studio/SDK,
   VC++ Redistributable, WebView2, .NET, Python, Node or network download is
   needed (static MSVC CRT).
3. Launch **0xTerm** from Start Menu/Windows Search. Optional tasks are
   unchecked by default: desktop shortcut, adding to the current user's PATH,
   and Explorer "Open in 0xTerm" folder context menu (`HKCU` only).
4. Use PowerShell 7 if installed, otherwise Windows PowerShell, then CMD;
   WSL and Git Bash profiles use existing shell executables. Shells are never
   auto-installed and elevation is never automatic.
5. Upgrade: run `xterm --stop-daemon` or close sessions first (Windows locks
   executables). `%APPDATA%\0xTerm` settings survive upgrade and uninstall.
6. Uninstall from Settings → Apps or:
   ```powershell
   "$env:LOCALAPPDATA\Programs\0xTerm\unins000.exe" /VERYSILENT /SUPPRESSMSGBOXES /NORESTART
   ```

## What changed in @VERSION@

- **Rendering:** retained per-pane render cache reuses styled-cell buffers and
  egui shapes; static repaints (hover/dialogs/focus) replay cached shapes, and
  streaming rebuilds reuse buffers. Scroll/selection/search invalidate view
  state separately from PTY output.
- **Daemon performance:** accept loop blocks in an accept thread and sleeps
  until real schedule/task deadlines instead of polling every 20–50 ms; child
  exit uses blocking `wait()` instead of 30 ms `try_wait` polling.
- **Windows native integration:** ConPTY children belong to a kill-on-close
  Job Object (no `taskkill.exe` helper in the normal stop path); DWM dark title
  bar and Windows 11 rounded corners; AppUserModelID `toxxxaka.0xTerm`;
  `xterm --cwd PATH`; optional Explorer context menu; offline static-CRT
  binaries and installer.
- **Reliability/security:** Windows config and endpoint writes use atomic
  rename replacement without deleting the old file first; unique temp names;
  Windows packaging rejects dynamic VC++/UCRT imports. OSC 52 refusal, paste
  sanitization, Linux peer-UID checks and Windows 256-bit loopback token auth
  remain in place. No telemetry, ads, accounts, auto-update, shell
  auto-install or auto-elevation.
- **Version/artifacts:** synchronized `1.0.1` workspace/Cargo.lock/docs/installer;
  Windows architecture label is `x64`.

## Verified compatibility and status

- **Linux x86_64:** local formatting, Clippy, tests, baseline and v1.0.1
  benchmarks passed; CI run `50035889092` passed the Debian 11 Linux package
  build/extract/CLI verification and generated SBOM/checksums. See
  `docs/verification.md` and `docs/performance.md`.
- **Windows 11 x64:** **pending mandatory clean offline validation.** CI run
  `50035889092` on commit `08340c1` passed the Windows x64 package job on
  `windows-latest`: static-CRT build/import inspection, installer + portable
  ZIP, checksums/SBOM, portable `--version`, silent per-user install, Start
  Menu shortcut, no unconsented PATH change, authenticated loopback daemon IPC,
  upgrade/uninstall preserving config, and opt-in PATH + Explorer context
  menu add/remove. `windows-latest` is Windows Server, **not** a clean Windows
  11 machine; do not publish this draft stable until installation, shells,
  Unicode/IME, clipboard, shortcuts, resize, tabs/panes, restart, persistence,
  upgrade, uninstall and GPU/RDP checks are recorded on clean Windows 11 in
  `docs/verification.md`.
- **macOS:** configured workflow; the `macos-14` test matrix job was cancelled
  in run `50035889092`, so macOS runtime is unverified in this cycle. Ad-hoc
  signed only, not Developer ID/notarized.

## Measured benchmarks (Linux host only)

Hardware: Intel Core i7-3630QM, 15 GiB RAM, Linux x86_64 (kernel 7.1.5),
Rust 1.100.1. Median of 5 runs, 120×40 grid, frame construction+tessellation
(µs), empty / 33-char / 108-char rows:

| | v1.0.0 baseline | v1.0.1 steady cached | v1.0.1 forced rebuild |
| --- | ---: | ---: | ---: |
| Empty grid | 55.4 | 12.2 | 61.7 |
| 33-character rows | 125.7 | 53.0 | 131.7 |
| 108-character rows | 266.9 | 110.9 | 252.4 |

PTY echo/flood/RSS values were within run-to-run noise of baseline; full
tables, 2,000-line scrollback results and methodology are in
`docs/performance.md`. **No Windows performance numbers are claimed.**

## Limitations

- Windows artifacts are **unsigned**; SmartScreen may show an unknown
  publisher. Verify SHA-256; no fake certificate or bypass is included. See
  `docs/signing.md`.
- Clean Windows 11 validation is currently unmet, so stable publication is
  blocked. No Windows GPU/Remote Desktop/VM/device-loss claim is made.
- No automatic updater, tray icon, Windows native toast notifications, or
  Windows ARM64 packages. Windows working-directory tracking falls back to
  startup directory (use `--cwd`).
- GPU path is `eframe`/`egui` OpenGL; no AVX requirement and no custom DXGI/
  Direct3D device-loss recovery. Linux packages target glibc 2.31+ (conflict
  with classic X11 `xterm`).
- Tasks/schedules/session snapshots restore layout/cwd/profiles, not
  processes or memory.

## Changelog and integrity

Full changelog: `CHANGELOG.md` (or the repository `[1.0.1]` entry). Verify
`SHA256SUMS.txt` with `sha256sum -c` (Linux/macOS) or `Get-FileHash` on
Windows; SBOM is attached as `0xTerm-v@VERSION@-sbom.cdx.json` and the
benchmark report as `0xTerm-v@VERSION@-benchmark-report.md`. Optional
provenance verification: `gh attestation verify <file> --repo toxxxaka/0xTerm`.
