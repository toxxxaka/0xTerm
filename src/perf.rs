//! Run in its own release test process, one sample per invocation.
//!
//! The frame benchmark runs on every desktop target (Linux, Windows, macOS).
//! The real PTY echo/flood probes currently run on Unix only because they
//! require `stty`, `cat`, `yes`, `head` and `/tmp`; on Windows only the
//! rendering and parser measurements are emitted.
use crate::{
    render::{draw_terminal_cached, RenderCache, TerminalView},
    terminal::{TerminalBackend, TerminalSize},
};
use alacritty_terminal::vte::ansi::{Processor, StdSyncHandler};
#[cfg(unix)]
use std::sync::atomic::Ordering;
#[cfg(unix)]
use std::time::Duration;
use std::time::Instant;

#[cfg(target_os = "linux")]
fn memory(key: &str) -> usize {
    let status = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
    status
        .lines()
        .find(|line| line.starts_with(key))
        .and_then(|line| line.split_whitespace().nth(1))
        .and_then(|v| v.parse().ok())
        .unwrap_or(0)
}

#[cfg(windows)]
fn memory(key: &str) -> usize {
    use windows_sys::Win32::System::ProcessStatus::{
        GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS,
    };
    use windows_sys::Win32::System::Threading::GetCurrentProcess;
    let mut counters: PROCESS_MEMORY_COUNTERS = unsafe { std::mem::zeroed() };
    counters.cb = std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32;
    let ok = unsafe { GetProcessMemoryInfo(GetCurrentProcess(), &mut counters, counters.cb) };
    if ok == 0 {
        return 0;
    }
    let bytes = if key.starts_with("peak") {
        counters.PeakWorkingSetSize
    } else {
        counters.WorkingSetSize
    };
    bytes / 1024
}

#[cfg(not(any(target_os = "linux", windows)))]
fn memory(_key: &str) -> usize {
    0
}

fn percentile(v: &mut [u128], p: usize) -> u128 {
    v.sort_unstable();
    v[(v.len() - 1) * p / 100]
}

#[test]
#[ignore = "manual performance probe"]
fn workload() {
    let ctx = egui::Context::default();
    if let Ok(limit) = std::env::var("XT_HISTORY") {
        ctx.data_mut(|d| {
            d.insert_temp(
                egui::Id::unique("scrollback"),
                limit.parse::<usize>().unwrap(),
            )
        });
    }
    let size = TerminalSize::new(120, 40);
    let mut measurements = vec![];
    let mut rebuild_measurements = vec![];
    for text in [
        "",
        "build ok: src/main.rs 1234 abcdef",
        "abcdefghijklmnopqrstuvwxyz0123456789".repeat(3).as_str(),
    ] {
        let (backend, _) = TerminalBackend::disconnected(size, &ctx);
        backend.with_term(|t| {
            let mut parser = Processor::<StdSyncHandler>::new();
            parser.advance(t, format!("{text}\r\n").repeat(40).as_bytes())
        });
        let view = TerminalView {
            columns: 120,
            rows: 40,
            cell_width: 9.,
            row_height: 18.,
            font_size: 15.,
            origin: egui::Pos2::ZERO,
        };
        let mut frames = vec![];
        let mut cache = RenderCache::new();
        let mut rebuilds = vec![];
        for i in 0..100 {
            let start = Instant::now();
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(1200., 800.),
                    )),
                    ..Default::default()
                },
                |ui| draw_terminal_cached(ui, &backend, &view, Default::default(), &mut cache),
            );
            out.textures_delta.clear(); // Headless benchmark has no GPU texture consumer.
            std::hint::black_box(ctx.tessellate(out.shapes, out.pixels_per_point));
            if i >= 10 {
                frames.push(start.elapsed().as_nanos())
            }
        }
        // Force a full rebuild every frame (as happens while output streams in)
        // while still reusing the grid buffer inside one cache.
        for i in 0..100 {
            backend.touch_view();
            let start = Instant::now();
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(1200., 800.),
                    )),
                    ..Default::default()
                },
                |ui| draw_terminal_cached(ui, &backend, &view, Default::default(), &mut cache),
            );
            out.textures_delta.clear(); // Headless benchmark has no GPU texture consumer.
            std::hint::black_box(ctx.tessellate(out.shapes, out.pixels_per_point));
            if i >= 10 {
                rebuilds.push(start.elapsed().as_nanos())
            }
        }
        measurements.push(percentile(&mut frames, 50));
        rebuild_measurements.push(percentile(&mut rebuilds, 50));
    }

    #[cfg(unix)]
    let (echo_ns, echo_p95, flood_ms, rss_delta, peak) = {
        let spawn = |script: &str| {
            TerminalBackend::new(
                size,
                &ctx,
                vec!["/bin/sh".into(), "-c".into(), script.into()],
                "",
                std::path::Path::new("/tmp"),
                &Default::default(),
            )
            .unwrap()
            .0
        };
        let mut echo = spawn("stty raw -echo; printf READY; exec cat");
        let wait = |backend: &TerminalBackend, rev: u64| {
            let start = Instant::now();
            while backend.revision.load(Ordering::Acquire) == rev {
                assert!(start.elapsed() < Duration::from_secs(5));
                std::thread::yield_now()
            }
        };
        wait(&echo, 0);
        let mut times = vec![];
        for i in 0..550 {
            let rev = echo.revision.load(Ordering::Acquire);
            let start = Instant::now();
            echo.write(b"a").unwrap();
            wait(&echo, rev);
            if i >= 50 {
                times.push(start.elapsed().as_nanos());
            }
        }
        echo.terminate().unwrap();
        let rss = memory("VmRSS:");
        let start = Instant::now();
        let lines = std::env::var("XT_LINES")
            .ok()
            .and_then(|v| v.parse::<usize>().ok())
            .unwrap_or(50000);
        let mut load = spawn(&format!(
            "yes 'abcdefghijklmnopqrstuvwxyz0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ' | head -n {lines}; printf 'FINISHED'"
        ));
        loop {
            if let Some(status) = load.poll_child() {
                assert!(!status.contains("Нет связи"), "{status}");
                break;
            }
            assert!(start.elapsed() < Duration::from_secs(30));
            std::thread::sleep(Duration::from_millis(1));
        }
        let elapsed = start.elapsed().as_millis();
        load.with_term(|term| {
            use alacritty_terminal::index::{Column, Line, Point};
            let tail = term.bounds_to_string(
                Point::new(Line(39), Column(0)),
                Point::new(Line(39), Column(119)),
            );
            assert!(tail.contains("FINISHED"), "missing stream tail: {tail}");
        });
        (
            percentile(&mut times, 50),
            percentile(&mut times, 95),
            elapsed,
            memory("VmRSS:").saturating_sub(rss),
            memory("VmHWM:"),
        )
    };

    #[cfg(not(unix))]
    let (echo_ns, echo_p95, flood_ms, rss_delta, peak) =
        (0u128, 0u128, 0u128, 0usize, memory("peak"));

    println!(
        "PERF frame_ns={measurements:?} rebuild_ns={rebuild_measurements:?} echo_ns={echo_ns}/{echo_p95} flood_ms={flood_ms} rss_kib={rss_delta} peak_kib={peak}"
    );
}
