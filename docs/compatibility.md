# Compatibility matrix

## Supported platforms

| Platform | Minimum supported version | Architectures | Distribution formats | Verification configured in CI |
| --- | --- | --- | --- | --- |
| Linux | glibc 2.31+: Debian 11, Ubuntu 20.04, Kali 2021.1+, Linux Mint 20+, Fedora 33+, RHEL/Rocky/Alma 9+, openSUSE Leap 15.4+/Tumbleweed, Arch/Manjaro rolling | x86_64 (`amd64`), ARM64 (`arm64`) | `.deb`, `.rpm`, Arch `.pkg.tar.zst`, `.AppImage`, portable `.tar.gz` | Debian 11 container (configured): validate desktop entry, build all five formats, extract packages, verify checksums/metadata, run bundled CLI. Locally, all five amd64 formats were built and verified in a Debian 11 rootfs; ARM64 and GitHub Actions are not yet executed |
| Windows | Windows 10 22H2 (build 19045) and Windows 11 | x86_64 | Inno Setup `.exe`, portable `.zip` | `windows-latest`: build, portable ZIP check, silent per-user install, installed CLI check, daemon IPC smoke, upgrade/config preservation, PATH opt-in/uninstall, Start Menu shortcut |
| macOS | macOS 11 Big Sur | Universal (arm64 + x86_64) | `.dmg` app bundle | `macos-14`: universal binaries, DMG mount, CLI checks, daemon IPC smoke, ad-hoc signature verification |

The CI checks in the last column are defined in `.github/workflows/` and are
not a claim that they have already run in this checkout; actual results are
tracked in [verification.md](verification.md). Debian 11 and Ubuntu 20.04 are
end-of-life upstream; they are listed because the prebuilt binaries target
glibc 2.31, not because they receive security updates.

Linux packages are built inside Debian 11 (bullseye) containers so the produced
binaries target glibc 2.31 or newer for both x86_64 and ARM64. RHEL/Rocky/Alma
8 (glibc 2.28) is **not** supported by the prebuilt packages; build from source
there if needed.

## Runtime requirements by feature

| Feature | Requirement |
| --- | --- |
| Graphical client | OpenGL-capable desktop session (X11 or Wayland on Linux; native windowing on Windows/macOS). Linux packages do not bundle a GPU driver or compositor. |
| Default shell | Linux/macOS: `$SHELL` (fallback `/bin/sh`). Windows: `pwsh.exe` if on `PATH`, else Windows PowerShell (`powershell.exe`), else `cmd.exe`. |
| Background tasks / scheduler | Linux/macOS: `/bin/sh -c`. Windows: PowerShell (`pwsh.exe` or `powershell.exe`) invoked with `-NoLogo -NoProfile -Command`. |
| Shell profiles | The selected shell must be installed and available on `PATH` (`bash`, `zsh`, `fish`, `sh`, `pwsh`, `powershell`). Bash command-block integration requires Bash 4.4+ (`PS0`, `EPOCHREALTIME`); macOS system `/bin/bash` 3.2 does not provide command blocks (use Zsh integration or install a newer Bash). |
| SSH profiles and tunnels | OpenSSH client (`ssh`) on `PATH`. `ssh -F none` is used, so `~/.ssh/config` aliases are intentionally ignored. Passwords/keys are never stored by 0xTerm. |
| Container profiles | Podman or Docker with a pre-existing local Linux image containing `/bin/sh`, `sleep`, `cat` and `readlink`. No image is pulled automatically; container profiles are currently not supported on Windows hosts. |
| Desktop notifications | Linux: `notify-send` plus a running notification service. macOS: `osascript`. Windows: not implemented; task completion is reported in the in-app notification list. |
| Current working directory tracking | Linux: `/proc/<pid>/cwd` for local panes. Other platforms and exited shells: startup directory is restored instead. |
| AppImage | FUSE 2 (`libfuse2`/`fuse2`) or the `--appimage-extract-and-run` fallback. |

## Known limitations

- **Signing**: Windows executables are not Authenticode signed. The macOS app
  is ad-hoc signed only and not notarized. See [signing.md](signing.md).
- **No automatic updater**: 0xTerm does not download or install updates.
  Updates are installed manually from a reviewed release.
- **Classic X11 `xterm` package**: 0xTerm installs `/usr/bin/xterm` and
  therefore conflicts with the classic `xterm` package on Linux; deb, RPM and
  Arch metadata declare this conflict. They cannot be installed side by side.
- **Windows ARM64** packages are not currently shipped. Windows x86_64
  binaries are provided only. The installer targets x64 Windows 10/11.
- **Linux desktop support**: X11 and Wayland are compiled in; the actual
  session behavior depends on the compositor and graphics driver. Headless
  servers without X11/Wayland can use `xtermd` only via the CLI/IPC tools, not
  the GUI client.
- **Arm64 Linux**: release CI is configured to build on GitHub's hosted
  `ubuntu-24.04-arm` runner inside a Debian 11 container. If a repository
  plan does not provide ARM64 hosted runners, that matrix entry must be
  replaced or run on a self-hosted ARM64 runner.
- **Windows live upgrade**: Windows locks running executables. Close 0xTerm
  sessions or run `xterm --stop-daemon` before upgrading so the installer can
  replace `xterm.exe`/`xtermd.exe`. User configuration in `%APPDATA%\0xTerm`
  is preserved.
- **Windows user PATH updates**: the optional PATH task writes the user PATH
  registry value. Already-open terminals may need to be restarted before
  `xterm` is found on `PATH`.
- **Notifications and tray**: no system tray icon is implemented. Closing the
  window detaches the UI; the daemon continues running.
- **Clipboard security**: OSC 52 clipboard reads/writes are always ignored.
  Pasting is sanitized and may require confirmation.
- **Shell integration**: Bash/Zsh/Fish/PowerShell integration is only injected
  into newly started interactive shells without explicit arguments. User
  startup files are not modified. Some prompt-customizing configurations can
  override integration hooks.
- **Container isolation**: container profiles are the only isolation boundary;
  all other panes run with the current user's privileges.
- **Session restoration**: snapshots restore layout, profiles and working
  directories, but not arbitrary processes or in-memory state. Schedules and
  background tasks live in daemon memory and do not survive daemon stop.
- **Prebuilt glibc baseline**: Linux binaries require glibc 2.31+. Older
  distributions must build from source against their own libc.
- **CI not yet exercised in this checkout**: the workflows are committed and
  ready to run on GitHub, but this local validation session did not execute
  GitHub-hosted Windows/macOS jobs. See [verification.md](verification.md).
