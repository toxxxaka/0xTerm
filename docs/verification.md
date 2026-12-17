# Verification status

This document records what was actually executed for 0xTerm v1.0.1 and what
remains unverified. Unexecuted workflow definitions are not proof of platform
success. Under the revised release authorization, v1.0.1 may be published as
a stable Windows-focused release after the available automated Windows
compilation, packaging, dependency inspection, runtime/smoke and security
checks pass. **Physical Windows 11 desktop acceptance validation is pending
and will be performed by the user after installation; no physical Windows 11
desktop result is claimed here.**

## v1.0.2 critical Windows startup hotfix

Root cause confirmed: on physical Windows 11, `TerminalApp::new` creates the
initial shell pane via daemon `Request::Spawn`, which calls
`security::Engine::check` -> `record`; `audit.lock` was opened with
`.append(true)` only (`FILE_APPEND_DATA`), and Rust `File::lock()`
(`LockFileEx`) rejected that handle with `ERROR_ACCESS_DENIED` (5). The daemon
returned the raw error string and eframe reported
`app creation error: Access is denied. (os error 5)`. CLI smoke tests missed
it because `--list`/`--stop-daemon` never call `security.check`.

Implemented fix and validation:

| Check | Result | Notes |
| --- | --- | --- |
| Audit lock fix (`crates/core/src/security.rs`) | Implemented | Windows opens `audit.lock` read+write; audit log read+append; lock remains exclusive |
| Local Linux `cargo fmt`, Clippy (Linux and Windows target), workspace tests | Passed | Includes new `audit_record_creates_locked_log_in_user_directory` and `format_io_error` tests |
| Windows unit tests (CI `Test (windows-latest)`) | Passed | Executes the audit-lock regression test on Windows |
| Real GUI startup smoke (`scripts/smoke-windows-gui.ps1`) | Passed in CI | Installed `0xTerm.exe` launched, Win32 window created, process remained alive, interactive shell pane verified through authenticated daemon IPC |
| CI run [`50052758421`](https://github.com/toxxxaka/0xTerm/actions/runs/50052758421) (commit `536df9c`) | Windows package/smoke job passed; Linux package passed; Windows/Ubuntu tests, lint, cross-checks passed | Overall run status shows cancelled only because GitHub reports the unsupported `macos-14-arm64-us-default` runner configuration; macOS job is preserved but non-blocking. CI artifact count 2 confirms Windows and Linux package uploads. |
| OpenGL fallback | Exercised on windows-latest | Runner exposes only OpenGL 1.1 (`egui_glow requires opengl 2.0+`); first attempt logged and retried with wgpu, GUI window created and smoke passed. Main Windows 11 desktop with OpenGL 2.0+ continues to use glow. |
| Startup diagnostics | Verified in CI failure path | `%LOCALAPPDATA%\0xTerm\logs\startup.log` captured stage/operation/error (`graphics.glow: egui_glow: OpenGL: egui_glow requires opengl 2.0+.`) without tokens/credentials/terminal contents; later successful run created GUI |
| Stable English OS error formatting | Implemented/tested | `FormatMessageW` US English + `(os error N)` avoids garbled Russian/CP866/CP1251 PowerShell output |
| Executable naming | Implemented in packaging/installer | `0xTerm.exe` primary + byte-identical legacy `xterm.exe` + `xtermd.exe`; `0xterm` resolves case-insensitively on PATH; Start Menu/Explorer use `0xTerm.exe`; upgrade AppId unchanged |
| Physical Windows 11 desktop validation | **Pending user confirmation** | v1.0.2 is published as a pre-release (not stable/Latest) until the user confirms the installer launches on their physical Windows 11 computer |

## Local verification actually performed (v1.0.1 branch)

Environment: Linux x86_64 host, Kali kernel 7.1.5, Intel Core i7-3630QM,
15 GiB RAM, Rust 1.100.1 pinned by `rust-toolchain.toml`. No local Windows,
Wine, PowerShell, Inno Setup, macOS or ARM64 runtime was available.

| Check | Result | Notes |
| --- | --- | --- |
| `cargo fmt --all -- --check` | Passed | Workspace formatted |
| `cargo clippy --workspace --all-targets --locked -- -D warnings` | Passed | Linux target |
| `cargo clippy --workspace --all-targets --locked --target x86_64-pc-windows-msvc -- -D warnings` | Passed | Cross-target lint; Windows-only `windows-sys` code compiled by rustc, not linked or run |
| `cargo test --workspace --locked -- --test-threads=1` | Passed | 37 `xterm` tests passed (1 ignored Linux/manual perf probe), 3 `xterm-core` tests, 3 `xterm-daemon` unit tests, 2 Linux daemon lifecycle integration tests |
| `cargo check --workspace --all-targets --locked --target x86_64-pc-windows-msvc` | Passed | Compilation only; Windows resource embedding, linking, static CRT import chain, ConPTY, Job Objects, DWM and IPC runtime behavior unverified locally |
| `cargo check --workspace --all-targets --locked --target x86_64-apple-darwin` | Passed | Compilation only |
| `cargo check --workspace --all-targets --locked --target aarch64-apple-darwin` | Passed | Compilation only |
| `cargo check --workspace --all-targets --locked --target aarch64-unknown-linux-gnu` | Passed | Compilation only |
| Baseline v1.0.0 worktree (`ab1c930`) benchmark | Passed | Built and ran release perf probe in isolated worktree; worktree removed afterwards |
| v1.0.1 benchmark (default and `XT_HISTORY=2000`) | Passed | Five/three runs; see [performance.md](performance.md) for measured numbers and hardware |
| `src/session.rs` atomic replacement regression test | Passed | New test verifies replacement and no leftover temp files |
| Daemon idle wake deadline test | Passed | New cross-platform scheduler test |
| Linux v1.0.1 package build | Passed in CI, not run locally this cycle | Debian 11 container CI job built/verified all five formats; local Debian 11 rootfs tooling was not reused and no v1.0.0 artifact is attached to v1.0.1 |
| `scripts/check-version.sh v1.0.1` (local untagged check) | Passed | Verifies `Cargo.toml`, `Cargo.lock`, placeholders and lockfile versions |
| SBOM generation (manual, `/tmp`) | Passed | CycloneDX 1.5 JSON with 356 components/357 dependency nodes for `1.0.1`; release artifact is generated in CI |
| Windows packaging scripts (`package-windows.ps1`, `smoke-windows.ps1`, `verify-windows-artifacts.ps1`) | Not executed locally; **passed in CI** | Require Windows + Inno Setup 6.3+ + PowerShell; ran successfully in the `windows-latest` package job referenced below |
| Windows installer/portable construction and smoke tests | **Not executed** | No Windows host/VM; workflow defines checks but has not run here |
| Physical Windows 11 x64 desktop validation | **Pending user acceptance** | Not available in the Linux build environment; user authorized stable publication with this explicitly disclosed and will run the acceptance checklist personally |
| macOS app/DMG construction/runtime | Not run this cycle | Requires macOS; workflow configured |
| Interactive GUI end-to-end (Windows 11 or Linux desktop) | **Not verified** | No interactive Windows 11 session; no GUI end-to-end claim |

## Physical Windows 11 acceptance validation (pending — user will perform)

The user will perform this acceptance validation on a physical Windows 11
x86_64 machine with no developer tools or dependencies installed, offline
after downloading the artifacts. Results are pending and must be reported
truthfully:

1. Verify SHA-256 of the unsigned setup/portable artifacts; inspect SmartScreen
   behavior and document it truthfully.
2. Install silently and via the wizard; check Start Menu/Search, optional
   desktop shortcut, opt-in PATH and Explorer context menu, config paths, and
   that no default-terminal registry hack or unconsented PATH change occurs.
3. Launch PowerShell 7 (if installed), Windows PowerShell, CMD, WSL, Git Bash
   and user shells; verify shell integration, Unicode/IME input, clipboard
   copy/paste confirmation and OSC 52 refusal, resize, tabs/splits/panes,
   detach/reattach, daemon restart, persistence, upgrade preserving settings,
   and uninstall cleanup.
4. Exercise GPU rendering, fallback/device-loss behavior if possible, Remote
   Desktop, high-DPI/multi-monitor and a VM if available.
5. Record exact Windows build, hardware, installer size/SHA-256, screenshots or
   logs and results here before publishing.

The user explicitly authorized v1.0.1 stable publication with physical
Windows 11 desktop validation performed personally after download. Automated
Windows checks passed on `windows-latest` (Windows Server) and are disclosed
as such; physical Windows 11 results remain pending. No stale v1.0.0 binaries
are attached.

## Package verification levels

- **Compilation**: `cargo check` / `cargo build` succeeds; no runtime claim.
- **Tests**: unit/integration logic passes on the runner; Windows/macOS CI
  runners are CI coverage, not the clean Windows 11 gate.
- **Package construction**: archive structure, metadata and checksums
  validated by scripts/CI when executed.
- **Installation/runtime**: installer lifecycle and GUI must be executed on a
  real Windows machine; compilation alone is not proof.
- **Full verification**: interactive GUI, shells, clipboard, IME/DPI, GPU/RDP
  and persistence exercised on a clean desktop, recorded per release.

## GitHub Actions results actually observed

The `release/v1.0.1` branch was pushed and CI ran on GitHub for commit
`08340c1` (run
[`50035889092`](https://github.com/toxxxaka/0xTerm/actions/runs/50035889092),
created 2026-12-17). Per-job check-run results recorded via the GitHub API:

| Job | Result | Notes |
| --- | --- | --- |
| Version consistency | Passed | `scripts/check-version.sh` |
| Format and Clippy | Passed | Ubuntu, `-D warnings` |
| Test (ubuntu-22.04) | Passed | Workspace tests |
| Test (windows-latest) | Passed | Workspace tests on Windows Server runner; not clean Windows 11 |
| Test (macos-14) | **Cancelled** | macOS runtime tests did not run/pass; macOS remains unverified |
| Check x86_64-pc-windows-msvc | Passed | Cross-target compile |
| Check x86_64-apple-darwin / aarch64-apple-darwin | Passed | Cross-target compile only |
| Check aarch64-unknown-linux-gnu | Passed | Cross-target compile only |
| Linux packages (Debian 11 / glibc 2.31) | Passed | Built `.deb`, `.rpm`, Arch, AppImage, tar; extracted/checked CLI; generated SBOM/checksums; uploaded artifacts |
| Windows x64 installer and portable package | **Passed** | Release build with static CRT, `package-windows.ps1`, PE/import/version/ZIP verifier, SBOM/checksums, and `smoke-windows.ps1` (portable ZIP/`--version`, silent per-user install, Start Menu shortcut, no unconsented PATH change, daemon loopback-token IPC, upgrade preserving config, uninstall preserving config, opt-in PATH + Explorer context-menu add/remove) passed on `windows-latest` |

The overall workflow conclusion is **cancelled** because the macOS test matrix
job was cancelled; no macOS runtime pass is claimed. Earlier run
`50034865885` on commit `c710612` exposed a verifier bug: Inno Setup's
installer stub is a PE32 executable, so the verifier now accepts the PE32
installer stub while still requiring x86_64 PE32+ for `xterm.exe` and
`xtermd.exe`; the rerun above passed. A later docs-only commit triggers its own
CI run, not evaluated here.

**Hosted `windows-latest` is Windows Server, not a physical Windows 11
desktop.** The successful Windows CI job validates packaging/smoke mechanics.
Physical Windows 11 desktop validation remains pending and is explicitly
disclosed in the release notes; the user authorized publication with that
pending user acceptance test.

## Published v1.0.1 release workflow results

The `v1.0.1` tag (commit `989c6fa596aaaac5faa7ab7c972aca97531ddd91`)
triggered the Release workflow run
[`50045180052`](https://github.com/toxxxaka/0xTerm/actions/runs/50045180052):

| Job | Result | Notes |
| --- | --- | --- |
| Validate tag and version | Passed | `v1.0.1` matches workspace version |
| Windows x86_64 | Passed | Static-CRT release build, Inno Setup 6 installer + portable ZIP, PE/import/version/ZIP verification, installer/portable/daemon/IPC/upgrade/uninstall/PATH/context-menu smoke tests on `windows-latest` |
| Publish stable release (Windows x64) | Passed | Generated benchmark report, SBOM, SHA256SUMS, attestation, published stable release, verified published installer download hash |
| Linux amd64 / arm64 | Passed | Debian 11 containers; Linux artifacts uploaded to workflow, not attached to this Windows-focused release |
| macOS universal | Cancelled | Preserved but non-blocking; no macOS runtime pass is claimed and no macOS artifact is attached |

Published release: <https://github.com/toxxxaka/0xTerm/releases/tag/v1.0.1>
(`draft: false`, `prerelease: false`, Latest badge). Public download and SHA-256
verification performed from the published assets:

- `0xTerm-v1.0.1-windows-x64-setup.exe` — 5,794,114 bytes, SHA-256
  `3368151c6b2e17f6829ce493c90627b2cc29759c3c2b4d0385d9d79b119e6cf1`
- `0xTerm-v1.0.1-windows-x64-portable.zip` — 6,564,508 bytes, SHA-256
  `4c9ce4e71ba41f9b320a0c057bdeed70f0b35fe31d456283437016e14e879bc1`
- `0xTerm-v1.0.1-sbom.cdx.json` — 152,012 bytes
- `0xTerm-v1.0.1-benchmark-report.md` — 6,282 bytes
- `SHA256SUMS.txt` — 401 bytes; `sha256sum -c SHA256SUMS.txt` passed for all
  downloaded files.

**Physical Windows 11 x64 desktop acceptance validation remains pending and
will be performed by the user on their own Windows 11 computer.**


## Published v1.0.2 release results

Tag `v1.0.2` (release commit `e0d5053ba173560cddb894766b10e0939806c434`)
triggered the Release workflow run
[`50054505187`](https://github.com/toxxxaka/0xTerm/actions/runs/50054505187):

| Job | Result | Notes |
| --- | --- | --- |
| Validate tag and version | Passed | `v1.0.2` matches workspace version |
| Windows x86_64 | Passed | Static-CRT release build; Inno Setup/portable build; PE/import/version/ZIP checks; installer/portable/daemon/IPC/upgrade/uninstall/PATH/context-menu and real GUI startup smoke (OpenGL 1.1 runner exercised wgpu fallback) |
| Linux amd64 / arm64 | Passed | Debian 11 containers; uploaded to workflow only, not attached to Windows-focused release |
| macOS universal | Cancelled | Runner configuration `macos-14-arm64-us-default` unsupported; preserved non-blocking; unverified |
| Publish stable release (Windows x64) job | Release/assets created; job exited 1 after creation | The release was created with prerelease/not-Latest metadata and all assets; the subsequent v1.0.1 warning step used an invalid PATCH endpoint (`releases/tags/...`), fixed in commit `80e14a8` / workflow maintenance |

Follow-up maintenance workflow run
[`50056639960`](https://github.com/toxxxaka/0xTerm/actions/runs/50056639960)
passed: it patched the v1.0.1 release notes with the prominent known-issue
warning using the release ID endpoint, verified v1.0.2 metadata
(`draft: false`, `prerelease: true`, `make_latest: false`), and downloaded the
published installer plus `SHA256SUMS.txt` and verified the checksum. Local
download of the published asset /tmp was also verified against `SHA256SUMS.txt`.

Published release (pre-release, not Latest until physical Windows 11
validation): <https://github.com/toxxxaka/0xTerm/releases/tag/v1.0.2>

- `0xTerm-v1.0.2-windows-x64-setup.exe` — 7,591,267 bytes, SHA-256
  `9b31b0ae145aa3ebe3b27fe8d5b654ef71393908992cb7eb2f7fd1d2a22c9d1e`
- `0xTerm-v1.0.2-windows-x64-portable.zip` — 17,613,225 bytes, SHA-256
  `3ce20c7b7d3a5691b9ed960a3a120d8f12566ec38170f344a19c47ca9a1ac424`
- `0xTerm-v1.0.2-sbom.cdx.json` — 157 KB reported by GitHub, SHA-256
  `03598e8b27a78096d087c5a269a4852b04e51ba18f360b92ae9f76d4af0bd6a0`
- `0xTerm-v1.0.2-benchmark-report.md` — SHA-256
  `66bc58016531d142ebdf23d212c49305d6647596f7d5671527b1639601d6180a`
- `SHA256SUMS.txt` — 401 bytes, SHA-256
  `714e5e45b56f4753c06f675af8f122b193cac366664ac315699e39c78f8d322c`

The v1.0.1 release notes now begin with a prominent known-issue warning
linking the fix to v1.0.2. **Physical Windows 11 desktop validation remains
pending user confirmation; v1.0.2 is deliberately a pre-release, not Latest.**


## v1.0.3 advanced SSH workspace release results

- Local: `cargo fmt`, Clippy (Linux + Windows targets, `-D warnings`), 54 workspace tests/checks passed locally including snippets/variables/import parsing, SSH OpenSSH config import/auth args, SSH key public-key validation, tunnel validation/port conflicts, shortcut full-chord capture/modifier filtering/default uniqueness, vault roundtrip, logging/OS error formatting, audit lock, daemon lifecycle.
- CI run [`50067635312`](https://github.com/toxxxaka/0xTerm/actions/runs/50067635312) on commit `9ca8383`: Linux package build/extract/CLI passed; Windows x64 package job passed (release build, PE/import/dependency checks, installer/portable, checksums/SBOM, smoke lifecycle/upgrade/uninstall/IPC and real installed GUI startup + interactive shell pane via wgpu fallback); Linux/Windows tests, lint and cross-checks passed. Overall run shows cancelled only because the GitHub `macos-14-arm64-us-default` runner is unsupported (macOS preserved, non-blocking, unverified).
- Release workflow run [`50069660949`](https://github.com/toxxxaka/0xTerm/actions/runs/50069660949) on tag `v1.0.3` (commit `c6eb86877ab5daf6c1d66d2feccf899ddc83417d`): validate, Windows x86_64, Linux amd64/arm64 and publish passed; macOS cancelled (unsupported runner config, non-blocking). Overall status cancelled only for that macOS job.
- Published pre-release: <https://github.com/toxxxaka/0xTerm/releases/tag/v1.0.3> — title `0xTerm v1.0.3 — Advanced SSH Workspace & Native Performance Update`, `draft: false`, `prerelease: true`, not marked Latest.
- Published assets verified by publish job and local download:
  - `0xTerm-v1.0.3-windows-x64-setup.exe` — 7,766,296 bytes, SHA-256 `67d4b47c982339bb89f597891d3d511f41c8a712e8f77653fc4df51b50606f09` (downloaded and hash matched `SHA256SUMS.txt`)
  - `0xTerm-v1.0.3-windows-x64-portable.zip` — 18,203,873 bytes, SHA-256 `117857617c8086f1dcfa075e2404164f605f57487619eba58d946ffef4d58110`
  - `0xTerm-v1.0.3-sbom.cdx.json` — SHA-256 `b634be4f117e0627d195b1cbaa516ce301f788ecba4bf9a0e99e3f630bd74a61`
  - `0xTerm-v1.0.3-benchmark-report.md` — SHA-256 `66bc58016531d142ebdf23d212c49305d6647596f7d5671527b1639601d6180a`
  - `SHA256SUMS.txt` — 401 bytes, SHA-256 `ba00f4d77bb37b23da929c4183c2409a01a03fe021ab15a268e815045b2c84fb`
- Local logs: `%LOCALAPPDATA%\0xTerm\logs\startup.log` and `application.log`; optional activity in `activity.jsonl` (off by default); diagnostic reports in same directory.
- **Physical Windows 11 desktop acceptance validation remains pending user confirmation; v1.0.3 is therefore a pre-release, not stable/Latest.** No Windows performance numbers are claimed.
