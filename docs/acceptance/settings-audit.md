# 0xTerm v1.0.10 — Settings functionality audit

Local Liquid Glass / updater / SFTP iteration. Version remains **1.0.10**; no
commit, push, tag or release was performed. Persistence uses `preferences.json`
(atomic writes, `#[serde(default)]` backward compatible), `session.json`,
`updates-history.json`, `sftp.json`, workspace files and the vault / Keychain.
"Live" = draft preview in the running window; "Save" = committed by the
Settings **Save** button (Cancel reverts).

Classification: **Verified** = consumer present and covered by unit or GUI
automation; **Implemented** = consumer present and exercised manually;
**Partial** = platform/visual approximation or incomplete translation;
**Unsupported** = honestly disabled/absent; **Legacy** = stored compatibility
field without a UI control.

## Appearance (Settings → Appearance)

| Control | Field | Default | Consumer / effect | Restart | Class |
|---|---|---|---|---|---|
| Appearance material Solid / Liquid Glass | `appearance.appearance_mode` | Solid | `design::set_glass`, `Ink::of`, `paint_glass_backdrop`, Windows DWM backdrop hint | No | Verified (serde test, gallery) |
| Glass intensity | `appearance.glass_intensity` | 60 | tint + backdrop light pools | No | Verified (rendered) |
| Surface opacity | `appearance.surface_opacity` | 84, 60–100 | alpha of rail/surfaces/controls over backdrop | No | Verified (rendered) |
| Material softness | `appearance.blur_intensity` | 50 | adjusts painted glass tint/softness; not a Gaussian blur | No | Partial: Windows DWM Acrylic hint only; Linux painted material fallback (stated in UI) |
| Performance fallback | `appearance.glass_fallback` | false | disables translucency, opaque surfaces | No | Verified |
| Application theme gallery | `appearance.app_theme` | Junction | 11 live miniature theme cards (sidebar, panel, token colors, swatches); `design::set_theme` + live `configure_style` | No | Verified (gallery + `--settings-audit` live preview/save/restart) |
| Custom primary accent | `appearance.custom_accent` | none | `with_accent` tokens, live | No | Verified |
| Theme export / import JSON | appearance + terminal theme | n/a | atomic file write / applied live | No | Implemented |
| Terminal palette gallery + preview | `theme` (`colors::Scheme`) | Midnight | 18 terminal palette cards with ANSI prompt previews/swatches; actual-font preview; `Pane.scheme` resolves ANSI/truecolor | Save | Verified (gallery screenshots; terminal palettes preserved) |
| UI font | `appearance.ui_font` | bundled Carlito | `chrome::hooks` rebuilds egui font families; live draft preview with Cyrillic/ASCII sample; Cancel restores saved font | Save | Verified (rendered + code) |
| Terminal font | `appearance.font_family` | bundled Fira Code | `chrome::hooks` sets terminal family; terminal preview line uses actual selected family/palette/size | Save | Verified (rendered) |
| Font size | `appearance.font` | 15, 8–32 | `pane.font_size` / `base_font` every frame | Live | Verified |
| Line height | `appearance.line_height` | 100, 100–180% | `pane.line_height`; terminal row metrics | Live | Verified |
| Independent zoom per tab | `appearance.tab_zoom` | true | zoom shortcut applies to active tab only when enabled | No | Verified |

## Interface (Settings → Interface)

| Control | Field | Default | Consumer / effect | Restart | Class |
|---|---|---|---|---|---|
| Language Русский/English | `appearance.english` | false | UI labels, page titles, editor titles; some secondary strings remain Russian | Save | Partial (mixed-language debt remains in some secondary views) |
| UI theme mode Dark/System/Light | `appearance.theme_mode` | Dark | `configure_style` theme preference | Live | Verified |
| Density | `appearance.density` | Comfortable | `style_for` compact spacing in `configure_style` | Save | Verified |
| Interface scale | `appearance.ui_scale` | 100, 75–200 | `ctx.set_zoom_factor` (DPI-aware) | Live | Verified |
| Follow system DPI | `appearance.follow_dpi` | true | scale divisor in `app.rs` | Live | Verified |
| Sidebar | `appearance.sidebar` | true | left navigation rail; toggle also on header | Live | Verified |
| Status bar | `appearance.status` | true | bottom status panel | Live | Verified |
| Reduce motion | `appearance.reduce_motion` | false | `design::motion`, `Motion::begin`, disables glass motion/reveal | Save | Verified (unit test) |
| Animation intensity | `appearance.animation_intensity` | 100, 0–100% | `Motion::begin` animation duration; 0 disables transitions | Save | Verified |
| Shortcut editor | `bindings` | defaults | responsive cards, capture/edit/remove/reset, conflict rejection, search, category, localized titles | Save | Verified (unit replace/conflict/lookup + GUI layout + main suite shortcut execution) |

