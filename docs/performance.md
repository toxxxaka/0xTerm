# Linux performance profiling

Run each benchmark as a separate process from the repository root:

```sh
cargo test --release --offline -p xterm perf::workload -- --ignored --nocapture
XT_HISTORY=2000 cargo test --release --offline -p xterm perf::workload -- --ignored --nocapture
XT_LINES=400000 cargo test --release --offline -p xterm perf::workload -- --ignored --nocapture
```

The test uses a real PTY, the daemon stream over a Unix socket and the client
grid in one process. Generating data requires `/bin/sh`, `stty`, `cat`, `yes`
and `head`. Peak memory covers the whole test process; the video driver,
compositor and a separate graphical window are not included.

## Results

Medians of five separate runs of each version on the original development
machine. The first two columns use the same 10,000-line history limit; the last
column shows memory savings with a shorter scrollback.

| Measurement | Before | After | After, 2,000 lines |
| --- | ---: | ---: | ---: |
| Empty grid, µs | 192.4 | 47.1 | 49.4 |
| 33-character rows, µs | 223.5 | 126.1 | 126.5 |
| 108-character rows, µs | 291.7 | 264.1 | 272.8 |
| PTY echo median, µs | 47.3 | 46.2 | 48.5 |
| PTY echo p95, µs | 64.5 | 62.6 | 63.9 |
| 50,000 lines, ms | 128 | 100 | 97 |
| RSS growth while printing, KiB | 31,656 | 31,648 | 9,104 |
| Peak RSS of process, KiB | 48,460 | 48,388 | 25,840 |

For the 120 × 40 grid, the measurement covers egui frame construction and
tessellation. After 30 warm-up frames, the median of 300 frames is taken.
Input latency is measured from writing one byte to grid update after echo via
`cat`, with busy waiting in the test. After warm-up, 500 iterations are used.
Echo timing varies within measurement noise; these numbers do not establish a
visible keyboard-to-screen speedup.

The workload includes spawning a child process, streaming ASCII, parsing and
termination. It uses plain output without styling. Heavy ANSI output and an
open Command Blocks panel produce a different workload. Before the changes,
all three 150,000-line runs aborted when the replay buffer overflowed. After
the changes, three 150,000-line and three 400,000-line runs completed with the
last-line `FINISHED` check. Medians were 268 ms and 615 ms respectively.

## What changed

- Empty row tails avoid allocating a styled-cell array and rasterizing spaces.
  Backgrounds, selections and underlines are preserved.
- IPC sends byte blocks whole; frame length and content are written in one
  operation where possible.
- Before evicting unread data from the journal, the daemon gives the active
  subscriber up to 100 ms to catch up. A long-stalled client can still be
  disconnected. The journal is capped at 4 MiB per PTY.
- The client compares the current layout with the previous one before
  serializing. Plain text before the first ESC skips the extra Command Blocks
  parser. Background task log viewing uses up to 1,000 history lines and skips
  block parsing.
- Settings → Terminal allows choosing 100–10,000 history lines for new panes.
  Choosing 2,000 reduces search/scrollback depth; it does not shrink the
  daemon journal or already-open panes.
