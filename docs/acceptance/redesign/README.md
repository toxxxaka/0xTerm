# 0xTerm desktop redesign

Local changes against v1.0.8. The [previous gallery](../screenshots/) is unchanged. The new captures use disposable data and loopback connections.

| Workflow | Before | Current |
| --- | --- | --- |
| Navigation and hosts | [Hosts](../screenshots/hosts.png) | [Grid](hosts-dark.png) · [Light, Russian](hosts-light.png) · [Compact](narrow.png) · [Editor](editor.png) |
| Terminal | [Snippets](../screenshots/snippets.png) | [Snippets](snippets.png) · [Parameters](parameters.png) · [Run](run.png) · [Close](confirm.png) |
| SSH | [Keys](../screenshots/keychain.png) | [Keychain](keychain.png) · [Deployment](deployment.png) · [Tunnels](tunnels.png) |
| Files | [SFTP](../screenshots/sftp.png) | [Transfer](sftp.png) · [Conflict](conflict.png) |
| Settings | [Settings](../screenshots/settings.png) | [Dark](settings-dark.png) · [Light](settings-light.png) · [Shells](shells.png) |
| Tools | [Logs](../screenshots/logs.png) | [Logs](logs.png) · [Containers](containers.png) · [Updates](updates.png) · [Backups](backup.png) |
| Sessions | [Workspaces](../screenshots/spaces.png) | [Workspaces](spaces.png) · [Projects](projects.png) · [Tasks](tasks.png) · [Daemon](daemon.png) |

## Interaction and performance

Use the logo to collapse or expand the navigation rail. The existing sidebar shortcut hides it completely. Narrow windows automatically use the rail. Settings → Interface controls motion, density and theme independently of terminal zoom. The terminal keeps its own color scheme even in a light workspace.

