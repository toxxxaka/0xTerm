use super::*;
use crate::{
    ipc,
    project::{self, Axis, Node, Project, Record},
};
use anyhow::{ensure, Context};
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
        let state = &mut self.extras.projects;
        let height = (ui.ctx().content_rect().height() - 270.).clamp(85., 420.);
        if let Some(i) = state.remove {
            ui.label(format!(
                "Удалить локальный профиль «{}»? Файл проекта останется на диске.",
                state.records[i].project.name
            ));
            if ui.button("Удалить профиль").clicked() {
                let mut records = state.records.clone();
                records.remove(i);
                session::write(BOOK, &records)?;
                state.records = records;
                state.remove = None;
            }
            if ui.button("Назад").clicked() {
                state.remove = None;
            }
            return Ok(false);
        }
        if let Some(preview) = &state.preview {
            ui.colored_label(
                Color32::LIGHT_RED,
                "Проверьте пути, переменные и команды. Они могут запускать код с вашими правами.",
            );
            ui.label(&state.root);
            egui::ScrollArea::vertical()
                .id_salt("review")
                .max_height(height)
                .show(ui, |ui| {
                    ui.add(
                        egui::Label::new(RichText::new(preview).monospace())
                            .wrap()
                            .selectable(true),
                    );
                });
            if ui.button("Доверяю · запустить проект").clicked() {
                let rec = state.record()?;
                let plan = preview.clone();
                self.activate_project(ui.ctx(), rec, &plan)?;
                return Ok(true);
            }
            if ui.button("Назад к редактору").clicked() {
                state.preview = None;
                d.error.clear();
            }
            return Ok(false);
        }
        let mut select = None;
        egui::ScrollArea::horizontal()
            .id_salt("records")
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    for (i, r) in state.records.iter().enumerate() {
                        if ui
                            .button(&r.project.name)
                            .on_hover_text(r.root.display().to_string())
                            .clicked()
                        {
                            select = Some(i);
                        }
                        if ui
                            .small_button("×")
                            .on_hover_text("Удалить профиль")
                            .clicked()
                        {
                            state.remove = Some(i);
                        }
                    }
                });
            });
        if let Some(i) = select {
            let r = &state.records[i];
            state.root = r.root.display().to_string();
            state.text = serde_json::to_string_pretty(&r.project)?;
            d.error.clear();
            state.message.clear();
        }
        ui.label(if en {
            "Project root · absolute path"
        } else {
            "Корень проекта · абсолютный путь"
        });
        ui.add(egui::TextEdit::singleline(&mut state.root).desired_width(f32::INFINITY));
        ui.horizontal_wrapped(|ui| -> Result<()> {
            if ui
                .button(if en {
                    "Load xterm.json"
                } else {
                    "Загрузить xterm.json"
                })
                .clicked()
            {
                state.load(&PathBuf::from(&state.root).join("xterm.json"))?;
                d.error.clear();
                state.message.clear();
            }
            if ui
                .button(if en {
                    "Use current layout"
                } else {
                    "Из текущей раскладки"
                })
                .clicked()
            {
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
                    name: format!("{} · копия", self.extras.spaces.name),
                    env: Default::default(),
                    tabs,
                    tasks: vec![],
                };
                state.text = serde_json::to_string_pretty(&p)?;
                d.error.clear();
                state.message.clear();
            }
            if ui
                .button(if en {
                    "Copy JSON"
                } else {
                    "Копировать JSON"
                })
                .clicked()
            {
                ui.ctx().copy_text(state.text.clone());
            }
            Ok(())
        })
        .inner?;
        egui::ScrollArea::both()
            .id_salt("json")
            .max_height(height)
            .show(ui, |ui| {
                ui.add(
                    egui::TextEdit::multiline(&mut state.text)
                        .code_editor()
                        .desired_rows(10)
                        .desired_width(ui.available_width()),
                );
            });
        ui.horizontal_wrapped(|ui| -> Result<()> {
            if ui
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
                .clicked()
            {
                state.save()?;
                d.error.clear();
            }
            if ui
                .button(if en {
                    "Validate and open…"
                } else {
                    "Проверить и открыть…"
                })
                .clicked()
            {
                state.preview = Some(state.record()?.resolve()?.1);
                d.error.clear();
            }
            Ok(())
        })
        .inner?;
        if !state.message.is_empty() {
            ui.small(&state.message);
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
