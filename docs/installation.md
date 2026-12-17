# Installation

0xTerm is distributed through GitHub Releases. Each release includes a
`SHA256SUMS.txt` file and a CycloneDX SBOM. Verify downloads before installing:

```sh
sha256sum -c SHA256SUMS.txt
```

Artifact names use the scheme `0xTerm-vVERSION-<platform>-<arch>.<ext>`.

## Linux

### Debian / Ubuntu / Kali / Linux Mint

```sh
sudo apt install ./0xTerm-v1.0.0-linux-amd64.deb
```

ARM64 systems use the `arm64` package. The package installs:

- `/usr/bin/xterm` — graphical client
- `/usr/bin/xtermd` — headless PTY daemon
- `/usr/share/applications/0xterm.desktop`
- `/usr/share/icons/hicolor/*/apps/0xterm.png`
- `/usr/share/metainfo/tech.0x870x4k3r.xterm.metainfo.xml`
- `/usr/share/doc/0xterm/` (license, copyright, README)

Runtime dependencies are declared for glibc and libgcc; desktop integration
packages (`libgl1`, `libegl1`, `xdg-utils`, `openssh-client`) are recommended
rather than forced so minimal systems can still install the terminal. The
packages install `/usr/bin/xterm` and declare a conflict with the classic X11
`xterm` package; remove the classic package first if it is installed (the
same conflict is declared in the RPM and Arch packages).

### Fedora / RHEL / Rocky / Alma / openSUSE

```sh
sudo dnf install ./0xTerm-v1.0.0-linux-amd64.rpm
```

or on openSUSE:

```sh
sudo zypper install ./0xTerm-v1.0.0-linux-amd64.rpm
```

The RPM declares the required glibc/libgcc shared-library capabilities
directly and is built for glibc 2.31 or newer (RHEL/Rocky/Alma 9+, Fedora 33+,
openSUSE Leap 15.4+ or Tumbleweed).

### Arch Linux / Manjaro

```sh
sudo pacman -U ./0xTerm-v1.0.0-linux-amd64.pkg.tar.zst
```

The package metadata is named `0xterm` and installs the same files as the
Debian package.

### AppImage

```sh
chmod +x 0xTerm-v1.0.0-linux-amd64.AppImage
./0xTerm-v1.0.0-linux-amd64.AppImage
```

AppImages require FUSE 2 on many distributions (`libfuse2` / `fuse2`). If FUSE
is unavailable, run with the standard AppImage fallback:

```sh
./0xTerm-v1.0.0-linux-amd64.AppImage --appimage-extract-and-run
```

The AppImage is built with the pinned type2 runtime release `20251108` and is
not self-updating; it contains no embedded update information.

### Portable tarball

```sh
tar -xzf 0xTerm-v1.0.0-linux-amd64.tar.gz
./0xTerm-v1.0.0-linux-amd64/bin/xterm
```

The portable tarball includes `bin/xterm`, `bin/xtermd`, the desktop entry,
icons, AppStream metadata, license and README. It does not register a desktop
entry or modify `PATH`.

## Windows 10 22H2 / Windows 11 (x86_64)

Run `0xTerm-v1.0.0-windows-x86_64-setup.exe` and follow the wizard.

- Default installation is per-user and does **not** require administrator
  rights: `%LOCALAPPDATA%\Programs\0xTerm`.
- A Start Menu shortcut is created. A desktop shortcut is optional and
  unchecked by default.
- Adding 0xTerm to the **current user's** `PATH` is an explicit opt-in task,
  unchecked by default. On uninstall, the installer removes the 0xTerm
  application directory from the current user's `PATH`.
- Configuration and session data live in `%APPDATA%\0xTerm` and are preserved
  across upgrades and uninstall.
- Silent install:

  ```powershell
  .\0xTerm-v1.0.0-windows-x86_64-setup.exe /VERYSILENT /SUPPRESSMSGBOXES /NORESTART
  ```

  To also select the optional PATH task:

  ```powershell
  .\0xTerm-v1.0.0-windows-x86_64-setup.exe /VERYSILENT /SUPPRESSMSGBOXES /NORESTART /TASKS=addtopath
  ```

- Silent uninstall:

  ```powershell
  "$env:LOCALAPPDATA\Programs\0xTerm\unins000.exe" /VERYSILENT /SUPPRESSMSGBOXES /NORESTART
  ```

The portable ZIP (`0xTerm-v1.0.0-windows-x86_64-portable.zip`) unpacks to a
`0xTerm-v1.0.0-windows-x86_64-portable` folder containing `xterm.exe`,
`xtermd.exe`, `LICENSE` and `README.md`. Unpack it anywhere and run
`xterm.exe`; configuration still uses `%APPDATA%\0xTerm`.

Before upgrading while a daemon is running, close interactive sessions or
stop the daemon with `xterm --stop-daemon`; Windows locks running executables.

## macOS 11+

Open `0xTerm-v1.0.0-macos-universal.dmg` and drag `0xTerm.app` to
`Applications`.

The bundle is universal (arm64 + x86_64) and ad-hoc signed only. It is **not**
Developer ID signed or notarized. On a stock Mac, Gatekeeper will refuse to
open it unless it is signed and notarized with an Apple Developer ID (see
[signing.md](signing.md)). No quarantine-removal or Gatekeeper-bypass
instructions are provided.

The application bundle installs `xterm` and `xtermd` in
`0xTerm.app/Contents/MacOS/`, with configuration in
`~/Library/Application Support/0xTerm`.

## First run and configuration

Run `xterm` from a terminal or desktop menu. If a daemon is already running
for the same user/configuration, the client reattaches to the live session;
otherwise it starts one automatically. Closing the window detaches the UI
without stopping tasks or shells. Use `xterm --stop-daemon` to stop
everything.

Configuration paths:

| Platform | Configuration | Runtime IPC |
| --- | --- | --- |
| Linux | `$XDG_CONFIG_HOME/xterm-rs` or `~/.config/xterm-rs` | `$XDG_RUNTIME_DIR/xterm-rs-<uid>` or `/tmp/xterm-rs-<uid>` |
| macOS | `~/Library/Application Support/0xTerm` | `/tmp/xterm-rs-<uid>` |
| Windows | `%APPDATA%\0xTerm` | `%LOCALAPPDATA%\0xTerm\runtime` |

Keep the same `XDG_CONFIG_HOME` and `XDG_RUNTIME_DIR` when reattaching on
Linux. The Windows transport is loopback-only and requires a random 256-bit
token stored in the per-user runtime directory.

## Verifying a release

1. Check that the tag matches `Cargo.toml` (`v1.0.0` ↔ `1.0.0`) using
   `scripts/check-version.sh v1.0.0`.
2. Verify downloaded files with `SHA256SUMS.txt`.
3. Review the attached CycloneDX SBOM (`0xTerm-v1.0.0-sbom.cdx.json`).
4. Optionally verify GitHub build provenance:

   ```sh
   gh attestation verify 0xTerm-v1.0.0-linux-amd64.deb --repo toxxxaka/0xTerm
   ```

See [verification.md](verification.md) for the current verification status and
known gaps.
