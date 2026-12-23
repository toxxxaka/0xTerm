//! Updates workspace: secure release discovery, signed-manifest verification,
//! verified download, explicit installation and update history.
use super::*;
use crate::updates::{
    self, Channel, CheckResult, DownloadEvent, DownloadHandle, HistoryEntry, PendingInstall,
};
use anyhow::Result;
use egui::{Frame, Stroke, Ui};
use std::path::PathBuf;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

#[derive(Default)]
pub(super) struct Manager {
    result: Option<CheckResult>,
    in_flight: Option<std::sync::mpsc::Receiver<CheckResult>>,
    last_checked: Option<u64>,
    auto_started_for: Option<String>,
    download: Option<DownloadHandle>,
    progress: Option<(u64, u64, u64)>,
    stage: String,
    verified: Option<(updates::Candidate, PathBuf)>,
    dl_error: Option<String>,
    cancelled: bool,
    history: Vec<HistoryEntry>,
    initialized: bool,
    armed: Option<(PendingInstall, PathBuf)>,
    confirm_install: bool,
    restart_after: bool,
    error: String,
    last_status: String,
    last_detail: String,
    last_version: String,
    show_log: bool,
}

fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn format_time(secs: u64) -> String {
    let days = (secs / 86400) as i64;
    let rem = secs % 86400;
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let mth = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if mth <= 2 { y + 1 } else { y };
    format!(
        "{y:04}-{mth:02}-{d:02} {:02}:{:02}",
        rem / 3600,
        rem / 60 % 60
    )
}

impl Manager {
    fn ensure_init(&mut self) {
        if self.initialized {
            return;
        }
        self.initialized = true;
        self.history = updates::load_history();
        if let Some(value) = updates::take_update_result() {
            let mut status = value["status"].as_str().unwrap_or("unknown").to_owned();
            let version = value["version"].as_str().unwrap_or("").to_owned();
            let mut detail = value["detail"].as_str().unwrap_or("").to_owned();
            let time = value["time"].as_u64().unwrap_or_else(unix_now);
            // A "running" status on the next GUI start means the helper was
            // terminated mid-install (crash, installer kill, power loss).
            if status == "running" {
                status = "interrupted".into();
                detail = format!(
                    "Update helper stopped before finishing ({detail}). Check updater.log and retry installation."
                );
            }
            self.last_status = status.clone();
            self.last_detail = detail.clone();
            self.last_version = version.clone();
            let entry = HistoryEntry {
                time,
                version: version.clone(),
                channel: Channel::Stable,
                status: status.clone(),
                detail: detail.clone(),
            };
            self.history.push(entry);
            let _ = updates::save_history(&self.history);
            match status.as_str() {
                "applied" => {
                    self.stage =
                        "Update installed and verified. Restart 0xTerm to use the new version."
                            .into();
                }
                "rolled_back" | "interrupted" | "failed" | "busy" => {
                    self.error = format!(
                        "{} {}: {detail}",
                        if self.stage.is_empty() {
                            "Previous update did not complete."
                        } else {
                            "Previous update failed."
                        },
                        version
                    );
                }
                _ => {}
            }
        }
    }

    fn check(&mut self, channel: Channel) {
        if self.in_flight.is_none() {
            self.auto_started_for = None;
            self.verified = None;
            self.dl_error = None;
            self.in_flight = Some(updates::spawn_check(channel));
        }
    }

    fn start_download(&mut self, candidate: updates::Candidate) {
        if self.download.is_some() {
            return;
        }
        self.progress = Some((0, candidate.manifest.size, 0));
        self.stage = "Preparing verified download…".into();
        self.dl_error = None;
        self.cancelled = false;
        self.verified = None;
        match updates::spawn_download(candidate) {
            Ok(handle) => self.download = Some(handle),
            Err(e) => {
                self.dl_error = Some(format!("{e:#}"));
                self.download = None;
            }
        }
    }

