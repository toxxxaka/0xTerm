# 0xTerm

0xTerm is a fast, GPU-accelerated terminal emulator written in Rust. A local
PTY daemon owns shells, background tasks, schedules and SSH tunnels so they
keep running after the graphical window closes. The client is built with
`eframe`/`egui`; terminal emulation uses `alacritty_terminal`.

**v1.0.13 — Tab Drag, Wrap Navigation & Shell Exit Reliability** is the
current stable Windows release (download links below). It adds mouse tab drag
reordering, wrap-around next/previous tab navigation, and automatic tab/pane
closing when a shell exits. Automated Windows CI covers compilation, Inno
Setup/portable packaging and updater checks; physical Windows 11 desktop
validation remains owner-side. See the [acceptance matrix and screenshots](docs/acceptance/README.md)
for coverage and known gaps.

> **v1.0.1 known critical issue:** Do not use `v1.0.1` on Windows. On physical
> Windows 11 it exits with `Error: app creation error: Access is denied. (os
> error 5)` before opening a window. Use a later build.

## Download for Windows 11 (x64)

| File | Description |
| --- | --- |
| [`0xTerm-v1.0.13-windows-x64-setup.exe`](https://github.com/toxxxaka/0xTerm/releases/download/v1.0.13/0xTerm-v1.0.13-windows-x64-setup.exe) | Self-contained offline per-user installer (no admin required; bundles OpenSSH client tools) |
| [`0xTerm-v1.0.13-windows-x64-portable.zip`](https://github.com/toxxxaka/0xTerm/releases/download/v1.0.13/0xTerm-v1.0.13-windows-x64-portable.zip) | Portable folder; unpack and run `0xTerm.exe` (legacy `xterm.exe` also included) |
| [SHA256SUMS.txt](https://github.com/toxxxaka/0xTerm/releases/download/v1.0.13/SHA256SUMS.txt) | SHA-256 checksums |
| [CycloneDX SBOM](https://github.com/toxxxaka/0xTerm/releases/download/v1.0.13/0xTerm-v1.0.13-sbom.cdx.json) | Software inventory |

**Simple end-user installation:**

1. Download the setup `.exe` and `SHA256SUMS.txt`; compare the SHA-256 hash.
   The Windows artifacts are **unsigned**, so SmartScreen may warn about an
   unknown publisher ([signing.md](docs/signing.md)).
2. Run the installer wizard. It installs per user to
   `%LOCALAPPDATA%\Programs\0xTerm` without administrator rights and is
   self-contained/offline (no Rust, Git, VS/SDK, Python, Node, .NET,
   WebView2 or VC++ Redistributable required; MSVC CRT is linked statically).
3. Upgrade over v1.0.8 (run `xterm --stop-daemon` first if a daemon is
   running); `%APPDATA%\0xTerm` settings are preserved. Launch **0xTerm** from
   Start Menu/Windows Search or run `%LOCALAPPDATA%\Programs\0xTerm\0xTerm.exe`.
   The primary executable is `0xTerm.exe`; legacy `xterm.exe` and daemon
   `xtermd.exe` are included, and `0xterm` resolves case-insensitively when
   the optional PATH task is enabled. Optional desktop/PATH/Explorer tasks
   are unchecked by default; no default-terminal registry change, shell
   auto-install or auto-elevation occurs.
4. PowerShell 7 is preferred if installed, then Windows PowerShell, then CMD.
   WSL and Git Bash profiles use their existing executables.
5. Before upgrading, run `xterm --stop-daemon` (or `0xterm --stop-daemon`) or close sessions so Windows can
   replace the executables. Configuration in `%APPDATA%\0xTerm` survives
   upgrades and uninstall.

See [docs/installation.md](docs/installation.md) for silent install,
uninstall, checksums and troubleshooting.

## Features

- Full VT/ANSI terminal with True Color, 16/256-color palettes, alternate
  screen, Unicode and IME input, bracketed paste, mouse reporting and
  scrollback search with regex support.
- When closing the window, choose whether to keep sessions running.
  Full exit stops the shared daemon, including its sessions in other windows.
- Snippets default to literal text. To request values, enable parameters,
  declare each name and write `@{name}`. Use `@@{name}` to keep a literal
  placeholder in parameter mode. Values are inserted verbatim. Check quoting
  and the destination session in the preview before running a command.
- Tabs, split panes, named workspaces, session save/restore, command palette
  and configurable key bindings.
- **Command Blocks** (OSC 133) for Bash, Zsh, Fish and PowerShell, with output
  and exit-status cards.
- **Projects**: declarative `xterm.json` manifests for tabs, splits, working
  directories, environment variables, shell profiles and startup tasks.
- **Background tasks and scheduler** with output capture, run history, pause/
  resume, desktop notifications (Linux and macOS), and `--list` reporting.
  Windows task processes are managed with Job Objects.
- **SSH profiles and tunnels**; on Windows the package bundles pinned Win32-OpenSSH client tools (self-contained, no manual installation); SFTP is fully native (russh).
- **Profiles** for Bash, Zsh, Fish, PowerShell 7, Windows PowerShell, CMD,
  `sh`, SSH and container sessions (Podman/Docker with a local Linux image).
- Windows native shell integration: DWM dark chrome, Windows 11 rounded
  corners, AppUserModelID grouping, Start Menu/Search shortcut, optional
  desktop/PATH/Explorer context-menu tasks; atomic config writes; UTF-8/Unicode
  terminal input through ConPTY; no telemetry, ads or accounts.
- Shell integration does not edit user startup files. Optional custom prompt
  for Bash/`sh`; Bash blocks need Bash 4.4+ (`PS0`/`EPOCHREALTIME`).

## Other platforms

| Platform | Packages |
| --- | --- |
| Linux x86_64 / ARM64 | `.deb`, `.rpm`, Arch `.pkg.tar.zst`, `.AppImage`, portable `.tar.gz` (CI build/verification preserved; Linux/macOS artifacts are not attached to this Windows-focused hotfix release) |
| macOS 11+ | universal `.dmg` (arm64 + x86_64, ad-hoc signed only, not notarized) |

See [docs/compatibility.md](docs/compatibility.md) for requirements and
limitations, and [docs/verification.md](docs/verification.md) for exact
executed checks and release blockers.

## Usage

```text
0xTerm

Usage:
  xterm [-- COMMAND ...]     Start or attach to the workspace (optionally run COMMAND)
  xterm --project PATH       Open a project directory or xterm.json manifest
  xterm --cwd PATH           Start a new pane in the given directory
  xterm --attach             Attach only to an existing daemon session
  xterm --list               List panels, tasks and schedules
  xterm --daemon             Run the PTY daemon in the foreground
  xterm --stop-daemon        Stop all panels/tasks and stop the daemon
  xterm --help | --version   Show this help or the version
```

Configuration paths:

| Platform | User configuration | IPC/runtime state |
| --- | --- | --- |
| Windows | `%APPDATA%\0xTerm` | `%LOCALAPPDATA%\0xTerm\runtime` |
| Linux | `$XDG_CONFIG_HOME/xterm-rs` or `~/.config/xterm-rs` | `$XDG_RUNTIME_DIR/xterm-rs-<uid>` or `/tmp/xterm-rs-<uid>` |
| macOS | `~/Library/Application Support/0xTerm` | `/tmp/xterm-rs-<uid>` |

The IPC transport uses a Unix domain socket with permission checks on Unix
(including peer UID validation on Linux). On Windows it uses a loopback TCP
listener authenticated with a random 256-bit token stored in the user runtime
directory. Configuration writes are atomic temp-file replacements.

## Keyboard shortcuts (defaults)

| Action | Shortcut |
| --- | --- |
| Toggle sidebar | `Ctrl+Shift+A` |
| Settings | `Ctrl+,` |
| Search active pane | `Ctrl+Shift+F` |
| Command Blocks | `Ctrl+Shift+M` |
| Projects | `Ctrl+Shift+F5` |
| Named workspaces | `Ctrl+Shift+F2` |
| Background tasks | `Ctrl+Shift+F3` |
| Daemon panel | `Ctrl+Shift+F4` |
| SSH and tunnels | `Ctrl+Shift+J` |
| New tab | `Ctrl+Shift+T` |
| Previous / next tab | `Ctrl+PageUp` / `Ctrl+PageDown` |
| Split right / down | `Ctrl+Shift+D` / `Ctrl+Shift+E` |
| Next pane | `Ctrl+Shift+O` |
| Rename tab / pane | `Ctrl+Shift+R` / `Ctrl+Shift+L` |
| Close pane / tab (with confirmation) | `Ctrl+Shift+W` / `Ctrl+Shift+Q` |
| Command palette | `Ctrl+Shift+P` |
| Save session / forget snapshot | `Ctrl+Shift+S` / `Ctrl+Shift+Y` |
| Choose shell for new tab | `Ctrl+Shift+N` |
| Container | `Ctrl+Shift+I` |
| Themes | `Ctrl+Shift+H` |
| Saved commands | `Ctrl+Shift+K` |
| Start / stop broadcast | `Ctrl+Shift+B` |
| Configure prompt | `Ctrl+Shift+U` |
| Copy / paste | `Ctrl+Shift+C` / `Ctrl+V` or `Ctrl+Shift+V` |
| Font size | `Ctrl+Shift+=`, `Ctrl+Shift+-`, `Ctrl+0` |

## Measured performance (Linux only in this cycle)

The benchmark report in [docs/performance.md](docs/performance.md) contains
v1.0.0 baseline, v1.0.6 medians and the v1.0.7 wakeup-coalescing measurements
on an Intel Core i7-3630QM Linux host: steady cached 120×40 frame
construction+tessellation for empty / 33-char / 108-char rows improved from
55.4 / 125.7 / 266.9 µs to **12.2 / 53.0 / 110.9 µs** in v1.0.6 and further to
**9.7 / 47.1 / 108.3 µs** in v1.0.7; the forced rebuild (streaming) path
improved to 47.3 / 122.0 / 248.3 µs (empty grid −23.6% time vs v1.0.6).
Backing buffers are reused and static frames replay cached shapes. No Windows
performance numbers are claimed until measured on Windows 11.

## Building from source (developers only)

End users do not need this section. Prerequisites: Rust 1.100.1 with
`rustfmt`/`clippy` (pinned in `rust-toolchain.toml`), a C linker; on Windows
MSVC Build Tools with Windows SDK; packaging optionally requires Inno Setup
6.3+ / Linux packaging tools / macOS tools.

```sh
cargo build --workspace --release --locked
cargo test --workspace --locked -- --test-threads=1
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo fmt --all -- --check
```

Windows packaging (on Windows):

```powershell
pwsh scripts/package-windows.ps1 -Version 1.0.9 -Arch x86_64 -BinDir target\release -OutDir dist -OpenSSHBundle target\openssh-bundle
```

See [docs/building.md](docs/building.md) for full details, static CRT
configuration, PE dependency verification, SBOM, and other platform builds.
Do not commit generated binaries to the repository.

## Additional documents

- [docs/installation.md](docs/installation.md) — Windows-first end-user
  install, silent modes, upgrade/uninstall, config paths, troubleshooting.
- [docs/compatibility.md](docs/compatibility.md) — supported OS versions,
  shells, runtime requirements and limitations.
- [docs/performance.md](docs/performance.md) — v1.0.7 benchmark report,
  baseline comparison and hardware.
- [docs/building.md](docs/building.md) — developer build and packaging.
- [docs/release.md](docs/release.md) — versioning, CI/release gates.
- [docs/signing.md](docs/signing.md) — unsigned status and future signing.
- [docs/verification.md](docs/verification.md) — executed checks and exact
  release blocker.
- [CHANGELOG.md](CHANGELOG.md), [CONTRIBUTING.md](CONTRIBUTING.md),
  [SECURITY.md](SECURITY.md).
