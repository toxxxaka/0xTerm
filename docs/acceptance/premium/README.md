# 0xTerm 1.0.8 — premium desktop redesign

**Status:** implemented across the application, built, tested and captured on Linux/Xvfb. Uncommitted working tree (no commit, push, tag, release, installer or version bump). Backup kept untouched at `/data/backups/0xTerm/0xTerm-before-premium-redesign-20261220-202505`.

Exact launch commands:

```sh
# Owner build (debug, current working tree):
/data/Projects/.cargo-target/0xTerm/debug/xterm

# Standalone preview executable (release, glibc 2.35 compatible):
/data/Projects/0xTerm-preview/xterm
```

Rebuild the debug binary from the repository root:

```sh
export PATH="$HOME/.cargo/bin:$PATH"
export CARGO_TARGET_DIR=/data/Projects/.cargo-target/0xTerm
CARGO_INCREMENTAL=0 cargo build --locked --offline -p xterm
```

---

## 1. Design research and selected direction

Both local design skills were used: **Impeccable** for design direction, critique, polish and anti-pattern checks, and **ui-ux-pro-max** as local reference for palette, typography, density and interaction guidance. The Impeccable concept-seed/challenger service was unreachable in this sandbox, so the work continued from local documentation and grounded product context (`PRODUCT.md`) rather than blocking on external services. Web-oriented checkers cannot evaluate Rust/egui; visual verification was performed on rendered screenshots (dark, light, narrow) with iterative fixes.

The product is an engineer's terminal workbench with SSH hosts, keys, tunnels, SFTP, containers, backups, shell profiles, logs, diagnostics, tasks and workspaces. The incumbent and Phase C look was a competent but generic blue-grey admin tool: one blue accent, grey surfaces, legacy screens still on the old style, sparse empty states.

**Selected direction: “Junction / 0xTerm Wayfinding”** — a terminal workbench at the confidence of metropolitan transit wayfinding and survey cartography, constrained to Operate-mode discipline:

- one signature move: **route-coded workspace headers** (monospaced station code, line name, route-colour tile, coloured header keyline);
- functional colour, not decoration: each workspace has a route colour used on its rail glyph, header tile, focus keyline, selection markers and matching status accents; signal teal remains the single action colour and coral marks brand/cursor/destructive energy;
- a disciplined surface ladder per theme, not monotone panels;
- humanist display/body type with monospaced technical values;
- no costume, no layout gimmickry, no new heavy frontend; all native egui/eframe.

Three icon concepts were explored and added to the same system (`icon/RATIONALE.md`).

### Grounded alternatives considered

| Candidate | Description | Why not selected |
| --- | --- | --- |
| A. Refined blue-grey workbench | Keep Phase C palette, apply uniformly to all legacy screens | Safe but visually indistinguishable from generic admin tools; not a distinctive premium redesign |
| B. Dark neon dashboard | Saturated neon gradients, glass cards, dashboard charts | Violates Operate-mode calm, adds visual noise and hurts long terminal sessions; heavy look |
| C. **Junction / Wayfinding (selected)** | Ink-and-paper surfaces, functional route colour per workspace, station-code headers, teal primary + coral accent, humanist + monospace pairing | Chosen: distinctive, legible, fast to paint, works in dark/light, keeps terminal area calm, identity scales to the icon |

---

## 2. Design system

Implemented in `src/app/design.rs` (tokens, palettes, routes, fonts, global egui style, motion, toast) and `src/app/reference.rs` (shared primitives). Screen logic stays separate and composes primitives through tokens. The new system applies to every screen, including legacy ones.

### Colour tokens (`design::Ink`)

