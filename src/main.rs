mod app;
mod blocks;
mod colors;
mod input;
mod ipc;
mod mouse;
mod pane;
#[cfg(all(test, target_os = "linux"))]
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
mod workspace;

use anyhow::{ensure, Result};
use app::TerminalApp;
use xterm_core::{Endpoint, Request};

fn main() -> Result<()> {
    let mut args: Vec<_> = std::env::args_os().skip(1).collect();
    let option = args.first().and_then(|s| s.to_str());
    if option == Some("--daemon") {
        return xterm_daemon::run();
    }
    if option == Some("--help") {
        println!("xterm [-- COMMAND ...] | --project PATH | --attach | --list | --daemon | --stop-daemon\nЗакрытие окна отсоединяет интерфейс. --stop-daemon завершает все процессы xTerm.");
        return Ok(());
    }
    let endpoint = Endpoint::current()?;
    match option {
        Some("--list") => {
            if !endpoint.0.exists() {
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
    let _lease = ipc::start(&endpoint, attach)?;
    if attach {
        ensure!(
            !ipc::list()?.0.is_empty() || ipc::has_jobs(),
            "Нет панелей или задач для подключения"
        );
    }
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1000.0, 700.0])
            .with_min_inner_size([480.0, 320.0])
            .with_title("xTerm"),
        ..Default::default()
    };
    eframe::run_native(
        "xTerm",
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
