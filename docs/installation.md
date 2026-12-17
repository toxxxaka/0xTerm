# Installation

0xTerm **v1.0.4** is distributed through GitHub Releases. Each release includes
`SHA256SUMS.txt` and a CycloneDX SBOM. Verify downloads before installing.
The Windows artifacts for this release are:

| Artifact | Purpose |
| --- | --- |
| `0xTerm-v1.0.4-windows-x64-setup.exe` | Self-contained offline Windows 11/10 x64 installer |
| `0xTerm-v1.0.4-windows-x64-portable.zip` | Portable Windows x64 folder (no installation) |

> **Release status:** v1.0.4 is a downloadable pre-release hotfix (not marked
> stable/Latest) until physical Windows 11 validation is confirmed. **Do not
> use v1.0.1 on Windows:** it fails to launch with `app creation error: Access
> is denied. (os error 5)`. v1.0.4 fixes the audit-lock root cause and upgrades
> v1.0.1 in place while preserving `%APPDATA%\0xTerm` settings. Physical
> Windows 11 acceptance validation is pending user testing; see
> [verification.md](verification.md).

Verify downloads (PowerShell):

```powershell
Get-FileHash -Algorithm SHA256 .\0xTerm-v1.0.4-windows-x64-setup.exe
Get-Content .\SHA256SUMS.txt
```

On Linux/macOS:

```sh
sha256sum -c SHA256SUMS.txt
```

Artifact names use `0xTerm-vVERSION-<platform>-<arch>.<ext>`. For the Windows
release the architecture label is `x64` (the build target is MSVC
`x86_64`).

## Windows 11 / Windows 10 22H2 (x64) — recommended

**End-user installation (no developer tools required):**

1. Download `0xTerm-v1.0.4-windows-x64-setup.exe` and `SHA256SUMS.txt`.
2. Compare the SHA-256 hash with `SHA256SUMS.txt`.
3. Run the installer and follow the wizard. The default installation is
   per-user and does **not** require administrator rights:
   `%LOCALAPPDATA%\Programs\0xTerm`.
4. Launch **0xTerm** from the Start Menu, Windows Search, the optional
   desktop shortcut, or `xterm.exe`.

The installer is **self-contained and offline-capable**: it embeds the
release `xterm.exe` and `xtermd.exe`, which are linked with the static MSVC C
runtime. It does not require Rust, Cargo, Git, Visual Studio, the Windows SDK,
CMake, Python, Node.js, .NET, WebView2, the VC++ Redistributable or any network
download during setup. The Inno Setup installer includes the uninstaller and
license text.

Installer options:

- **Start Menu** shortcut (also indexed by Windows Search and taskbar search)
  is created for the current user.
- **Desktop shortcut** is optional and unchecked by default.
- **Add 0xTerm to the current user's PATH** is an explicit opt-in task,
  unchecked by default. Uninstall removes the application directory it added.
- **Open in 0xTerm** Explorer folder context menu entry is an explicit opt-in
  task, unchecked by default. It writes only per-user `HKCU\Software\Classes`
  keys and is removed on uninstall.
- 0xTerm does **not** register itself as the default terminal, does not modify
  `HKCU`/`HKLM` terminal defaults, does not install shells, and does not
  auto-elevate. Elevated shells must be started explicitly by the user (for
  example from an elevated shell/profile), never silently.
- Windows taskbar/Start identity is grouped with the process AppUserModelID
  `toxxxaka.0xTerm`; the main window uses the DWM dark title bar and Windows 11
  rounded corners.

Silent install:

```powershell
.\0xTerm-v1.0.4-windows-x64-setup.exe /VERYSILENT /SUPPRESSMSGBOXES /NORESTART
```

Select optional integrations explicitly:

```powershell
.\0xTerm-v1.0.4-windows-x64-setup.exe /VERYSILENT /SUPPRESSMSGBOXES /NORESTART /TASKS=addtopath,explorercontext
```

Silent uninstall:

```powershell
"$env:LOCALAPPDATA\Programs\0xTerm\unins000.exe" /VERYSILENT /SUPPRESSMSGBOXES /NORESTART
```

Configuration and session data live in `%APPDATA%\0xTerm`; runtime IPC
state lives in `%LOCALAPPDATA%\0xTerm\runtime`. Both are preserved across
upgrades and uninstall. The portable ZIP
(`0xTerm-v1.0.4-windows-x64-portable.zip`) unpacks to
`0xTerm-v1.0.4-windows-x64-portable/` containing `0xTerm.exe`, `xterm.exe`,
`xtermd.exe`, `LICENSE` and `README.md`; unpack anywhere and run `0xTerm.exe`.
The legacy `xterm.exe` alias is byte-identical; `0xterm` CLI resolves to
`0xTerm.exe` case-insensitively when the install directory is on PATH.
Portable use does not register shortcuts or modify PATH.