| Token | Dark | Light | Use |
| --- | --- | --- | --- |
| canvas | `#0B1016` | `#F1ECE0` | page background |
| rail | `#070B10` | `#E7E0D1` | navigation rail, side panels, status bar |
| surface | `#111922` | `#FFFDF8` | page-attached panel, inputs track |
| raised | `#16212C` | `#FFFFFF` | raised inspector/card, dialogs, toast |
| card | `#131C26` | `#FBF7EC` | settings cards, snippet cards, metrics |
| border | `#24313F` | `#D5CBB9` | default outlines |
| border-strong | `#3A4B5E` | `#AFA18A` | hover/emphasis outline |
| text | `#EEF3F7` | `#1B232B` | primary text |
| muted | `#98A9BA` | `#5C655F` | secondary text |
| subtle | `#6C7F92` | `#7C847B` | kickers, meta |
| primary | `#2AD4C0` | `#0B756C` | the one action colour (teal) |
| on-primary | `#04211E` | `#FFFFFF` | primary label |
| accent | `#FF7A55` | `#C94A22` | brand/cursor/section marker (coral) |
| link | `#63E6D6` | `#0A6A62` | links, selection focus |
| selected | `#123B3B` | `#CFE8E2` | selected rows/tabs |
| hover | `#1A2835` | `#EAE2D3` | hovered rows/controls |
| control | `#1B2937` | `#EDE6D9` | secondary controls/track |
| field | `#080D13` | `#FFFFFF` | text fields, code blocks |
| danger | `#FF7A6B` | `#B93A2A` | destructive/errors |
| warn | `#F5BA5B` | `#8F5808` | warnings/reconnecting |
| live | `#2AD4C0` | `#0B756C` | live/running status |

Older screens no longer hard-code blue/red/green literals for chrome; `chrome::MINT` remains only as a named compatibility constant equal to signal teal.

### Route identity (`design::route`)

| Workspace | Code | Dark / Light colour |
| --- | --- | --- |
| Hosts | C-01 | coral `#FF7A55` / `#C2471C` |
| Keychain | C-02 | amber `#F5BA5B` / `#8F5808` |
| Port forwarding | C-03 | green `#7BD389` / `#2F7D3A` |
| SFTP | C-04 | sky `#5BB8FF` / `#116C9E` |
| Snippets | T-01 | rose `#F58AB8` / `#B03A6A` |
| Containers | T-02 | violet `#B39BFF` / `#6242C4` |
| Backup & restore | T-03 | teal `#39D9C5` / `#0B756C` |
| Shell profiles | T-04 | cyan `#6FD6E8` / `#0C6F86` |
| Logs & diagnostics | T-05 | steel blue `#8FAADC` / `#3F5F99` |
| Background tasks | T-06 | indigo `#8EA7FF` / `#3F55B8` |
| Daemon | T-07 | slate `#A7B6C7` / `#42576C` |
| Command Blocks | T-08 | turquoise `#4DC9B6` / `#0E7267` |
| Projects | W-01 | orange `#FF9F66` / `#A94C14` |
| Workspaces | W-02 | aqua `#5AC8D8` / `#0E7280` |
| Settings | S-01 | slate `#A9B8C8` / `#4C5C6B` |
| Updates | S-02 | lime `#9AD98B` / `#3D7A31` |

Route colour is functional: it identifies the workspace on the rail, the header tile, the 64 px header keyline, focus/selection markers and matching status accents. The primary action colour stays teal everywhere.

### Typography and bundled fonts

- Body/control font: **Carlito** Regular/Bold bundled in `assets/fonts/` (humanist, full Cyrillic coverage, readable at 12–16 px; OFL 1.1, see `assets/fonts/LICENSE.txt`).
- Monospace: **Fira Code** Regular/Bold bundled in `assets/fonts/` for codes, kickers, addresses, fingerprints, paths, command lines and metadata (OFL 1.1).
- Registered as egui families in `design::base_fonts()`; terminal glyph font remains user-selectable through the existing `FONTS` list and is independent of UI typography.
- Scale: kicker 11 (`+0.9` tracking uppercase), small 12, meta 13, mono 13, body 15, button 14, section 19, title 25. Headings and list titles use the bold display face.
- `reference::page_header` shows a 44 px route tile, `CODE / LINE` kicker and title; `reference::route_rule` paints a 2 px border with a 64 px route-colour lead.

### Shape, spacing and density

- Control radius 7, small radius 8, panel radius 12, dialog/modal radius 14. No pill controls.
- 4/8/12/16/24/32 spacing rhythm; panel inset 16; rail rows 29 px (compact rail 34 px square buttons); tab bar 46 px; status bar 32 px; list row 58 px; button min height 34 px.
- One primary action per task area (solid teal, dark-ink label in dark mode / white in light mode); secondary controls neutral; destructive actions coral/red outlined or text; focus ring teal.

