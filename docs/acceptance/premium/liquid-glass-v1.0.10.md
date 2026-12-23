# 0xTerm 1.0.10 — local Liquid Glass / identity / SFTP / updater iteration

Version is intentionally unchanged at **1.0.10**. All work is local and
uncommitted. Backup: `/data/backups/0xTerm/0xTerm-pre-liquid-glass-20261223-135223`
(`source.tar.gz` sha256 `d3827714b97f70c6441ca882c338a9725922ba0f36b077d3cb77b4126ef32721`,
restore verified; restore command in `METADATA.txt`).

## Identity

- Primary application icon: LEFT character-head concept from `original.png`,
  extracted with an anti-aliased transparency matte (no white background),
  transparent master `assets/icons/0xterm-master.png`, production PNG 16/24/32/
  48/64/128/256/512/1024, ICO (16–256), ICNS, SVGs. Small sizes use a larger
  head on a restrained midnight squircle with blue rim for taskbar readability.
- Internal mascot: RIGHT full-character concept, transparent and blue-rim
  enhanced, `assets/branding/mascot.png`, `mascot-full.png`, `mascot-128.png`;
  placed in the sidebar header on a subtle theme-aware plate (collapsed rail
  keeps the mascot tile).
- Wordmark: `0xTerm` — technical blue `0x` (Fira Code bold) + pale `Term`
  (Carlito bold) with a small hex node. `assets/branding/0xterm-wordmark.{png,svg}`.
- Application name, AppId, executable names, config paths, update protocol
  and credential storage are unchanged.

## Palette and Liquid Glass

- Calm midnight-blue palette (canvas `#10141D`, rail `#0C1119`, surface
  `#171E2A`, raised `#202A39`, border `#303D50`, primary `#548BFF`, secondary
  `#78B9F5`, text `#E5EAF3`, secondary `#9BAAC0`); red is reserved for errors
  and destructive actions; semantic green/amber/blue/teal preserved. Light
  theme is cool slate. Existing app themes and all terminal palettes remain.
- Appearance material: **Solid** (default) and **Liquid Glass** (optional).
  Glass uses GPU-painted layered translucent surfaces, controlled edge
  highlights, midnight gradient backdrop with two subtle blue/cyan light
  pools, and opaque terminal panes (readability/performance). Settings:
  material, intensity, surface opacity (60–100%), blur/softness, and
  performance-friendly opaque fallback. Glass auto-disables in Battery Saver,
  Compatibility, remote session and reduced-motion modes.
- Native integration: Windows 11 DWM caption/text/border colours match the
  new palette; `DWMWA_SYSTEMBACKDROP_TYPE` receives an Acrylic hint in glass
  mode (respected only when supported; skipped under High Contrast). The
  layered glass materials themselves are rendered in the GPU canvas on both
  platforms — no browser stack, wallpaper dependency or compositor requirement.
  True blur is not claimed on Linux; the slider controls painted softness.

## Appearance settings and keyboard

- Application-theme cards now show mini app previews (sidebar, panel, text
  lines, accent action, swatches); terminal palette cards show ANSI swatches
  and a preview line; settings split into material, app theme, terminal
  palette, UI/terminal font, terminal metrics.
- Shortcut editor rebuilt as responsive cards (no Grid squeezing): long
  combos like `Ctrl+Shift+F5` stay on one horizontal line; category filter,
  search, add binding, edit existing binding, remove, reset, conflict
  indication, localized English/Russian action titles. Verified at 1360×870
  and 780×640.
- New optional Terminal setting: semantic hints tint only default-foreground
  IP/URL/path tokens during rendering; explicit ANSI/truecolor and terminal
  bytes are never modified. Default off.
- Full settings matrix: `docs/acceptance/settings-audit.md`.

## SFTP reconstruction

- File-first full-height workspace (no oversized page header / outer scroll);
  connected file lists take about 80% of the workspace height at 1360×870.
- Compact top header, connection toolbar (host, live status, auth method,
  refresh, disconnect, deploy key), filter row; connection settings and
  authentication live in a collapsible section while Connect stays visible.
- Both local and remote path bars are first-class editable single-line
  fields: click/paste any absolute path, Windows drive path, Linux path,
  spaces/Unicode, `~`/`~/…`, remote relative paths (`sub`, `..`), press Enter
  to navigate, Esc cancels, copy button, clickable breadcrumbs, back/forward/
  up/home. **Defect fixed:** singleline egui TextEdit loses focus on Enter;
  the previous code only checked `has_focus`, so manual entry appeared dead.
- Columns: Name, Size, Mode (remote), Type, Modified with independent local/
  remote sorting and draggable column separators; resizable persisted
  split divider; multi-select, Shift range, keyboard navigation.
- Real drag-and-drop: local→remote upload, remote→local download (files and
  recursive directories), multi-selection payloads, external OS file drops
  into remote pane, valid/invalid drop target feedback, conflict modal,
  transfers through the existing verified worker. Queue footer is collapsible.
- Screenshots in `docs/acceptance/premium/liquid-glass/`: disconnected,
  connected after real drag transfers, direct local path editing, Keychain
  connected state.
- Automated GUI results: main suite passes including local absolute path entry,
  remote relative path entry, drag upload, drag recursive download, conflict
  cancel/replace; Keychain suite passes connect + restart persistence.

## Updater

See `docs/acceptance/updater/windows-real-validation.md` for root-cause
analysis, implemented fixes, persistent logs, recovery, and the real Inno
Installer Windows validation script/procedure. Windows real-installer
acceptance remains **blocked/unverified** without a Windows 11 host; the Linux
updater fixture passes (`updater-linux-ok`).

## Local preview

```sh
/data/Projects/0xTerm-preview/xterm-liquid-glass
```

Optimized glibc 2.35-compatible build; existing previews untouched.
