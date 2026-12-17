# 0xTerm

0xTerm is a fast, GPU-accelerated terminal emulator written in Rust. A local
PTY daemon owns shells, background tasks, schedules and SSH tunnels so they
keep running after the graphical window closes. The client is built with
`eframe`/`egui`; terminal emulation uses `alacritty_terminal`.

The project is distributed as native packages for Linux, an Inno Setup
installer for Windows, and a universal macOS application bundle.

![Command Blocks and search](docs/command-blocks.png)

## Features

- Full VT/ANSI terminal with True Color, 16/256-color palettes, alternate
  screen, Unicode and IME input, bracketed paste, mouse reporting and
  scrollback search with regex support.
- Detachable PTY daemon: closing the window disconnects the UI while shells,
  background tasks, schedules, SSH sessions and tunnels keep running.
- Tabs, split panes, named workspaces, session save/restore, command palette
  and configurable key bindings.
- **Command Blocks** (OSC 133) for Bash, Zsh, Fish and PowerShell, with output
  and exit-status cards.
- **Projects**: declarative `xterm.json` manifests for tabs, splits, working
  directories, environment variables, shell profiles and startup tasks.
- **Background tasks and scheduler** with output capture, run history, pause/
  resume, desktop notifications (Linux and macOS), and `--list` reporting.
- **SSH profiles and tunnels** using the system OpenSSH client, including
  local/reverse forwards, SOCKS5 and PAC generation for domain routing.
- **Profiles** for Bash, Zsh, Fish, PowerShell 7, Windows PowerShell, `sh`,
  SSH and container sessions (Podman/Docker with a local Linux image).
- Shell integration that does not edit user startup files, plus an optional
  custom prompt for Bash/`sh`. Bash command-block hooks require Bash 4.4+
  (`PS0` and `EPOCHREALTIME`).

## Installation

Prebuilt release artifacts are attached to GitHub Releases:

| Platform | Packages |
| --- | --- |
| Linux x86_64 | `.deb`, `.rpm`, Arch `.pkg.tar.zst`, `.AppImage`, portable `.tar.gz` |
| Linux ARM64 | `.deb`, `.rpm`, Arch `.pkg.tar.zst`, `.AppImage`, portable `.tar.gz` |
| Windows 10 22H2 / 11 x86_64 | Inno Setup installer (per-user, no admin), portable `.zip` |
| macOS 11+ | universal `.dmg` (arm64 + x86_64) |

Artifact names follow `0xTerm-vVERSION-<platform>-<arch>.<ext>`, for example
`0xTerm-v1.0.0-linux-amd64.deb` and
`0xTerm-v1.0.0-windows-x86_64-setup.exe`. Every release includes
`SHA256SUMS.txt` and a CycloneDX SBOM.

See [docs/installation.md](docs/installation.md) for installation, silent
install, upgrade/uninstall and config paths, and
[docs/compatibility.md](docs/compatibility.md) for supported operating
systems, runtime requirements and limitations.

### Windows notes

The installer supports a normal wizard, optional desktop shortcut, and an
opt-in per-user PATH entry (unchecked by default). It installs without
administrator rights by default and preserves configuration in
`%APPDATA%\0xTerm` across upgrades/uninstall. Silent installation is supported
with `/VERYSILENT /SUPPRESSMSGBOXES /NORESTART`.

The current installer and binaries are **unsigned**; see
[docs/signing.md](docs/signing.md).

### macOS notes

The `.dmg` contains an ad-hoc signed app bundle. It is not Developer ID signed
or notarized, so Gatekeeper will block it on stock systems until it is signed
with an Apple Developer ID. No Gatekeeper bypass is provided. See
[docs/signing.md](docs/signing.md).

## Usage

```text
0xTerm

Usage:
  xterm [-- COMMAND ...]     Start or attach to the workspace (optionally run COMMAND)
  xterm --project PATH       Open a project directory or xterm.json manifest
  xterm --attach             Attach only to an existing daemon session
  xterm --list               List panels, tasks and schedules
  xterm --daemon             Run the PTY daemon in the foreground
  xterm --stop-daemon        Stop all panels/tasks and stop the daemon
  xterm --help | --version   Show this help or the version
```

Run `xterm` to start or reattach. If no daemon session exists, xTerm starts
one automatically. The daemon binary `xtermd` is also installed for direct
headless use.

Example project manifest run:

```sh
xterm --project examples
xterm --project examples/xterm.json
```

The project preview shows environment variables and commands before anything
is launched.

### Configuration locations

| Platform | User configuration | IPC/runtime state |
| --- | --- | --- |
| Linux | `$XDG_CONFIG_HOME/xterm-rs` or `~/.config/xterm-rs` | `$XDG_RUNTIME_DIR/xterm-rs-<uid>` or `/tmp/xterm-rs-<uid>` |
| macOS | `~/Library/Application Support/0xTerm` | `/tmp/xterm-rs-<uid>` |
| Windows | `%APPDATA%\0xTerm` | `%LOCALAPPDATA%\0xTerm\runtime` |

On Linux, the existing `xterm-rs` directory name is kept for compatibility
with earlier 0xTerm builds. The configuration directory holds `session.json`,
`preferences.json`, `projects.json`, `ssh.json`, prompt settings and audit
logs. Session snapshots store shells/tasks metadata, not arbitrary process
memory or output history.

The IPC transport uses a Unix domain socket with permission checks on Unix
(including peer UID validation on Linux). On Windows it uses a loopback TCP
listener authenticated with a random 256-bit token stored in the user's
runtime directory under `%LOCALAPPDATA%`.