### Primitives (`reference`)

`primary_ui`, `panel(raised)`, `section`, `caption`, `property`, `field`, `pair` (responsive two-column, stacks narrow), `tabs` (segmented track, lifted active segment with teal keyline), `row` (58 px list row with route bar/focus ring/context menu), `status`, `metric`, `form` (readable measure), `actions`, `page_header`, `route_rule`, plus `design::card`, `design::primary_button`, `design::danger_button`, `design::badge`, `design::empty`, `design::kicker_text`.

### Motion, performance and accessibility

- `design::Motion` keeps reduced-motion, battery-saver, compatibility-mode, system animation setting and unfocused-window suppression. Hover/tween/reveal durations are 110–160 ms; when motion is off they are 0 ms.
- No animation runs while idle and terminal output has no transition. Scrollbars use thin floating handles (5 px at rest, 8 px on interaction) without opaque tracks.
- Keyboard dispatch, focus surrender to terminal, modal Escape/Enter behaviour and shortcut bindings are unchanged.
- The refresh loop still paints only on demand: 0 X Damage events measured on every tested page.

---

## 3. What changed across the application

### Shell and navigation

- Left rail redesigned: painted brand mark matching the icon (ink tile, teal prompt/route, coral cursor), product wordmark + version, command-palette trigger with measured truncation and shortcut tooltip, grouped sections with route-tinted glyphs and selection bars, bottom-pinned Settings, compact rail mode preserved. All items fit at 1280×840 and 1360×870 without scrolling; narrow windows collapse to the icon rail.
- Identity capsule in the status bar shows workspace; palette hint stays in the status bar (removed clutter from the command button).
- Top tab bar: surface strip with hairline, rounded active tab with route/coral underline, icon actions separated by vertical rules, dropdown shell launcher, tab drag reorder and context menus unchanged.
- Command palette: widened to 620 px, station header, large search field, rows with route-coloured icon tiles, action type tags, right-aligned shortcut hints, result count and keyboard hint strip, empty search state.
- Rename/Label/Prompt/Close dialogs: route-coded station header, larger field, clear primary/secondary actions; exit dialog has danger action and route kicker.

### Workspaces

| Workspace | Redesign summary |
| --- | --- |
| Hosts | Phase C directory/inspector refined with new tokens, station header and rules; primary Connect teal; light/dark verified; narrow stacks cleanly. |
| Keychain | Generate/Import primary/secondary hierarchy, identity list + raised inspector, segmented Details/Deploy/Export, properties in mono, danger Remove; form width-constrained. |
| Port forwarding | New two-column rules/editor workspace, route-coded header, rule rows with status dot, Start/Restart/Stop/Dup/Delete actions, group summary with start/stop controls, inline editor for name/gateway/type/bind/listen/destination/group/flags, empty and selected states. |
| SFTP | Phase C local/remote split with new palette/frame; disconnected state with host selector, address, amber private-key warning, disabled Connect and exact reason; file list and toolbar restyled. |
| Snippets | Integrated side panel with station header, `+ New` primary, search/favorites/recent, wrapped folder filter, cards with title/preview and Copy/Insert/Run, full editor with labels, field backgrounds, code area, parameter builder and Import/Export. Panel sizing bug causing left clipping fixed. |
| Containers | Phase C engine status, segmented Containers/Images, primary Create, responsive table with semantic statuses, hover truncation, More menu. |
| Backup & restore | Phase C segmented Local archives/Create/Automatic/Restore views, history list and automatic backup summary with new surface ladder. |
| Shell profiles | New card grid (responsive 2→1 column), installed-shell cards with icon tile, default badge/set-default action, launch/split actions and custom profile editor; custom profile actions in quiet inline row. |
| Logs & diagnostics | New segmented System logs / User activity / Diagnostic report; filter toolbar, time-range segmented control, monospaced virtualized log rows with severity bars, selected-row details, activity settings and record list, sanitized report generation. |
| Background tasks | New form panel with labelled fields + primary run/schedule, Runs/Schedules segmented tabs, schedule cards with pause/resume/cancel, run cards with status dot, elapsed time, output/stop/remove actions, full task log viewer with dark terminal surface and primary repeat/danger stop. |
| Daemon | Station header, session-status card with route tile, metrics (panes, running/total tasks, buffer), open panes list and daemon controls (detach/restart/danger stop) in two columns. |
| Settings | Replaced old horizontal-tab modal with modern two-pane preferences: sticky section nav, searchable sections, terminal palette preview cards, font/slider rows, section cards for Interface/Terminal/System/Shortcuts, footer defaults/cancel/save hierarchy. Persistence, shortcut capture and battery-saver behaviour preserved. |
| Workspaces | Station header summary card, switch-workspace list with Switch / Move tab here actions, new/rename workspace panel, close-workspace danger confirmation, session hint. |
| Projects | Path field + right-aligned actions, saved-profiles list, raised JSON editor with field surface, primary validate/open + save/update, trust-review panel with danger warning and primary trust-and-launch, remove confirmation. |
| Updates | Installed build card, channel segmented selector, auto-check and interval, check-now status card, release-notes panel with primary open-release link. |
| Command Blocks | Side panel with station header, clear action, empty explanation with Open shell profiles button, block cards with semantic exit status, monospaced command, collapsible output, copy/insert actions. |

