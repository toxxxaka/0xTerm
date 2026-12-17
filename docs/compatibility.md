# Compatibility matrix

## Supported platforms

| Platform | Minimum version | Architectures | Distribution formats | Verification policy |
| --- | --- | --- | --- | --- |
| Windows | Windows 11 x86_64 (priority); Windows 10 22H2 build 19045 x64 | x86_64 (artifact label `x64`) | `0xTerm-v1.0.3-windows-x64-setup.exe`, `0xTerm-v1.0.3-windows-x64-portable.zip` | CI `windows-latest` (Server) package/smoke job passed; physical Windows 11 desktop acceptance validation is pending user testing |
| Linux | glibc 2.31+ (Debian 11, Ubuntu 20.04, Kali, Mint 20+, Fedora 33+, RHEL/Rocky/Alma 9+, openSUSE Leap 15.4+, Arch) | x86_64 (`amd64`), ARM64 (`arm64`) | `.deb`, `.rpm`, Arch `.pkg.tar.zst`, `.AppImage`, `.tar.gz` | Debian 11 container build/extract/CLI checks in CI; v1.0.0 local rootfs run is historical, v1.0.3 Linux packaging not rerun locally |
| macOS | macOS 11 Big Sur | universal (arm64 + x86_64) | `.dmg` app bundle | CI `macos-14` workflow configured; not executed locally |

Windows x64 binaries and installer are **unsigned**; macOS is ad-hoc signed
only; see [signing.md](signing.md). Linux packages built for glibc 2.31 do
not support RHEL/Rocky/Alma 8 (glibc 2.28) without rebuilding from source.
Debian 11 and Ubuntu 20.04 are EOL upstream; the baseline is listed because
prebuilt binaries target glibc 2.31.

## Runtime requirements by feature

| Feature | Requirement |
| --- | --- |
| Windows runtime prerequisites | **None beyond Windows 11/10 x64.** Primary executable is `0xTerm.exe` (`0xterm` CLI resolves to it); legacy `xterm.exe` and `xtermd.exe` remain installed. v1.0.3 fixes the v1.0.1 audit-lock startup crash (`os error 5`). Release binaries use the static MSVC CRT (`+crt-static`); no VC++ Redistributable, WebView2, .NET, Rust, Python or Node.js is required. Installer is self-contained/offline. |
| Graphical client | OpenGL-capable desktop session (X11/Wayland on Linux; native Windows/macOS windowing). 0xTerm has no AVX requirement and builds for baseline x86_64. |
| Windows integration | Primary `0xTerm.exe` plus legacy `xterm.exe` alias; startup diagnostics in `%LOCALAPPDATA%\0xTerm\logs\startup.log`; DWM dark title bar and Windows 11 rounded corners; AppUserModelID `toxxxaka.0xTerm`; Start Menu/Search via shortcut; optional desktop/PATH/Explorer context menu (all optional tasks unchecked by default). No default-terminal registry changes. |
| Default shell | Windows: `pwsh.exe` (PowerShell 7) if on `PATH`, else Windows PowerShell (`powershell.exe`), else `cmd.exe`. Linux/macOS: `$SHELL`, fallback `/bin/sh`. Shells are never auto-installed or auto-elevated. |
| Background tasks / scheduler | Linux/macOS: `/bin/sh -c`. Windows: PowerShell (`pwsh.exe` or `powershell.exe`) with `-NoLogo -NoProfile -Command`. Windows tasks are terminated via a Job Object rather than a `taskkill.exe` helper (fallback only if job assignment fails). |
| Shell profiles | Selected shell must already exist (`bash`, `zsh`, `fish`, `sh`, `pwsh`, `powershell`; on Windows additionally `cmd.exe`, `wsl.exe`, and Git Bash resolved from `PATH` or standard Git for Windows directories). Shells are never installed automatically. Bash command blocks require Bash 4.4+ (`PS0`, `EPOCHREALTIME`). Shell integration is injected only into newly started interactive shells without explicit arguments. |
| SSH profiles/tunnels | OpenSSH client (`ssh`) on `PATH`; `ssh -F none` is used so `~/.ssh/config` is intentionally ignored. Passwords/keys are never stored. |
| Container profiles | Podman or Docker with a pre-existing local Linux image containing `/bin/sh`, `sleep`, `cat`, `readlink`. No image is pulled automatically; container profiles are not supported on Windows hosts. |
| Desktop notifications | Linux: `notify-send`; macOS: `osascript`. Windows: native toast notifications are **not implemented**; completion appears in the in-app notification list. |
| Working-directory tracking | Linux: `/proc/<pid>/cwd` for local panes. Other platforms and exited shells restore the startup directory. Windows panes can be opened in a selected folder with `xterm --cwd PATH`. |

## Known limitations and risks

- **Windows validation**: automated packaging/import/dependency/smoke checks
  passed on hosted `windows-latest` (Windows Server); physical Windows 11
  desktop validation (wizard/SmartScreen, shells, Unicode/IME, clipboard,
  tabs/panes, GPU/RDP, etc.) is pending user acceptance and unverified.
- **Signing**: Windows binaries/installer are unsigned (SmartScreen warning
  expected; verify SHA-256). macOS is ad-hoc signed only and not notarized.
- **No automatic updater**: updates are manual from a reviewed release. No
  telemetry, ads, accounts or update beacon exist.
- **GPU/Remote Desktop/VM/device loss**: rendering uses `eframe`/`egui` glow
  (OpenGL). No custom Direct3D/DXGI device-loss recovery is implemented or
  claimed; if the OpenGL context is lost, behavior depends on `winit`/driver
  and remains unverified for RDP/VM/device-removal scenarios. No AVX
  requirement is introduced.
- **Classic X11 `xterm` package**: Linux packages install `/usr/bin/xterm`
  and conflict with classic `xterm`; deb/RPM/Arch declare the conflict.
- **Windows ARM64** is not shipped; only x64 artifacts are built.
- **Windows live upgrade**: executables are locked while running. Close
  sessions or run `xterm --stop-daemon` before upgrading. `%APPDATA%\0xTerm`
  configuration is preserved across upgrade/uninstall.
- **Windows PATH/context menu**: optional installer tasks write only
  `HKCU`; already-open Explorer/terminals may need restart. Uninstall removes
  entries the installer added.
- **No tray icon**: closing the window detaches the UI; the daemon continues.
- **Clipboard security**: OSC 52 reads/writes are always ignored; paste is
  sanitized and may require confirmation.
- **Session restoration**: snapshots restore layout/profiles/cwd, not
  processes or memory; tasks/schedules are daemon-memory only.
- **Shell integration**: does not edit user startup files; some prompt
  customizations can override hooks.
- **Container isolation**: container profiles are the only isolation boundary;
  other panes run with the current user's privileges. Elevated sessions are
  never auto-created; users must explicitly start an elevated shell.
- **Notifications/tray/RDP**: see above; unverified or incomplete features are
  not claimed as working.
