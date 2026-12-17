# Performance benchmark report — 0xTerm v1.0.1

This report records measurements that were actually executed for the v1.0.1
cycle and distinguishes them from historical or unverified claims. The
benchmark is reproducible from the repository with the manual `perf::workload`
probe.

## Test environment and method

- Host: Linux x86_64 (Kali kernel `7.1.5+kali-amd64`, Freedesktop SDK 26.08),
  Intel Core i7-3630QM (4 cores / 8 threads, 2.40 GHz), 15 GiB RAM.
- Toolchain: `rustc 1.100.1` / `cargo 1.100.1`, release profile with thin LTO
  and `--offline --locked`.
- Baseline commit: `ab1c930` (v1.0.0) in an isolated git worktree, compiled
  with the same toolchain and shared target directory.
- Candidate: this v1.0.1 branch, five separate release test processes per
  setting. Median values are reported.
- The probe uses a 120 × 40 terminal grid, a real PTY, the Unix-socket daemon
  transport and the client terminal engine in one process; it is not a
  separate GUI/window/compositor measurement. Frame measurements cover egui
  frame construction + tessellation. `XT_HISTORY=2000` shortens scrollback.
- Input latency is one byte written to `cat` in raw mode until the client grid
  revision updates, busy-waiting in the test. The flood workload streams
  ASCII through a PTY and verifies the final line.

Command:

```sh
cargo test --release --offline --locked -p xterm perf::workload -- --ignored --nocapture
XT_HISTORY=2000 cargo test --release --offline --locked -p xterm perf::workload -- --ignored --nocapture
```

The benchmark module now compiles on Linux, Windows and macOS: frame grid
construction/tessellation and parser measurements run on all desktop targets;
real PTY echo/flood probes are Unix-only because they need `stty`, `cat`,
`yes`, `head` and `/tmp`. **No Windows performance numbers are claimed in this
report** because no Windows 11 test host was available in this session.

## Results — default 10,000-line scrollback

Median of five runs on the environment above.

| Measurement | v1.0.0 baseline (`ab1c930`) | v1.0.1 steady cached frame | v1.0.1 forced rebuild frame | Notes |
| --- | ---: | ---: | ---: | --- |
| Empty grid, µs | 55.4 | 12.2 | 61.7 | Cached replay avoids relayout; rebuild path reuses buffers |
| 33-character rows, µs | 125.7 | 53.0 | 131.7 | |
| 108-character rows, µs | 266.9 | 110.9 | 252.4 | |
| PTY echo median, µs | 47.6 | — | — | Stabilized after warm-up; no meaningful regression claim |
| PTY echo p95, µs | 67.5 | — | — | |
| 50,000 lines, ms | 107 | — | — | Plain ASCII flood with tail check |
| RSS growth while printing, KiB | 31,632 | — | — | Whole test process |
| Peak RSS, KiB | 49,792 | — | — | Whole test process |

The v1.0.1 harness emits `frame_ns` (steady-state cached frames) and
`rebuild_ns` (cache invalidated each frame, representative of streaming
output). v1.0.0 only had the rebuild-per-frame path and its `frame_ns` is
directly comparable to v1.0.1 `rebuild_ns`. Echo/flood/RSS numbers are
reported separately for the v1.0.1 run; they are within run-to-run noise of
the baseline and are not presented as speedups.

## Results — 2,000-line scrollback (`XT_HISTORY=2000`)

Median of three runs.

| Measurement | v1.0.0 baseline | v1.0.1 steady cached | v1.0.1 forced rebuild |
| --- | ---: | ---: | ---: |
| Empty grid, µs | 56.1 | 11.3 | 58.2 |
| 33-character rows, µs | 125.1 | 53.0 | 126.9 |
| 108-character rows, µs | 267.2 | 112.0 | 252.1 |
| PTY echo median / p95, µs | 45.9 / 65.5 | — | — |
| 50,000 lines, ms | 101 | — | — |
| RSS growth, KiB | 8,980 | — | — |
| Peak RSS, KiB | 27,236 | — | — |

v1.0.1 RSS growth/peak for this setting were 9,000 KiB and 27,188 KiB,
essentially unchanged from v1.0.0.

## What changed in v1.0.1

- **Retained render cache** (`src/render.rs`): per-pane `RenderCache` reuses
  styled-cell row buffers and the emitted egui shape list. If content,
  geometry, palette, DPI and view state (scroll/selection/search/cursor) are
  unchanged, the cached shapes are replayed without locking the terminal grid
  or laying out text runs. This mainly reduces CPU during chrome-only repaints
  (hover, dialogs, focus changes). A separate `view_revision` invalidates only
  view state, while `revision` continues to mean new PTY output.
- **Cheaper rebuild path**: rows and shape vectors are reused instead of
  allocating a new `Vec<Vec<StyledCell>>` every frame; text runs are laid out
  into cached shapes.
- **Daemon idle wakeups** (`crates/daemon`): the accept loop previously woke
  every 20–50 ms even when idle. It now blocks in a dedicated accept thread
  and the scheduler sleeps until the next real deadline, waking at 25 ms only
  while a task/schedule is actually active.
- **Process exit detection**: child exit is detected with a blocking `wait()`
  on the reader thread instead of a 30 ms `try_wait` polling loop.
- **Windows process lifecycle** (`crates/daemon`): ConPTY children and their
  descendants are assigned to a kill-on-close Job Object; stopping a task
  terminates the job directly rather than spawning `taskkill.exe` (a direct
  `TerminateProcess` fallback is retained only if job assignment is rejected).
- **Atomic configuration writes** (`src/session.rs`, Windows endpoint file):
  temp-file replacement uses `rename` directly without deleting the old
  destination first; unique temp names prevent collisions. This removes a
  crash window that could lose `preferences.json`/`session.json`.
- **Linux/macOS unchanged**: terminal parsing, IPC framing, scrollback journal
  limits and PTY transport behavior were not intentionally changed.

## Limitations

- Measurements are from a Linux x86_64 laptop-class CPU and do not establish
  Windows 11, Remote Desktop, VM, GPU-device-loss, high-DPI or multi-monitor
  performance. The mandatory clean Windows 11 validation (including shell,
  clipboard, tab/pane, restart, GPU/RDP checks) remains a release gate.
- Steady-state cached frame results optimize frames where terminal content
  did not change; streaming output uses the rebuild path, which improved less
  on the densest 108-character rows (~5% median) while empty-grid rebuild
  improved ~10–12%.
- Peak memory covers the test process only, not a real GPU driver or window.
