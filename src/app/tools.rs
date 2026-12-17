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
        if !self.extras.live || !self.tab().pane().recipient {
            return;
        }
        let active = self.tab().pane().id;
        for pane in self.tabs.iter_mut().flat_map(|t| &mut t.panes) {
            if pane.recipient && pane.id != active {
                send(pane);
            }
        }
    }
    pub(super) fn save_prefs(&mut self, prefs: Preferences) -> Result<()> {
        session::write(session::PREFS, &prefs)?;
        self.extras.prefs = prefs;
        Ok(())
    }
    fn open_profile(&mut self, ctx: &egui::Context, profile: Profile) -> Result<()> {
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
        let response =
            egui::Modal::new(egui::Id::unique(("tools", d.kind as u8))).show(ctx, |ui| {
                ui.set_width(if matches!(d.kind, Tasks | Daemon | Projects) {
                    690_f32.min(ctx.content_rect().width() - 48.)
                } else if d.kind == Ssh {
                    560_f32.min(ctx.content_rect().width() - 48.)
                } else {
                    410.
                });
                ui.heading(COMMANDS.iter().find(|c| c.0 == d.kind).unwrap().1);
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
        }
    }
    fn tool_contents(&mut self, ui: &mut Ui, d: &mut Dialog) -> Result<bool> {
        match d.kind {
            Projects => return self.projects_ui(ui, d),
            Spaces => return self.spaces_ui(ui, d),
            Tasks | Daemon => return self.manage(ui, d.kind),
            Ssh => return self.connections(ui),
            Profiles => {
                ui.label("Запускается установленная на компьютере оболочка.");
                for (profile, name) in Profile::choices() {
                    if ui.button(name).clicked() {
                        self.open_profile(ui.ctx(), profile)?;
                        return Ok(true);
                    }
                }
                if ui.button("Изолированный контейнер…").clicked() {
                    d.kind = Isolate;
                    d.text = "alpine:latest".into();
                    d.error.clear();
                }
            }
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
                        d.targets.len() > 1,
                        egui::Button::new("Включить трансляцию"),
                    )
                    .clicked()
                {
                    ensure!(
                        self.tab().pane().process_status.is_none(),
                        "Процесс завершён"
                    );
                    for pane in self.tabs.iter_mut().flat_map(|t| &mut t.panes) {
                        pane.recipient = d.targets.contains(&pane.id);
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
            Custom => {
                ui.label("Сниппеты сохраняются открытым текстом. Вставка без Enter.");
                let mut prefs = self.extras.prefs.clone();
                let mut remove = None;
                let mut insert = None;
                egui::ScrollArea::vertical()
                    .max_height(170.)
                    .show(ui, |ui| {
                        for (i, (name, cmd)) in prefs.commands.iter().enumerate() {
                            ui.horizontal(|ui| {
                                if ui.small_button("Вставить").clicked() {
                                    insert = Some(cmd.clone());
                                }
                                if ui.small_button("×").clicked() {
                                    remove = Some(i);
                                }
                                if ui
                                    .selectable_label(false, name)
                                    .on_hover_text(cmd)
                                    .clicked()
                                {
                                    d.text = name.clone();
                                    d.extra = cmd.clone();
                                }
                            });
                        }
                    });
                if let Some(cmd) = insert {
                    self.tab().pane().pending = Some(cmd);
                    return Ok(true);
                }
                if let Some(i) = remove {
                    prefs.commands.remove(i);
                    self.save_prefs(prefs)?;
                    return Ok(false);
                }
                ui.add(egui::TextEdit::singleline(&mut d.text).hint_text("Название"));
                ui.add(egui::TextEdit::singleline(&mut d.extra).hint_text("Команда"));
                if ui.button("Сохранить по имени").clicked() {
                    ensure!(
                        !d.text.trim().is_empty()
                            && !d.extra.trim().is_empty()
                            && !d.extra.chars().any(char::is_control),
                        "Введите имя и однострочную команду"
                    );
                    prefs.commands.retain(|c| c.0 != d.text.trim());
                    prefs
                        .commands
                        .push((d.text.trim().to_owned(), d.extra.clone()));
                    self.save_prefs(prefs)?;
                    d.text.clear();
                    d.extra.clear();
                    d.error.clear();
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
