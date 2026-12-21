# Performance benchmark report — 0xTerm v1.0.7

This report records measurements that were actually executed and distinguishes
them from historical or unverified claims. The benchmark is reproducible from
the repository with the manual `perf::workload` probe.

## Test environment and method

- Host: Linux x86_64 (Kali kernel `7.1.5+kali-amd64`, Freedesktop SDK 26.08),
  Intel Core i7-3630QM (4 cores / 8 threads, 2.40 GHz), 15 GiB RAM.
- Toolchain: `rustc 1.100.1` / `cargo 1.100.1`, release profile with thin LTO.
- The probe uses a 120 × 40 terminal grid, a real PTY, the Unix-socket daemon
  transport and the client terminal engine in one process; it is not a
  separate GUI/window/compositor measurement. Frame measurements cover egui
  frame construction + tessellation.
- Input latency is one byte written to `cat` in raw mode until the client grid
  revision updates. The flood workload streams ASCII through a PTY and
  verifies the final line.

Command:

```sh
cargo test --release --locked -p xterm perf::workload -- --ignored --nocapture
```

The benchmark module compiles on Linux, Windows and macOS: frame grid
construction/tessellation and parser measurements run on all desktop targets;
real PTY echo/flood probes are Unix-only because they need `stty`, `cat`,
`yes`, `head` and `/tmp`. **No Windows performance numbers are claimed in this
report** because no Windows 11 test host was available for this release.

## v1.0.10 results — NULL Identity & Crimson Edition (no runtime-path rewrite)

Measured on the same Linux x86_64 host with the glibc 2.35-compatible release
binary (`/data/Projects/.cargo-target/0xTerm-glibc235/release/xterm`). v1.0.10
changes branding, palette tokens and Windows chrome on top of the existing
event-driven architecture; no new polling or blocking loops were introduced.

| Probe | Result |
| --- | --- |
| Cached frame empty / 33-char / 108-char, µs | 9.7 / 82.6 / 209.6 |
| Rebuild frame empty / 33-char / 108-char, µs | 50.7 / 211.3 / 429.3 |
| PTY echo median / p95, µs | 59.2 / 161.7 |
| 50,000-line flood, ms | 133 |
| RSS growth while printing / peak, KiB | 31,608 / 52,380 |
| GUI timing median (hosts / settings / dialog / tabs), ms | 16.9 / 17.5 / 18.4 / 13.7 |
| Warm window start median / max, ms | 317.5 / 922 |
| Warm command median / max, ms | 419.5 / 1041 |
| Idle GUI CPU median / max, % | 0.0 / 0.5 |
| GUI RSS median, KiB | 114,186 |
| Exit to process gone median, ms | 116 |

These are single-session Linux/Xvfb measurements and include run-to-run noise
(the frame numbers differ from the v1.0.7 table partly because the host was
busy during builds); they are recorded as a baseline, not as a speedup claim.
Windows 11 performance remains unverified without physical hardware.

## v1.0.7 results — same workloads before/after the wakeup-coalescing change

Both runs were executed on this host within one day, single process each.
Median of 90+ samples per cell after warm-up (10 discarded).

| Measurement | before (v1.0.6 tree) | after (v1.0.7) | change |
| --- | ---: | ---: | --- |
| Cached frame, empty grid, µs | 12.6 | 9.7 | −23.2% |
| Cached frame, 33-char rows, µs | 53.4 | 47.1 | −11.8% |
| Cached frame, 108-char rows, µs | 114.5 | 108.3 | −5.4% |
| Rebuild frame, empty grid, µs | 61.9 | 47.3 | **−23.6%** |
| Rebuild frame, 33-char rows, µs | 138.6 | 122.0 | −12.0% |
| Rebuild frame, 108-char rows, µs | 248.5 | 248.3 | −0.1% (unchanged) |
| PTY echo median, µs | 44.5 | 50.8 | +14% (within run-to-run noise) |
| PTY echo p95, µs | 79.2 | 77.7 | −1.9% (noise) |
| 50,000 lines, ms | 107 | 108 | unchanged |
| RSS growth while printing, KiB | 31,704 | 31,928 | +0.7% (noise) |
| Peak RSS, KiB | 52,188 | 52,268 | +0.2% (noise) |

Note: the correct characterization of the empty-grid rebuild improvement is
**23.6% less time** (61.9 µs → 47.3 µs), which is equivalent to about 31%
more rebuild throughput. Earlier drafts of this report that said "15%"
were wrong.

The intended effect of the change is not raw frame time but **fewer UI
wakeups during heavy output**: repaint requests coalesce when they arrive
faster than 4 ms apart, with a trailing repaint guaranteeing the final chunk
is rendered. Minimized windows are limited to ~4 wakeups/s while sessions,
SSH and transfers keep running.

## Historical results — v1.0.1 cycle

Median of five runs on the environment above (baseline commit `ab1c930`).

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

## What changed in v1.0.7

- **Output wakeup coalescing** (`src/terminal.rs`): reader threads coalesce
  `request_repaint` calls arriving faster than 4 ms apart and schedule a
  trailing repaint, reducing egui wakeups and partial re-renders during heavy
  output streams.
- **Minimized window limits**: while the window is minimized, reader threads
  request repaints at most ~4×/second; background sessions, SSH connections,
  transfers and the daemon are unaffected.
- **Battery Saver**: background polling is reduced (existing behavior) and
  the optional history limit for *new* panes is now an explicit, opt-in
  setting; existing scrollback is never truncated silently.
- **Daemon stale-lock recovery** (`src/ipc.rs`): a daemon lock orphaned by a
  crashed session no longer permanently blocks startup. Recovery only fires
  when the IPC socket does not answer (checked with retries) and the lock
  file's flock is held by a dead owner.

## Limitations

- Measurements are from a Linux x86_64 laptop-class CPU and do not establish
  Windows 11, Remote Desktop, VM, GPU-device-loss, high-DPI or multi-monitor
  performance. Windows CI (GitHub Actions windows-latest) compiles and
  smoke-tests the release, but the mandatory clean Windows 11 validation
  remains a release gate.
- Echo/flood/RSS differences between the v1.0.7 runs are within run-to-run
  noise and are not presented as speedups.
- Peak memory covers the test process only, not a real GPU driver or window.