The design draws on [Termius for Windows](https://www.termius.com/free-ssh-client-for-windows) for host and file workflows, [Linear](https://linear.app/changelog/2024-03-20-new-linear-ui) for grouping and hierarchy, and [Windows animation guidance](https://learn.microsoft.com/en-us/windows/win32/uxguide/vis-animations) for motion. Icons are drawn in Rust. Hover and tab feedback use 110 ms easing. Workspace and dialog content enters over 150 ms. Terminal text has no transition.

The prior host view built every card on every pass. The new view caches the filtered order and lays out visible rows. Snippets use the same strategy. SFTP directory scans on the local side and container engine discovery run off the UI thread. The palette keeps a snapshot while open. Shell discovery refreshes when reopening the page or changing a profile. Reopen these views to see external changes.

## Reproduction on Linux

Run from the repository root with the relocated target mounted. Keep the executable in place during SSH tests because it doubles as the askpass helper. Run one GUI scenario at a time because they share loopback ports. Dependencies include Xvfb, xclip, setxkbmap, python-xlib, Pillow and asyncssh. The local test environment has Python dependencies under target/qa-python.

```sh
export CARGO_TARGET_DIR=/data/Projects/.cargo-target/0xTerm
test "$(realpath target)" = "$CARGO_TARGET_DIR" && test "$(findmnt -n -o TARGET -T target)" = /data || exit 1
cargo build --locked --offline --workspace
export PYTHONPATH="$PWD/target/qa-python"
python3 scripts/gui/accept.py
python3 scripts/gui/accept.py --management
python3 scripts/gui/accept.py --visual
python3 scripts/gui/accept.py --timing
python3 scripts/gui/accept.py --idle
(
    export XDG_CONFIG_HOME="$(mktemp -d "$CARGO_TARGET_DIR/bench.XXXXXXXX")"
    export XDG_STATE_HOME="$XDG_CONFIG_HOME" XDG_RUNTIME_DIR="$XDG_CONFIG_HOME"
    cargo test --locked --offline -p xterm --bin xterm workspace_timing -- --ignored --nocapture
    cargo test --locked --offline -p xterm --bin xterm perf::workload -- --ignored --nocapture
)
```

## Local evidence

Kali Linux under RustRover Flatpak, i7-3630QM, Rust 1.100.1, debug build, Xvfb 1440 × 960 and software rendering. No Windows machine or real display timing was used. [Samples](samples.json) include the initial redesign (nav-after), a subsequent test of the navigation pass (nav-end), and the final build (nav-measured). Test runs were sequential for the final timings. Host load, CPU frequency and disk cache were uncontrolled.

The CPU probe ran 100 egui frames after five warmups at 900 × 620. Values in milliseconds are median / p95 / p99. They include app and layout work but exclude GPU rendering and presentation.

| Workspace | Baseline | Updated |
| --- | --- | --- |
| Terminal | 3.180 / 5.216 / 5.292 | 2.436 / 2.886 / 3.065 |
| Hosts, 1,000 records | 457.656 / 565.664 / 635.804 | 5.649 / 6.443 / 6.812 |
| Settings | 6.238 / 6.881 / 7.122 | 4.698 / 6.175 / 8.004 |
| Shell profiles | 4.357 / 4.959 / 5.541 | 4.114 / 4.921 / 5.577 |

Settings p99 rose despite a faster median. The PTY probe during development measured median / p95 echo of 74 / 97 µs before and 69 / 88 µs after. Flooding 50,000 lines took 632 and 664 ms respectively. These single workload runs do not establish a throughput improvement.

The separate XTEST probe covers 12 shortcut presses per view. It polls a region of the window for the first changed pixels at approximately 2 ms intervals. It uses two tabs and an empty host list. Median times in milliseconds include X server and software renderer overhead. They do not measure display scanout. Immediate relayout after navigation skips rendering the stale scene while retaining the existing event-consumption rules.

| Shortcut destination | Baseline | First redesign | Final |
| --- | ---: | ---: | ---: |
| Hosts | 38.5 | 77.85 | 55.15 |
| Settings | 51.1 | 88.2 | 63.45 |
| Close dialog | 41.1 | 57.75 | 53.75 |
| Previous tab | 28.8 | 53.75 | 39.55 |

The stale-frame change helped the intermediate design. Final response times still trail baseline on this host. Ten warm binary launches with new profiles also showed variability. The sample columns below match the launch arrays in samples.json. CPU measures user and system ticks for the GUI alone across two idle seconds. One tick is about 0.5 percentage points. Individual samples reached 0.5%.

| Launch and idle medians | Previous run | Final |
| --- | ---: | ---: |
| Window mapped | 299 ms | 467.5 ms |
| First shell command completed | 432 ms | 597 ms |
| Idle GUI CPU | 0% | 0% |
| GUI resident memory | 141,926 KiB | 142,290 KiB |
| Close to process exit and socket removal | 116 ms | 116.5 ms |

The final window times ranged from 292 to 526 ms. No cause has been established for the startup regression. Repeat on native hardware before judging fluidity.

With REDUCE_MOTION=1 the same first-change medians were 58.75, 71.1, 55.9 and 42.55 ms respectively. Disabling motion alone did not recover the earlier timings.

## Verification and limits

Formatting and strict workspace Clippy passed. Workspace tests recorded 107 passes, zero failures and five ignored manual probes. The frame and PTY probes were invoked separately.

The Linux GUI suite injected native X11 keyboard and mouse events against the development binary. It verified ordinary typing, layout changes, confirmation and cancellation, zoom, clipboard and PTY snippet actions, host editing, saved password restart, key generation and import, fixture deployment and authentication, tunnel payloads, SFTP download, upload and conflict resolution, report export, shell launch, retained sessions and shutdown. The isolated SSH fixture simulates writing authorized_keys. The management suite exercised backup and selective restore, background tasks, project and workspace navigation and daemon stop. The container screenshot shows the missing-engine state only.

Visual review covered English dark and Russian light workspaces, compact navigation, and sizes from 670 × 490 to 1280 × 840. Some editor and task text still uses a single language. The gallery does not cover every theme, dialog or state. Command previews remain plain monospace. No new syntax-aware highlighter was added. Large concurrent transfers, continuously changing logs, multi-session GPU load, real container engines and battery drain remain unmeasured.

Windows changes use native DWM titlebar theme updates and the system animation preference. They preserve the existing renderer selection and frame controls. No Windows compilation or hardware testing was performed. Windows bundled OpenSSH, IME, native DPI changes, Snap, high refresh rates, RDP, GPU frame pacing and shutdown remain owner checks. Cargo reported a future compatibility warning in russh 0.54.5.

## Owner checks

1. Toggle the logo, resize across the compact threshold and switch tabs while output is flowing.
2. Check both themes and reduced motion in Settings. Move the window between monitors.
3. Type paths and Russian text, zoom the terminal, then cancel and confirm a tab close.
4. Insert a literal Docker template and verify the destination before running it.
5. Connect to a test host, transfer a file, check tunnel status and exit with session shutdown.
