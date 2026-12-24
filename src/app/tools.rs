use super::*;
use crate::colors::Scheme as ThemeChoice;
use anyhow::ensure;
impl TerminalApp {
    pub(super) fn stop_live(&mut self) {
        self.extras.live = false;
        self.extras.windows.clear();
        for pane in self.tabs.iter_mut().flat_map(|t| &mut t.panes) {
            pane.recipient = false;
        }
    }
    pub(super) fn mirror(&mut self, mut send: impl FnMut(&mut Pane)) {
        if !self.extras.live {
            return;
        }
        let active = self.tab().pane().id;
        if self.tab().pane().process_status.is_some() {
            return;
        }
        for pane in self.tabs.iter_mut().flat_map(|t| &mut t.panes) {
            if pane.recipient && pane.id != active && pane.process_status.is_none() {
                send(pane);
            }
        }
    }
    pub(super) fn save_prefs(&mut self, prefs: Preferences) -> Result<()> {
        session::write(session::PREFS, &prefs)?;
        self.extras.prefs = prefs;
        Ok(())
    }
    pub(super) fn open_profile(&mut self, ctx: &egui::Context, profile: Profile) -> Result<()> {
        let cwd = if profile.isolated() {
            "/".into()
        } else {
            std::env::current_dir()?
        };
        let pane = if let Some((root, env)) = &self.extras.spaces.project {
            if profile.isolated() {
                Pane::open(ctx, self.serial + 1, profile, cwd, &self.prompt)?
            } else {
                Pane::project(
                    ctx,
                    self.serial + 1,
                    profile,
                    root.clone(),
                    &self.prompt,
                    env,
                )?
            }
        } else {
            Pane::open(ctx, self.serial + 1, profile, cwd, &self.prompt)?
        };
        self.serial += 1;
        self.current = self.tabs.len();
        self.tabs.push(Tab::new(pane));
        self.reveal = true;
        Ok(())
    }
    pub(super) fn tool_dialog(&mut self, ctx: &egui::Context, mut d: Dialog) {
        let sftp_width = {
            let appearance = &self.extras.prefs.appearance;
            let rail = if appearance.sidebar {
                if appearance.compact_rail {
                    60.
                } else {
                    240.
                }
            } else {
                0.
            };
            (ctx.content_rect().width() - rail - 48.).clamp(520., 1560.)
        };
        let response =
            egui::Modal::new(egui::Id::unique(("tools", d.kind as u8))).show(ctx, |ui| {
                ui.set_width(match d.kind {
                    Tasks | Daemon | Projects | Custom | Keys | Tunnels | Logs | Containers => {
                        820_f32.min(ctx.content_rect().width() - 48.)
                    }
                    Backup => 620_f32.min(ctx.content_rect().width() - 48.),
                    Update => 620_f32.min(ctx.content_rect().width() - 48.),
                    Sftp => sftp_width.min(ctx.content_rect().width() - 48.),
                    Ssh => 680_f32.min(ctx.content_rect().width() - 48.),
                    _ => 410.,
                });
                ui.heading(page_title(d.kind, self.extras.prefs.appearance.english));
                let result = self.tool_contents(ui, &mut d);
                if let Err(e) = &result {
                    d.error = format!("{e:#}");
                }
                if !d.error.is_empty() {
                    ui.colored_label(Color32::LIGHT_RED, &d.error);
                }
                if ui.button("Закрыть (Esc)").clicked() {
                    ui.close();
                }
                matches!(result, Ok(true))
            });
        if !response.should_close() && !response.inner {
            self.dialog = Some(d);
        } else if matches!(d.kind, Tasks | Daemon) {
            self.extras.manager.clear();
        } else if d.kind == Containers {
            self.extras.containers.clear();
        }
    }
    pub(super) fn tool_contents(&mut self, ui: &mut Ui, d: &mut Dialog) -> Result<bool> {
        match d.kind {
            Settings => return self.settings(ui, d),
            Projects => return self.projects_ui(ui, d),
            Spaces => return self.spaces_ui(ui, d),
            Tasks | Daemon => return self.manage(ui, d.kind),
            Ssh => return self.connections(ui),
            Containers => return super::containers_ui::containers_ui(self, ui, d),
            Backup => return super::backup_ui::backup_ui(self, ui),
            Update => return super::updates_ui::update_ui(self, ui),
            Sftp => return super::sftp::sftp_ui(self, ui),
            Custom => {
                self.snippets_ui(ui)?;
                return Ok(false);
            }
            Snippets => {
                self.snippets_page(ui)?;
                return Ok(false);
            }
            Keys => {
                self.keys_ui(ui)?;
                return Ok(false);
            }
            Tunnels => {
                self.tunnels_ui(ui)?;
                return Ok(false);
            }
            Logs => {
                self.logs_ui(ui, d)?;
                return Ok(false);
            }
            Profiles => return self.profile_page(ui),
            Isolate => {
                ui.label("Локальный Linux-образ с /bin/sh и sleep. Без сети и каталогов хоста. Контейнер остаётся на диске и продолжает работать после закрытия панели.");
                let running = self.tab().pane().process_status.is_none();
                if let Profile::Container { engine, id } = &self.tab().pane().profile {
                    ui.monospace(format!("{} · {}", engine.bin(), &id[..12]));
                    if running && ui.button("Остановить контейнер и его процессы").clicked()
                    {
                        engine.stop(id)?;
                        self.stop_live();
                        return Ok(true);
                    }
                }
                ui.text_edit_singleline(&mut d.text);
                for engine in [Engine::Podman, Engine::Docker] {
                    if ui.button(format!("Создать · {}", engine.bin())).clicked() {
                        let profile = engine.create(d.text.trim())?;
                        self.open_profile(ui.ctx(), profile)?;
                        return Ok(true);
                    }
                }
            }
            TabColor => {
                ui.label("Цвет подчёркивания вкладки. Несколько вкладок могут иметь один цвет.");
                ui.horizontal_wrapped(|ui| {
                    let current = self.tab().color;
                    for (name, rgb) in [
                        ("Без цвета", None),
                        ("Мята", Some(0x61FFB0)),
                        ("Голубой", Some(0x61A8FF)),
                        ("Жёлтый", Some(0xFFD861)),
                        ("Розовый", Some(0xFF61B0)),
                        ("Оранжевый", Some(0xFF9F61)),
                        ("Сиреневый", Some(0xB061FF)),
                    ] {
                        let color = rgb
                            .map(|c| Color32::from_rgb((c >> 16) as u8, (c >> 8) as u8, c as u8));
                        let swatch = |ui: &mut egui::Ui| -> egui::Response {
                            let (rect, r) =
                                ui.allocate_exact_size(egui::vec2(64., 30.), egui::Sense::click());
                            ui.painter()
                                .rect_filled(rect, 6., color.unwrap_or(chrome::SIGNAL));
                            if color.is_none() {
                                ui.painter().rect_stroke(
                                    rect,
                                    6,
                                    egui::Stroke::new(1., Color32::GRAY),
                                    egui::StrokeKind::Inside,
                                );
                            }
                            r
                        };
                        let selected = current == rgb.map(|c| c & 0xFFFFFF);
                        let r = swatch(ui).on_hover_text(name);
                        if r.clicked() {
                            self.tab().color = rgb;
                        }
                        if selected {
                            ui.painter().rect_stroke(
                                r.rect,
                                6,
                                egui::Stroke::new(2., Color32::WHITE),
                                egui::StrokeKind::Inside,
                            );
                        }
                    }
                });
            }
            Scheme => {
                for scheme in [
                    ThemeChoice::Midnight,
                    ThemeChoice::Ocean,
                    ThemeChoice::Forest,
                    ThemeChoice::Amber,
                ] {
                    let (bg, fg) = scheme.palette();
                    if ui
                        .add_sized(
                            [390., 34.],
                            egui::Button::new(
                                RichText::new(format!("{scheme:?}    ~/code  ❯ cargo test"))
                                    .monospace()
                                    .color(fg),
                            )
                            .fill(bg),
                        )
                        .clicked()
                    {
                        let mut prefs = self.extras.prefs.clone();
                        prefs.theme = scheme;
                        self.save_prefs(prefs)?;
                        return Ok(true);
                    }
                }
            }
            Broadcast => {
                ui.label("Все клавиши, включая пароли и Ctrl+C, получат отмеченные панели. Вставка требует подтверждения. Для остановки нажмите «Стоп трансляции».");
                ui.checkbox(
                    &mut d.windows,
                    "Открыть вывод получателей в отдельных окнах",
                );
                let source = self.tab().pane().id;
                egui::ScrollArea::vertical()
                    .max_height(240.)
                    .show(ui, |ui| {
                        for tab in &self.tabs {
                            for pane in &tab.panes {
                                let mut checked = d.targets.contains(&pane.id);
                                if ui
                                    .add_enabled(
                                        pane.id != source && pane.process_status.is_none(),
                                        egui::Checkbox::new(
                                            &mut checked,
                                            format!("{} / {}  #{}", tab.name, pane.name, pane.id),
                                        ),
                                    )
                                    .changed()
                                {
                                    d.targets.retain(|&id| id != pane.id);
                                    if checked {
                                        d.targets.push(pane.id);
                                    }
                                }
                            }
                        }
                    });
                if ui
                    .add_enabled(
                        !d.targets.is_empty(),
                        egui::Button::new(if self.extras.prefs.appearance.english {
                            "Start broadcast"
                        } else {
                            "Включить трансляцию"
                        }),
                    )
                    .clicked()
                {
                    ensure!(
                        self.tab().pane().process_status.is_none(),
                        "Процесс завершён"
                    );
                    for pane in self.tabs.iter_mut().flat_map(|t| &mut t.panes) {
                        pane.recipient = d.targets.contains(&pane.id) && pane.id != source;
                    }
                    if d.windows {
                        self.extras.windows = d
                            .targets
                            .iter()
                            .copied()
                            .filter(|&id| id != source)
                            .collect();
                    }
                    self.extras.live = true;
                    return Ok(true);
                }
            }
            Forget => {
                ui.label("Удалить снимок? Открытые панели и контейнеры сохранятся.");
                if ui.button("Удалить снимок").clicked() {
                    let path = crate::prompt::path()?.with_file_name(session::FILE);
                    match std::fs::remove_file(path) {
                        Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e.into()),
                        _ => self.extras.notice = "Автовосстановление отключено".into(),
                    }
                    return Ok(true);
                }
            }
            _ => unreachable!(),
        }
        Ok(false)
    }
}