    fn poll(&mut self, auto_download: bool) {
        self.ensure_init();
        if let Some(rx) = &self.in_flight {
            match rx.try_recv() {
                Ok(result) => {
                    self.last_checked = Some(unix_now());
                    if let CheckResult::Update(candidate) = &result {
                        crate::logging::system(
                            "INFO",
                            "updates",
                            "available",
                            &format!("version={}", candidate.manifest.version),
                        );
                        if auto_download
                            && self.auto_started_for.as_deref()
                                != Some(candidate.manifest.version.as_str())
                        {
                            self.auto_started_for = Some(candidate.manifest.version.clone());
                            self.start_download(candidate.clone());
                        }
                    }
                    self.result = Some(result);
                    self.in_flight = None;
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => {}
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    self.in_flight = None;
                    self.result = Some(CheckResult::Failed("Update check interrupted".into()));
                }
            }
        }
        while let Some(Ok(event)) = self.download.as_ref().map(|d| d.rx.try_recv()) {
            match event {
                DownloadEvent::Stage(text) => self.stage = text,
                DownloadEvent::Progress {
                    downloaded,
                    total,
                    speed_bps,
                } => {
                    self.progress = Some((downloaded, total, speed_bps));
                    self.stage = "Downloading and verifying package…".into();
                }
                DownloadEvent::Verified { path } => {
                    self.download = None;
                    if let Some(CheckResult::Update(candidate)) = &self.result {
                        let candidate = candidate.clone();
                        match updates::verify_staged_file(&path, &candidate.manifest) {
                            Ok(()) => {
                                self.stage = "Signature, size and SHA-256 verified.".into();
                                let _ = updates::record_history(HistoryEntry {
                                    time: unix_now(),
                                    version: candidate.manifest.version.clone(),
                                    channel: candidate.manifest.channel,
                                    status: "verified".into(),
                                    detail: format!(
                                        "{} · {} bytes · SHA-256 verified",
                                        candidate.manifest.filename, candidate.manifest.size
                                    ),
                                });
                                self.history = updates::load_history();
                                self.verified = Some((candidate, path));
                            }
                            Err(e) => {
                                let _ = std::fs::remove_file(&path);
                                self.dl_error = Some(format!("{e:#}"));
                            }
                        }
                    }
                }
                DownloadEvent::Failed(error) => {
                    self.download = None;
                    self.dl_error = Some(error);
                    self.stage.clear();
                }
                DownloadEvent::Cancelled => {
                    self.download = None;
                    self.cancelled = true;
                    self.stage = "Download cancelled.".into();
                    if let Some(CheckResult::Update(c)) = &self.result {
                        let _ = updates::record_history(HistoryEntry {
                            time: unix_now(),
                            version: c.manifest.version.clone(),
                            channel: c.manifest.channel,
                            status: "cancelled".into(),
                            detail: "Download cancelled by user".into(),
                        });
                        self.history = updates::load_history();
                    }
                }
            }
        }
    }

    fn disarm(&mut self) {
        if let Some((_, path)) = self.armed.take() {
            let _ = std::fs::remove_file(path);
        }
        let _ = std::fs::remove_file(updates::pending_plan_path().unwrap_or_default());
    }
}

/// Starts installation immediately: stops sessions/daemon, writes the plan,
/// launches the detached helper and closes the GUI.
pub(super) fn start_install_now(
    app: &mut TerminalApp,
    ctx: &egui::Context,
    candidate: &updates::Candidate,
    staged: &std::path::Path,
    restart: bool,
) -> Result<()> {
    anyhow::ensure!(
        updates::install_mode() == updates::InstallMode::WindowsInstalled,
        "Automatic installation is only supported for the installed Windows build"
    );
    anyhow::ensure!(
        !updates::install_locked(),
        "Another update installation is already in progress"
    );
    let plan = updates::make_pending_install(candidate, staged, restart)?;
    let plan_path = updates::write_pending_install(&plan)?;
    updates::append_updater_log(&format!(
        "gui: install requested version={} restart={} install_dir={} staged={}",
        plan.version, restart, plan.install_dir, plan.installer_path
    ));
    app.stop_live();
    let _ = crate::ipc::request(xterm_core::Request::Stop);
    if let Err(e) = updates::spawn_helper(&plan_path) {
        let detail = format!("Update helper failed to start: {e:#}");
        updates::append_updater_log(&format!("gui: {detail}"));
        updates::write_update_failure_result(&plan.version, &detail);
        let _ = std::fs::remove_file(&plan_path);
        return Err(e);
    }
    let _ = updates::record_history(HistoryEntry {
        time: unix_now(),
        version: plan.version.clone(),
        channel: candidate.manifest.channel,
        status: "install_started".into(),
        detail: "Installer helper launched; sessions and daemon stopped".into(),
    });
    app.extras.updates.download = None;
    app.extras.manager.quitting = true;
    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
    Ok(())
}

