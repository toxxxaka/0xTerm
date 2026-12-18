//! Диалог резервного копирования и восстановления.
use super::*;
use crate::backup;
use anyhow::Result;
use egui::{Color32, Ui};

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
}

impl Manager {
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
    let mut settings = app.extras.prefs.backup.clone();
    let mut settings_changed = false;
    ui.heading("Автоматические копии");
    if ui
        .checkbox(&mut settings.auto, "Создавать автоматически при запуске")
        .changed()
    {
        settings_changed = true;
    }
    ui.horizontal(|ui| {
        ui.label("Раз в");
        if ui
            .add(egui::DragValue::new(&mut settings.every_days).range(1..=365))
            .changed()
        {
            settings_changed = true;
        }
        ui.label("дней, хранить");
        if ui
            .add(egui::DragValue::new(&mut settings.keep).range(1..=50))
            .changed()
        {
            settings_changed = true;
        }
        ui.label("копий");
    });
    if ui.button("Создать автоматическую копию сейчас").clicked() {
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
    ui.heading("Резервная копия");
    ui.label("Копия хранит JSON-файл с версией формата и контрольной суммой SHA-256. Пароли и ключи включаются только в зашифрованный паролем архив.");
    ui.add_space(4.);
    ui.horizontal(|ui| {
        ui.checkbox(&mut m.selection.preferences, "Настройки и тема");
        ui.checkbox(&mut m.selection.snippets, "Snippets");
        ui.checkbox(&mut m.selection.ssh_hosts, "SSH-хосты");
    });
    ui.horizontal(|ui| {
        ui.checkbox(&mut m.selection.ssh_keys, "Метаданные ключей");
        ui.checkbox(&mut m.selection.tunnels, "Туннели");
        ui.checkbox(&mut m.selection.prompt, "Приглашение");
        ui.checkbox(&mut m.selection.session_layouts, "Раскладки");
    });
    ui.checkbox(
        &mut m.selection.secrets,
        "Секреты: пароли и фразы ключей (требует пароль архива)",
    );
    ui.horizontal(|ui| {
        ui.label("Файл:");
        let hint = m.default_path();
        ui.add(
            egui::TextEdit::singleline(&mut m.path)
                .hint_text(hint)
                .desired_width(f32::INFINITY),
        );
    });
    ui.horizontal(|ui| {
        ui.label("Пароль:");
        ui.add(egui::TextEdit::singleline(&mut m.password).password(true));
        ui.label("Повтор:");
        ui.add(egui::TextEdit::singleline(&mut m.password2).password(true));
    });
    ui.horizontal(|ui| {
        if ui
            .add_enabled(m.selection.any(), egui::Button::new("Создать копию"))
            .clicked()
        {
            match create_backup(m) {
                Ok(path) => {
                    m.message = format!("Копия создана: {path}");
                    crate::logging::system("INFO", "backup", "created", &format!("path={path}"));
                }
                Err(e) => m.message = format!("{e:#}"),
            }
        }
    });
    ui.separator();
    ui.heading("Восстановление");
    ui.label("Файл архива. Данные перезаписываются атомарно; выбранные категории будут заменены содержимым архива.");
    ui.horizontal(|ui| {
        ui.label("Файл:");
        ui.add(
            egui::TextEdit::singleline(&mut m.restore_path)
                .hint_text(format!("….{EXTENSION}", EXTENSION = backup::EXTENSION))
                .desired_width(f32::INFINITY),
        );
    });
    ui.horizontal(|ui| {
        ui.label("Пароль:");
        ui.add(egui::TextEdit::singleline(&mut m.restore_password).password(true));
        if ui.button("Проверить и показать").clicked() {
            m.message.clear();
            match open_archive(&m.restore_path, &m.restore_password) {
                Ok((archive, contents)) => {
                    let pv = backup::preview(&contents);
                    m.message = format!(
                        "Архив {} · формат {} · версия {} · {}",
                        if archive.encrypted {
                            "зашифрован"
                        } else {
                            "без шифрования"
                        },
                        archive.format,
                        archive.app_version,
                        pv.items
                            .iter()
                            .map(|(n, c)| format!("{n}: {c}"))
                            .collect::<Vec<_>>()
                            .join(", "),
                    );
                    m.preview = Some((pv, contents, m.restore_path.clone()));
                }
                Err(e) => {
                    m.preview = None;
                    m.message = format!("{e:#}");
                }
            }
        }
    });
    if m.preview.is_some() {
        ui.horizontal_wrapped(|ui| {
            ui.checkbox(&mut m.restore_selection.preferences, "Настройки");
            ui.checkbox(&mut m.restore_selection.snippets, "Snippets");
            ui.checkbox(&mut m.restore_selection.ssh_hosts, "SSH-хосты");
            ui.checkbox(&mut m.restore_selection.ssh_keys, "Ключи");
        });
        ui.horizontal_wrapped(|ui| {
            ui.checkbox(&mut m.restore_selection.tunnels, "Туннели");
            ui.checkbox(&mut m.restore_selection.prompt, "Приглашение");
            ui.checkbox(&mut m.restore_selection.session_layouts, "Раскладки");
            ui.checkbox(&mut m.restore_selection.secrets, "Секреты");
        });
        if ui.button("Восстановить выбранное").clicked() {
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
    let (_, contents) = open_archive(&m.restore_path, &m.restore_password)?;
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
    backup::restore(&base, &contents, &m.restore_selection)
}
