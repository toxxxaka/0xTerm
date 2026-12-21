use super::*;
use crate::profile::{ShellLibrary, ShellSpec};

#[derive(Default)]
pub(super) struct Editor {
    pub cache: Option<(ShellLibrary, Vec<(Profile, String)>)>,
    draft: Option<ShellSpec>,
    deleting: Option<u64>,
    pub search: String,
    pub quick: String,
    pub launch: Option<(Profile, Action)>,
}

impl TerminalApp {
    pub(super) fn profile_page(&mut self, ui: &mut Ui) -> Result<bool> {
        let en = self.extras.prefs.appearance.english;
        let ink = design::Ink::of(ui);
        let e = &mut self.extras.profiles;
        if e.cache.is_none() {
            let lib = ShellLibrary::load()?;
            let entries = lib.entries();
            e.cache = Some((lib, entries));
        }
        let (library, entries) = e.cache.as_mut().unwrap();
        let mut container = false;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.;
            ui.add(
                egui::TextEdit::singleline(&mut e.search)
                    .hint_text(if en {
                        "Search installed shells"
                    } else {
                        "Поиск оболочек"
                    })
                    .desired_width(300.)
                    .background_color(ink.field)
                    .margin(egui::Margin::symmetric(10, 7)),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui
                    .add(reference::primary_ui(
                        ui,
                        if en {
                            "+ Custom profile"
                        } else {
                            "+ Свой профиль"
                        },
                    ))
                    .clicked()
                {
                    e.draft = Some(Default::default());
                }
                if ui
                    .button(if en {
                        "Container shell…"
                    } else {
                        "Контейнер…"
                    })
                    .on_hover_text(if en {
                        "Open an isolated Linux image"
                    } else {
                        "Открыть изолированный Linux-образ"
                    })
                    .clicked()
                {
                    container = true;
                }
            });
        });
        if container {
            self.execute(Isolate, ui.ctx())?;
            return Ok(true);
        }
        let mut dirty = false;
        let mut close = false;
        if let Some(s) = e.draft.as_mut() {
            reference::panel(ui, true).show(ui, |ui| {
                ui.set_width(ui.available_width().min(780.));
                reference::section(
                    ui,
                    if en {
                        "Custom shell profile"
                    } else {
                        "Свой профиль оболочки"
                    },
                );
                ui.add_space(10.);
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = egui::vec2(14., 8.);
                    ui.vertical(|ui| {
                        ui.set_width(320.);
                        reference::field(ui, if en { "Name" } else { "Имя" }, &mut s.name, false);
                        reference::field(
                            ui,
                            if en {
                                "Executable"
                            } else {
                                "Исполняемый файл"
                            },
                            &mut s.program,
                            false,
                        );
                    });
                    ui.vertical(|ui| {
                        ui.set_width(320.);
                        reference::field(
                            ui,
                            if en {
                                "Working directory"
                            } else {
                                "Рабочий каталог"
                            },
                            &mut s.cwd,
                            false,
                        );
                        reference::caption(
                            ui,
                            if en {
                                "Arguments go directly to the executable; one per line."
                            } else {
                                "Аргументы передаются исполняемому файлу; по одному в строке."
                            },
                        );
                        ui.add(
                            egui::TextEdit::multiline(&mut s.args)
                                .desired_rows(2)
                                .desired_width(320.)
                                .background_color(ink.field),
                        );
                    });
                });
                ui.add_space(6.);
                ui.horizontal_wrapped(|ui| {
                    ui.vertical(|ui| {
                        ui.set_width(320.);
                        reference::caption(
                            ui,
                            if en {
                                "Environment · NAME=value, one per line"
                            } else {
                                "Окружение · ИМЯ=значение, по одному в строке"
                            },
                        );
                        ui.add(
                            egui::TextEdit::multiline(&mut s.environment)
                                .desired_rows(3)
                                .desired_width(320.)
                                .background_color(ink.field),
                        );
                    });
                    ui.vertical(|ui| {
                        ui.add_space(18.);
                        ui.checkbox(&mut s.login, "Login (-l)");
                        ui.checkbox(&mut s.interactive, "Interactive (-i)");
                        ui.checkbox(&mut s.favorite, if en { "Favorite" } else { "Избранный" });
                    });
                });
                ui.label(
                    RichText::new(if en {
                        "Environment values are stored in the profile file. Keep secrets out."
                    } else {
                        "Значения окружения сохраняются в файле профиля. Не храните секреты."
                    })
                    .size(design::SMALL)
                    .color(ink.muted),
                );
                reference::actions(ui, |ui| {
                    if ui
                        .add(reference::primary_ui(
                            ui,
                            if en {
                                "Save profile"
                            } else {
                                "Сохранить"
                            },
                        ))
                        .clicked()
                    {
                        dirty = true;
                    }
                    if ui.button(if en { "Cancel" } else { "Отмена" }).clicked() {
                        close = true;
                    }
                });
            });
            if dirty {
                s.command()?;
                if s.id == 0 {
                    s.id = std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)?
                        .as_nanos() as u64;
                }
                library.custom.retain(|p| p.id != s.id);
                library.custom.push(s.clone());
                close = true;
            }
        }
        if close {
            e.draft = None;
        }
        let query = e.search.to_lowercase();
        let mut launch = None;
        ui.add_space(10.);
        let visible: Vec<(Profile, String)> = entries
            .iter()
            .filter(|(_, name)| name.to_lowercase().contains(&query))
            .cloned()
            .collect();
        let cols = if ui.available_width() >= 600. { 2 } else { 1 };
        let card_w =
            ((ui.available_width() - 12. * (cols as f32 - 1.)) / cols as f32).clamp(260., 620.);
        let rc = design::route(Profiles).color_ui(ui);
        for row in visible.chunks(cols) {
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = 12.;
                for (profile, name) in row {
                    let custom = library
                        .custom
                        .iter()
                        .find(|p| *profile == Profile::Saved(p.id))
                        .cloned();
                    ui.allocate_ui_with_layout(
                        egui::vec2(card_w, 0.),
                        egui::Layout::top_down(egui::Align::Min),
                        |ui| {
                            ui.set_width(card_w);
                            reference::panel(ui, false).show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 10.;
                                    let (tile, _) = ui
                                        .allocate_exact_size(egui::vec2(36., 36.), Sense::hover());
                                    ui.painter().rect_filled(
                                        tile,
                                        9,
                                        ink.surface.lerp_to_gamma(rc, 0.18),
                                    );
                                    chrome::glyph(ui, Profiles, tile.center(), rc);
                                    ui.vertical(|ui| {
                                        ui.spacing_mut().item_spacing.y = 0.;
                                        ui.label(
                                            RichText::new(name)
                                                .font(design::display(16.))
                                                .color(ink.text),
                                        );
                                        let detail = custom
                                            .as_ref()
                                            .map(|c| c.program.clone())
                                            .unwrap_or_else(|| {
                                                if en {
                                                    "Installed shell".into()
                                                } else {
                                                    "Установленная оболочка".into()
                                                }
                                            });
                                        ui.label(
                                            RichText::new(detail)
                                                .font(design::mono(10.5))
                                                .color(ink.subtle),
                                        );
                                    });
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            if library.default == *profile {
                                                design::badge(
                                                    ui,
                                                    if en {
                                                        "DEFAULT"
                                                    } else {
                                                        "ПО УМОЛЧАНИЮ"
                                                    },
                                                    true,
                                                );
                                            } else if ui
                                                .add(
                                                    egui::Button::new(
                                                        RichText::new(if en {
                                                            "Set default"
                                                        } else {
                                                            "По умолчанию"
                                                        })
                                                        .size(design::SMALL)
                                                        .color(ink.link),
                                                    )
                                                    .frame(false),
                                                )
                                                .clicked()
                                            {
                                                library.default = profile.clone();
                                                dirty = true;
                                            }
                                        },
                                    );
                                });
                                ui.add_space(8.);
                                ui.horizontal_wrapped(|ui| {
                                    ui.spacing_mut().item_spacing = egui::vec2(6., 6.);
                                    for (a, title) in [
                                        (
                                            New,
                                            if en {
                                                "Open tab"
                                            } else {
                                                "Открыть вкладку"
                                            },
                                        ),
                                        (
                                            Right,
                                            if en {
                                                "Split →"
                                            } else {
                                                "Разделить →"
                                            },
                                        ),
                                        (
                                            Down,
                                            if en {
                                                "Split ↓"
                                            } else {
                                                "Разделить ↓"
                                            },
                                        ),
                                    ] {
                                        if ui.button(title).clicked() {
                                            launch = Some((profile.clone(), a));
                                        }
                                    }
                                });
                                if let Some(item) = custom.clone() {
                                    ui.separator();
                                    ui.horizontal_wrapped(|ui| {
                                        ui.spacing_mut().item_spacing = egui::vec2(6., 4.);
                                        if ui
                                            .add(
                                                egui::Button::new(
                                                    RichText::new(if en {
                                                        "Edit"
                                                    } else {
                                                        "Изменить"
                                                    })
                                                    .size(design::SMALL)
                                                    .color(ink.muted),
                                                )
                                                .frame(false),
                                            )
                                            .clicked()
                                        {
                                            e.draft = Some(item.clone());
                                        }
                                        if ui
                                            .add(
                                                egui::Button::new(
                                                    RichText::new(if en {
                                                        "Duplicate"
                                                    } else {
                                                        "Дублировать"
                                                    })
                                                    .size(design::SMALL)
                                                    .color(ink.muted),
                                                )
                                                .frame(false),
                                            )
                                            .clicked()
                                        {
                                            let mut copy = item.clone();
                                            copy.id = 0;
                                            copy.name.push_str(" copy");
                                            e.draft = Some(copy);
                                        }
                                        if ui
                                            .add(
                                                egui::Button::new(
                                                    RichText::new(if en {
                                                        "Delete…"
                                                    } else {
                                                        "Удалить…"
                                                    })
                                                    .size(design::SMALL)
                                                    .color(ink.danger),
                                                )
                                                .frame(false),
                                            )
                                            .clicked()
                                        {
                                            e.deleting = Some(item.id);
                                        }
                                        if e.deleting == Some(item.id) {
                                            ui.separator();
                                            ui.label(
                                                RichText::new(if en {
                                                    "Delete this custom profile?"
                                                } else {
                                                    "Удалить этот профиль?"
                                                })
                                                .size(design::SMALL)
                                                .color(ink.danger),
                                            );
                                            if ui
                                                .add(design::danger_button(
                                                    ui,
                                                    if en { "Delete" } else { "Удалить" },
                                                ))
                                                .clicked()
                                            {
                                                library.custom.retain(|p| p.id != item.id);
                                                if library.default == *profile {
                                                    library.default = Profile::Default;
                                                }
                                                dirty = true;
                                                e.deleting = None;
                                            }
                                            if ui
                                                .button(if en { "Cancel" } else { "Отмена" })
                                                .clicked()
                                            {
                                                e.deleting = None;
                                            }
                                        }
                                    });
                                }
                            });
                        },
                    );
                }
            });
            ui.add_space(12.);
        }
        if dirty {
            e.cache.take().unwrap().0.save()?;
        }
        if let Some((profile, mode)) = launch {
            self.launch_shell(ui.ctx(), profile, mode)?;
            return Ok(true);
        }
        Ok(false)
    }

    pub(super) fn launch_shell(
        &mut self,
        ctx: &egui::Context,
        profile: Profile,
        mode: Action,
    ) -> Result<()> {
        if mode == New {
            self.open_profile(ctx, profile.clone())?;
        } else {
            let id = self.serial + 1;
            let cwd = self
                .tab()
                .pane()
                .cwd()
                .or_else(|_| std::env::current_dir())?;
            let pane = Pane::open(ctx, id, profile.clone(), cwd, &self.prompt)?;
            self.serial = id;
            let tab = self.tab();
            let old = tab.pane().id;
            tab.tree.split(old, id, mode == Right);
            tab.active = tab.panes.len();
            tab.panes.push(pane);
        }
        if let Ok(mut lib) = ShellLibrary::load() {
            lib.recent.retain(|x| *x != profile);
            lib.recent.insert(0, profile);
            lib.recent.truncate(6);
            lib.save()?;
        }
        Ok(())
    }
}
