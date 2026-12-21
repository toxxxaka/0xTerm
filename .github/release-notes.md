# 0xTerm v@VERSION@ — NULL Identity & Crimson Edition

**Windows x64 pre-release.** Physical Windows 11 desktop acceptance is still
pending; this build is published as a pre-release and is not marked latest.
Windows compile, installer/portable packaging and updater helper checks run in
Windows CI; they do not replace physical Windows 11 acceptance.

- **NULL Identity & Crimson Edition**: original "Null Void" logo (empty-set
  aperture zero ring cut by a signal-red blade on a deep ink tile), custom
  `NULL EXTERM` sidebar wordmark with hex accent, saturated crimson brand
  palette across chrome/navigation/actions/focus while preserving semantic
  teal/amber/blue/red and every existing theme and terminal palette.
- **Windows 11 chrome polish**: native title bar and Snap Layouts kept intact;
  DWM caption/text/border colours now follow the Junction canvas, text and
  crimson frame, with dark mode and rounded corners, and are skipped under
  Windows High Contrast.
- **SFTP redesign**: resizable persisted split divider, editable local and
  remote path bars with breadcrumbs and Home, per-host remote and local folder
  persistence (`sftp.json`, no credentials), aligned sortable
  Name/Size/Mode/Type/Modified columns, Ctrl/Shift multi-select and arrow-key
  navigation, terminal-here and copy-path actions, properties dialog, and a
  compact connect card that starts local browsing in Documents/Home instead of
  the installation folder.
- **Saved SFTP credentials fixed**: the connect card now hydrates the selected
  host through the vault (`ssh::find`) so saved passwords and Keychain
  identities are recognised instead of falsely reported as missing; Keychain
  rows show identity name, type and fingerprint, and temporary overrides stay
  distinct from saving to the host.
- **Single version source**: all header, About, CLI, settings and updater
  labels derive from the workspace `Cargo.toml` version via
  `xterm_core::VERSION`; regression tests guard against stale literals.
- **Built-in secure updater preserved**: Ed25519-signed update manifest
  verification against the embedded production key, exact size/SHA-256
  verification, private staging, consent, rollback and restart health checks.
  See [docs/acceptance/updater/README.md](https://github.com/toxxxaka/0xTerm/blob/main/docs/acceptance/updater/README.md).

Use the offline per-user installer or extract the entire portable ZIP and open
0xTerm.exe. Back up your profile before upgrading. Compare downloads with
SHA256SUMS.txt. The signed update manifest
(`0xTerm-v@VERSION@-windows-x64-update.json`) is uploaded after publication so
the built-in updater can verify the release.

Known gaps: physical Windows 11 GUI/updater acceptance has not been performed
(CI-only Windows verification); Authenticode signing is not configured; some
secondary English/Russian strings remain untranslated; live container and
tunnel checks are limited to isolated loopback fixtures.
