//! Диалог проверки обновлений: только уведомление и ссылки, без загрузки.
use super::*;
use crate::updates::{self, Channel, CheckResult, Release};
use anyhow::Result;
use egui::{Color32, Ui};

#[derive(Default)]
pub(super) struct Manager {
    result: Option<CheckResult>,
    in_flight: Option<std::sync::mpsc::Receiver<CheckResult>>,
}

impl Manager {
    fn check(&mut self, channel: Channel) {
        if self.in_flight.is_none() {
            self.in_flight = Some(updates::spawn_check(channel));
        }
    }

    fn poll(&mut self) {
        let Some(rx) = &self.in_flight else { return };
        match rx.try_recv() {
            Ok(result) => {
                if let CheckResult::Update(release) = &result {
                    crate::logging::system(
                        "INFO",
                        "updates",
                        "available",
                        &format!("version={}", release.version),
                    );
                }
                self.result = Some(result);
                self.in_flight = None;
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => {}
            Err(std::sync::mpsc::TryRecvError::Disconnected) => self.in_flight = None,
        }
    }
}

pub(super) fn update_ui(app: &mut TerminalApp, ui: &mut Ui) -> Result<bool> {
    app.extras.updates.poll();
    let en = app.extras.prefs.appearance.english;

    // Настройки канала и автопроверки — до захвата &mut app.extras.updates.
    let mut settings = app.extras.prefs.updates;
    let mut changed = false;
    ui.label(format!(
        "{} · {}",
        if en {
            "Installed version"
        } else {
            "Установленная версия"
        },
        env!("CARGO_PKG_VERSION")
    ));
    ui.label(if en{"Checks release information on GitHub for toxxxaka/0xTerm. Downloads are manual."}else{"Проверка обращается к официальному GitHub-репозиторию toxxxaka/0xTerm и не скачивает файлы."});
    ui.horizontal(|ui| {
        ui.label(if en { "Channel" } else { "Канал:" });
        for (channel, title) in [
            (Channel::Stable, if en { "Stable" } else { "Стабильный" }),
            (
                Channel::Pre,
                if en {
                    "Preview"
                } else {
                    "Предварительный"
                },
            ),
        ] {
            if ui
                .add(egui::Button::new(title).selected(settings.channel == channel))
                .clicked()
            {
                settings.channel = channel;
                changed = true;
            }
        }
    });
    if ui
        .checkbox(
            &mut settings.auto,
            if en {
                "Check automatically"
            } else {
                "Проверять автоматически"
            },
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
    if changed {
        app.extras.prefs.updates = settings;
        let prefs = app.extras.prefs.clone();
        app.save_prefs(prefs)?;
    }

    let m = &mut app.extras.updates;
    ui.horizontal(|ui| {
        if m.in_flight.is_some() {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(250));
            ui.colored_label(
                Color32::YELLOW,
                if en {
                    "Checking…"
                } else {
                    "Проверка…"
                },
            );
        } else if ui
            .button(if en {
                "Check now"
            } else {
                "Проверить сейчас"
            })
            .clicked()
        {
            m.check(app.extras.prefs.updates.channel);
        }
    });

    ui.separator();
    match &m.result {
        None => {
            ui.weak(if en {
                "No checks in this window yet."
            } else {
                "Проверка ещё не выполнялась в этом окне."
            });
        }
        Some(CheckResult::UpToDate) => {
            ui.colored_label(
                Color32::LIGHT_GREEN,
                if en {
                    "Up to date"
                } else {
                    "Установлена последняя версия"
                },
            );
        }
        Some(CheckResult::Failed(error)) => {
            ui.colored_label(Color32::LIGHT_RED, format!("Не удалось проверить: {error}"));
        }
        Some(CheckResult::Update(release)) => release_view(ui, release),
    }
    Ok(false)
}

fn release_view(ui: &mut Ui, release: &Release) {
    ui.colored_label(
        Color32::LIGHT_GREEN,
        format!(
            "Доступна новая версия: {} ({})",
            release.version,
            if release.prerelease {
                "предварительный релиз"
            } else {
                "стабильный"
            }
        ),
    );
    if !release.published.is_empty() {
        ui.weak(format!(
            "Опубликовано: {}",
            &release.published[..release.published.len().min(10)]
        ));
    }
    if ui.button("Открыть страницу релиза").clicked() {
        ui.ctx().open_url(egui::OpenUrl::new_tab(&release.url));
    }
    if !release.notes.trim().is_empty() {
        ui.strong("Примечания к релизу:");
        egui::ScrollArea::vertical()
            .max_height(240.)
            .show(ui, |ui| {
                ui.monospace(release.notes.trim());
            });
    }
    ui.weak("Скачивание и установка — вручную со страницы релиза.");
}

/// Запуск асинхронной автопроверки при старте приложения.
/// Результат приходит в UI каналом уведомлений.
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
            // Пауза, чтобы не мешать запуску и не занимать сеть сразу.
            std::thread::sleep(std::time::Duration::from_secs(30));
            let period = (settings.every_hours.max(1) as u64) * 3600;
            loop {
                let start = std::time::Instant::now();
                match updates::fetch_latest(settings.channel) {
                    Ok(release) => {
                        if updates::is_newer(&release.version, env!("CARGO_PKG_VERSION")) {
                            let _ = notify.send(format!(
                                "Доступна новая версия 0xTerm {}: {}",
                                release.version,
                                if release.url.is_empty() {
                                    "см. страницу релизов GitHub".into()
                                } else {
                                    release.url.clone()
                                }
                            ));
                            crate::logging::system(
                                "INFO",
                                "updates",
                                "auto.available",
                                &format!(
                                    "version={} url={}",
                                    release.version,
                                    release.url.chars().take(160).collect::<String>()
                                ),
                            );
                        }
                    }
                    Err(e) => {
                        // Офлайн и лимиты — нормальные состояния, только лог.
                        crate::logging::system("WARN", "updates", "auto.failed", &format!("{e:#}"));
                    }
                }
                // До следующей проверки; процесс завершится вместе с UI.
                while start.elapsed() < std::time::Duration::from_secs(period) {
                    std::thread::sleep(std::time::Duration::from_secs(300));
                }
            }
        })
        .ok();
}
