> Historical Phase C snapshot (five reference screens). The complete app redesign, preview executable and final evidence are documented in [`../premium/README.md`](../premium/README.md).

# Reference workspaces · Phase C candidate for owner review

**Status:** ready for owner feedback. Phase C only — Hosts, Keychain, SFTP, Containers and Backups. Phase D screens are intentionally untouched and must not be started until the owner approves this pass. No commit, tag, release or version change was made; earlier uncommitted work is preserved.

**Build under review:** Kali Linux, debug build in the relocated target. Launch command:

```sh
/data/Projects/.cargo-target/0xTerm/debug/xterm
```

Rebuild from the repository root with:

```sh
export PATH="$HOME/.cargo/bin:$PATH"
export CARGO_TARGET_DIR=/data/Projects/.cargo-target/0xTerm
CARGO_INCREMENTAL=0 cargo build --locked --offline -p xterm
```

The captures below were produced by `scripts/gui/accept.py --reference` with disposable fixture data, a private `HOME`/XDG tree and Xvfb at 1360 × 870 (760 × 625 for `*-small`). This is a Linux/Xvfb/software-rendering acceptance pass; it is not a Windows acceptance pass and no live Docker/Podman daemon was available.

---

## 1. Why the previous redesign was rejected

The earlier uncommitted pass had good intent but shipped concrete defects:

| Owner defect | Root cause found in code | What changed in Phase C |
| --- | --- | --- |
| Monotone, flat surfaces | Three or four nearly identical gray fills; no surface ladder; cards and page background were hard to tell apart | Explicit surface ladder for both themes: dark rail `#090C12`, canvas `#0E1219`, surface `#171D28`, card `#1B2331`, raised `#1E2635`, border `#2C3648`, border-strong `#3E4E68`, field `#0B0F16`. Light: canvas `#F3F6FA`, rail `#E8EDF5`, surface/raised `#FFFFFF`, card `#FAFCFF`, border `#D5DEEA`, field `#FFFFFF`. Panels, cards, fields and table headers now have clearly different steps. |
| Blending controls | Buttons, fields and tabs shared the same fill and border; selected and idle controls looked alike | Single primary action is solid blue `#3B6FE8` with white label in both themes. Muted/secondary controls use the control fill; active tab is lifted on a bordered track (`reference::tabs`); focus outlines use the blue link tone; amber and red are reserved for warning/error. |
| Tiny text and buttons | `reference::style` was only re-applied inside the containers/dialog branch, so most screens still rendered the old 14 pt body style; button padding was tight | Unified global type scale in `design::style`: title 26, section 20, body 16, button 15, meta 14, small 13, monospace 14. `reference::style` now re-asserts the scale safely after nested containers. Primary buttons are 34 px high with 14 × 7 padding in the global style and matching explicit radius. |
| Pill-shaped controls everywhere | Old `RADIUS_CONTROL = 4` was being mixed with inconsistent larger radii, and some segmented controls used full pills | Consistent radii: control 6, panel 10, dialog 12, table header/rows 6. No pill controls remain on the five screens. |
| Arbitrary layouts, crowding, excess empty space | Everything used one dense vertical stack; forms had no width constraint; Containers column widths collapsed; narrow toolbar controls overlapped | Shared layout primitives: `reference::pair` for directory + inspector (stacks below threshold), `reference::panel(raised)` for page-attached vs raised cards, `reference::form` to constrain long forms, `reference::actions` for primary/secondary ordering, `reference::row` for 60 px list rows with selection bar and focus ring. Containers is an allocated-column table with narrow-width column reduction. Hosts toolbar wraps into two rows below 880 px instead of overlapping. |
| Weak action hierarchy | Generate/Import/Create/Restore buttons sat beside unrelated secondary actions with equal weight | Exactly one blue primary action per task area: `+ New host` (Hosts), `Generate key` / `Import key file` (Keychain), `Connect SFTP` (SFTP disconnected, disabled with exact reason when key is missing), `Create` (Containers), `+ Create backup` / `Verify and preview` / `Create automatic backup now` (Backups). Destructive restore and delete use red text/stroke, not primary blue. |
| Identical generic forms | Every form reused the same undifferentiated text fields and column widths | Forms are now task-specific: Hosts inspector separates connection, authentication and lifecycle actions from quiet metadata rows; Keychain separates generation, import, deploy and export and shows properties/fingerprint/expandable public key; Backups separates history, create, automatic schedule and restore views into exclusive tabs; SFTP splits local and remote panes with a specific missing-key warning. |

---

## 2. Design-system summary

Implemented in `src/app/design.rs` (tokens, theme palettes, global egui style, motion, toasts) and `src/app/reference.rs` (layout primitives used by the reference screens). Styling, layout and screen logic stay separate: screens compose primitives; primitives read tokens through `design::Ink::of(ui)`.