impl TerminalApp {
    /// Called just before the GUI process exits. If an update was armed for
    /// install-on-exit, stop the daemon and spawn the detached helper.
    pub(super) fn finish_pending_update(&mut self) {
        let Some((plan, plan_path)) = self.extras.updates.armed.take() else {
            return;
        };
        self.stop_live();
        let _ = crate::ipc::request(xterm_core::Request::Stop);
        match updates::spawn_helper(&plan_path) {
            Ok(()) => {
                updates::append_updater_log(&format!(
                    "gui: install-on-exit launched helper for version={}",
                    plan.version
                ));
                let _ = updates::record_history(HistoryEntry {
                    time: unix_now(),
                    version: plan.version.clone(),
                    channel: Channel::Stable,
                    status: "install_started".into(),
                    detail: "Install on exit; sessions and daemon stopped".into(),
                });
            }
            Err(e) => {
                let detail = format!("Update helper failed to start: {e:#}");
                updates::append_updater_log(&format!("gui: install-on-exit {detail}"));
                updates::write_update_failure_result(&plan.version, &detail);
                let _ = std::fs::remove_file(&plan_path);
                self.extras.notice = detail;
            }
        }
    }
}

fn progress_bar(ui: &mut Ui, fraction: f32) {
    let ink = design::Ink::of(ui);
    let width = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(egui::vec2(width, 10.), egui::Sense::hover());
    ui.painter().rect_filled(rect, 5, ink.control);
    let filled = rect.width() * fraction.clamp(0.0, 1.0);
    if filled > 1. {
        ui.painter().rect_filled(
            egui::Rect::from_min_size(rect.min, egui::vec2(filled, rect.height())),
            5,
            ink.primary,
        );
    }
}