Before upgrading while a daemon is running, close interactive sessions or run
`xterm --stop-daemon`; Windows locks running executables.

**Unsigned artifacts / SmartScreen:** Windows binaries and the installer are
**not Authenticode signed**. SmartScreen may warn about an unknown publisher.
No bypass or fake certificate is included; see [signing.md](signing.md).
Verify the SHA-256 checksum before running. Signing is optional and would be
performed before final checksum generation when a real certificate is
available.

## Linux

Linux packages are built and verified by CI in Debian 11 containers for
platform regression coverage, but Linux and macOS artifacts are not attached
to the Windows-focused v1.0.4 hotfix release. No stale v1.0.0 or broken v1.0.1
Windows artifacts are attached to v1.0.4.

### Debian / Ubuntu / Kali / Linux Mint

```sh
sudo apt install ./0xTerm-v1.0.4-linux-amd64.deb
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
sudo dnf install ./0xTerm-v1.0.4-linux-amd64.rpm
```

or on openSUSE:

```sh
sudo zypper install ./0xTerm-v1.0.4-linux-amd64.rpm
```

The RPM declares the required glibc/libgcc shared-library capabilities
directly and is built for glibc 2.31 or newer (RHEL/Rocky/Alma 9+, Fedora 33+,
openSUSE Leap 15.4+ or Tumbleweed).

### Arch Linux / Manjaro

```sh
sudo pacman -U ./0xTerm-v1.0.4-linux-amd64.pkg.tar.zst
```

### AppImage

```sh
chmod +x 0xTerm-v1.0.4-linux-amd64.AppImage
./0xTerm-v1.0.4-linux-amd64.AppImage
```

If FUSE 2 is unavailable:

```sh
./0xTerm-v1.0.4-linux-amd64.AppImage --appimage-extract-and-run
```

### Portable tarball

```sh
tar -xzf 0xTerm-v1.0.4-linux-amd64.tar.gz
./0xTerm-v1.0.4-linux-amd64/bin/xterm
```

## macOS 11+

The universal DMG (arm64 + x86_64) is ad-hoc signed only and **not**
Developer ID signed or notarized; Gatekeeper blocks it on stock macOS. No
Gatekeeper-bypass instructions are provided. See [signing.md](signing.md).

## First run and configuration

Run `xterm` from a terminal or desktop menu. If a daemon is already running
for the same user/configuration, the client reattaches to the live session;
otherwise it starts one automatically. Closing the window detaches the UI
without stopping tasks or shells. Use `xterm --stop-daemon` to stop
everything. Use `xterm --cwd PATH` to start a new pane in a directory (used by
the optional Explorer context menu) or `xterm --project PATH` to open a
project manifest.

Configuration paths:

| Platform | Configuration | Runtime IPC |
| --- | --- | --- |
| Windows | `%APPDATA%\0xTerm` | `%LOCALAPPDATA%\0xTerm\runtime` |
| Linux | `$XDG_CONFIG_HOME/xterm-rs` or `~/.config/xterm-rs` | `$XDG_RUNTIME_DIR/xterm-rs-<uid>` or `/tmp/xterm-rs-<uid>` |
| macOS | `~/Library/Application Support/0xTerm` | `/tmp/xterm-rs-<uid>` |

The Windows transport is loopback-only (`127.0.0.1`) and requires a random
256-bit token stored in the per-user runtime directory. Configuration writes
use atomic temp-file replacement so a crash cannot leave half-written
settings.

## Verifying a release

1. Check that the tag matches `Cargo.toml` (`v1.0.4` ↔ `1.0.4`) with
   `scripts/check-version.sh v1.0.4`.
2. Verify downloaded files with `SHA256SUMS.txt`.
3. Review the attached CycloneDX SBOM (`0xTerm-v1.0.4-sbom.cdx.json`) and
   benchmark report (`0xTerm-v1.0.4-benchmark-report.md`, also
   [performance.md](performance.md)).
4. Optionally verify GitHub build provenance for Linux artifacts:

   ```sh
   gh attestation verify 0xTerm-v1.0.4-linux-amd64.deb --repo toxxxaka/0xTerm
   ```

See [verification.md](verification.md) for actual executed checks and release
blockers, and [performance.md](performance.md) for the benchmark report.