### Tokens

- **Type scale:** `TITLE 26`, `SECTION 20`, `BODY 16`, `BUTTON 15`, `META 14`, `SMALL 13`, `MONO 14`. Monospace is used for addresses, fingerprints, paths and technical values.
- **Radii:** control 6, panel 10, dialog 12.
- **Spacing rhythm:** 4 / 8 / 12 / 16 / 24 / 32; panel inset 16; row height 60 in lists; table rows 46.
- **Primary action blue:** `#3B6FE8` (hover/active states remain distinct without changing hue), white label, border `#6C96F8`. Blue is the only action color.
- **Mint/accent:** `#5EDCBF` (dark) / `#0F766E` (light) reserved for live status, brand marks and links/selection accents.
- **Semantic:** amber `#F0C069` / `#9A5B06` for warnings; red `#F87171` / `#C0392B` for errors and destructive actions.
- **State fills:** selected `#243B63` dark / `#D3E4FF` light; hover `#232D3F` / `#E7EEF8`; control `#263042` / `#E9EFF7`; field `#0B0F16` / `#FFFFFF`.

### Primitives

- `reference::page`-level pieces: `section`, `property`, `caption`, `status` dot, `tabs` segmented control, `row` list row with accent bar/focus ring/context menu, `panel(raised)`, `pair` responsive two-column layout, `field`, `form`, `actions`.
- `design::card`, `design::primary_button`, `design::badge`, `design::empty`, `design::Motion` (reduced-motion aware reveal/hover; 0 ms when `reduce_motion`, battery saver, compatibility mode or unfocused).
- Existing shell, terminal, navigation rail, keyboard dispatcher, dialogs and toast handling are preserved.

---

## 3. Screen-by-screen outcome

### Hosts

- Toolbar: primary `+ New host`, search, right-side sort (`Name A–Z` / `Recent first`), favorites toggle, `List` / `Cards` segmented switch. Below 880 px the sort/favorites/view group wraps to a second row so nothing overlaps (captured at 760 × 625).
- Directory and inspector are separate raised/surface panels. The list uses 60 px rows with selected accent bar and monospace address line. Inspector shows status dot, name, address, Connect / SFTP / Split / Edit action bar, then quiet property rows (Authentication, Folder, Tags, Notes), then secondary utility buttons.
- `directory.png`, `directory-small.png`, `directory-light.png`, `identity-related` host context fixtures in `--visual`.

### Keychain

- Header separates `Generate key` (primary), `Import key` (secondary) and the quiet `OpenSSH identities` explanation.
- Identities panel is a searchable surface panel; inspector is a raised panel with segmented `Details / Deploy / Export`, property rows for fingerprint and linked hosts, expandable public key in monospace, favorite/copy actions, and `Remove…` below a separator in danger styling.
- Generation/import forms are width-constrained inside the inspector with primary + `Cancel` action rows. Empty inspector explains the next step instead of rendering a mostly blank form.
- Captures: `keychain-empty.png`, `identity.png`, `import-form.png`, `identity-light.png`. The reference script generates an Ed25519 key and asserts `keys.json` contains `key_type == "ED25519"`.

### SFTP

- Fixed the run-together "File transfer" header: now a muted label plus hint line.
- Disconnected state is the useful first state: local pane always shows real local files; remote pane is a raised connect card with host selector, Address property, Authentication or amber `Private key required` warning, and `Connect SFTP` (disabled when that exact key file is missing/blank) plus `Edit host`. The raw `"No such file or directory (os error 2)"` came from attempting to resolve/read an empty or missing private-key path through a generic file error. `sftpnet::private_key_path` now validates and explains an empty key, a directory, an unreachable path and a non-absolute path, with a unit test for those cases; the form also refuses to submit the missing-key state and states the fix inline without altering saved credentials.
- Toolbar has filter field, hidden toggle, parallel count and segmented sort (`Name` / `Size`).
- Fixed a real overflow found during screenshot review: the remote card previously expanded past the window by ~20 px because inner width calculations were based on the outer pair width. Both panes now size from their own available inner width; `missing-key.png` and `missing-key-light.png` stay inside the 1360 px content area with equal 16 px gutters.
- Local and remote panes scroll independently; paired layout stacks below threshold. Connected-state transfer behavior is preserved from v1.0.8 and remains covered by the existing GUI/unit suites; this fixture pass only recaptures the disconnected/missing-key state.

### Containers

