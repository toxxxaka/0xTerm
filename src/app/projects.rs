use super::*;
use crate::{
    ipc,
    project::{self, Axis, Node, Project, Record},
};
use anyhow::{ensure, Context};
use egui::{Frame, Stroke};
use std::{
    io::Read,
    path::{Path, PathBuf},
};
use xterm_core::{CommandSpec, Request, ScheduleSpec, TaskSpec};

const BOOK: &str = "projects.json";
const MAX: usize = 256 * 1024;
#[derive(Default)]
pub(super) struct ProjectsUi {
    records: Vec<Record>,
    root: String,
    text: String,
    preview: Option<String>,
    remove: Option<usize>,
    message: String,
}
impl ProjectsUi {
    pub(super) fn open(root: PathBuf) -> Result<Self> {
        Ok(Self {
            records: session::read(BOOK)?.unwrap_or_default(),
            root: root.display().to_string(),
            text: r#"{
  "version": 1,
  "name": "Проект",
  "env": {},
  "tabs": [
    { "name": "Код", "layout": { "name": "Терминал", "cwd": "." } }
  ],
  "tasks": []
}"#
            .into(),
            ..Default::default()
        })
    }
    fn record(&self) -> Result<Record> {
        ensure!(self.text.len() <= MAX, "Предел размера 256 КиБ");
        Ok(Record {
            root: self.root.clone().into(),
            project: serde_json::from_str(&self.text)?,
        })
    }
    fn load(&mut self, path: &Path) -> Result<()> {
        let file = if path.is_dir() {
            path.join("xterm.json")
        } else {
            path.to_owned()
        };
        ensure!(file.is_file(), "Файл не найден {}", file.display());
        let mut text = String::new();
        std::fs::File::open(&file)?
            .take(MAX as u64 + 1)
            .read_to_string(&mut text)?;
        ensure!(text.len() <= MAX, "Предел размера 256 КиБ");
        let file = std::env::current_dir()?.join(file);
        self.root = file
            .parent()
            .context("Нет родительского каталога")?
            .canonicalize()?
            .display()
            .to_string();
        self.text = text;
        self.preview = None;
        Ok(())
    }
    fn save(&mut self) -> Result<()> {
        let record = self.record()?;
        record.resolve()?;
        let mut records = self.records.clone();
        let label = record.project.name.to_lowercase();
        if let Some(item) = records
            .iter_mut()
            .find(|r| r.project.name.to_lowercase() == label)
        {
            *item = record;
        } else {
            records.push(record);
        }
        session::write(BOOK, &records)?;
        self.records = records;
        self.message = "Профиль сохранён локально".into();
        Ok(())
    }
}
fn capture(t: &Tab, tree: &Tree, root: &Path) -> Result<Node> {
    Ok(match tree {
        Tree::Leaf(id) => {
            let p = t.panes.iter().find(|p| p.id == *id).context("Нет панели")?;
            let path = p.cwd()?;
            let cwd = if p.profile.isolated() {
                path
            } else {
                let rel = path.strip_prefix(root).unwrap_or(&path);
                if rel.as_os_str().is_empty() {
                    ".".into()
                } else {
                    rel.into()
                }
            };
            Node::Leaf {
                name: p.name.clone(),
                cwd,
                profile: p.profile.clone(),
            }
        }
        Tree::Split {
            horizontal,
            fraction,
            children,
        } => Node::Split {
            split: if *horizontal { Axis::Right } else { Axis::Down },
            ratio: *fraction,
            children: Box::new([
                capture(t, &children[0], root)?,
                capture(t, &children[1], root)?,
            ]),
        },
    })
}
impl TerminalApp {
    pub fn open_manifest(&mut self, ctx: &egui::Context, path: &Path) -> Result<()> {
        self.execute(Projects, ctx)?;
        let ui = &mut self.extras.projects;
        ui.load(path)?;
        ui.preview = Some(ui.record()?.resolve()?.1);
        Ok(())
    }
    fn activate_project(
        &mut self,
        ctx: &egui::Context,
        record: Record,
        preview: &str,
    ) -> Result<()> {
        let (p, current, count) = record.resolve()?;
        ensure!(
            current == preview,
            "Конфигурация изменилась. Проверьте проект ещё раз."
        );
        self.check_space(&p.name)?;
        let existing: usize = self
            .tabs
            .iter()
            .chain(self.extras.spaces.others.iter().flat_map(|s| &s.tabs))
            .map(|t| t.panes.len())
            .sum();
        ensure!(
            existing + count <= 128,
            "Лимит 128 панелей во всех пространствах"
        );
        let mut tabs = Vec::new();
        let mut serial = self.serial;
        for tab in p.tabs {
            let mut list = vec![];
            let tree = tab.layout.tree(&mut serial, &mut list);
            tabs.push(Tab {
                name: tab.name,
                active: 0,
                tree,
                panes: vec![],
                pinned: false,
                color: None,
                activity: false,
                last_rev: Default::default(),
            });
            for (id, name, profile, path) in list {
                let result = Pane::project(ctx, id, profile, path, &self.prompt, &p.env);
                let mut pane = match result {
                    Ok(pane) => pane,
                    Err(e) => {
                        for pane in tabs.iter_mut().flat_map(|t| &mut t.panes) {
                            let _ = pane.backend.terminate();
                        }
                        return Err(e.context(format!("Панель {name}")));
                    }
                };
                pane.name = name;
                tabs.last_mut().unwrap().panes.push(pane);
            }
        }
        self.park();
        self.extras.spaces.name = p.name;
        self.extras.spaces.project = Some((record.root, p.env.clone()));
        self.tabs = tabs;
        self.current = 0;
        self.serial = serial;
        self.reveal = true;
        let mut errors = vec![];
        for j in p.tasks {
            let mut cmd = xterm_core::platform::task_shell();
            for (k, v) in &p.env {
                cmd.env(k, v);
            }
            let cmd = CommandSpec::from_builder(&cmd);
            let task = TaskSpec {
                name: j.name.clone(),
                cwd: j.cwd,
                command: j.command,
            };
            let request = if j.delay == 0 && j.interval.is_none() {
                Request::RunTask(task, cmd)
            } else {
                Request::Schedule(
                    ScheduleSpec {
                        task,
                        delay: j.delay,
                        interval: j.interval,
                        desktop: false,
                    },
                    cmd,
                )
            };
            if let Err(e) = ipc::request(request) {
                errors.push(format!("{} · {e}", j.name));
            }
        }
        if !errors.is_empty() {
            self.extras.notice = format!("Не запущены задачи: {}", errors.join(", "));
        }
        Ok(())
    }
    pub(super) fn projects_ui(&mut self, ui: &mut Ui, d: &mut Dialog) -> Result<bool> {
        let en = self.extras.prefs.appearance.english;
        let ink = design::Ink::of(ui);
        let rc = design::route(Projects).color_ui(ui);
        let state = &mut self.extras.projects;
        let height = (ui.ctx().content_rect().height() - 315.).clamp(150., 440.);
        if let Some(i) = state.remove {
            let name = state.records[i].project.name.clone();
            let mut remove_now = false;
            reference::panel(ui, false).show(ui, |ui| {
                ui.set_width(ui.available_width());
                reference::section(
                    ui,
                    if en {
                        "Remove saved project profile"
                    } else {
                        "Удалить профиль проекта"
                    },
                );
                ui.add_space(6.);
                ui.label(if en {
                    format!("Remove the local profile “{name}”? The project file stays on disk.")
                } else {
                    format!("Удалить локальный профиль «{name}»? Файл проекта останется на диске.")
                });
                reference::actions(ui, |ui| {
                    if ui
                        .add(design::danger_button(
                            ui,
                            if en {
                                "Remove profile"
                            } else {
                                "Удалить профиль"
                            },
                        ))
                        .clicked()
                    {
                        remove_now = true;
                    }
                    if ui.button(if en { "Back" } else { "Назад" }).clicked() {
                        state.remove = None;
                    }
                });
            });
            if remove_now {
                let mut records = state.records.clone();
                records.remove(i);
                session::write(BOOK, &records)?;
                state.records = records;
                state.remove = None;
            }
            return Ok(false);
        }
        if state.preview.is_some() {
            let preview = state.preview.clone().unwrap();
            let root = state.root.clone();
            let mut launch = false;
            reference::panel(ui, false).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 10.;
                    let (tile, _) = ui.allocate_exact_size(egui::vec2(36., 36.), Sense::hover());
                    ui.painter()
                        .rect_filled(tile, 9, ink.surface.lerp_to_gamma(ink.warn, 0.2));
                    chrome::glyph(ui, Projects, tile.center(), ink.warn);
                    ui.vertical(|ui| {
                        design::kicker_text(ui, if en { "TRUST REVIEW" } else { "ПРОВЕРКА ДОВЕРИЯ" }, ink.warn);
                        ui.label(
                            RichText::new(if en {
                                "Review paths, variables and commands"
                            } else {
                                "Проверьте пути, переменные и команды"
                            })
                            .font(design::display(18.))
                            .color(ink.text),
                        );
                    });
                });
                ui.add_space(6.);
                ui.colored_label(
                    ink.danger,
                    if en {
                        "This manifest can run code with your rights. Launch only if you trust it."
                    } else {
                        "Манифест может запускать код с вашими правами. Запускайте только доверенные проекты."
                    },
                );
                ui.label(RichText::new(root).font(design::mono(11.)).color(ink.subtle));
                ui.add_space(6.);
                Frame::NONE
                    .fill(ink.field)
                    .stroke(Stroke::new(1., ink.border))
                    .corner_radius(design::RADIUS)
                    .inner_margin(10)
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        egui::ScrollArea::both()
                            .id_salt("review")
                            .max_height(height)
                            .show(ui, |ui| {
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(&preview).font(design::mono(12.)).color(ink.text),
                                    )
                                    .wrap()
                                    .selectable(true),
                                );
                            });
                    });
                reference::actions(ui, |ui| {
                    if ui
                        .add(reference::primary_ui(
                            ui,
                            if en {
                                "Trust and launch project"
                            } else {
                                "Доверяю · запустить проект"
                            },
                        ))
                        .clicked()
                    {
                        launch = true;
                    }
                    if ui
                        .button(if en { "Back to editor" } else { "Назад к редактору" })
                        .clicked()
                    {
                        state.preview = None;
                        d.error.clear();
                    }
                });
            });
            if launch {
                let rec = state.record()?;
                self.activate_project(ui.ctx(), rec, &preview)?;
                return Ok(true);
            }
            return Ok(false);
        }
        let mut copy = false;
        let mut capture_layout = false;
        let mut load = false;
        reference::caption(
            ui,
            if en {
                "PROJECT ROOT · ABSOLUTE PATH"
            } else {
                "КОРЕНЬ ПРОЕКТА · АБСОЛЮТНЫЙ ПУТЬ"
            },
        );
        ui.add(
            egui::TextEdit::singleline(&mut state.root)
                .desired_width(f32::INFINITY)
                .background_color(ink.field)
                .margin(egui::Margin::symmetric(10, 7)),
        );
        ui.add_space(8.);
        ui.horizontal(|ui| {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 8.;
                copy = ui
                    .button(if en {
                        "Copy JSON"
                    } else {
                        "Копировать JSON"
                    })
                    .clicked();
                capture_layout = ui
                    .button(if en {
                        "Use current layout"
                    } else {
                        "Из текущей раскладки"
                    })
                    .on_hover_text(if en {
                        "Capture the open tabs and panes as a new project manifest"
                    } else {
                        "Сохранить открытые вкладки и панели как манифест проекта"
                    })
                    .clicked();
                load = ui
                    .button(if en {
                        "Load xterm.json"
                    } else {
                        "Загрузить xterm.json"
                    })
                    .clicked();
            });
        });
        if copy {
            ui.ctx().copy_text(state.text.clone());
        }
        if capture_layout {
            let root = Path::new(&state.root);
            let tabs = self
                .tabs
                .iter()
                .map(|t| {
                    Ok(project::Tab {
                        name: t.name.clone(),
                        layout: capture(t, &t.tree, root)?,
                    })
                })
                .collect::<Result<_>>()?;
            let p = Project {
                version: 1,
                name: format!("{} · copy", self.extras.spaces.name),
                env: Default::default(),
                tabs,
                tasks: vec![],
            };
            state.text = serde_json::to_string_pretty(&p)?;
            d.error.clear();
            state.message.clear();
        }
        if load {
            state.load(&PathBuf::from(&state.root).join("xterm.json"))?;
            d.error.clear();
            state.message.clear();
        }
        ui.add_space(10.);
        let mut select = None;
        let mut validate = false;
        let mut save = false;
        reference::pair(ui, 0.34, |ui, right| {
            if !right {
                reference::panel(ui, false).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    reference::section(ui, if en { "Saved profiles" } else { "Сохранённые профили" });
                    ui.add_space(8.);
                    if state.records.is_empty() {
                        ui.label(
                            RichText::new(if en {
                                "No saved project profiles yet. Edit the manifest and save it by name."
                            } else {
                                "Сохранённых профилей пока нет. Измените манифест и сохраните его по имени."
                            })
                            .size(design::SMALL)
                            .color(ink.muted),
                        );
                    }
                    for (i, r) in state.records.iter().enumerate() {
                        let selected = r.root.display().to_string() == state.root;
                        let (rect, response) =
                            ui.allocate_exact_size(egui::vec2(ui.available_width(), 58.), Sense::click());
                        let fill = if selected {
                            ink.selected
                        } else if response.hovered() {
                            ink.hover
                        } else {
                            ink.surface
                        };
                        ui.painter().rect_filled(rect, design::RADIUS_CONTROL, fill);
                        if selected {
                            ui.painter().rect_filled(
                                egui::Rect::from_min_size(rect.min + egui::vec2(0., 10.), egui::vec2(3., 38.)),
                                1.5,
                                rc,
                            );
                        }
                        let mut name = egui::text::LayoutJob::simple_singleline(
                            r.project.name.clone(),
                            design::display(14.),
                            ink.text,
                        );
                        name.wrap = egui::text::TextWrapping::truncate_at_width(rect.width() - 40.);
                        let galley = ui.painter().fonts_mut(|f| f.layout_job(name));
                        ui.painter()
                            .galley(rect.min + egui::vec2(12., 9.), galley, ink.text);
                        let mut root = egui::text::LayoutJob::simple_singleline(
                            r.root.display().to_string(),
                            design::mono(10.5),
                            ink.subtle,
                        );
                        root.wrap = egui::text::TextWrapping::truncate_at_width(rect.width() - 40.);
                        let galley = ui.painter().fonts_mut(|f| f.layout_job(root));
                        ui.painter()
                            .galley(rect.min + egui::vec2(12., 32.), galley, ink.subtle);
                        let del = ui.allocate_rect(
                            egui::Rect::from_min_size(
                                egui::pos2(rect.right() - 26., rect.center().y - 11.),
                                egui::vec2(20., 22.),
                            ),
                            Sense::click(),
                        );
                        ui.painter().text(
                            del.rect.center(),
                            egui::Align2::CENTER_CENTER,
                            "×",
                            design::body(14.),
                            ink.subtle,
                        );
                        if del.on_hover_text(if en { "Remove profile" } else { "Удалить профиль" }).clicked() {
                            state.remove = Some(i);
                        } else if response.clicked() {
                            select = Some(i);
                        }
                        response.on_hover_text(r.root.display().to_string());
                    }
                });
            } else {
                reference::panel(ui, true).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        reference::section(ui, "xterm.json");
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.label(
                                RichText::new(if state.text.len() < 1024 {
                                    format!("{} B", state.text.len())
                                } else {
                                    format!("{} KiB", state.text.len() / 1024)
                                })
                                .font(design::mono(10.5))
                                .color(ink.subtle),
                            );
                        });
                    });
                    ui.add_space(8.);
                    Frame::NONE
                        .fill(ink.field)
                        .stroke(Stroke::new(1., ink.border))
                        .corner_radius(design::RADIUS)
                        .inner_margin(8)
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            egui::ScrollArea::both()
                                .id_salt("json")
                                .max_height(height)
                                .show(ui, |ui| {
                                    ui.add(
                                        egui::TextEdit::multiline(&mut state.text)
                                            .code_editor()
                                            .desired_rows(12)
                                            .desired_width(ui.available_width())
                                            .background_color(ink.field),
                                    );
                                });
                        });
                    reference::actions(ui, |ui| {
                        validate = ui
                            .add(reference::primary_ui(
                                ui,
                                if en {
                                    "Validate and open…"
                                } else {
                                    "Проверить и открыть…"
                                },
                            ))
                            .clicked();
                        save = ui
                            .button(if en {
                                "Save or update by name"
                            } else {
                                "Сохранить / обновить по имени"
                            })
                            .on_hover_text(if en {
                                "Stored in projects.json. Keep secrets out."
                            } else {
                                "Локальная копия в projects.json. Не храните в ней секреты."
                            })
                            .clicked();
                    });
                    if !state.message.is_empty() {
                        ui.colored_label(ink.live, &state.message);
                    }
                });
            }
        });
        if validate {
            state.preview = Some(state.record()?.resolve()?.1);
            d.error.clear();
        }
        if save {
            state.save()?;
            d.error.clear();
        }
        if let Some(i) = select {
            let r = &state.records[i];
            state.root = r.root.display().to_string();
            state.text = serde_json::to_string_pretty(&r.project)?;
            d.error.clear();
            state.message.clear();
        }
        Ok(false)
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    fn app(ctx: &egui::Context) -> TerminalApp {
        TerminalApp {
            extras: Default::default(),
            tabs: vec![Tab::new(
                Pane::new(ctx, 1, vec!["/bin/cat".into()], "").unwrap(),
            )],
            current: 0,
            serial: 1,
            dialog: None,
            prompt: String::new(),
            reveal: false,
            title: String::new(),
        }
    }
    #[test]
    fn preview_is_inert_and_activation_is_scoped() {
        let ctx = egui::Context::default();
        let mut app = app(&ctx);
        let mut project: Project =
            serde_json::from_str(include_str!("../../examples/xterm.json")).unwrap();
        project.tasks[0].command =
            "test \"$RUST_BACKTRACE\" = 1 && test \"$(pwd -P)\" = \"$(cd /tmp && pwd -P)\"".into();
        let rec = Record {
            root: "/tmp".into(),
            project,
        };
        let (_, review, count) = rec.resolve().unwrap();
        assert_eq!(count, 3);
        assert!(app.activate_project(&ctx, rec.clone(), "stale").is_err());
        assert_eq!(ipc::list().unwrap().0.len(), 1);
        assert!(ipc::dashboard().unwrap().tasks.is_empty());
        app.activate_project(&ctx, rec.clone(), &review).unwrap();
        assert_eq!(app.tabs.len(), 2);
        assert_eq!(app.tabs[0].panes.len(), 2);
        assert_eq!(app.tabs[0].panes[0].origin, Path::new("/tmp"));
        app.layout(|p| Ok(p.origin.clone())).unwrap();
        assert!(app.activate_project(&ctx, rec, &review).is_err());
        let end = std::time::Instant::now() + std::time::Duration::from_secs(5);
        loop {
            let d = ipc::dashboard().unwrap();
            assert_eq!(d.tasks.len(), 1);
            if let Some(exit) = &d.tasks[0].process.exit {
                assert!(exit.contains("Success"), "{exit}");
                break;
            }
            assert!(std::time::Instant::now() < end);
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        app.publish().unwrap();
        let (infos, live) = ipc::list().unwrap();
        app.tabs.clear();
        app.reconnect(&ctx, infos, &live).unwrap();
        assert_eq!(
            app.extras.spaces.project.as_ref().unwrap().1["RUST_BACKTRACE"],
            "1"
        );
        assert_eq!(ipc::dashboard().unwrap().tasks.len(), 1);
        app.switch_space(0);
        assert!(app.extras.spaces.project.is_none());
        assert_eq!(app.tabs[0].panes[0].id, 1);
    }
    #[test]
    fn missing_folder_cannot_partially_launch() {
        let ctx = egui::Context::default();
        let mut app = app(&ctx);
        let mut p: Project =
            serde_json::from_str(include_str!("../../examples/xterm.json")).unwrap();
        p.tasks[0].cwd = "/dev/null".into();
        let record = Record {
            root: "/tmp".into(),
            project: p,
        };
        assert!(app.activate_project(&ctx, record, "").is_err());
        assert_eq!(ipc::list().unwrap().0.len(), 1);
        assert!(ipc::dashboard().unwrap().tasks.is_empty());
    }
    #[test]
    fn manifest_validation() {
        let mut ui = ProjectsUi {
            root: "/tmp".into(),
            text: include_str!("../../examples/xterm.json").into(),
            ..Default::default()
        };
        let mut rec = ui.record().unwrap();
        assert!(rec.resolve().is_ok());
        rec.project.env.insert("BAD=NAME".into(), "val".into());
        assert!(rec.resolve().is_err());
        ui.text = ui.text.replace("0.62", "1.9");
        assert!(ui.record().unwrap().resolve().is_err());
        ui.text = ui.text.replace("ratio", "unexpected");
        assert!(ui.record().is_err());
    }
}