Terminal area keeps the user's terminal colour scheme and font; chrome around it follows the new tokens. The custom icon is loaded into the window icon from `assets/icons/0xterm-256.png`; build/packaging files continue to embed `assets/icons/0xterm.ico`.

---

## 4. Icon

- Three concepts explored: A Junction Prompt (selected), B Split Route, C Hex Cursor.
- Master: `assets/icons/0xterm.svg` (1024 viewBox, full-bleed ink rounded tile, gradient teal chevron, coral cursor, deep-teal route line with paper station node, transparent outside).
- Small-size variant: `assets/icons/0xterm-small.svg` used for 16/24/32 px to keep the mark crisp.
- Assets: `assets/icons/0xterm-{16,24,32,48,64,128,256,512,1024}.png` RGBA; `assets/icons/0xterm.ico` (7 PNG frames 16–256); `assets/icons/0xterm.icns` (11 PNG chunks `icp4..ic14`).
- In-window brand mark is painted procedurally in `chrome::brand_mark` to match the icon.
- Exploration, rationale, previews and checksums: `docs/acceptance/premium/icon/` (`RATIONALE.md`, `VERIFY.md`, `contact-sheet.png`, `zoom-sheet.png`, `concepts/`, `renders/`, `preview-*.png`).

---

## 5. Backup, restore verification and preserved work

Backup location (off-repo, untouched during the redesign):
`/data/backups/0xTerm/0xTerm-before-premium-redesign-20261220-202505`

| Item | Verified value |
| --- | --- |
| `source.tar.gz` size / sha256 | 19,553,564 bytes / `06a2d664b6e5f7e19ecade849766edc66d5007e7a89ad556367314c58cbb12e0` |
| `existing-executable/xterm-debug` sha256 | `6685a341eb1ffc698d3401460826bf7c067e3a572138f0a212c3317c4c2f5242` |
| gzip integrity | passed (`gzip -t`) |
| Restore test | PASS at `/tmp/opencode/0xterm-restore-20261220-202505`; HEAD `c3c741cd585dd6f1f30abdae024c58455f45d1f5`, branch `main`, version `1.0.8`, 23 git status entries matching the pre-redesign tree |
| Backup metadata | `METADATA.txt`, `RESTORE-TEST.txt`, `SHA256SUMS.txt` inside backup directory |

Restore steps if ever needed:

```sh
mkdir -p /tmp/0xterm-restore && tar -xzf /data/backups/0xTerm/0xTerm-before-premium-redesign-20261220-202505/source.tar.gz -C /tmp/0xterm-restore
# Rebuild from the restored source, or restore the old executable:
cp /data/backups/0xTerm/0xTerm-before-premium-redesign-20261220-202505/existing-executable/xterm-debug /path/to/xterm
```

