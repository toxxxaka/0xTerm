use super::*;
use anyhow::ensure;
use egui::{Frame, Stroke};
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
        let ink = design::Ink::of(ui);
        let rc = design::route(Spaces).color_ui(ui);
        let name = self.extras.spaces.name.clone();
        let tabs = self.tabs.len();
        let others = self.extras.spaces.others.len();
        let project = self
            .extras
            .spaces
            .project
            .as_ref()
            .map(|(root, _)| root.display().to_string());
        reference::panel(ui, true).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 12.;
                let (tile, _) = ui.allocate_exact_size(egui::vec2(44., 44.), Sense::hover());
                ui.painter()
                    .rect_filled(tile, 11, ink.surface.lerp_to_gamma(rc, 0.18));
                chrome::glyph(ui, Spaces, tile.center(), rc);
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 0.;
                    design::kicker_text(ui, "CURRENT WORKSPACE", ink.subtle);
                    ui.label(
                        RichText::new(if en && name == "Основное" {
                            "Main".to_owned()
                        } else {
                            name.clone()
                        })
                        .font(design::display(23.))
                        .color(ink.text),
                    );
                    ui.label(
                        RichText::new(format!(
                            "{} {}   ·   {} {}",
                            tabs,
                            if en { "tabs" } else { "вкл." },
                            others,
                            if en {
                                "other workspaces"
                            } else {
                                "других пространств"
                            }
                        ))
                        .size(design::SMALL)
                        .color(ink.muted),
                    );
                });
            });
            if let Some(root) = project {
                ui.add_space(4.);
                ui.label(
                    RichText::new(root)
                        .font(design::mono(11.))
                        .color(ink.subtle),
                );
            }
        });
        ui.add_space(12.);
        if d.index == 1 {
            let mut close_now = false;
            reference::panel(ui, false).show(ui, |ui| {
                ui.set_width(ui.available_width());
                reference::section(ui, if en { "Close workspace" } else { "Закрыть пространство" });
                ui.add_space(6.);
                ui.label(if en {
                    "End all processes in this workspace? Background tasks will keep running."
                } else {
                    "Закрыть все вкладки этого пространства и завершить их процессы? Фоновые задачи останутся у демона."
                });
                reference::actions(ui, |ui| {
                    close_now = ui
                        .add(design::danger_button(
                            ui,
                            if en { "Close workspace" } else { "Закрыть пространство" },
                        ))
                        .clicked();
                    if ui.button(if en { "Cancel" } else { "Отмена" }).clicked() {
                        d.index = 0;
                    }
                });
            });
            if close_now {
                self.stop_live();
                for p in self.tabs.iter_mut().flat_map(|t| &mut t.panes) {
                    p.backend.terminate()?;
                }
                self.take_space(0);
                return Ok(true);
            }
            return Ok(false);
        }
        let mut go = None;
        let mut move_to = None;
        let mut create = false;
        let mut rename = false;
        reference::pair(ui, 0.56, |ui, right| {
            if !right {
                reference::panel(ui, false).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    reference::section(
                        ui,
                        if en {
                            "Switch workspace"
                        } else {
                            "Переключить пространство"
                        },
                    );
                    ui.add_space(8.);
                    if self.extras.spaces.others.is_empty() {
                        ui.label(
                            RichText::new(if en {
                                "No other workspaces yet. Create one to separate projects and sessions."
                            } else {
                                "Других пространств пока нет. Создайте новое, чтобы разделить проекты и сеансы."
                            })
                            .size(design::SMALL)
                            .color(ink.muted),
                        );
                    }
                    for (i, s) in self.extras.spaces.others.iter().enumerate() {
                        Frame::NONE
                            .fill(ink.surface)
                            .stroke(Stroke::new(1., ink.border))
                            .corner_radius(design::RADIUS)
                            .inner_margin(10)
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.horizontal(|ui| {
                                    ui.vertical(|ui| {
                                        ui.spacing_mut().item_spacing.y = 0.;
                                        ui.label(
                                            RichText::new(if en && s.name == "Основное" {
                                                "Main".to_owned()
                                            } else {
                                                s.name.clone()
                                            })
                                            .font(design::display(14.5))
                                            .color(ink.text),
                                        );
                                        ui.label(
                                            RichText::new(format!(
                                                "{} {}",
                                                s.tabs.len(),
                                                if en { "tabs" } else { "вкл." }
                                            ))
                                            .font(design::mono(10.5))
                                            .color(ink.subtle),
                                        );
                                    });
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            if ui
                                                .add_enabled(
                                                    self.tabs.len() > 1,
                                                    egui::Button::new(
                                                        RichText::new(if en {
                                                            "Move tab here"
                                                        } else {
                                                            "Переместить вкладку"
                                                        })
                                                        .size(design::SMALL),
                                                    ),
                                                )
                                                .on_hover_text(if en {
                                                    "Move the current tab into this workspace"
                                                } else {
                                                    "Переместить текущую вкладку в это пространство"
                                                })
                                                .clicked()
                                            {
                                                move_to = Some(i);
                                            }
                                            if ui
                                                .add(
                                                    egui::Button::new(
                                                        RichText::new(if en { "Switch" } else { "Перейти" })
                                                            .size(design::SMALL)
                                                            .color(ink.link),
                                                    )
                                                    .fill(ink.selected),
                                                )
                                                .clicked()
                                            {
                                                go = Some(i);
                                            }
                                        },
                                    );
                                });
                            });
                        ui.add_space(6.);
                    }
                });
            } else {
                reference::panel(ui, false).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    reference::section(
                        ui,
                        if en {
                            "New workspace"
                        } else {
                            "Новое пространство"
                        },
                    );
                    ui.add_space(8.);
                    let edit = ui.add(
                        egui::TextEdit::singleline(&mut d.text)
                            .hint_text(if en {
                                "Workspace name"
                            } else {
                                "Название пространства"
                            })
                            .desired_width(f32::INFINITY)
                            .background_color(ink.field)
                            .margin(egui::Margin::symmetric(10, 8)),
                    );
                    if d.first {
                        edit.request_focus();
                        d.first = false;
                    }
                    reference::actions(ui, |ui| {
                        create = ui
                            .add(reference::primary_ui(
                                ui,
                                if en { "Create" } else { "Создать" },
                            ))
                            .clicked();
                        rename = ui
                            .button(if en {
                                "Rename current"
                            } else {
                                "Переименовать текущее"
                            })
                            .clicked();
                    });
                    if edit.lost_focus() && fresh_enter(ui) {
                        create = true;
                    }
                });
            }
        });
        if create {
            self.create_space(ui.ctx(), d.text.trim())?;
            return Ok(true);
        }
        if rename {
            self.check_space(d.text.trim())?;
            self.extras.spaces.name = d.text.trim().into();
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
        if let Some(i) = go {
            self.switch_space(i);
            return Ok(true);
        }
        ui.add_space(8.);
        ui.horizontal(|ui| {
            if !self.extras.spaces.others.is_empty()
                && ui
                    .add(egui::Button::new(
                        RichText::new(if en {
                            "Close current workspace…"
                        } else {
                            "Закрыть текущее пространство…"
                        })
                        .color(ink.danger),
                    ))
                    .clicked()
            {
                d.index = 1;
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(
                    RichText::new(if en {
                        "Save session writes all workspaces to disk."
                    } else {
                        "«Сохранить сессию» записывает все пространства на диск."
                    })
                    .size(design::SMALL)
                    .color(ink.subtle),
                );
            });
        });
        Ok(false)
    }
}
