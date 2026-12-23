# Windows updater repair and real-installer validation

## Observed failure (production v1.0.10 updater path)

Owner report: v1.0.9 discovered and downloaded the signed v1.0.10 update,
the GUI closed after consent, then nothing reopened and installation success
was never confirmed.

## Root causes found in the code

1. **Helper executed from inside the installation directory being replaced.**
   `updates::spawn_helper` launched `xterm-update-helper.exe` directly
   from `<install_dir>`. Inno Setup replaces every file in `<install_dir>`,
   including `xterm-update-helper.exe` itself, while that helper process was
   running. Windows locks the image file; Inno Setup's Restart Manager /
   `CloseApplications` handling can terminate the helper (or file replacement
   fails). Either way the process that verifies the result and restarts 0xTerm
   disappears. This is the primary cause of "GUI closed and never reopened".
2. **No job breakaway / spawn fallback.** On Windows the helper was spawned
   with `DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP` only. If the GUI is
   inside a Job Object (installer/terminal/CI/launcher), closing the GUI can
   terminate the helper with it.
3. **Failure path never reopened the old application.** On error the helper
   wrote `rolled_back` and exited 0; `restart_app` was only called on success.
   The GUI stayed closed and the user saw nothing.
4. **No durable progress logging.** The helper only wrote a final
   `last-result.json` / `.helper.log`. If killed mid-install, no phase, exit
   code or reason survived. `show_log` did not exist and the next GUI start
   only surfaced `applied` results in its status line, not failure detail.
5. **Interrupted helpers were invisible.** A `running`/absent result after a
   crash/kill was not shown; stale locks blocked retries for up to 30 minutes.
6. **The updater UI discarded the result file** in `ensure_init`, so the exact
   failure reason was never shown with recovery actions.

## Implemented fixes