pub(super) fn update_ui(app: &mut TerminalApp, ui: &mut Ui) -> Result<bool> {
    let settings_now = app.extras.prefs.updates;
    app.extras.updates.poll(settings_now.auto_download);
    let en = app.extras.prefs.appearance.english;
    let ink = design::Ink::of(ui);
    let mut settings = app.extras.prefs.updates;
    let mut changed = false;
    let mut trigger_check = false;
    let mut trigger_arm = false;
    let mut trigger_download = false;
    let mut trigger_cancel = false;
    let mut trigger_retry = false;
    let mut trigger_disarm = false;

    let mode = updates::install_mode();
    let mode_label = match mode {
        updates::InstallMode::WindowsInstalled => {
            if en {
                "Windows installed · in-app updates enabled"
            } else {
                "Windows · установленная версия · обновление из приложения"
            }
        }
        updates::InstallMode::Portable => {
            if en {
                "Portable / development build · automatic installation unsupported"
            } else {
                "Портативная / dev-сборка · автоустановка не поддерживается"
            }
        }
        updates::InstallMode::UnsupportedPlatform => {
            if en {
                "Linux build · download & signature verification available; automatic install is Windows-only"
            } else {
                "Сборка Linux · доступны загрузка и проверка подписи; автоустановка только в Windows"
            }
        }
    };

    reference::panel(ui, true).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 12.;
            let (tile, _) = ui.allocate_exact_size(egui::vec2(46., 46.), Sense::hover());
            chrome::brand_mark(ui, tile, 12);
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 0.;
                design::kicker_text(ui, if en { "INSTALLED BUILD" } else { "УСТАНОВЛЕННАЯ СБОРКА" }, ink.subtle);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.;
                    ui.label(RichText::new("0xTerm").font(design::display(24.)).color(ink.text));
                    design::badge(ui, xterm_core::VERSION, true);
                    ui.label(RichText::new(if en { "Installed" } else { "Установлено" }).size(design::SMALL).color(ink.muted));
                });
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 1.;
                    ui.label(RichText::new(mode_label).size(design::SMALL).color(ink.muted));
                    if let Some(ts) = app.extras.updates.last_checked {
                        ui.label(
                            RichText::new(format!(
                                "{} {}",
                                if en { "Last checked" } else { "Последняя проверка" },
                                format_time(ts)
                            ))
                            .font(design::mono(10.5))
                            .color(ink.subtle),
                        );
                    }
                });
            });
        });
        ui.add_space(4.);
        ui.label(
            RichText::new(if en {
                "Updates are discovered from the official GitHub Releases API and authenticated with an Ed25519-signed manifest embedded in the application. No GitHub account is required."
            } else {
                "Обновления находятся через официальный GitHub Releases API и аутентифицируются подписанным Ed25519-манифестом. Учётная запись GitHub не требуется."
            })
            .size(design::SMALL)
            .color(ink.muted),
        );
    });

    ui.add_space(12.);
    reference::pair(ui, 0.52, |ui, right| {
        if !right {
            reference::panel(ui, false).show(ui, |ui| {
                ui.set_width(ui.available_width());
                reference::section(ui, if en { "Channel and schedule" } else { "Канал и расписание" });
                ui.add_space(10.);
                ui.label(RichText::new(if en { "Release channel" } else { "Канал релизов" }).size(design::META).color(ink.muted));
                if reference::tabs(
                    ui,
                    &mut settings.channel,
                    &[
                        (Channel::Stable, if en { "Stable" } else { "Стабильный" }),
                        (Channel::Pre, if en { "Preview" } else { "Предварительный" }),
                    ],
                ) {
                    changed = true;
                }
                ui.add_space(10.);
                if ui
                    .checkbox(
                        &mut settings.auto,
                        if en { "Check automatically" } else { "Проверять автоматически" },
                    )
                    .changed()
                {
                    changed = true;
                }
                ui.horizontal(|ui| {
                    ui.label(if en { "Every" } else { "Раз в" });
                    if ui
                        .add(egui::DragValue::new(&mut settings.every_hours).range(1..=24 * 30))
                        .changed()
                    {
                        changed = true;
                    }
                    ui.label(if en { "hours" } else { "часов" });
                });
                ui.separator();
                if ui
                    .checkbox(
                        &mut settings.auto_download,
                        if en {
                            "Download and verify automatically after checking"
                        } else {
                            "Автоматически скачивать и проверять после проверки"
                        },
                    )
                    .changed()
                {
                    changed = true;
                }
                if ui
                    .checkbox(
                        &mut settings.install_on_exit,
                        if en {
                            "Install verified updates when 0xTerm exits (closes sessions and stops the daemon on exit)"
                        } else {
                            "Устанавливать проверенные обновления при выходе из 0xTerm (закрывает сеансы и останавливает демон)"
                        },
                    )
                    .changed()
                {
                    changed = true;
                }
                ui.label(
                    RichText::new(if en {
                        "Updates never install silently while you are working. Installation always requires an explicit action or this opt-in policy."
                    } else {
                        "Обновления никогда не устанавливаются скрытно во время работы. Установка требует явного действия или этой включённой политики."
                    })
                    .size(design::SMALL)
                    .color(ink.subtle),
                );
            });
        } else {
            reference::panel(ui, false).show(ui, |ui| {
                ui.set_width(ui.available_width());
                reference::section(ui, if en { "Check now" } else { "Проверка сейчас" });
                ui.add_space(10.);
                let (tone, title, detail) = match &app.extras.updates.result {
                    None => (
                        ink.subtle,
                        if en { "Not checked in this window yet" } else { "В этом окне ещё не проверялось" },
                        if en { "Use the button to query releases and verify the signed manifest." } else { "Нажмите кнопку, чтобы запросить релизы и проверить подписанный манифест." }.to_owned(),
                    ),
                    Some(CheckResult::UpToDate) => (
                        ink.live,
                        if en { "Up to date" } else { "Установлена последняя версия" },
                        if en { "No newer signed release is available on this channel." } else { "На выбранном канале нет более нового подписанного релиза." }.to_owned(),
                    ),
                    Some(CheckResult::Failed(_)) => (
                        ink.danger,
                        if en { "Check failed" } else { "Не удалось проверить" },
                        if en { "Verification or network failed; details below. No unsigned fallback was attempted." } else { "Ошибка сети или проверки подписи; подробности ниже. Неподписанный резерв не использовался." }.to_owned(),
                    ),
                    Some(CheckResult::Update(c)) => (
                        ink.accent,
                        if en { "Signed update available" } else { "Доступно подписанное обновление" },
                        format!(
                            "0xTerm {} · {}",
                            c.manifest.version,
                            updates::format_bytes(c.manifest.size)
                        ),
                    ),
                };
                reference::status(ui, title, tone);
                ui.label(RichText::new(detail).size(design::SMALL).color(ink.muted));
                ui.add_space(8.);
                if app.extras.updates.in_flight.is_some() {
                    ui.ctx().request_repaint_after(Duration::from_millis(250));
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label(if en { "Checking releases and signature…" } else { "Проверка релизов и подписи…" });
                    });
                } else if ui
                    .add(design::primary_button(
                        ui,
                        if en { "Check now" } else { "Проверить сейчас" },
                    ))
                    .clicked()
                {
                    trigger_check = true;
                }
                if let Some(CheckResult::Failed(error)) = &app.extras.updates.result {
                    ui.add_space(6.);
                    ui.colored_label(ink.danger, format!("{} · {error}", if en { "Details" } else { "Подробности" }));
                }
            });
        }
    });
    if changed {
        app.extras.prefs.updates = settings;
        let prefs = app.extras.prefs.clone();
        app.save_prefs(prefs)?;
    }

    let candidate = match &app.extras.updates.result {
        Some(CheckResult::Update(c)) => Some(c.clone()),
        _ => None,
    };
    if let Some(candidate) = &candidate {
        ui.add_space(12.);
        let m = &mut app.extras.updates;
        reference::panel(ui, false).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 1.;
                    design::kicker_text(
                        ui,
                        if en { "SIGNED RELEASE" } else { "ПОДПИСАННЫЙ РЕЛИЗ" },
                        ink.accent,
                    );
                    ui.label(
                        RichText::new(format!("0xTerm {}", candidate.manifest.version))
                            .font(design::display(22.))
                            .color(ink.text),
                    );
                    ui.label(
                        RichText::new(format!(
                            "{} · {} · {}",
                            if candidate.manifest.channel == Channel::Pre {
                                if en { "Preview" } else { "Предварительный" }
                            } else if en {
                                "Stable"
                            } else {
                                "Стабильный"
                            },
                            candidate.manifest.filename,
                            updates::format_bytes(candidate.manifest.size)
                        ))
                        .font(design::mono(10.5))
                        .color(ink.subtle),
                    );
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    reference::status(
                        ui,
                        if en { "Ed25519 manifest verified" } else { "Подпись Ed25519 проверена" },
                        ink.live,
                    );
                    if candidate.release.prerelease {
                        design::badge(ui, "PRE-RELEASE", true);
                    }
                });
            });
            ui.add_space(8.);
            ui.horizontal(|ui| {
                reference::property(
                    ui,
                    if en { "Release id" } else { "ID релиза" },
                    &candidate.manifest.release_id.to_string(),
                    true,
                );
                if !candidate.manifest.published_at.is_empty() {
                    reference::property(
                        ui,
                        if en { "Published" } else { "Опубликовано" },
                        &candidate.manifest.published_at[..candidate.manifest.published_at.len().min(10)],
                        true,
                    );
                }
            });
            if !candidate.release.notes.trim().is_empty() {
                ui.add_space(6.);
                Frame::NONE
                    .fill(ink.field)
                    .stroke(Stroke::new(1., ink.border))
                    .corner_radius(design::RADIUS)
                    .inner_margin(10)
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        egui::ScrollArea::vertical()
                            .id_salt("update-notes")
                            .max_height(150.)
                            .show(ui, |ui| {
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(candidate.release.notes.trim())
                                            .font(design::mono(11.))
                                            .color(ink.muted),
                                    )
                                    .wrap()
                                    .selectable(true),
                                );
                            });
                    });
            }
            ui.add_space(8.);
            if let Some((downloaded, total, speed)) = m.progress {
                if m.download.is_some() {
                    let frac = if total > 0 { downloaded as f32 / total as f32 } else { 0.0 };
                    progress_bar(ui, frac);
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(format!(
                                "{} / {}",
                                updates::format_bytes(downloaded),
                                updates::format_bytes(total)
                            ))
                            .font(design::mono(11.))
                            .color(ink.text),
                        );
                        if speed > 0 {
                            ui.label(
                                RichText::new(format!("{} /s", updates::format_bytes(speed)))
                                    .font(design::mono(11.))
                                    .color(ink.muted),
                            );
                        }
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.label(RichText::new(&m.stage).size(design::SMALL).color(ink.subtle));
                        });
                    });
                    ui.add_space(6.);
                    ui.horizontal(|ui| {
                        if ui.button(if en { "Cancel download" } else { "Отменить загрузку" }).clicked() {
                            trigger_cancel = true;
                        }
                        ui.label(
                            RichText::new(if en {
                                "Partial files are discarded if cancelled or if verification fails."
                            } else {
                                "Незавершённые файлы удаляются при отмене или ошибке проверки."
                            })
                            .size(design::SMALL)
                            .color(ink.subtle),
                        );
                    });
                    ui.ctx().request_repaint_after(Duration::from_millis(120));
                }
            }
            if let Some(error) = &m.dl_error {
                ui.colored_label(ink.danger, format!("{} · {error}", if en { "Download failed" } else { "Ошибка загрузки" }));
                ui.add_space(4.);
                if ui.button(if en { "Retry download" } else { "Повторить загрузку" }).clicked() {
                    trigger_retry = true;
                }
            }
            if m.download.is_none() && m.verified.is_none() && m.dl_error.is_none() {
                ui.horizontal(|ui| {
                    if ui
                        .add(design::primary_button(
                            ui,
                            if en { "Download and verify" } else { "Скачать и проверить" },
                        ))
                        .clicked()
                    {
                        trigger_download = true;
                    }
                    ui.label(
                        RichText::new(if en {
                            "The package is accepted only if the signature, size and SHA-256 match."
                        } else {
                            "Пакет принимается только при совпадении подписи, размера и SHA-256."
                        })
                        .size(design::SMALL)
                        .color(ink.subtle),
                    );
                });
            }
            if let Some((verified_candidate, path)) = &m.verified {
                ui.horizontal(|ui| {
                    reference::status(
                        ui,
                        if en { "Package verified locally" } else { "Пакет проверен локально" },
                        ink.live,
                    );
                    ui.label(
                        RichText::new(format!(
                            "SHA-256 {}… · {}",
                            &verified_candidate.manifest.sha256[..16],
                            updates::format_bytes(verified_candidate.manifest.size)
                        ))
                        .font(design::mono(10.5))
                        .color(ink.subtle),
                    );
                });
                ui.add_space(6.);
                match mode {
                    updates::InstallMode::WindowsInstalled => {
                        if let Some((_, _plan_path)) = &m.armed {
                            ui.horizontal(|ui| {
                                reference::status(
                                    ui,
                                    if en {
                                        "Queued: will install when 0xTerm exits"
                                    } else {
                                        "В очереди: установка при выходе из 0xTerm"
                                    },
                                    ink.accent,
                                );
                                if ui.button(if en { "Cancel queue" } else { "Отменить очередь" }).clicked() {
                                    trigger_disarm = true;
                                }
                            });
                        } else {
                            ui.horizontal_wrapped(|ui| {
                                ui.spacing_mut().item_spacing = egui::vec2(8., 8.);
                                if ui
                                    .add(design::primary_button(
                                        ui,
                                        if en { "Install and restart" } else { "Установить и перезапустить" },
                                    ))
                                    .clicked()
                                {
                                    m.restart_after = true;
                                    m.confirm_install = true;
                                }
                                if ui.button(if en { "Install now" } else { "Установить сейчас" }).clicked() {
                                    m.restart_after = false;
                                    m.confirm_install = true;
                                }
                                if ui.button(if en { "Install on exit" } else { "Установить при выходе" }).clicked() {
                                    trigger_arm = true;
                                }
                            });
                            ui.label(
                                RichText::new(if en {
                                    "Installing stops all sessions, background tasks, tunnels and the daemon. Settings, keys, hosts and backups are preserved."
                                } else {
                                    "Установка завершает все сеансы, фоновые задачи, туннели и демон. Настройки, ключи, узлы и резервные копии сохраняются."
                                })
                                .size(design::SMALL)
                                .color(ink.muted),
                            );
                            ui.label(
                                RichText::new(format!(
                                    "{} {}",
                                    if en { "Staged package:" } else { "Подготовленный пакет:" },
                                    path.display()
                                ))
                                .font(design::mono(10.))
                                .color(ink.subtle),
                            );
                        }
                    }
                    updates::InstallMode::Portable => {
                        ui.label(
                            RichText::new(if en {
                                "Portable mode detected. Automatic installation is intentionally disabled so a portable copy is never silently replaced by a system installation. Replace the portable files manually with the verified package."
                            } else {
                                "Обнаружен портативный режим. Автоустановка отключена, чтобы портативная копия не была заменена системной установкой. Замените файлы вручную проверенным пакетом."
                            })
                            .size(design::SMALL)
                            .color(ink.warn),
                        );
                    }
                    updates::InstallMode::UnsupportedPlatform => {
                        ui.label(
                            RichText::new(if en {
                                "This Linux build can download and cryptographically verify a signed Windows/Linux package, but automatic installation is implemented only for the installed Windows build. Manual installation remains explicit."
                            } else {
                                "Эта сборка Linux может скачать и проверить подписанный пакет, но автоматическая установка реализована только для установленной сборки Windows. Ручная установка остаётся явной."
                            })
                            .size(design::SMALL)
                            .color(ink.muted),
                        );
                    }
                }
            }
            if !m.error.is_empty() {
                ui.colored_label(ink.danger, &m.error);
            }
        });
    }

    ui.add_space(12.);
    let history = app.extras.updates.history.clone();
    let last_status = app.extras.updates.last_status.clone();
    let last_detail = app.extras.updates.last_detail.clone();
    let last_version = app.extras.updates.last_version.clone();
    let mut show_log = app.extras.updates.show_log;
    reference::panel(ui, false).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            reference::section(ui, if en { "Update history" } else { "История обновлений" });
            ui.label(
                RichText::new(format!("{}", history.len()))
                    .font(design::mono(11.))
                    .color(ink.subtle),
            );
        });
        ui.add_space(4.);
        if history.is_empty() {
            ui.label(
                RichText::new(if en {
                    "No updates downloaded or installed yet. Entries appear after verification and installation attempts."
                } else {
                    "Обновления ещё не скачивались и не устанавливались. Записи появляются после проверки и попыток установки."
                })
                .size(design::SMALL)
                .color(ink.muted),
            );
        }
        for entry in history.iter().rev().take(8) {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(format_time(entry.time))
                        .font(design::mono(10.5))
                        .color(ink.subtle),
                );
                design::badge(ui, &entry.status, entry.status == "verified" || entry.status == "applied");
                ui.label(RichText::new(&entry.version).size(design::META).color(ink.text));
                ui.add(
                    egui::Label::new(
                        RichText::new(&entry.detail)
                            .size(design::SMALL)
                            .color(ink.muted),
                    )
                    .truncate(),
                )
                .on_hover_text(&entry.detail);
            });
        }
        if !last_status.is_empty() && last_status != "applied" && last_status != "install_started" {
            egui::Frame::NONE
                .fill(ink.control)
                .stroke(Stroke::new(1., ink.danger))
                .corner_radius(design::RADIUS_CONTROL)
                .inner_margin(egui::Margin::symmetric(12, 10))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(
                        RichText::new(format!(
                            "{} {} · {}",
                            if en { "Last update did not complete:" } else { "Последнее обновление не завершено:" },
                            last_version, last_status
                        ))
                        .strong()
                        .color(ink.danger),
                    );
                    ui.add(egui::Label::new(RichText::new(&last_detail).color(ink.muted)).wrap());
                    ui.horizontal_wrapped(|ui| {
                        if ui.button(if en { "Show updater log" } else { "Показать журнал" }).clicked() {
                            show_log = !show_log;
                        }
                        if ui.button(if en { "Copy log path" } else { "Копировать путь журнала" }).clicked() {
                            if let Ok(path) = updates::updater_log_path() {
                                ui.ctx().copy_text(path.display().to_string());
                            }
                        }
                    });
                });
        }
        if show_log {
            let log = updates::read_updater_log_tail(40);
            egui::Frame::NONE
                .fill(ink.field)
                .stroke(Stroke::new(1., ink.border))
                .corner_radius(design::RADIUS_CONTROL)
                .inner_margin(10)
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    egui::ScrollArea::vertical().id_salt("updater-log").max_height(180.).show(ui, |ui| {
                        ui.add(
                            egui::Label::new(
                                RichText::new(if log.is_empty() { "(no updater log yet)" } else { &log })
                                    .font(design::mono(10.5))
                                    .color(ink.muted),
                            )
                            .selectable(true),
                        );
                    });
                });
        }
        ui.label(
            RichText::new(if en {
                "Recovery: the updater helper runs from a private directory outside the installation, keeps a rollback copy of the previous binaries, logs every phase to updates/updater.log, and restores + reopens 0xTerm if the installer or version check fails."
            } else {
                "Восстановление: помощник запускается из отдельной папки вне каталога установки, сохраняет копию предыдущих файлов, пишет журнал в updates/updater.log и при ошибке установщика или проверки версии восстанавливает и заново открывает 0xTerm."
            })
            .size(design::SMALL)
            .color(ink.subtle),
        );
    });
    app.extras.updates.show_log = show_log;

    if let Some(candidate) = candidate {
        if trigger_check {
            app.extras.updates.check(app.extras.prefs.updates.channel);
        }
        if trigger_cancel {
            if let Some(d) = &app.extras.updates.download {
                d.cancel.store(true, std::sync::atomic::Ordering::Relaxed);
            }
        }
        if trigger_retry || trigger_download {
            app.extras.updates.start_download(candidate.clone());
        }
        if trigger_disarm {
            app.extras.updates.disarm();
        }
        if trigger_arm {
            if updates::install_locked() {
                app.extras.updates.error =
                    "Another update installation is already in progress".into();
            } else if let Some((verified_candidate, path)) = app.extras.updates.verified.clone() {
                match updates::make_pending_install(&verified_candidate, &path, false)
                    .and_then(|plan| updates::write_pending_install(&plan).map(|p| (plan, p)))
                {
                    Ok((plan, plan_path)) => {
                        app.extras.updates.armed = Some((plan, plan_path));
                        app.extras.notice = if en {
                            "Update will be installed when 0xTerm exits".into()
                        } else {
                            "Обновление будет установлено при выходе из 0xTerm".into()
                        };
                    }
                    Err(e) => app.extras.updates.error = format!("{e:#}"),
                }
            }
        }
    } else if trigger_check {
        app.extras.updates.check(app.extras.prefs.updates.channel);
    }
    if app.extras.updates.confirm_install {
        if let Some((verified_candidate, path)) = app.extras.updates.verified.clone() {
            let panes: usize = app.tabs.iter().map(|t| t.panes.len()).sum();
            let detail = if en {
                format!(
                    "Install 0xTerm {} now? This stops {} terminal pane(s), background tasks, tunnels and the daemon. Settings and keys are preserved.",
                    verified_candidate.manifest.version, panes
                )
            } else {
                format!(
                    "Установить 0xTerm {} сейчас? Будет остановлено панелей: {}, фоновые задачи, туннели и демон. Настройки и ключи сохраняются.",
                    verified_candidate.manifest.version, panes
                )
            };
            if let Some(yes) = confirm(
                ui.ctx(),
                "install-update",
                if en {
                    "Install update"
                } else {
                    "Установить обновление"
                },
                &detail,
                if en {
                    "Stop sessions and install"
                } else {
                    "Остановить сеансы и установить"
                },
            ) {
                app.extras.updates.confirm_install = false;
                if yes {
                    let restart = app.extras.updates.restart_after;
                    if let Err(e) =
                        start_install_now(app, ui.ctx(), &verified_candidate, &path, restart)
                    {
                        app.extras.updates.error = format!("{e:#}");
                    }
                }
            }
        } else {
            app.extras.updates.confirm_install = false;
        }
    }

    // Explicit opt-in policy: automatically arm a verified download for exit.
    if app.extras.prefs.updates.auto_download
        && app.extras.prefs.updates.install_on_exit
        && mode == updates::InstallMode::WindowsInstalled
        && app.extras.updates.armed.is_none()
    {
        if let Some((candidate, path)) = app.extras.updates.verified.clone() {
            if let Ok(plan) = updates::make_pending_install(&candidate, &path, false) {
                if let Ok(plan_path) = updates::write_pending_install(&plan) {
                    app.extras.updates.armed = Some((plan, plan_path));
                }
            }
        }
    }
    Ok(false)
}

