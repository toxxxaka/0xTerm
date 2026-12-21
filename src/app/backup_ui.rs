//! Диалог резервного копирования и восстановления.
use super::*;
use crate::backup;
use anyhow::Result;
use egui::Ui;

type PreviewData = (backup::Preview, backup::Contents, String);
type BackupResult = Result<(String, Option<PreviewData>)>;
#[derive(Default, Copy, Clone, PartialEq)]
enum BackupView {
    #[default]
    History,
    Create,
    Schedule,
    Restore,
}
#[derive(Default)]
pub(super) struct Manager {
    view: BackupView,
    scanned: bool,
    scan: Option<std::sync::mpsc::Receiver<Result<Vec<std::path::PathBuf>>>>,
    // Создание копии.
    pub path: String,
    pub password: String,
    pub password2: String,
    pub selection: backup::Selection,
    // Восстановление.
    pub restore_path: String,
    pub restore_password: String,
    pub restore_selection: backup::RestoreSelection,
    pub preview: Option<(backup::Preview, backup::Contents, String)>,
    // Автокопии.
    pub message: String,
    archives: Vec<std::path::PathBuf>,
    confirm_restore: bool,
    worker: Option<std::sync::mpsc::Receiver<BackupResult>>,
}

impl Manager {
    fn start(&mut self, job: impl FnOnce() -> BackupResult + Send + 'static) {
        let (tx, rx) = std::sync::mpsc::channel();
        self.worker = Some(rx);
        self.message.clear();
        self.preview = None;
        std::thread::spawn(move || {
            let _ = tx.send(job());
        });
    }
    /// Разрешить путь к файлу: по умолчанию каталог backups с меткой времени.
    fn default_path(&self) -> String {
        if !self.path.trim().is_empty() {
            return self.path.trim().to_owned();
        }
        backup::default_dir()
            .map(|dir| {
                dir.join(format!(
                    "0xterm-backup-{}.{ext}",
                    std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)
                        .unwrap_or_default()
                        .as_secs(),
                    ext = backup::EXTENSION
                ))
                .display()
                .to_string()
            })
            .unwrap_or_default()
    }
}