- Engine status card shows each engine with a semantic dot: mint `Connected`, amber `Daemon unavailable`, muted `Not installed`, with diagnostics on hover. The old string has been replaced with a compact status row; missing-engine hint remains.
- Header: segmented `Containers / Images`, primary `Create`, secondary `Refresh`; search field with margin, live running/total counts as a status row.
- Table uses allocated column widths (Name / Image / Status / Ports / Uptime / Actions) with 46 px rows, `More` action menu per row, truncation + hover text for long identifiers, and semantic status coloring. Narrow width drops secondary columns (Image/Uptime/Ports) while keeping name, status and actions; identifiers no longer wrap one character per line.
- Captures: `table.png`, `table-small.png`, `table-light.png`, `filter.png`. The fake Docker fixture is test-only; no real engine was available.

### Backups

- Tabs are now a proper segmented control: `Local archives`, `Create`, `Automatic backups`, `Restore`.
- History view: `Backup history` section, archive directory path in monospace, refresh, empty state with explanation and `+ Create backup` / `Open archive…`, archive rows that open the Restore view, and a separate automatic-backups summary card with `Enabled/Disabled` status and `Manage schedule…`.
- Create view: width-constrained form inside a raised panel, explicit step 1 (what to save) and step 2 (destination + archive password/repeat), password guidance, primary `Create backup` (disabled until something is selected) and `Cancel`.
- Automatic backups: description, startup checkbox, interval/keep numeric fields with suffixes, primary `Create automatic backup now`, secondary `Back`. Values persist through the existing settings callback.
- Restore view: width-constrained form with archive path, archive password, primary `Verify and preview`; once previewed, selection checkboxes, caution copy, and a separate danger-styled `Restore selected…` + `Cancel` row. Existing preview-before-confirm flow preserved.
- Captures: `history.png`, `create.png`, `schedule.png`, `restore-form.png`, `history-light.png`.

---

## 4. Before / after evidence

Before images are the unchanged v1.0.8 acceptance gallery in `docs/acceptance/screenshots/` (and the earlier rejected pass in `docs/acceptance/redesign/`). After images are in this folder from the final capture run.

| Screen | Before (v1.0.8) | After (Phase C candidate) |
| --- | --- | --- |
| Hosts | [screenshots/hosts.png](../screenshots/hosts.png) | [directory.png](directory.png) · [directory-light.png](directory-light.png) · [directory-small.png](directory-small.png) |
| Keychain | [screenshots/keychain.png](../screenshots/keychain.png) | [keychain-empty.png](keychain-empty.png) · [identity.png](identity.png) · [import-form.png](import-form.png) · [identity-light.png](identity-light.png) |
| SFTP | [screenshots/sftp.png](../screenshots/sftp.png) | [missing-key.png](missing-key.png) · [missing-key-light.png](missing-key-light.png) |
| Containers | [screenshots/containers.png](../screenshots/containers.png) | [table.png](table.png) · [table-small.png](table-small.png) · [table-light.png](table-light.png) · [filter.png](filter.png) |
| Backups | [screenshots/backup.png](../screenshots/backup.png) | [history.png](history.png) · [history-light.png](history-light.png) · [create.png](create.png) · [schedule.png](schedule.png) · [restore-form.png](restore-form.png) |

All after captures use English labels because the fixture sets `appearance.english = true`; Russian labels are implemented in the same code paths as `tr(…)` pairs and were exercised by the earlier `--visual` Russian pass. The earlier rejected-pass images remain in `docs/acceptance/redesign/` for comparison.

---

## 5. Functional verification

Run on the final working tree (latest clippy fix + rustfmt):

| Check | Command | Result |
| --- | --- | --- |
| Formatting | `cargo fmt --all -- --check` | clean |
| Lint | `CARGO_INCREMENTAL=0 cargo clippy --workspace --all-targets --locked --offline -- -D warnings` | clean (only upstream `russh` future-incompat note) |
| Workspace tests | `CARGO_INCREMENTAL=0 cargo test --workspace --locked --offline` | `xterm` 98 passed / 0 failed / 5 ignored; `xterm-core` 5 passed; `xterm` integration 3 passed; workspace crate tests 4 passed; all other crates 0 failed |
| Reference GUI capture | `PYTHONPATH=/data/Projects/.cargo-target/0xTerm/qa-python python3 scripts/gui/accept.py --reference` | completed; evidence `/data/Projects/.cargo-target/0xTerm/gui-kdzm0rrv` (screenshots copied here) |
| GUI capture assertions | same run | Ed25519 key generated and present in `keys.json`; fixture `ssh.json` unchanged after navigating SFTP, Containers and Backups views (before/after byte comparison) |

The reference GUI script navigates with real injected input: opens Hosts, uses Keychain to fill and save a generated key, opens SFTP disconnected state, switches to Containers, types a filter, resizes to 760 × 625, opens Backups tabs, then relaunches in light theme and repeats the core views. It is a smoke/visual acceptance script, not an exhaustive click test; existing v1.0.8 tests and GUI suites (`--management`, `--visual`) remain the functional regression base.

