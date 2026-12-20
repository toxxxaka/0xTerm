use super::*;
use anyhow::ensure;
use session::Group;

pub(super) struct Space {
    pub(super) project: Option<(std::path::PathBuf, crate::project::Env)>,
    pub(super) name: String,
    pub(super) tabs: Vec<Tab>,
    pub(super) current: usize,
}
pub(super) struct Collection {
    pub(super) project: Option<(std::path::PathBuf, crate::project::Env)>,
    pub(super) name: String,
    pub(super) others: Vec<Space>,
}
impl Default for Collection {
    fn default() -> Self {
        Self {
            project: None,
            name: "Основное".into(),
            others: vec![],
        }
    }
}
impl TerminalApp {
    pub(super) fn space_groups(&self) -> Vec<Group> {
        let mut groups = vec![Group {
            name: self.extras.spaces.name.clone(),
            count: self.tabs.len(),
            current: self.current,
        }];
        groups.extend(self.extras.spaces.others.iter().map(|s| Group {
            name: s.name.clone(),
            count: s.tabs.len(),
            current: s.current,
        }));
        groups
    }
    // Saved tabs are contiguous, with the selected workspace first.
    pub(super) fn unpack_spaces(&mut self, mut groups: Vec<Group>) {
        let mut spaces = Collection::default();
        while groups.len() > 1 {
            let group = groups.pop().unwrap();
            let tabs = self.tabs.split_off(self.tabs.len() - group.count);
            spaces.others.push(Space {
                project: None,
                name: group.name,
                tabs,
                current: group.current,
            });
        }
        spaces.others.reverse();
        if let Some(first) = groups.pop() {
            spaces.name = first.name;
        }
        self.extras.spaces = spaces;
    }
    pub(super) fn check_space(&self, name: &str) -> Result<()> {
        ensure!(
            session::valid_name(name),
            "Имя должно содержать от 1 до 40 символов"
        );
        ensure!(
            !self
                .space_groups()
                .iter()
                .any(|g| g.name.to_lowercase() == name.to_lowercase()),
            "Имя уже занято"
        );
        Ok(())
    }
    pub(super) fn park(&mut self) {
        self.stop_live();
        self.extras.spaces.others.push(Space {
            project: self.extras.spaces.project.take(),
            name: self.extras.spaces.name.clone(),
            tabs: std::mem::take(&mut self.tabs),
            current: self.current,
        });
    }
    pub(super) fn take_space(&mut self, index: usize) {
        let s = self.extras.spaces.others.remove(index);
        self.extras.spaces.project = s.project;
        self.extras.spaces.name = s.name;
        self.tabs = s.tabs;
        self.current = s.current;
        self.reveal = true;
    }
    pub(super) fn create_space(&mut self, ctx: &egui::Context, name: &str) -> Result<()> {
        self.check_space(name)?;
        let p = Pane::new(ctx, self.serial + 1, vec![], &self.prompt)?;
        self.serial += 1;
        self.park();
        self.extras.spaces.name = name.into();
        self.tabs.push(Tab::new(p));
        self.current = 0;
        self.reveal = true;
        Ok(())
    }
    pub(super) fn switch_space(&mut self, i: usize) {
        self.park();
        self.take_space(i);
    }
    pub(super) fn spaces_ui(&mut self, ui: &mut Ui, d: &mut Dialog) -> Result<bool> {
        let en = self.extras.prefs.appearance.english;
        let name = &self.extras.spaces.name;
        ui.strong(format!(
            "{} · {} {}",
            if en && name == "Основное" {
                "Main"
            } else {
                name
            },
            self.tabs.len(),
            if en { "tabs" } else { "вкл." }
        ));
        if d.index == 1 {
            ui.label(if en{"End all processes in this workspace? Background tasks will keep running."}else{"Закрыть все вкладки этого пространства и завершить их процессы? Фоновые задачи останутся у демона."});
            if ui
                .button(if en {
                    "Close workspace"
                } else {
                    "Закрыть пространство"
                })
                .clicked()
            {
                self.stop_live();
                for p in self.tabs.iter_mut().flat_map(|t| &mut t.panes) {
                    p.backend.terminate()?;
                }
                self.take_space(0);
                return Ok(true);
            }
            if ui.button(if en { "Cancel" } else { "Отмена" }).clicked() {
                d.index = 0;
            }
            return Ok(false);
        }
        let mut go = None;
        let mut move_to = None;
        egui::ScrollArea::vertical()
            .max_height(160.)
            .show(ui, |ui| {
                for (i, s) in self.extras.spaces.others.iter().enumerate() {
                    ui.horizontal(|ui| {
                        if ui
                            .button(format!(
                                "{} · {}",
                                if en && s.name == "Основное" {
                                    "Main"
                                } else {
                                    &s.name
                                },
                                s.tabs.len()
                            ))
                            .clicked()
                        {
                            go = Some(i);
                        }
                        if ui
                            .add_enabled(
                                self.tabs.len() > 1,
                                egui::Button::new(if en {
                                    "Move tab here"
                                } else {
                                    "Переместить вкладку сюда"
                                }),
                            )
                            .clicked()
                        {
                            move_to = Some(i);
                        }
                    });
                }
            });
        if let Some(i) = go {
            self.switch_space(i);
            return Ok(true);
        }
        if let Some(i) = move_to {
            self.stop_live();
            let tab = self.tabs.remove(self.current);
            self.current = self.current.min(self.tabs.len() - 1);
            let dest = &mut self.extras.spaces.others[i];
            dest.current = dest.tabs.len();
            dest.tabs.push(tab);
            self.switch_space(i);
            return Ok(true);
        }
        ui.separator();
        let edit = ui.add(
            egui::TextEdit::singleline(&mut d.text)
                .hint_text(if en {
                    "Workspace name"
                } else {
                    "Название пространства"
                })
                .desired_width(f32::INFINITY),
        );
        if d.first {
            edit.request_focus();
            d.first = false;
        }
        let (create, rename) = ui
            .horizontal(|ui| {
                (
                    ui.button(if en { "Create" } else { "Создать" }).clicked(),
                    ui.button(if en {
                        "Rename current"
                    } else {
                        "Переименовать текущее"
                    })
                    .clicked(),
                )
            })
            .inner;
        if create || (edit.lost_focus() && fresh_enter(ui)) {
            self.create_space(ui.ctx(), d.text.trim())?;
            return Ok(true);
        }
        if rename {
            self.check_space(d.text.trim())?;
            self.extras.spaces.name = d.text.trim().into();
            return Ok(true);
        }
        if !self.extras.spaces.others.is_empty()
            && ui
                .button(if en {
                    "Close current workspace…"
                } else {
                    "Закрыть текущее пространство…"
                })
                .clicked()
        {
            d.index = 1;
        }
        ui.small(if en {
            "Save session writes all workspaces to disk."
        } else {
            "«Сохранить сессию» записывает все пространства на диск."
        });
        Ok(false)
    }
}