- **Stage the helper outside the install directory.** `updates::spawn_helper`
  copies the helper to `%APPDATA%\xterm-rs\updates\helper\<pid>-<nonce>\` and
  launches that copy, with `CREATE_BREAKAWAY_FROM_JOB` retried without it on
  access-denied, plus `DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP`, null stdio
  and an explicit working directory. Old helper copies are cleaned after 24 h.
- **Same fix for install-on-exit** (`finish_pending_update` uses the same
  `spawn_helper`).
- **Durable phase log** at `updates/updater.log` plus `last-result.json`
  updated with `status: "running"` and the current phase before each blocking
  step. Phases: `helper_start`, `verify_manifest`, `lock`, `verify_installer`,
  `wait_gui_exit`, `stage_installer`, `backup`, `installer_launch`,
  `installer_exit`, `verify_version`, `rolled_back`, `rollback`, `restart`,
  `recover_restart`. No secrets, manifest payloads or signatures are logged.
- **Installer verification unchanged**: Ed25519 production key still required
  in release builds; signed manifest fields, size, SHA-256, filename, platform,
  archive type, non-downgrade and staged copy are re-verified fail-closed.
- **Installer working directory / args**: installer copy runs from the
  private exec dir; paths are passed as single arguments (spaces/Unicode safe
  through Windows wide argv), log path under the config root.
- **Post-install verification** runs `<install_dir>\0xTerm.exe --version`
  against the signed target version; rollback restores previous binaries on
  failure and **reopens the previous application** when restart was requested.
- **Success restart is checked** and logged; failure is reported in the result
  detail instead of silently disappearing.
- **Stale locks** are ignored/removed when the helper PID recorded in the lock
  is no longer alive; a fresh lock still refuses concurrent updates.
- **UI recovery**: the Updates workspace shows a persistent failure panel with
  version, status, reason, a toggle for the last 40 `updater.log` lines and a
  copy-log-path action. A `running` result left by a killed helper becomes
  `interrupted` with a clear retry instruction.
- **Linux fixture updated** for the new non-zero failure exit codes and passes
  (`scripts/test-updater-linux.sh` → `updater-linux-ok`).

## What was verified locally

- Linux helper fixture: unsigned/tampered/wrong-version plans rejected,
  signed plan applied, downgrade refused, installer failure rolled back,
  concurrent fresh lock refused (`busy`, exit 4), new phase log written.
- `updater-e2e` CLI gained `--restart` so a Windows automation run can verify
  the restart path.

## What is NOT verified here (requires physical/isolated Windows 11)

No Windows host is available in this sandbox. The following remain **blocked**
until run on Windows 11 with the owner's isolated test environment:

- The real production Inno Setup installer replacing the running helper
  (fix is implemented by staging outside install dir; Windows CI must still
  exercise it end-to-end).
- Windows `CREATE_BREAKAWAY_FROM_JOB` behavior under real launchers.
- DWM / antivirus / file-lock timing and `0xTerm.exe` restart visibility.
- Real v1.0.9 GUI → v1.0.10 test build update with test signing key and
  loopback endpoint.

Do **not** describe the Windows updater as repaired on production until the
procedure below passes on Windows 11.

## Reproducible real-installer validation (no production release)

`scripts/validate-updater-windows.ps1` uses real Inno installers, a test
Ed25519 key compiled into an `updater-e2e` build and a loopback-only mock
GitHub API. Nothing is published.

1. On Windows 11 (x64), build the baseline installer from the current tree:
   `scripts/package-windows.ps1 -Version 1.0.10 -Arch x86_64 ...` → baseline
   `0xTerm-v1.0.10-windows-x64-setup.exe`.
2. Make a temporary **copy** of the repository, set the workspace version in
   that copy to `1.0.11` (never commit/bump the production tree), build release
   binaries and run `scripts/package-windows.ps1 -Version 1.0.11 ...` → target
   real installer.
3. Generate a throwaway Ed25519 PKCS#8 test key PEM. Export its raw public key
   hex and build the E2E binaries in the copy with
   `XTERM_UPDATE_PUBKEY_E2E=<hex>` and
   `cargo build --release --features updater-e2e --bin xterm --bin xterm-update-helper`.
4. Install Inno Setup 6 and Python + `cryptography` on the test host.
5. Run (elevated not required; use an isolated user profile):

```powershell
pwsh -File scripts/validate-updater-windows.ps1 `
  -BaselineInstaller .\0xTerm-v1.0.10-windows-x64-setup.exe `
  -TargetInstaller .\0xTerm-v1.0.11-windows-x64-setup.exe `
  -BaselineVersion 1.0.10 -TargetVersion 1.0.11 `
  -E2EXterm .\e2e\xterm.exe -E2EHelper .\e2e\xterm-update-helper.exe `
  -TestKeyFile .\test-key.pem
```

The script installs the real baseline silently to an isolated directory,
writes a marker config, serves a signed test manifest + real target installer
over loopback, runs discovery → download → staged verification → helper
copy-out → real Inno install → `--version` check → restart, then asserts the
installed version, preserved config, all `updater.log` phases and restart
confirmation. Capture the output and `%APPDATA%\xterm-rs\updates\updater.log`
as acceptance evidence.

Additional manual GUI acceptance: perform the same flow from the real GUI
Updates workspace using an `updater-e2e` build, click Install and restart,
confirm 0xTerm reopens and shows the new version, and verify rollback by
simulating a failed installer (locked file / invalid target). Record Windows
11 screenshots and logs.

## Additional hardening in refined iteration

`run_checked` in `update_helper.rs` now drains both stdout and stderr pipes on
dedicated reader threads while polling the child. Previously an updater child
emitting more than the pipe buffer could block until the 600 s timeout and then
be killed, leaving the GUI closed with no result; the installer/`--version`
calls can no longer deadlock on pipe back-pressure. The Linux updater fixture
was re-run after this change and passes (`updater-linux-ok`). Real Windows 11
Inno Setup / helper survival / restart acceptance remains **blocked** until the
procedure above is executed on Windows hardware; it is not marked verified.