---

## 6. Performance measurements (same Kali host, debug build)

Measured on the final working tree in an isolated temporary config directory using the existing ignored probes. Values are from one run; host load, CPU frequency and disk cache are uncontrolled, so treat them as a spot check rather than a benchmark.

CPU per frame (`workspace_timing`, 100 frames, milliseconds median / p95 / p99, 900 × 620):

| Workspace | Measured now | Previous Phase C draft |
| --- | --- | --- |
| Terminal | 2.474 / 2.954 / 3.391 | 2.436 / 2.886 / 3.065 |
| Hosts, 1,000 records | 4.868 / 5.493 / 5.771 | 5.649 / 6.443 / 6.812 |
| Settings | 4.736 / 5.379 / 5.970 | 4.698 / 6.175 / 8.004 |
| Shell profiles | 4.136 / 4.648 / 5.135 | 4.114 / 4.921 / 5.577 |

Terminal/core render probe (`perf::workload`): median frame time `0.166 / 0.548 / 1.589 ms` across empty / normal / long-line text; median cache-rebuild time `0.602 / 1.544 / 3.121 ms`; PTY echo `66.9 / 83.7 µs` p50/p95; 50,000-line flood `843 ms`; RSS delta `31,912 KiB`, peak `72,600 KiB`. This probe measures the terminal path and is independent of the workspace chrome; no regression claim beyond these samples is made.

Reduced motion: `design::motion` returns false when `reduce_motion`, battery saver, compatibility mode or unfocused window applies; hover/tab/reveal easing is then 0 ms. No animation runs while idle and terminal output has no transition. The earlier `--idle`/launch/close measurements in `docs/acceptance/redesign/README.md` were not re-run in this pass and remain the reference for shell startup/idle behavior.

---

## 7. Known limitations and non-goals

- **Phase D not started:** Snippets, Port Forwarding, Shell Profiles, Logs, Settings, Workspaces, Updates and Diagnostics still use the previous layout. This is not a whole-app redesign.
- **Windows not verified here:** no Windows runtime was available in this Linux sandbox. Owner Windows validation is still required.
- **No live container runtime:** Containers is verified with the existing fake-docker fixture (`--reference`), not a real Docker/Podman daemon.
- **SFTP connected state not recaptured:** this pass recaptures the redesigned disconnected/missing-key state; upload/download and conflict-dialog behavior still rely on the v1.0.8/earlier acceptance coverage.
- **Screenshot language:** new captures are English; Russian strings exist for all added labels (`tr(…)` pairs) but were not all recaptured in this run.
- **Narrow-width Hosts:** at 760 px the directory stacks above the inspector so the inspector requires scrolling; the toolbar no longer overlaps.
- **Empty Keychain inspector:** the empty state is explanatory copy plus the top primary/secondary buttons rather than additional embedded buttons; acceptable for Phase C but can be tightened if the owner wants the empty panel itself action-bearing.
- **Light theme token choices** were checked visually in dark and light, but no contrast analyzer was run.

---

## 8. Owner acceptance checklist

Please review the captures and the running binary against your original defects, then reply with approval or requested changes before Phase D:

- [ ] Surfaces are visibly separated (page / panel / raised card / fields / table) in dark and light.
- [ ] Primary action hierarchy is clear and single-blue; secondary actions are quiet; destructive actions are red and not primary.
- [ ] Text sizes and button padding are comfortable and consistent across all five screens (16 pt body, 15 pt buttons, 14 pt metadata).
- [ ] Controls are subtly rounded (6 / 10 / 12), with no pill-shaped controls.
- [ ] Hosts: directory + inspector are distinct; narrow toolbar wraps cleanly; Keychain is reachable from Hosts.
- [ ] Keychain: generate/import/deploy/export/delete are separated; inspector is readable; empty state explains next step.
- [ ] SFTP: disconnected state is useful, local files visible, missing-key reason is clear and prevents connection, card no longer overflows.
- [ ] Containers: real responsive table columns, long identifiers truncate on hover, narrow view keeps name/status/action, no 1-character wrapping.
- [ ] Backups: history / create / automatic / restore are separate views; empty state has next step; forms are constrained; restore requires preview and separate confirmation; automatic schedule controls fit.
- [ ] Existing behavior preserved: keyboard input, snippets, process shutdown, SSH auth, Keychain, SFTP, tunnels, Docker, backup/restore, zoom and existing config.
- [ ] Performance spot checks show no obvious regression on this host.
- [ ] Approval to proceed to Phase D (or list of corrections to make first).

**Blocked pending this feedback:** Phase D screens and any commit/release action. No commits, pushes, tags, version bumps or installer packaging were performed.
