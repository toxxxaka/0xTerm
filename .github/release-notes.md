# 0xTerm v@VERSION@ — Secure Updater & Workspace Polish

**Windows x64 pre-release.** Physical Windows 11 desktop acceptance is still pending; this build is published as a pre-release and is not marked latest. Windows compile, installer/portable packaging and updater helper checks run in Windows CI; they do not replace physical Windows 11 acceptance.

- **Built-in secure updater** (Updates workspace): official GitHub Releases discovery, Ed25519-signed update manifest verified against an embedded production public key, exact size/SHA-256 verification, private staging directory, cancel/retry, explicit consent, install-and-restart or install-on-exit, detached `xterm-update-helper.exe` with single-instance lock, version re-check, binary rollback on failure, and restart/health verification. Portable installs and Linux builds never auto-install. See [docs/acceptance/updater/README.md](https://github.com/toxxxaka/0xTerm/blob/main/docs/acceptance/updater/README.md).
- **SFTP**: per-pane back/forward folder history, Type and Modified columns with clickable sorting, and real pause/resume for queued transfers (cancel still works while paused).
- **Workspace polish**: updated Junction visual design, dedicated Snippets page and quick panel with literal-safe defaults, clearer host/key/forwarding editors, tunnel assistant, container form layout, log severity filters/export/redaction, palette/font/theme corrections and localization fixes for English/Russian.
- **Preserved fixes from v1.0.8**: terminal keyboard isolation, full-exit daemon shutdown, Windows background probes without console windows, OpenSSH bundling, static MSVC CRT, offline installer and portable ZIP with per-user data preserved across upgrades.

Use the offline per-user installer or extract the entire portable ZIP and open 0xTerm.exe. Back up your profile before upgrading. Compare downloads with SHA256SUMS.txt. The signed update manifest (`0xTerm-v@VERSION@-windows-x64-update.json`) is uploaded after publication so the built-in updater can verify the release.

Known gaps: physical Windows 11 GUI/updater acceptance has not been performed (CI-only Windows verification); Authenticode signing is not configured; some secondary English/Russian strings remain untranslated; live container and tunnel checks are limited to isolated loopback fixtures.