### Keyboard shortcuts (defaults)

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

## Platform support

- **Linux**: primary development platform; the release workflow is configured
  to build both x86_64 and ARM64 packages in Debian 11 containers with a
  glibc 2.31 baseline. X11 and Wayland sessions are supported through
  `eframe`.
- **Windows 10 22H2 / Windows 11 x86_64**: ConPTY via `portable-pty`, default
  shell prefers PowerShell 7 (`pwsh.exe`), then Windows PowerShell, then
  `cmd.exe`; background tasks use PowerShell. See limitations in
  [docs/compatibility.md](docs/compatibility.md).
- **macOS 11+**: universal app bundle for arm64 and x86_64; OpenSSH and shell
  integration use the system tools.

The full compatibility and verification matrix is maintained in
[docs/compatibility.md](docs/compatibility.md) and
[docs/verification.md](docs/verification.md). Windows and macOS builds and
smoke tests are configured in GitHub Actions; see
[docs/verification.md](docs/verification.md) for what has actually been run
and what remains unverified.

## Building from source

Prerequisites: Rust 1.100.1 (channel pinned in `rust-toolchain.toml`) with
`rustfmt` and `clippy`, Cargo, and a C compiler/linker. On Linux, X11 and
Wayland libraries are loaded at runtime by `eframe`.

```sh
cargo build --workspace --release --locked
cargo test --workspace --locked -- --test-threads=1
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo fmt --all -- --check
```

Local packaging helpers:

```sh
# Linux (deb, rpm, Arch package, AppImage, portable tarball)
scripts/package-linux.sh --version 1.0.0 --arch amd64 \
  --bin-dir target/release --out-dir dist --formats deb,rpm,arch,appimage,tar

# Windows (PowerShell; requires Inno Setup 6.3+)
pwsh scripts/package-windows.ps1 -Version 1.0.0 -BinDir target\release -OutDir dist

# macOS (requires hdiutil and lipo)
scripts/package-macos.sh --version 1.0.0 --arch-label universal \
  --arm-bin-dir target/aarch64-apple-darwin/release \
  --x86-bin-dir target/x86_64-apple-darwin/release --out-dir dist
```

See [docs/building.md](docs/building.md) and [docs/release.md](docs/release.md)
for packaging prerequisites, CI/CD details, versioning and the draft release
process.

## Additional documents

- [docs/installation.md](docs/installation.md) — packages, silent install,
  upgrade/uninstall, configuration paths.
- [docs/compatibility.md](docs/compatibility.md) — minimum OS versions,
  runtime requirements and limitations.
- [docs/building.md](docs/building.md) — build and packaging prerequisites.
- [docs/release.md](docs/release.md) — versioning, CI/CD and draft releases.
- [docs/signing.md](docs/signing.md) — current signing status and future
  Authenticode/Developer ID requirements.
- [docs/verification.md](docs/verification.md) — verification matrix and
  known gaps.
- [CHANGELOG.md](CHANGELOG.md), [CONTRIBUTING.md](CONTRIBUTING.md) and
  [SECURITY.md](SECURITY.md).

## Repository layout

- `crates/core` (`xterm-core`): shared IPC protocol, terminal sizes, palette,
  platform paths/shell helpers, platform-specific transport and security checks.
- `crates/daemon` (`xterm-daemon`, binary `xtermd`): PTY lifecycle, VT replies,
  replay buffer, tasks, schedules and client subscriptions.
- Root package `xterm`: `egui` client, terminal rendering, input handling,
  workspaces, projects, SSH UI and session persistence.
- `packaging/`: Linux desktop/AppStream/RPM assets, Windows Inno Setup
  template and manifest, macOS `Info.plist`.
- `scripts/`: icon generator, package builders, SBOM generator, artifact
  verifier and version consistency checks.
- `.github/workflows/`: CI validation and tag-driven release pipeline.

## Security and privacy

- OSC 52 clipboard reads/writes are ignored, including over SSH.
- Paste sanitization strips unsafe control characters and prompts for changed,
  multi-line, tabbed or large (>4096 byte) pastes.
- Secret-like output can be redacted in audit logs; configuration files such
  as `ssh.json` and saved commands may contain sensitive metadata and are
  stored as plain text. Protect your user profile and do not put passwords or
  tokens into command lines.
- Local processes run with the current user's privileges; container profiles
  are the only isolation boundary.
- No automatic updater is included. Release publishing is intentionally a
  draft-then-review workflow.

## Performance

See [docs/performance.md](docs/performance.md) for Linux benchmarks, commands
to reproduce them and their limitations.

## Status

The original feature roadmap (Command Blocks for Zsh/Fish/PowerShell, task
scheduler/notifications, declarative project profiles and custom keybindings,
and input/memory profiling) is implemented. Cross-platform distribution
scaffolding and CI/CD are in place; see
[docs/verification.md](docs/verification.md) for what has been verified in
which environment.

## License

0xTerm is distributed under the [xTerm Non-Commercial License 1.0](LICENSE).

- Free use, modification, distribution, forks, security audits and improvement
  proposals are permitted for non-commercial purposes only.
- Any commercial use is prohibited for everyone except the author without
  prior written permission.
- All copies and derivative works must preserve attribution to
  **toxxxaka (AK)** — <https://0x870x4k3r.tech/>.
- For commercial licensing, contact the author via
  <https://0x870x4k3r.tech/>.

Copyright (c) 2026 toxxxaka (AK). All rights reserved.
