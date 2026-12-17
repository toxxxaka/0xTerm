use super::*;
use crate::ssh::{self, Connection, Direction, Forward, Mode};
use anyhow::ensure;

#[derive(Default)]
pub(super) struct Manager {
    list: Vec<Connection>,
    draft: Connection,
    deleting: bool,
    message: String,
}
impl Manager {
    pub(super) fn load(selected: Option<u64>) -> Result<Self> {
        let list = ssh::load()?;
        let draft = list
            .iter()
            .find(|c| Some(c.id) == selected)
            .or_else(|| list.first())
            .cloned()
            .unwrap_or_default();
        Ok(Self {
            list,
            draft,
            ..Default::default()
        })
    }
    fn save(&mut self) -> Result<()> {
        let mut c = self.draft.clone();
        c.name = c.name.trim().to_owned();
        c.host = c.host.trim().to_owned();
        c.user = c.user.trim().to_owned();
        c.validate()?;
        let mut list = ssh::load()?;
        ensure!(
            !list
                .iter()
                .any(|other| other.id != c.id && other.name.eq_ignore_ascii_case(&c.name)),
            "Это имя уже занято"
        );
        if c.id == 0 {
            c.id = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)?
                .as_micros() as u64;
            ensure!(!list.iter().any(|p| p.id == c.id), "Повторите сохранение");
            list.push(c.clone());
        } else {
            let entry = list
                .iter_mut()
                .find(|p| p.id == c.id)
                .ok_or_else(|| anyhow::anyhow!("Профиль удалён"))?;
            *entry = c.clone();
        }
        ssh::save(&list)?;
        self.draft = c;
        self.list = list;
        self.deleting = false;
        self.message = "Сохранено. Изменения применятся при следующем подключении.".into();
        Ok(())
    }
    fn editor(&mut self, ui: &mut Ui) {
        ui.horizontal_wrapped(|ui| {
            if ui.button("+ Новый").clicked() {
                self.draft = Connection::default();
                self.deleting = false;
                self.message.clear();
            }
            for c in &self.list {
                if ui
                    .selectable_label(c.id == self.draft.id, &c.name)
                    .clicked()
                {
                    self.draft = c.clone();
                    self.deleting = false;
                    self.message.clear();
                }
            }
        });
        ui.separator();
        let c = &mut self.draft;
        egui::Grid::new("ssh-address")
            .num_columns(2)
            .show(ui, |ui| {
                for (name, field, hint) in [
                    ("Профиль", &mut c.name, "Имя подключения"),
                    ("Сервер", &mut c.host, "Хост или IP без логина"),
                    ("Пользователь", &mut c.user, "По умолчанию системный"),
                    ("Файл ключа", &mut c.identity, "~/.ssh/id_ed25519 или пусто"),
                ] {
                    ui.label(name);
                    ui.add(
                        egui::TextEdit::singleline(field)
                            .hint_text(hint)
                            .desired_width(280.),
                    );
                    ui.end_row();
                }
                ui.label("Порт SSH");
                port(ui, &mut c.port);
                ui.end_row();
            });
        ui.checkbox(
            &mut c.reconnect,
            "Подключаться при восстановлении сохранённой сессии",
        );
        ui.small("Аутентификация в терминале через OpenSSH. Настройки ~/.ssh/config отключены.");
        ui.separator();
        ui.horizontal_wrapped(|ui| {
            ui.strong("Проброс портов");
            if ui.button("+ Локальный").clicked() {
                c.forwards.push(Forward::default());
            }
            if ui.button("+ Обратный").clicked() {
                c.forwards.push(Forward {
                    direction: Direction::Remote,
                    ..Default::default()
                });
            }
        });
        let mut remove = None;
        for (i, f) in c.forwards.iter_mut().enumerate() {
            ui.push_id(i, |ui| {
                ui.horizontal_wrapped(|ui| {
                    let local = f.direction == Direction::Local;
                    let (from, to) = if local {
                        ("ПК", "сервер")
                    } else {
                        ("Сервер", "ПК")
                    };
                    ui.label(from);
                    port(ui, &mut f.listen);
                    ui.label(format!("→ {to}"));
                    ui.add(egui::TextEdit::singleline(&mut f.host).desired_width(145.));
                    port(ui, &mut f.port);
                    if ui.button("×").clicked() {
                        remove = Some(i);
                    }
                });
            });
        }
        if !c.forwards.is_empty() {
            ui.small("Слева порт приёма на 127.0.0.1. Справа адрес и порт назначения с противоположной стороны.");
        }
        if let Some(i) = remove {
            c.forwards.remove(i);
        }
        ui.separator();
        ui.horizontal(|ui| {
            let mut enabled = c.socks.is_some();
            if ui.checkbox(&mut enabled, "SOCKS5 · 127.0.0.1").changed() {
                c.socks = enabled.then_some(1080);
            }
            if let Some(p) = &mut c.socks {
                port(ui, p);
            }
        });
        if c.socks.is_some() {
            ui.label("Через туннель · домены с поддоменами, через запятую");
            ui.add(
                egui::TextEdit::singleline(&mut c.domains)
                    .desired_width(f32::INFINITY)
                    .hint_text("example.org, internal.example.net"),
            );
            ui.small("Остальные адреса идут напрямую. Выберите экспортированный PAC в настройках прокси приложения.");
        }
    }
}
fn port(ui: &mut Ui, value: &mut u16) {
    ui.add(egui::DragValue::new(value).range(1..=65535).speed(1.));
}
impl TerminalApp {
    pub(super) fn connections(&mut self, ui: &mut Ui) -> Result<bool> {
        let current = self.tab().pane();
        let active = if let Profile::Ssh { id, mode } = current.profile {
            Some((id, mode, current.process_status.is_none()))
        } else {
            None
        };
        let m = &mut self.extras.ssh;
        let height = (ui.ctx().content_rect().height() - 215.).clamp(100., 520.);
        egui::ScrollArea::vertical()
            .max_height(height)
            .show(ui, |ui| m.editor(ui));
        ui.separator();
        let mut launch = None;
        let mut save = false;
        let mut export = false;
        let mut disconnect = false;
        let mut retry = false;
        ui.horizontal_wrapped(|ui| {
            save = ui.button("Сохранить").clicked();
            if ui.button("Сохранить и подключить").clicked() {
                launch = Some(Mode::Full);
            }
            if m.draft.has_tunnels() {
                if ui.button("Только туннели").clicked() {
                    launch = Some(Mode::Tunnel);
                }
                if ui.button("Только оболочка").clicked() {
                    launch = Some(Mode::Shell);
                }
            }
        });
        ui.horizontal_wrapped(|ui| {
            if m.draft.socks.is_some() {
                export = ui.button("Сохранить и экспортировать PAC").clicked();
            }
            if m.draft.id != 0 && ui.button("Удалить…").clicked() {
                m.deleting = true;
            }
            if let Some((id, _, running)) = active {
                if id == m.draft.id {
                    if running {
                        disconnect = ui.button("Отключить эту панель").clicked();
                    } else {
                        retry = ui.button("Повторить в этой панели").clicked();
                    }
                }
            }
        });
        if m.deleting {
            ui.label("Удалить профиль? Сохранённые панели потеряют автоподключение.");
            let mut confirm = false;
            ui.horizontal(|ui| {
                confirm = ui.button("Удалить профиль").clicked();
                if ui.button("Отмена").clicked() {
                    m.deleting = false;
                }
            });
            if confirm {
                let id = m.draft.id;
                ensure!(
                    !self
                        .tabs
                        .iter()
                        .chain(self.extras.spaces.others.iter().flat_map(|s| &s.tabs))
                        .flat_map(|t| &t.panes)
                        .any(|p| matches!(p.profile,Profile::Ssh{id:pid,..} if id==pid)
                            && p.process_status.is_none()),
                    "Сначала отключите активные панели профиля"
                );
                let mut list = ssh::load()?;
                list.retain(|p| p.id != id);
                ssh::save(&list)?;
                *m = Manager::load(None)?;
            }
        }
        if save || launch.is_some() || export || retry {
            m.save()?;
        }
        if export {
            let path = m.draft.export()?;
            ui.ctx().copy_text(path.display().to_string());
            m.message = format!("Путь скопирован · {}", path.display());
        }
        if !m.message.is_empty() {
            ui.label(&m.message);
        }
        if disconnect || retry {
            let (id, mode, _) = active.unwrap();
            self.stop_live();
            let old = self.tab().pane();
            let profile = Profile::Ssh { id, mode };
            let mut pane = if retry {
                Pane::open(ui.ctx(), old.id, profile, old.origin.clone(), "")?
            } else {
                Pane::offline(
                    ui.ctx(),
                    old.id,
                    profile,
                    old.origin.clone(),
                    "SSH отключён".into(),
                )
            };
            pane.name = old.name.clone();
            pane.font_size = old.font_size;
            old.backend.terminate()?;
            *old = pane;
            return Ok(true);
        }
        if let Some(mode) = launch {
            let c = &m.draft;
            let name = if mode == Mode::Tunnel {
                format!("{} · туннель", c.name)
            } else {
                c.name.clone()
            };
            let profile = Profile::Ssh { id: c.id, mode };
            let id = self.serial + 1;
            let mut pane = Pane::open(ui.ctx(), id, profile, std::env::current_dir()?, "")?;
            pane.name = name;
            self.serial = id;
            self.current = self.tabs.len();
            self.tabs.push(Tab::new(pane));
            self.reveal = true;
            return Ok(true);
        }
        Ok(false)
    }
}
