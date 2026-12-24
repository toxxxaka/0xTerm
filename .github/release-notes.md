# 0xTerm v@VERSION@ — Tab Drag, Wrap Navigation & Shell Exit Reliability

**Windows x64 stable release.** This build is published as a stable
(non-pre-release, Latest) release. Automated Windows CI verifies compilation,
Inno Setup installer and portable packaging, installer lifecycle checks and
updater validation on Windows runners; physical Windows 11 desktop acceptance
has not been performed and remains owner-side.

- **Tab drag reordering**: drag tabs with the primary mouse button to move them
  left or right. Reordering keeps the active tab selected at its new position
  and works across multiple positions and gaps.
- **Wrap-around tab navigation**: moving to the next tab from the last tab
  jumps to the first tab, and moving to the previous tab from the first tab
  jumps to the last tab.
- **Automatic close when a shell exits**: typing `exit` (or any natural end of
  a pane's shell process) closes its split pane, or closes the tab and records
  it in closed-tab history when it is the last pane. Exits in parked
  workspaces clean up that pane/tab/workspace; offline spawn-error panes are
  preserved for manual close.
- **Preserved behavior**: confirmed close remains available for open panes,
  tab rename/context menus stay intact, and existing sessions/profiles remain
  compatible. v1.0.11 and v1.0.12 tags, assets and manifests are unchanged;
  branding, themes/fonts, configuration compatibility and updater identity
  (including the production Ed25519 signing key) are unchanged.

Use the offline per-user installer or extract the entire portable ZIP and open
0xTerm.exe. Back up your profile before upgrading. Compare downloads with
SHA256SUMS.txt. The signed update manifest
(`0xTerm-v@VERSION@-windows-x64-update.json`, stable channel) is uploaded after
publication so the built-in updater can verify the release.

Known gaps: physical Windows 11 manual desktop acceptance has not been performed
(automated Windows CI only); Authenticode signing is not configured; some
secondary English/Russian strings remain untranslated; live container and
tunnel checks are limited to isolated loopback fixtures.