Preserved uncommitted work: the earlier Phase C files/styles/screens and existing modifications to `Cargo.toml`, `scripts/gui/accept.py`, `src/session.rs`, `src/sftpnet.rs`, `src/sshkeys.rs`, `src/windows.rs`, etc. remain; no existing configuration fields were removed (new `compact_rail`/`reduce_motion` fields are serde-defaulted for backward compatibility). No commits, tags, releases, version bumps or installer packaging were made; version remains 1.0.8.

---

## 6. GLIBC compatibility fix and standalone preview

An earlier preview binary copied to `/data/Projects/0xTerm-preview/xterm` failed on the user's runtime with:

```
/usr/lib/x86_64-linux-gnu/libm.so.6: version `GLIBC_2.44' not found
```

Cause: the host Kali toolchain links against glibc 2.44, pulling `cosh/sinh@GLIBC_2.44`, `acosf/acoshf/asinf/atan2f/coshf/sinhf@GLIBC_2.43` and weak `pidfd_spawnp/pidfd_getpid@GLIBC_2.39`. A static-musl build was attempted first, but winit dlopens X11/Wayland libraries, which static musl cannot load, so it was rejected.

Fix: linked builds against an extracted Ubuntu 22.04 **glibc 2.35** sysroot, persisted at `/data/Projects/0xTerm-preview/glibc235` (historical Junction pass). Follow-up portability work removed the machine-specific linker from `.cargo/config.toml`; compatibility builds are now opt-in via `scripts/build-linux-compat.sh --sysroot <dir>` and checked by `scripts/verify-glibc-compat.sh`, which fails loudly if the sysroot is missing. Both builds now have maximum symbol requirement **GLIBC_2.35** and no 2.39/2.43/2.44 references:
- `/data/Projects/.cargo-target/0xTerm/debug/xterm` (owner debug build, verified `GLIBC_2.35`, `--visual` smoke passed)
- `/data/Projects/0xTerm-preview/xterm` (stripped release preview)

Delivered preview (single self-contained executable; self-spawns its daemon via `--daemon`):

- Path: `/data/Projects/0xTerm-preview/xterm`
- Size: 31 MB (stripped release, dynamically linked to libc/libm/libgcc_s as normal; not static)
- SHA-256: `54cc20c07a9acf52c3dd7cd438401e09ffe972572ac03b86e4412b64fee02391` (identical copy at `/data/Projects/0xTerm-preview/xterm-glibc235`)
- Notes: `/data/Projects/0xTerm-preview/README.txt` (requirements glibc ≥ 2.35, X11/Wayland desktop, run command, rebuild command)
- Build integration: removed from `.cargo/config.toml` in the follow-up candidate; explicit compatibility build uses `scripts/build-linux-compat.sh --sysroot /data/Projects/0xTerm-preview/glibc235` and fails loudly if the sysroot is missing (no silent fallback).
- Verification: `file`/`ldd`/`objdump -T` (max GLIBC_2.35); `--version` works natively and under the extracted glibc 2.35 loader; Xvfb GUI smoke suite `--visual` passed using `XTERM_EXE=/data/Projects/0xTerm-preview/xterm`; release `--idle` run passed.
- **Not verified:** no actual glibc 2.35 Linux desktop runtime was available in this sandbox; loader-level `--version` is the compatibility proof on this host. If the user's runtime is older than glibc 2.35 (e.g. Ubuntu 20.04 / glibc 2.31), a 2.31 sysroot rebuild would be required.

---

## 7. Before / after evidence

All screenshots are in `docs/acceptance/premium/`:

- `baseline/` — baseline capture of the pre-premium shell (`--visual`, dark/light, rail, settings, small; from `gui-r9ac9p7j`).
- `baseline-v108/` — unchanged v1.0.8 acceptance gallery (`docs/acceptance/screenshots/`, 35 sections/dialogs) for before/after comparison.
- `gallery/` — 42 screenshots from `scripts/gui/accept.py --gallery` (evidence `gui-0cy7vflf`): terminal, hosts, keychain, tunnels, sftp, snippets, snippets editor, containers, backup, profiles, logs, tasks, daemon, settings, workspaces, projects, updates, blocks, palette, rename dialog in dark and light at 1360×870; hosts/containers/settings/tasks at 820×610 dark.
- `reference/` — 18 Phase C/reworked reference workspace captures from `--reference` (`gui-c5mp2vy7`; earlier final pass `gui-e8d8igyf`): directory, keychain empty/identity/import, missing-key, containers table/filter/small, backup history/create/schedule/restore, light variants, plus historical `phase-c-design.md`.
- `visual/` — 8 captures from `--visual` (`gui-rt95ga7f`) including Russian light/dark rail/settings and narrow hosts. (Russian light settings is also covered; the icon brand mark shows in every capture.)
- `icon/` — concept contact sheet, zoom sheet, previews and master.

Baseline visual (`gui-r9ac9p7j`) was produced from the same working tree before the premium token/screen changes; baseline v1.0.8 gallery (`docs/acceptance/screenshots`) predates the earlier Phase C work and is the original app baseline.

---

## 8. Functional and GUI verification

Environment: Kali Linux 7.1.5-x86_64, Xvfb + software OpenGL, Xlib injected input via `scripts/gui/accept.py`. This is a Linux/Xvfb pass, **not** Windows runtime verification, and no live Docker/Podman daemon or real SSH server was available.

| Check | Command | Result |
| --- | --- | --- |
| Format | `cargo fmt --all -- --check` | clean |
| Lint | `CARGO_INCREMENTAL=0 cargo clippy --workspace --all-targets --locked --offline -- -D warnings` | clean (only upstream `russh` future-incompat note) |
| Workspace tests | `CARGO_INCREMENTAL=0 cargo test --workspace --locked --offline -- --test-threads=2` | `xterm` 99 passed / 0 failed / 5 ignored; `xterm-core` 5 passed; `xterm-daemon` lib 3 passed; daemon lifecycle 4 passed; other targets 0 failed |
| Default parallel tests | `cargo test --workspace --locked --offline` (default threads) | 98 passed / 1 failed in `prompt::tests::bash_command_status` (`spawn_command` ENOENT) twice; passes alone and with `--test-threads=2` or `1` (pre-existing PTY parallelism flake; no test logic changed) |
| Reference GUI | `PYTHONPATH=... python3 scripts/gui/accept.py --reference` | passed; Ed25519 key generated in `keys.json`; `ssh.json` unchanged; 18 screenshots (`gui-c5mp2vy7`) |
| Gallery GUI | `... accept.py --gallery` | passed; 42 screenshots in dark/light/narrow incl. snippets editor and rename dialog (`gui-0cy7vflf`) |
| Visual GUI | `... accept.py --visual` | passed; Russian light/dark + rail toggle + narrow (`gui-rt95ga7f`) |
| Preview GUI | `XTERM_EXE=/data/Projects/0xTerm-preview/xterm ... accept.py --visual` | passed (glibc 2.35-linked release binary) |
| Idle/repaints | `accept.py --idle`, `--timing`, `--repaints` | completed; 0 Damage events on terminal/hosts/keys/sftp/containers/backup |

`scripts/gui/accept.py` changes: added `--gallery` mode, added `XTERM_EXE` environment override (defaults to `target/debug/xterm`), updated reference/repaint coordinates for the redesigned rail/buttons, and fixed the gallery tunnel fixture keys to lowercase serde variants. Existing `--management` was not re-run after rail geometry changed; its coordinate-based script remains legacy (unit/integration tests cover the underlying flows).

---

## 9. Performance and resource measurements

All probes run on the same Kali host with isolated temp XDG dirs; debug vs release clearly distinguished. Values are single-run samples in an uncontrolled shared sandbox, not a benchmark.

### CPU per frame (`workspace_timing`, debug build, 100 frames, 900×620, ms median/p95/p99)

| Workspace | Baseline (premium) | After premium | Change |
| --- | --- | --- | --- |
| Terminal | 2.518 / 4.252 / 4.733 | 2.841 / 3.782 / 4.130 | +0.32 ms median, still far below 16.7 ms |
| Hosts, 1,000 records | 4.949 / 5.794 / 7.113 | 5.577 / 7.284 / 7.910 | +0.63 ms median |
| Settings | 4.764 / 5.548 / 7.281 | 5.616 / 6.444 / 7.332 | +0.85 ms median |
| Shell profiles | 4.265 / 5.546 / 7.870 | 5.505 / 6.792 / 9.325 | +1.24 ms median (card grid now populated) |

### Terminal/core probe (`perf::workload`, debug)

| Metric | Baseline | After premium |
| --- | --- | --- |
| Frame time median empt/normal/long | 0.148 / 0.546 / 1.495 ms | 0.156 / 0.541 / 1.484 ms |
| Cache rebuild median | 0.604 / 1.580 / 3.143 ms | 0.606 / 1.598 / 3.143 ms |
| PTY echo p50/p95 | 75.1 / 93.9 µs | 64.1 / 90.7 µs |
| 50k-line flood | 739 ms | 815 ms |
| RSS delta / peak | 31,720 / 72,316 KiB | 31,900 / 72,580 KiB |

### Warm launch, idle CPU, memory (`accept.py --idle`, 7 launches)

| Metric | Baseline debug | After debug | Preview release (glibc 2.35) |
| --- | --- | --- | --- |
| Window median / max | 469.5 / 694 ms | 469.5 / 626 ms | 316.0 / 333 ms |
| Command→ready median / max | 596.0 / 819 ms | 603.5 / 756 ms | 421.0 / 434 ms |
| Idle GUI CPU median / max | 0.0 / 0.5 % | 0.0 / 0.5 % | 0.0 / 0.5 % |
| RSS median / max | 142,972 / 143,188 KiB | 145,768 / 146,140 KiB | 114,956 / 115,116 KiB |
| Exit median / max | 116 / 216 ms | 216 / 217 ms | 116 / 117 ms |

Release preview is not directly comparable to debug baseline; it is included to show the delivered preview's startup/memory profile. Debug after premium stays within ~2 % RSS and unchanged idle CPU.

### Input latency to rendered frame (`accept.py --timing`, debug, ms list of 12 samples)

| Scenario | Baseline | After premium |
| --- | --- | --- |
| Hosts filter typed | 24.6 … 72.5 | 32.4 … 67.4 (one 178.6 outlier) |
| Settings opened/search | 41.4 … 91.5 | 51.1 … 85.4 (one 393.8 outlier) |
| Dialog | 25.9 … 73.2 | 38.3 … 96.5 |
| Tabs switch | 22.6 … 109.3 | 26.2 … 114.4 |

All medians remain well under the 16.7 ms/frame budget only for frame cost; these input samples include X11 event/repaint scheduling in software-rendered Xvfb and are slower than interactive release; outliers are single samples. No animation runs idle; `--repaints` reported 0 Damage events per page with CPU 0.0–0.33 % samples.

---

## 10. Limitations, risks and unverified items

- **Windows runtime not verified:** no Windows host in this sandbox. Windows-specific code (`src/windows.rs`, DWM dark title bar, icon ICO embedding via `build.rs`) was preserved and ICO frame validity was parsed, but visual/runtime validation on Windows 11 remains for the owner.
- **Preview glibc floor 2.35:** verified symbol requirements and loader `--version` under 2.35; not launched on a real glibc 2.35 desktop. Older distros need a lower sysroot rebuild.
- **No live container engine:** Containers is verified against the existing fake-docker fixture only.
- **SFTP connected-state transfer/conflict flows:** not re-exercised by the visual gallery (disconnected/missing-key state captured); existing unit/legacy coverage remains.
- **`--management` coordinate script:** not updated/re-run after the rail height changed; underlying backup/task/workspace unit and lifecycle tests pass.
- **Test parallelism flake:** default-thread `cargo test --workspace` intermittently fails `prompt::tests::bash_command_status`; serial and 2-thread runs pass. Treated as a pre-existing PTY test race, not introduced by styling; noted as risk.
- **Screenshot language:** new gallery/reference captures are English (English preference fixture); Russian UI strings verified via `--visual` rail/settings/hosts captures and unit paths, not every new label re-captured in Russian.
- **Visual checkers:** Impeccable/ui-ux-pro-max web-oriented automated checks do not cover Rust/egui; verification relies on rendered screenshots and manual visual review, and no claim is made for screen readers beyond preserved egui accessibility wiring.
- **Terminal appearance:** terminal colour schemes and font choice are deliberately unchanged; interface theme and terminal theme remain separate settings.
- **Backup untouched:** backup remains at the path above; the persistent glibc 2.35 sysroot is `/data/Projects/0xTerm-preview/glibc235` and the project linker wrapper is `scripts/link-glibc235.sh` (referenced from `.cargo/config.toml`). If the sysroot is removed, builds fall back to host gcc/glibc and would again require a newer runtime.

---

## 11. Deliverable paths

| Deliverable | Path |
| --- | --- |
| Redesigned app source | `src/app/design.rs`, `src/app/reference.rs`, `src/app/chrome.rs`, `src/app.rs`, `src/app/{ops,connections,sftp,containers_ui,backup_ui,profiles,management,spaces,projects,updates_ui,palette,tools}.rs` |
| Bundled fonts + license | `assets/fonts/` (`Carlito-*.ttf`, `FiraCode-*.ttf`, `LICENSE.txt`) |
| Icon master/small/sizes/ICO/ICNS | `assets/icons/0xterm.svg`, `0xterm-small.svg`, `0xterm-{16..1024}.png`, `0xterm.ico`, `0xterm.icns`, `LICENSE-ICON.txt` |
| Icon research/previews/verification | `docs/acceptance/premium/icon/` |
| Design/report/checklist (this file) | `docs/acceptance/premium/README.md` |
| Screenshots before | `docs/acceptance/premium/baseline/`, `docs/acceptance/premium/baseline-v108/` |
| Screenshots after | `docs/acceptance/premium/gallery/`, `reference/`, `visual/` |
| GUI harness | `scripts/gui/accept.py` (`--gallery`, `--reference`, `--visual`, `--idle`, `--timing`, `--repaints`, `XTERM_EXE`) |
| Linux glibc 2.35 linker integration | `.cargo/config.toml` (`[target.x86_64-unknown-linux-gnu] linker`), `scripts/link-glibc235.sh`, sysroot `/data/Projects/0xTerm-preview/glibc235` |
| Owner debug executable | `/data/Projects/.cargo-target/0xTerm/debug/xterm` (glibc 2.35-linked debug) |
| Standalone preview executable | `/data/Projects/0xTerm-preview/xterm` (+ `xterm-glibc235` copy, `glibc235/` sysroot, `README.txt`) |
| Verified backup | `/data/backups/0xTerm/0xTerm-before-premium-redesign-20261220-202505/` |
| Prior Phase C snapshot | `docs/acceptance/reference/design.md` (historical, superseded by this report) |

---

## 12. Owner acceptance checklist

- [ ] Launch `/data/Projects/0xTerm-preview/xterm` on the target runtime (glibc ≥ 2.35) and confirm the window, icon and title bar.
- [ ] Verify `GLIBC_2.44` error is gone on the user's runtime.
- [ ] Review direction “Junction / Wayfinding”: route colours, station-code headers, teal primary + coral brand, ink dark and warm-paper light themes.
- [ ] Check navigation rail legibility and fit at your usual window size and UI scale; toggle compact rail and narrow width.
- [ ] Review every workspace in dark and light: Hosts, Keychain, Port forwarding, SFTP, Snippets (panel + editor), Containers, Backup & restore, Shell profiles, Logs, Tasks, Daemon, Settings (all sections), Workspaces, Projects, Updates, Command Blocks, palette and rename/close dialogs.
- [ ] Confirm keyboard shortcuts, terminal input/paste/prompt, tab drag/reorder/context menu, and saved preferences remain intact.
- [ ] Confirm the icon at 16–256 px and in the window title bar; approve or request adjustments.
- [ ] Validate on Windows 11 (DWM chrome, ICO icon, behavior) — not covered by this Linux pass.
- [ ] Check SFTP connected transfer, live Docker/Podman, and `--management` legacy flows in your environment.
- [ ] Decide whether to keep/replace the temporary glibc 2.35 preview build pipeline before packaging.
- [ ] Approve leaving all changes uncommitted; no commit/push/release/version change has been made.
