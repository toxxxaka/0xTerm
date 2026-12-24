# 0xTerm v@VERSION@ — Sidebar & SFTP Refinement

**Windows x64 pre-release.** Physical Windows 11 desktop acceptance is still
pending; this build is published as a pre-release and is not marked latest.
Windows compile, real Inno Setup installer upgrade checks, installer/portable
packaging and updater helper checks run in Windows CI; they do not replace
manual Windows 11 hardware acceptance.

- **Accepted Liquid Glass visual foundation preserved**: Solid and Liquid Glass
  modes, dark/light themes, miniature theme/palette galleries, live font
  previews and the custom 0xTerm wordmark.
- **Collapsed sidebar fixed**: all navigation icons, mascot, search and
  settings controls share the exact rail centerline with aligned hit areas,
  selection/hover pills and group dividers; crisp device-pixel-snapped icon
  strokes; scrollbars reserve a gutter and never cover controls.
- **Mascot quality**: reprocessed from the original artwork with clean
  anti-aliased matte, no white/blue edge speckles, premultiplied small-size
  scaling and DPI-aware embedded textures. The left character remains the
  official application icon.
- **Sidebar scrolling**: fixed branding header and bottom controls; single
  scrollable navigation area; zero-width hidden-until-needed overlay scrollbar
  that never shifts icons or leaves unnecessary gutters; all items and hitboxes
  remain centered/reachable at 100–200% DPI.
- **SFTP**: one compact connection toolbar with host/auth/status/Connect,
  adaptive single breadcrumb ↔ editable address bar per pane, full-height file
  tables, concise disconnected state, dialog-based advanced authentication,
  overflow/context secondary actions and idle-collapsed transfer queue; manual
  paths, real drag-and-drop, SHA-256 verified large transfers preserved.
- **Containers**: clearer card/header/row separation and non-overlapping
  scrollbar.
- **Windows updater reliability**: helper copied outside the installation
  directory before launch, Job Object breakaway fallback, durable phase logs
  in `updates/updater.log`, failure rollback and automatic reopen, drained
  installer pipes, and silent-upgrade relaunch fallback so updates from the
  published v1.0.10 helper can recover. Production Ed25519 verification and
  the signed update protocol are unchanged.

Use the offline per-user installer or extract the entire portable ZIP and open
0xTerm.exe. Back up your profile before upgrading. Compare downloads with
SHA256SUMS.txt. The signed update manifest
(`0xTerm-v@VERSION@-windows-x64-update.json`) is uploaded after publication so
the built-in updater can verify the release.

Known gaps: physical Windows 11 manual acceptance has not been performed
(Windows Server CI + validation workflow only); Authenticode signing is not
configured; some secondary English/Russian strings remain untranslated; live
container and tunnel checks are limited to isolated loopback fixtures.
