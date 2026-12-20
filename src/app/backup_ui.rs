//! Диалог резервного копирования и восстановления.
use super::*;
use crate::backup;
use anyhow::Result;
use egui::{Color32, Ui};

type PreviewData = (backup::Preview, backup::Contents, String);
type BackupResult = Result<(String, Option<PreviewData>)>;
#[derive(Default)]
pub(super) struct Manager {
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
    }
    let mut settings = app.extras.prefs.backup.clone();
    let mut settings_changed = false;
    ui.heading(if en {
        "Automatic backups"
    } else {
        "Автоматические копии"
    });
    if ui
        .checkbox(
            &mut settings.auto,
            if en {
                "Back up on startup"
            } else {
                "Создавать автоматически при запуске"
            },
        )
        .changed()
    {
        settings_changed = true;
    }
    ui.horizontal(|ui| {
        ui.label(if en { "Every" } else { "Раз в" });
        if ui
            .add(egui::DragValue::new(&mut settings.every_days).range(1..=365))
            .changed()
        {
            settings_changed = true;
        }
        ui.label(if en {
            "days, keep"
        } else {
            "дней, хранить"
        });
        if ui
            .add(egui::DragValue::new(&mut settings.keep).range(1..=50))
            .changed()
        {
            settings_changed = true;
        }
        ui.label(if en { "archives" } else { "копий" });
    });
    if ui
        .button(if en {
            "Check automatic backup now"
        } else {
            "Создать автоматическую копию сейчас"
        })
        .clicked()
    {
        match backup::auto_backup(settings.every_days, settings.keep) {
            Ok(path) if !path.as_os_str().is_empty() => {
                let m = &mut app.extras.backup;
                m.message = format!("Копия создана: {}", path.display());
            }
            Ok(_) => {
                let m = &mut app.extras.backup;
                m.message = "Свежая копия уже есть".into();
            }
            Err(e) => {
                let m = &mut app.extras.backup;
                m.message = format!("{e:#}");
            }
        }
    }
    if settings_changed {
        app.extras.prefs.backup = settings;
        let prefs = app.extras.prefs.clone();
        app.save_prefs(prefs)?;
    }
    ui.separator();

    let m = &mut app.extras.backup;
    ui.heading(if en {
        "Create backup"
    } else {
        "Резервная копия"
    });
    ui.label(if en{"A password encrypts the archive. Private key files are excluded. Scripts and environment settings may contain sensitive text."}else{"Копия хранит JSON-файл с версией формата и контрольной суммой SHA-256. Пароли и ключи включаются только в зашифрованный паролем архив."});
    ui.add_space(4.);
    ui.horizontal(|ui| {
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
    ui.horizontal(|ui| {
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
    ui.checkbox(
        &mut m.selection.secrets,
        if en {
            "Vault credentials (archive password required)"
        } else {
            "Секреты: пароли и фразы ключей (требует пароль архива)"
        },
    );
    ui.horizontal(|ui| {
        ui.label(if en { "Path" } else { "Файл:" });
        let hint = m.default_path();
        ui.add(
            egui::TextEdit::singleline(&mut m.path)
                .hint_text(hint)
                .desired_width(f32::INFINITY),
        );
    });
    ui.horizontal(|ui| {
        ui.label(if en { "Password" } else { "Пароль:" });
        ui.add(egui::TextEdit::singleline(&mut m.password).password(true));
        ui.label(if en { "Repeat" } else { "Повтор:" });
        ui.add(egui::TextEdit::singleline(&mut m.password2).password(true));
    });
    ui.horizontal(|ui| {
        if ui
            .add_enabled(
                m.selection.any(),
                egui::Button::new(if en {
                    "Create backup"
                } else {
                    "Создать копию"
                }),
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
    });
    ui.separator();
    ui.heading(if en {
        "Restore"
    } else {
        "Восстановление"
    });
    ui.label(if en{"Only restore trusted archives. Selected files will be replaced. Restart after restoring settings."}else{"Файл архива. Данные перезаписываются атомарно; выбранные категории будут заменены содержимым архива."});
    ui.horizontal(|ui| {
        ui.label(if en { "Path" } else { "Файл:" });
        ui.add(
            egui::TextEdit::singleline(&mut m.restore_path)
                .hint_text(format!("….{EXTENSION}", EXTENSION = backup::EXTENSION))
                .desired_width(f32::INFINITY),
        );
    });
    ui.horizontal(|ui| {
        ui.label(if en { "Password" } else { "Пароль:" });
        ui.add(egui::TextEdit::singleline(&mut m.restore_password).password(true));
        if ui
            .button(if en {
                "Verify and preview"
            } else {
                "Проверить и показать"
            })
            .clicked()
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
    });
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
        if ui
            .button(if en {
                "Restore selected"
            } else {
                "Восстановить выбранное"
            })
            .clicked()
        {
            m.confirm_restore = true;
        }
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
    if !m.message.is_empty() {
        ui.colored_label(Color32::LIGHT_BLUE, &m.message);
    }
    Ok(false)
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
