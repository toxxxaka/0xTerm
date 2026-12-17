#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod app;
mod blocks;
mod colors;
mod input;
mod ipc;
mod mouse;
mod pane;
#[cfg(test)]
mod perf;
mod profile;
mod project;
mod prompt;
mod render;
mod search;
mod session;
mod shells;
mod shortcuts;
mod ssh;
mod terminal;
#[cfg(target_os = "windows")]
mod windows;
mod workspace;

use anyhow::{ensure, Context, Result};
use app::TerminalApp;
use xterm_core::{Endpoint, Request};

fn main() -> Result<()> {
    let mut args: Vec<_> = std::env::args_os().skip(1).collect();
    let option = args.first().and_then(|s| s.to_str()).map(str::to_owned);
    let option = option.as_deref();
    if matches!(
        option,
        Some("--help" | "-h" | "--version" | "-V" | "--list" | "--stop-daemon" | "--cwd")
    ) {
        xterm_core::platform::attach_parent_console();
    }
    if option == Some("--daemon") {
        return xterm_daemon::run();
    }
    if option == Some("--help") || option == Some("-h") {
        println!(
            "0xTerm {}\n\nUsage:\n  xterm [-- COMMAND ...]     Start or attach to the workspace (optionally run COMMAND)\n  xterm --project PATH       Open a project directory or xterm.json manifest\n  xterm --cwd PATH           Start a new pane in the given directory\n  xterm --attach             Attach only to an existing daemon session\n  xterm --list               List panels, tasks and schedules\n  xterm --daemon             Run the PTY daemon in the foreground\n  xterm --stop-daemon        Stop all panels/tasks and stop the daemon\n  xterm --help | --version   Show this help or the version\n\nClosing the window detaches the UI; background sessions keep running.",
            env!("CARGO_PKG_VERSION")
        );
        return Ok(());
    }
    if option == Some("--version") || option == Some("-V") {
        println!("0xTerm {}", env!("CARGO_PKG_VERSION"));
        return Ok(());
    }
    let endpoint = Endpoint::current()?;
    match option {
        Some("--list") => {
            if !endpoint.exists() {
                println!("Демон не запущен");
                return Ok(());
            }
            let (panes, _) = ipc::list()?;
            let mut rows = panes;
            if let Ok(d) = ipc::dashboard() {
                for t in d.tasks {
                    let mut row = t.process;
                    row.label = format!("[task] {}", row.label);
                    rows.push(row);
                }
            }
            for p in rows {
                println!(
                    "{}\t{}\t{}\t{}",
                    p.id,
                    p.pid.map(|v| v.to_string()).unwrap_or_default(),
                    p.label.escape_default(),
                    p.exit.unwrap_or("running".into())
                );
            }
            if let Ok(xterm_core::Reply::Schedules(plans)) = ipc::request(Request::Schedules) {
                for plan in plans {
                    let state = if plan.paused {
                        "paused".to_string()
                    } else if let Some(id) = plan.running {
                        format!("running #{id}")
                    } else {
                        format!("in {}s", plan.remaining)
                    };
                    println!(
                        "{}\t\t[schedule] {}\t{}",
                        plan.id,
                        plan.task.name.escape_default(),
                        state
                    );
                }
            }
            return Ok(());
        }
        Some("--stop-daemon") => {
            let _guard = endpoint.lock("desktop")?;
            ipc::request(Request::Stop)?;
            return Ok(());
        }
        _ => {}
    }
    let attach = option == Some("--attach");
    let cwd = if option == Some("--cwd") {
        ensure!(args.len() == 2, "Укажите каталог для новой панели");
        Some(std::path::PathBuf::from(&args[1]))
    } else {
        None
    };
    if let Some(dir) = &cwd {
        std::env::set_current_dir(dir)
            .with_context(|| format!("Не удалось открыть каталог {}", dir.display()))?;
        args.clear();
    }
    let project = if option == Some("--project") {
        ensure!(
            args.len() == 2,
            "Укажите каталог проекта или файл xterm.json"
        );
        Some(std::path::PathBuf::from(&args[1]))
    } else {
        None
    };
    if attach || option == Some("--") {
        args.remove(0);
    }
    if project.is_some() {
        args.clear();
    }
    #[cfg(target_os = "windows")]
    windows::set_app_user_model_id();
    let _lease = ipc::start(&endpoint, attach)?;
    if attach {
        ensure!(
            !ipc::list()?.0.is_empty() || ipc::has_jobs(),
            "Нет панелей или задач для подключения"
        );
    }
    let mut viewport = egui::ViewportBuilder::default()
        .with_inner_size([1000.0, 700.0])
        .with_min_inner_size([480.0, 320.0])
        .with_title("0xTerm");
    if let Ok(decoded) = image::load_from_memory(include_bytes!("../assets/icons/0xterm-256.png")) {
        let rgba = decoded.to_rgba8();
        viewport = viewport.with_icon(std::sync::Arc::new(egui::IconData {
            rgba: rgba.as_raw().clone(),
            width: rgba.width(),
            height: rgba.height(),
        }));
    }
    let options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };
    eframe::run_native(
        "0xTerm",
        options,
        Box::new(|cc| {
            let mut app = TerminalApp::new(cc, args)?;
            if let Some(path) = project {
                app.open_manifest(&cc.egui_ctx, &path)?;
            }
            Ok(Box::new(app))
        }),
    )
    .map_err(|e| anyhow::anyhow!("{e}"))
}
