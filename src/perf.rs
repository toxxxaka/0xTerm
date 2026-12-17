//! Run in its own release test process, one sample per invocation.
use crate::{
    render::{draw_terminal, TerminalView},
    terminal::{TerminalBackend, TerminalSize},
};
use alacritty_terminal::vte::ansi::{Processor, StdSyncHandler};
use std::{
    sync::atomic::Ordering,
    time::{Duration, Instant},
};

fn memory(key: &str) -> usize {
    let status = std::fs::read_to_string("/proc/self/status").unwrap();
    status
        .lines()
        .find(|line| line.starts_with(key))
        .unwrap()
        .split_whitespace()
        .nth(1)
        .unwrap()
        .parse()
        .unwrap()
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
        let mut frames = vec![];
        for i in 0..330 {
            let start = Instant::now();
            let out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(1200., 800.),
                    )),
                    ..Default::default()
                },
                |ui| {
                    draw_terminal(
                        ui,
                        &backend,
                        &TerminalView {
                            columns: 120,
                            rows: 40,
                            cell_width: 9.,
                            row_height: 18.,
                            font_size: 15.,
                            origin: egui::Pos2::ZERO,
                        },
                        Default::default(),
                    )
                },
            );
            std::hint::black_box(ctx.tessellate(out.shapes, out.pixels_per_point));
            if i >= 30 {
                frames.push(start.elapsed().as_nanos())
            }
        }
        measurements.push(percentile(&mut frames, 50));
    }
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
    let mut load=spawn(&format!("yes 'abcdefghijklmnopqrstuvwxyz0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ' | head -n {lines}; printf 'FINISHED'"));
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
    println!(
        "PERF frame_ns={measurements:?} echo_ns={}/{} flood_ms={elapsed} rss_kib={} peak_kib={}",
        percentile(&mut times, 50),
        percentile(&mut times, 95),
        memory("VmRSS:").saturating_sub(rss),
        memory("VmHWM:")
    );
}