pub(super) fn backup_ui(app: &mut TerminalApp, ui: &mut Ui) -> Result<bool> {
    // Автокопии редактируются до захвата &mut app.extras.backup, чтобы
    // сохранение настроек не конфликтовало с менеджером диалога.
    let en = app.extras.prefs.appearance.english;
    let m = &mut app.extras.backup;
    if let Some(rx) = &m.worker {
        match rx.try_recv() {
            Ok(Ok((message, preview))) => {
                m.message = message;
                m.preview = preview;
            }
            Ok(Err(e)) => m.message = format!("{e:#}"),
            Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                m.message = "Backup worker stopped".into()
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => {
                ui.spinner();
                ui.label(if en {
                    "Processing archive…"
                } else {
                    "Обработка архива…"
                });
                ui.ctx()
                    .request_repaint_after(std::time::Duration::from_millis(100));
                return Ok(false);
            }
        }
        m.worker = None;
        m.scanned = false;
        m.scan = None;
    }
    use BackupView::*;
    let tr = |en_label: &'static str, ru: &'static str| if en { en_label } else { ru };
    let mut settings = app.extras.prefs.backup.clone();
    let mut settings_changed = false;
    if reference::tabs(
        ui,
        &mut m.view,
        &[
            (History, tr("Local archives", "Архивы")),
            (Create, tr("Create", "Создать")),
            (Schedule, tr("Automatic backups", "Расписание")),
            (Restore, tr("Restore", "Восстановить")),
        ],
    ) {
        m.message.clear();
        m.confirm_restore = false;
        m.preview = None;
        m.password.clear();
        m.password2.clear();
        m.restore_password.clear();
    }
    ui.add_space(12.);
    let content_width = ui
        .available_width()
        .min(if m.view == History { 1040. } else { 680. });
    ui.scope(|ui| {
        ui.set_width(content_width);
        reference::panel(ui, true).show(ui, |ui| match m.view {
            History => history_view(ui, m, en),
            Schedule => schedule_view(ui, m, en, &mut settings, &mut settings_changed),
            Create => create_form(ui, m, en),
            Restore => restore_form(ui, m, en),
        });
        if m.view == History {
            ui.add_space(12.);
            reference::panel(ui, true).show(ui, |ui| {
                ui.horizontal(|ui| {
                    reference::section(ui, tr("Automatic backups", "Автокопирование"));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui
                            .button(tr("Manage schedule…", "Настроить расписание…"))
                            .clicked()
                        {
                            m.view = Schedule;
                        }
                    });
                });
                ui.add_space(2.);
                let ink = design::Ink::of(ui);
                reference::status(
                    ui,
                    if settings.auto {
                        tr("Enabled", "Включено")
                    } else {
                        tr("Disabled", "Отключено")
                    },
                    if settings.auto {
                        ink.accent
                    } else {
                        ink.subtle
                    },
                );
                ui.add_space(2.);
                ui.weak(if en {
                    format!(
                        "Runs every {} days and keeps the latest {} archives.",
                        settings.every_days, settings.keep
                    )
                } else {
                    format!(
                        "Раз в {} дн., хранить последние {} копий.",
                        settings.every_days, settings.keep
                    )
                });
            });
        }
    });
    if !m.message.is_empty() {
        ui.label(&m.message);
    }
    if settings_changed {
        app.extras.prefs.backup = settings;
        app.save_prefs(app.extras.prefs.clone())?;
    }
    Ok(false)
}
fn history_view(ui: &mut Ui, m: &mut Manager, en: bool) {
    use BackupView::{Create, Restore};
    let tr = |en_label: &'static str, ru: &'static str| if en { en_label } else { ru };

    ui.horizontal(|ui| {
        reference::section(ui, tr("Backup history", "История копирования"));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui.button(tr("Refresh", "Обновить")).clicked() {
                m.scanned = false;
            }
        });
    });
    if let Ok(path) = backup::default_dir() {
        ui.add(
            egui::Label::new(
                RichText::new(path.display().to_string())
                    .monospace()
                    .size(design::SMALL)
                    .color(design::Ink::of(ui).muted),
            )
            .truncate(),
        )
        .on_hover_text(path.display().to_string());
    }
    if !m.scanned && m.scan.is_none() {
        let (tx, rx) = std::sync::mpsc::channel();
        m.scan = Some(rx);
        std::thread::spawn(move || {
            let _ = tx.send(local_archives());
        });
    }
    if let Some(rx) = &m.scan {
        match rx.try_recv() {
            Ok(result) => {
                m.scan = None;
                m.scanned = true;
                match result {
                    Ok(paths) => m.archives = paths,
                    Err(e) => m.message = e.to_string(),
                }
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => {
                ui.spinner();
                ui.ctx()
                    .request_repaint_after(std::time::Duration::from_millis(100));
            }
            Err(_) => {
                m.scanned = true;
                m.scan = None;
                m.message = "Archive scan interrupted".into();
            }
        }
    }
    ui.add_space(10.);
    if m.scanned && m.archives.is_empty() {
        egui::Frame::NONE
            .fill(design::Ink::of(ui).card)
            .stroke(egui::Stroke::new(1., design::Ink::of(ui).border))
            .corner_radius(design::RADIUS)
            .inner_margin(20)
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(
                    RichText::new(tr("No local backups yet", "Локальных копий пока нет"))
                        .size(17.)
                        .strong(),
                );
                ui.weak(tr(
                    "Create a copy of your settings, hosts and snippets, or open an existing archive from Restore.",
                    "Создайте копию настроек, узлов и сниппетов или откройте существующий архив.",
                ));
                ui.add_space(10.);
                reference::actions(ui, |ui| {
                    if ui
                        .add(reference::primary_ui(ui, tr("+ Create backup", "+ Создать копию")))
                        .clicked()
                    {
                        m.view = Create;
                    }
                    if ui.button(tr("Open archive…", "Открыть архив…")).clicked() {
                        m.view = Restore;
                    }
                });
            });
        return;
    }
    let count = m.archives.len();
    ui.horizontal(|ui| {
        reference::caption(ui, &format!("{} {count}", tr("Archives:", "Копий:")));
    });
    ui.add_space(4.);
    egui::ScrollArea::vertical().max_height(340.).show_rows(
        ui,
        62.,
        m.archives.len(),
        |ui, range| {
            for path in &m.archives[range] {
                if reference::row(
                    ui,
                    false,
                    &path.file_name().unwrap_or_default().to_string_lossy(),
                    tr("Open in Restore   →", "Открыть для восстановления   →"),
                )
                .clicked()
                {
                    m.restore_path = path.display().to_string();
                    m.preview = None;
                    m.restore_password.clear();
                    m.view = Restore;
                }
            }
        },
    );
    ui.add_space(10.);
    reference::actions(ui, |ui| {
        if ui
            .add(reference::primary_ui(
                ui,
                tr("+ Create backup", "+ Создать копию"),
            ))
            .clicked()
        {
            m.view = Create;
        }
        if ui.button(tr("Open archive…", "Открыть архив…")).clicked() {
            m.view = Restore;
        }
    });
}
fn schedule_view(
    ui: &mut Ui,
    m: &mut Manager,
    en: bool,
    settings: &mut crate::session::BackupSettings,
    settings_changed: &mut bool,
) {
    let tr = |en_label: &'static str, ru: &'static str| if en { en_label } else { ru };
    reference::section(
        ui,
        if en {
            "Automatic backups"
        } else {
            "Автоматические копии"
        },
    );
    ui.weak(tr(
        "Create a local archive on a schedule and prune older copies automatically.",
        "Создавайте локальный архив по расписанию и автоматически удаляйте старые копии.",
    ));
    ui.add_space(10.);
    if ui
        .checkbox(
            &mut settings.auto,
            if en {
                "Run automatic backups on startup"
            } else {
                "Создавать автоматически при запуске"
            },
        )
        .changed()
    {
        *settings_changed = true;
    }
    ui.add_space(8.);
    ui.columns(2, |cols| {
        reference::caption(&mut cols[0], tr("Interval (days)", "Интервал (дней)"));
        if cols[0]
            .add(
                egui::DragValue::new(&mut settings.every_days)
                    .range(1..=365)
                    .suffix(if en { " days" } else { " дн." }),
            )
            .changed()
        {
            *settings_changed = true;
        }
        reference::caption(&mut cols[1], tr("Keep archives", "Хранить копий"));
        if cols[1]
            .add(
                egui::DragValue::new(&mut settings.keep)
                    .range(1..=50)
                    .suffix(if en { " copies" } else { " копий" }),
            )
            .changed()
        {
            *settings_changed = true;
        }
    });
    ui.add_space(12.);
    ui.separator();
    ui.add_space(10.);
    reference::actions(ui, |ui| {
        if ui
            .add(reference::primary_ui(
                ui,
                if en {
                    "Create automatic backup now"
                } else {
                    "Создать автоматическую копию сейчас"
                },
            ))
            .clicked()
        {
            let days = settings.every_days;
            let keep = settings.keep;
            m.start(move || {
                let path = backup::auto_backup(days, keep)?;
                let message = if path.as_os_str().is_empty() {
                    if en {
                        "Backup already current"
                    } else {
                        "Свежая копия уже есть"
                    }
                    .to_owned()
                } else {
                    format!(
                        "{} · {}",
                        if en { "Saved" } else { "Сохранено" },
                        path.display()
                    )
                };
                Ok((message, None))
            });
        }
        if ui.button(tr("Back", "Назад")).clicked() {
            m.view = BackupView::History;
        }
    });
}
fn create_form(ui: &mut Ui, m: &mut Manager, en: bool) {
    let tr = |en_label: &'static str, ru: &'static str| if en { en_label } else { ru };
    reference::section(
        ui,
        if en {
            "Create backup"
        } else {
            "Резервная копия"
        },
    );
    ui.weak(tr(
        "Private key files are excluded. Use a password for vault data or sensitive scripts.",
        "Файлы закрытых ключей исключены. Задайте пароль для хранилища и конфиденциальных команд.",
    ));
    ui.add_space(10.);
    ui.separator();
    ui.add_space(8.);
    reference::caption(ui, tr("STEP 1 OF 2", "ШАГ 1 ИЗ 2"));
    ui.label(
        RichText::new(tr("Choose what to save", "Выберите данные"))
            .size(17.)
            .strong(),
    );
    ui.add_space(6.);
    ui.horizontal_wrapped(|ui| {
        ui.checkbox(
            &mut m.selection.preferences,
            if en {
                "Settings and shell profiles"
            } else {
                "Настройки и тема"
            },
        );
        ui.checkbox(&mut m.selection.snippets, "Snippets");
        ui.checkbox(
            &mut m.selection.ssh_hosts,
            if en { "SSH hosts" } else { "SSH-хосты" },
        );
    });
    ui.horizontal_wrapped(|ui| {
        ui.checkbox(
            &mut m.selection.ssh_keys,
            if en {
                "Key metadata"
            } else {
                "Метаданные ключей"
            },
        );
        ui.checkbox(
            &mut m.selection.tunnels,
            if en { "Tunnels" } else { "Туннели" },
        );
        ui.checkbox(
            &mut m.selection.prompt,
            if en {
                "Prompt"
            } else {
                "Приглашение"
            },
        );
        ui.checkbox(
            &mut m.selection.session_layouts,
            if en { "Layouts" } else { "Раскладки" },
        );
    });
    ui.add_space(4.);
    ui.checkbox(
        &mut m.selection.secrets,
        if en {
            "Vault credentials (archive password required)"
        } else {
            "Секреты: пароли и фразы ключей (требует пароль архива)"
        },
    );
    ui.add_space(12.);
    ui.separator();
    ui.add_space(8.);
    reference::caption(ui, tr("STEP 2 OF 2", "ШАГ 2 ИЗ 2"));
    ui.label(
        RichText::new(tr("Destination and protection", "Путь и защита"))
            .size(17.)
            .strong(),
    );
    ui.add_space(6.);
    reference::caption(
        ui,
        if en {
            "Destination file"
        } else {
            "Файл архива"
        },
    );
    let hint = m.default_path();
    ui.add(
        egui::TextEdit::singleline(&mut m.path)
            .hint_text(hint)
            .desired_width(f32::INFINITY)
            .margin(egui::Margin::symmetric(10, 8)),
    );
    ui.add_space(8.);
    ui.columns(2, |cols| {
        reference::field(
            &mut cols[0],
            tr("Password", "Пароль"),
            &mut m.password,
            true,
        );
        reference::field(
            &mut cols[1],
            tr("Repeat password", "Повтор пароля"),
            &mut m.password2,
            true,
        );
    });
    ui.add_space(6.);
    ui.weak(tr(
        "Leave the password empty for an unencrypted archive. Encryption is required for vault secrets.",
        "Оставьте пароль пустым для архива без шифрования. Для секретов шифрование обязательно.",
    ));
    reference::actions(ui, |ui| {
        if ui
            .add_enabled(
                m.selection.any(),
                reference::primary_ui(
                    ui,
                    if en {
                        "Create backup"
                    } else {
                        "Создать копию"
                    },
                ),
            )
            .clicked()
        {
            let job = Manager {
                path: m.default_path(),
                selection: m.selection.clone(),
                password: std::mem::take(&mut m.password),
                password2: std::mem::take(&mut m.password2),
                ..Default::default()
            };
            m.start(move || {
                let path = create_backup(&job)?;
                crate::logging::system("INFO", "backup", "created", "Archive saved locally");
                Ok((
                    format!(
                        "{} · {path}",
                        if en {
                            "Archive saved"
                        } else {
                            "Копия создана"
                        }
                    ),
                    None,
                ))
            });
        }
        if ui.button(tr("Cancel", "Отмена")).clicked() {
            m.view = BackupView::History;
            m.password.clear();
            m.password2.clear();
        }
    });
}
fn restore_form(ui: &mut Ui, m: &mut Manager, en: bool) {
    let tr = |en_label: &'static str, ru: &'static str| if en { en_label } else { ru };
    reference::section(
        ui,
        if en {
            "Restore"
        } else {
            "Восстановление"
        },
    );
    ui.weak(if en{"Only restore trusted archives. Selected files will be replaced. Restart after restoring settings."}else{"Файл архива. Данные перезаписываются атомарно; выбранные категории будут заменены содержимым архива."});
    ui.add_space(10.);
    reference::caption(
        ui,
        if en {
            "Archive file"
        } else {
            "Файл архива"
        },
    );
    if ui
        .add(
            egui::TextEdit::singleline(&mut m.restore_path)
                .hint_text(format!("….{EXTENSION}", EXTENSION = backup::EXTENSION))
                .desired_width(f32::INFINITY)
                .margin(egui::Margin::symmetric(10, 8)),
        )
        .changed()
    {
        m.preview = None;
        m.confirm_restore = false;
    }
    ui.add_space(8.);
    reference::caption(
        ui,
        if en {
            "Archive password"
        } else {
            "Пароль архива"
        },
    );
    let mut verify = false;
    ui.horizontal(|ui| {
        ui.add(
            egui::TextEdit::singleline(&mut m.restore_password)
                .password(true)
                .desired_width(240.)
                .margin(egui::Margin::symmetric(10, 8)),
        );
        verify = ui
            .add(reference::primary_ui(
                ui,
                if en {
                    "Verify and preview"
                } else {
                    "Проверить и показать"
                },
            ))
            .clicked();
    });
    if verify {
        {
            let path = m.restore_path.clone();
            let password = std::mem::take(&mut m.restore_password);
            m.start(move || {
                let (archive, contents) = open_archive(&path, &password)?;
                let pv = backup::preview(&contents);
                let items = pv
                    .items
                    .iter()
                    .map(|(name, n)| {
                        format!(
                            "{} · {n}",
                            if en {
                                match *name {
                                    "настройки" => "Settings",
                                    "SSH-хосты" => "Hosts",
                                    "метаданные ключей" => "Key metadata",
                                    "туннели" => "Tunnels",
                                    "раскладки" => "Layouts",
                                    "приглашение" => "Prompt",
                                    "секреты" => "Secrets",
                                    other => other,
                                }
                            } else {
                                *name
                            }
                        )
                    })
                    .collect::<Vec<_>>()
                    .join(", ");
                let status = match (archive.encrypted, en) {
                    (true, true) => "Encrypted",
                    (false, true) => "Plain",
                    (true, false) => "Зашифрован",
                    _ => "Без шифрования",
                };
                Ok((
                    format!("{status} · v{} · {items}", archive.app_version),
                    Some((pv, contents, path)),
                ))
            });
        }
    }
    if m.preview.is_some() {
        ui.horizontal_wrapped(|ui| {
            ui.checkbox(
                &mut m.restore_selection.preferences,
                if en {
                    "Settings and shell profiles"
                } else {
                    "Настройки"
                },
            );
            ui.checkbox(&mut m.restore_selection.snippets, "Snippets");
            ui.checkbox(
                &mut m.restore_selection.ssh_hosts,
                if en { "SSH hosts" } else { "SSH-хосты" },
            );
            ui.checkbox(
                &mut m.restore_selection.ssh_keys,
                if en { "Keys" } else { "Ключи" },
            );
        });
        ui.horizontal_wrapped(|ui| {
            ui.checkbox(
                &mut m.restore_selection.tunnels,
                if en { "Tunnels" } else { "Туннели" },
            );
            ui.checkbox(
                &mut m.restore_selection.prompt,
                if en {
                    "Prompt"
                } else {
                    "Приглашение"
                },
            );
            ui.checkbox(
                &mut m.restore_selection.session_layouts,
                if en { "Layouts" } else { "Раскладки" },
            );
            ui.checkbox(
                &mut m.restore_selection.secrets,
                if en { "Vault" } else { "Секреты" },
            );
        });
        ui.add_space(8.);
        ui.separator();
        reference::actions(ui, |ui| {
            if ui
                .add(
                    egui::Button::new(
                        RichText::new(if en {
                            "Restore selected…"
                        } else {
                            "Восстановить выбранное…"
                        })
                        .color(design::Ink::of(ui).danger),
                    )
                    .stroke(egui::Stroke::new(1., design::Ink::of(ui).danger)),
                )
                .clicked()
            {
                m.confirm_restore = true;
            }
            if ui.button(tr("Cancel", "Отмена")).clicked() {
                m.preview = None;
                m.confirm_restore = false;
            }
        });
        let decision = if m.confirm_restore {
            confirm(
                ui.ctx(),
                "backup",
                "Restore backup?",
                "Selected local settings will be replaced by the previewed backup.",
                "Restore",
            )
        } else {
            None
        };
        if decision.is_some() {
            m.confirm_restore = false;
        }
        if decision == Some(true) {
            match restore_backup(m) {
                Ok(categories) => {
                    m.message = format!("Восстановлено: {}", categories.join(", "));
                }
                Err(e) => m.message = format!("{e:#}"),
            }
        }
    }
}
fn local_archives() -> Result<Vec<std::path::PathBuf>> {
    let entries = match std::fs::read_dir(backup::default_dir()?) {
        Ok(v) => v,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(e.into()),
    };
    let mut files = Vec::new();
    for entry in entries {
        let entry = entry?;
        let path = entry.path();
        if path.extension().is_some_and(|ext| ext == backup::EXTENSION)
            && entry.file_type()?.is_file()
        {
            files.push(path);
        }
    }
    files.sort_unstable_by(|a, b| b.cmp(a));
    Ok(files)
}
fn create_backup(m: &Manager) -> Result<String> {
    if m.selection.secrets && m.password.is_empty() {
        anyhow::bail!("Задайте пароль для архива с секретами");
    }
    if m.password != m.password2 {
        anyhow::bail!("Пароли не совпадают");
    }
    let path = m.default_path();
    anyhow::ensure!(!path.is_empty(), "Укажите файл архива");
    let path = std::path::PathBuf::from(path);
    let base = xterm_core::platform::config_root()?;
    let archive = backup::create(&base, &m.selection, Some(&m.password))?;
    anyhow::ensure!(
        !path.exists(),
        "Backup already exists. Choose a new filename."
    );
    archive.save(&path)?;
    Ok(path.display().to_string())
}

fn open_archive(path: &str, password: &str) -> Result<(backup::Archive, backup::Contents)> {
    anyhow::ensure!(!path.trim().is_empty(), "Укажите файл архива");
    let archive = backup::Archive::load(std::path::Path::new(path.trim()))?;
    let contents = archive.open(if password.is_empty() {
        None
    } else {
        Some(password)
    })?;
    Ok((archive, contents))
}

fn restore_backup(m: &Manager) -> Result<Vec<&'static str>> {
    let (_, contents, path) = m.preview.as_ref().context("Preview the archive first")?;
    anyhow::ensure!(
        *path == m.restore_path,
        "Archive path changed. Preview it again."
    );
    anyhow::ensure!(
        m.restore_selection.preferences
            || m.restore_selection.snippets
            || m.restore_selection.ssh_hosts
            || m.restore_selection.ssh_keys
            || m.restore_selection.tunnels
            || m.restore_selection.prompt
            || m.restore_selection.session_layouts
            || m.restore_selection.secrets,
        "Выберите хотя бы одну категорию"
    );
    let base = xterm_core::platform::config_root()?;
    backup::restore(&base, contents, &m.restore_selection)
}
