# Verification status

This document records what was actually executed for 0xTerm v1.0.1 and what
remains unverified. Unexecuted workflow definitions are not proof of platform
success. **The mandatory clean Windows 11 validation gate is not satisfied in
this cycle; therefore v1.0.1 must not be published as a stable GitHub
release.**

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
| Linux v1.0.1 package rebuild (`deb/rpm/arch/AppImage/tar`) | Not run this cycle | Debian 11 rootfs tooling from the v1.0.0 session was not reused; no v1.0.0 artifact is attached to v1.0.1 |
| `scripts/check-version.sh v1.0.1` (local untagged check) | Passed | Verifies `Cargo.toml`, `Cargo.lock`, placeholders and lockfile versions |
| SBOM generation (manual, `/tmp`) | Passed | CycloneDX 1.5 JSON with 356 components/357 dependency nodes for `1.0.1`; release artifact is generated in CI |
| Windows packaging scripts (`package-windows.ps1`, `smoke-windows.ps1`, `verify-windows-artifacts.ps1`) | Not executed locally | Require Windows + Inno Setup 6.3+ + PowerShell; reviewed statically only in this Linux session |
| Windows installer/portable construction and smoke tests | **Not executed** | No Windows host/VM; workflow defines checks but has not run here |
| Clean Windows 11 x64 validation | **Not performed** | Mandatory release gate; exact blocker: no genuine clean Windows 11 VM, Windows Sandbox or physical host is available in this Linux environment |
| macOS app/DMG construction/runtime | Not run this cycle | Requires macOS; workflow configured |
| Interactive GUI end-to-end (Windows 11 or Linux desktop) | **Not verified** | No interactive Windows 11 session; no GUI end-to-end claim |

## Mandatory clean Windows 11 gate (unmet)

A stable v1.0.1 release requires validation on a clean Windows 11 x86_64
machine with no developer tools or dependencies installed, offline after
downloading the artifacts:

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

Until this completes, the repository preserves the v1.0.1 work on branch
`release/v1.0.1` and does **not** create/publish a stable release or attach
stale binaries.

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

## CI workflow status

Workflows are updated to add a Windows package job in `.github/workflows/ci.yml`
(build, dependency inspection, artifact validation, checksums, SBOM, smoke)
and to use `scripts/smoke-windows.ps1` in `.github/workflows/release.yml`.
They have **not executed on GitHub** for this branch at the time of writing;
no CI run URL or pass claim is recorded. GitHub-hosted `windows-latest` is
Windows Server, not Windows 11, and does not satisfy the clean Windows 11
gate.