## Terminal (Settings → Terminal)

| Control | Field | Default | Consumer / effect | Restart | Class |
|---|---|---|---|---|---|
| History lines for new panes | `appearance.scrollback` | 10000 (100–10000) | `hooks` publishes scrollback; new panes only; existing never truncated | New panes | Verified |
| Confirm all pastes | `appearance.confirm` | false | `pane.confirm_all`; paste confirmation modal | Live | Verified |
| Command Blocks hooks | `appearance.hooks` | true | `disable_hooks` temp; prompt hook injection | New panes | Verified |
| Optional semantic hints | `appearance.semantic_hints` | false | `render`: tints default-fg IP/URL/path tokens only; never explicit ANSI/truecolor or terminal bytes | Save | Verified (unit tests) |
| Persistence after restart | whole `Appearance`/`Preferences` | defaults | atomic `preferences.json`, serde backward compatible | n/a | Verified (`--settings-audit`: choose Liquid Glass + Graphite, Save, relaunch, prefs/UI retained) |
| Open after saving buttons | n/a | n/a | save + switch workspace | n/a | Implemented |

## System (Settings → System)

| Control | Field | Default | Consumer / effect | Restart | Class |
|---|---|---|---|---|---|
| Close behavior Ask/Detach/Stop | `appearance.close_behavior` | Ask | `app.rs` close-requested handler | Live | Verified (GUI shutdown test) |
| Performance mode | `appearance.performance` | Automatic | `management::set_performance_mode`, motion, glass fallback, battery/remote adaptation | Live | Verified |
| Battery Saver history cap | `appearance.battery_saver_scrollback` | false | caps NEW panes to 2000 lines when Battery Saver active | New panes | Verified |
| Diagnostics readouts | n/a | n/a | local CPU/RSS/frame/daemon metrics, refresh button | n/a | Verified |

## Updates workspace (Settings-like controls)

| Control | Field | Default | Consumer / effect | Restart | Class |
|---|---|---|---|---|---|
| Release channel Stable/Preview | `updates.channel` | Stable | `find_candidate` channel filter | No | Verified |
| Check automatically / interval | `updates.auto`, `every_hours` | true / 24 | `schedule_auto_check` background thread (30 s initial, then period) | No | Implemented |
| Auto-download verified update | `updates.auto_download` | false | `poll` starts verified download after check | No | Implemented |
| Install verified update on exit | `updates.install_on_exit` | false | arm plan; `finish_pending_update` spawns staged helper | No | Implemented; real Windows GUI acceptance pending |

## Backup, Logs, SFTP, Hosts and Keychain

| Area / control | Field | Default | Consumer / effect | Class |
|---|---|---|---|---|
| Backup automatic on startup | `backup.auto` | false | `app.rs` startup thread calls `backup::auto_backup` | Implemented (GUI management test) |
| Backup interval / keep count | `backup.every_days`, `keep` | 7 / 5 | pruning/throttling in `backup::auto_backup` | Verified (unit + GUI) |
| Backup manual create/restore/encrypt | n/a | n/a | archive create/open/preview/restore + password | Verified (GUI) |
| Activity log enable/categories/retention | `activity.*` | off / 30 days | `logging::activity` category gate + prune older than retention | Verified |
| Logs filters/export/diagnostic report | n/a | n/a | renderer/log redaction/export; never includes secrets or terminal output | Verified (GUI) |
| SFTP hidden files | `sftp.json.show_hidden` | true | listing filter | Verified |
| SFTP split divider | `sftp.json.split_ratio` | 0.5 | resizable divider, persisted | Verified |
| SFTP local/remote remembered paths | `sftp.json.local_path`, `remote_paths` | Home/Documents | persisted navigation, never credentials | Verified (unit + GUI) |
| SFTP parallel transfers | in-memory `parallel` 1–4 | 2 | worker semaphore | Implemented |
| SFTP auth choices / save to host | host `auth` + vault/Keychain | host config | saved/temporary password, imported key, key file, agent; never logged | Verified (Keychain GUI + unit) |
| Terminal palette independence | `theme` | Midnight | separate from application theme; ANSI/truecolor untouched | Verified |

## Legacy / non-UI fields

`appearance.compact_rail` is internal sidebar state (toggled by the header /
shortcut, persisted). `appearance.snippet_confirm` is retained for preference
compatibility; the visible UI has no dummy control and snippet Run always asks
for confirmation as verified in the GUI suite.