/// Startup/periodic background checks. Never downloads or installs on its own
/// unless the user later enables those explicit settings in the UI.
pub(super) fn schedule_auto_check(
    notify: std::sync::mpsc::Sender<String>,
    settings: crate::session::UpdateSettings,
) {
    if !settings.auto {
        return;
    }
    std::thread::Builder::new()
        .name("xterm-update-auto".into())
        .spawn(move || {
            std::thread::sleep(Duration::from_secs(30));
            let period = (settings.every_hours.max(1) as u64) * 3600;
            loop {
                let start = std::time::Instant::now();
                match updates::find_candidate(settings.channel, xterm_core::VERSION) {
                    Ok(Some(candidate)) => {
                        let _ = notify.send(format!(
                            "Signed update available: 0xTerm {} (open Updates to review)",
                            candidate.manifest.version
                        ));
                        crate::logging::system(
                            "INFO",
                            "updates",
                            "auto.available",
                            &format!("version={}", candidate.manifest.version),
                        );
                    }
                    Ok(None) => {}
                    Err(e) => {
                        crate::logging::system("WARN", "updates", "auto.failed", &format!("{e:#}"));
                    }
                }
                while start.elapsed() < Duration::from_secs(period) {
                    std::thread::sleep(Duration::from_secs(300));
                }
            }
        })
        .ok();
}
