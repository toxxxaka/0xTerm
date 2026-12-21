#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod app;
mod backup;
mod blocks;
mod colors;
mod containers;
mod exec;
mod input;
mod ipc;
mod keyboard;
mod logging;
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
mod sftpnet;
mod shells;
mod shortcuts;
mod snippets;
mod ssh;
mod sshkeys;
mod terminal;
mod tunnels;
mod updates;
mod vault;
#[cfg(target_os = "windows")]
mod windows;
mod workspace;

use anyhow::{ensure, Context, Result};
use app::TerminalApp;
use std::ffi::OsString;
use xterm_core::{Endpoint, Request};

fn main() {
    if let Ok(id) = std::env::var("XTERM_ASKPASS_ID") {
        let prompt = std::env::args_os().nth(1).unwrap_or_default();
        if let Some(value) = ssh::askpass(&id, &prompt.to_string_lossy()) {
            println!("{value}");
            return;
        }
        std::process::exit(1);
    }
    xterm_core::platform::log_diagnostic("client", "process start");
    crate::logging::system(
        "INFO",
        "startup",
        "process.start",
        &format!("version {}", env!("CARGO_PKG_VERSION")),
    );
    if let Err(error) = run() {
        let message = xterm_core::platform::format_error(&error);
        xterm_core::platform::log_diagnostic("fatal", &message);
        // Print a stable UTF-8/ASCII-safe diagnostic instead of relying on
        // localized Rust std Windows messages, which PowerShell can mis-decode
        // when its console code page is not UTF-8.
        eprintln!("Error: {message}");
        std::process::exit(1);
    }
}

fn run() -> Result<()> {
    let mut args: Vec<_> = std::env::args_os().skip(1).collect();
    let option = args.first().and_then(|s| s.to_str()).map(str::to_owned);
    let option = option.as_deref();
    #[cfg(feature = "updater-e2e")]
    let e2e_update = option == Some("--update-e2e");
    #[cfg(not(feature = "updater-e2e"))]
    let e2e_update = false;
    if e2e_update
        || matches!(
            option,
            Some(
                "--help"
                    | "-h"
                    | "--version"
                    | "-V"
                    | "--list"
                    | "--stop-daemon"
                    | "--cwd"
                    | "--verify-update-manifest"
            )
        )
    {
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
    if option == Some("--verify-update-manifest") {
        let path = args
            .get(1)
            .context("usage: xterm --verify-update-manifest <manifest.json>")?;
        let body = std::fs::read_to_string(path)?;
        let manifest = updates::parse_manifest(&body)?;
        updates::verify_signature(&manifest, updates::UPDATE_PUBLIC_KEY_HEX)?;
        println!(
            "verified version={} channel={:?} platform={}/{} package={} size={} sha256={}",
            manifest.version,
            manifest.channel,
            manifest.platform,
            manifest.arch,
            manifest.package_type,
            manifest.size,
            manifest.sha256
        );
        return Ok(());
    }
    #[cfg(feature = "updater-e2e")]
    if option == Some("--update-e2e") {
        let rest: Vec<String> = args
            .iter()
            .skip(1)
            .filter_map(|a| a.to_str().map(str::to_owned))
            .collect();
        return updates::update_e2e_cli(&rest);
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
    let _lease = ipc::start(&endpoint, attach).context("start or attach to daemon")?;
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
    let mut options = options;
    options.renderer = eframe::Renderer::Glow;
    let result = launch_gui(options.clone(), args.clone(), project.clone());
    let result = match result {
        Ok(()) => Ok(()),
        Err(error) if should_try_wgpu(&error) => {
            let first = error.to_string();
            xterm_core::platform::log_diagnostic(
                "graphics.glow",
                &format!("OpenGL startup failed: {first}; retrying with wgpu"),
            );
            let mut fallback = options;
            fallback.renderer = eframe::Renderer::Wgpu;
            configure_wgpu_fallback(&mut fallback);
            launch_gui(fallback, args, project)
        }
        Err(error) => Err(error),
    };
    match result {
        Ok(()) => Ok(()),
        Err(error) => {
            let message = error.to_string();
            xterm_core::platform::log_diagnostic("graphics.run_native", &message);
            Err(anyhow::anyhow!(message))
        }
    }
}

fn configure_wgpu_fallback(options: &mut eframe::NativeOptions) {
    if let eframe::egui_wgpu::WgpuSetup::CreateNew(setup) = &mut options.wgpu_options.wgpu_setup {
        setup.native_adapter_selector = Some(std::sync::Arc::new(|adapters, surface| {
            adapters
                .iter()
                .filter(|adapter| {
                    surface.is_none_or(|surface| adapter.is_surface_supported(surface))
                })
                .min_by_key(|adapter| {
                    u8::from(matches!(
                        adapter.get_info().device_type,
                        eframe::wgpu::DeviceType::Cpu
                    ))
                })
                .cloned()
                .ok_or_else(|| "no compatible wgpu adapter found".to_owned())
        }));
    }
}

fn should_try_wgpu(error: &eframe::Error) -> bool {
    matches!(
        error,
        eframe::Error::OpenGL(_) | eframe::Error::Glutin(_) | eframe::Error::NoGlutinConfigs(..)
    )
}

fn launch_gui(
    options: eframe::NativeOptions,
    args: Vec<OsString>,
    project: Option<std::path::PathBuf>,
) -> std::result::Result<(), eframe::Error> {
    eframe::run_native(
        "0xTerm",
        options,
        Box::new(
            move |cc| -> std::result::Result<
                Box<dyn eframe::App>,
                Box<dyn std::error::Error + Send + Sync>,
            > {
                let create = (|| -> Result<Box<dyn eframe::App>> {
                    let mut app = TerminalApp::new(cc, args)?;
                    if let Some(path) = project {
                        app.open_manifest(&cc.egui_ctx, &path)?;
                    }
                    Ok(Box::new(app) as Box<dyn eframe::App>)
                })();
                match create {
                    Ok(app) => Ok(app),
                    Err(error) => {
                        let message = xterm_core::platform::format_error(&error);
                        xterm_core::platform::log_diagnostic("app_creation", &message);
                        Err(Box::new(std::io::Error::other(message)))
                    }
                }
            },
        ),
    )
}
