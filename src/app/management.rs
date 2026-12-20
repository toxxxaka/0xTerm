use super::*;
use crate::{ipc, terminal::TerminalBackend};
use anyhow::bail;
use std::sync::atomic::{AtomicU8, Ordering};
static PERFORMANCE: AtomicU8 = AtomicU8::new(0);
pub(super) fn set_performance_mode(mode: crate::session::PerformanceMode) {
    let value = match mode {
        crate::session::PerformanceMode::Automatic => 0,
        crate::session::PerformanceMode::Maximum => 1,
        crate::session::PerformanceMode::Balanced => 2,
        crate::session::PerformanceMode::BatterySaver => 3,
        crate::session::PerformanceMode::Compatibility => 4,
    };
    PERFORMANCE.store(value, Ordering::Relaxed);
}
fn poll_interval() -> Duration {
    let battery = xterm_core::platform::on_battery() == Some(true);
    let remote = xterm_core::platform::is_remote_session();
    let ms = match PERFORMANCE.load(Ordering::Relaxed) {
        1 => 500u64,
        2 => 2000,
        3 => 5000,
        4 => 3000,
        _ => {
            if battery || remote {
                4000
            } else {
                1500
            }
        }
    };
    Duration::from_millis(ms)
}
use std::{
    path::PathBuf,
    time::{Duration, Instant},
};
use xterm_core::{CommandSpec, Dashboard, Reply, Request, TaskInfo, TaskSpec};
use xterm_core::{ScheduleInfo, ScheduleSpec};

// Keep IPC waits out of the paint loop, including while the daemon restarts.
pub(super) fn alerts(ctx: egui::Context) -> std::sync::mpsc::Receiver<String> {
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || loop {
        if let Ok(Reply::Notifications(messages)) = ipc::request(Request::Notifications) {
            for message in messages {
                if tx.send(message).is_err() {
                    return;
                }
                ctx.request_repaint();
            }
        }
        std::thread::sleep(poll_interval());
    });
    rx
}
#[derive(Default)]
pub(super) struct Manager {
    pub(super) quitting: bool,
    schedules: Option<Vec<ScheduleInfo>>,
    planning: bool,
    desktop: bool,
    delay: u64,
    interval: u64,
    name: String,
    command: String,
    dir: String,
    data: Option<Dashboard>,
    refresh: Option<Instant>,
    log: Option<(u64, TerminalBackend)>,
    pending: Option<Intent>,
}
#[derive(Clone, Copy)]
enum Intent {
    Stop(u64),
    Remove(u64),
    Cancel(u64),
    Shutdown,
    Restart,
}
fn duration(t: u64) -> String {
    format!("{:02}:{:02}:{:02}", t / 3600, t / 60 % 60, t % 60)
}
impl Manager {
    pub(super) fn open(&mut self, dir: PathBuf) {
        self.clear();
        self.dir = dir.to_string_lossy().into_owned();
    }
    pub(super) fn clear(&mut self) {
        self.data = None;
        self.refresh = None;
        self.pending = None;
        self.log = None;
        self.desktop = false;
        self.planning = false;
        self.delay = 0;
        self.interval = 0;
        self.schedules = None;
        self.command.clear();
        self.name.clear();
    }
    fn refresh(&mut self, ctx: &egui::Context) -> Result<()> {
        ctx.request_repaint_after(Duration::from_secs(1));
        if self
            .refresh
            .is_none_or(|t| t.elapsed() >= Duration::from_secs(1))
        {
            self.data = None;
            self.data = Some(ipc::dashboard()?);
            self.schedules = match ipc::request(Request::Schedules) {
                Ok(Reply::Schedules(v)) => Some(v),
                _ => None,
            };
            self.refresh = Some(Instant::now());
        }
        Ok(())
    }
    fn show_log(&mut self, ctx: &egui::Context, id: u64) -> Result<()> {
        let (backend, _) = TerminalBackend::attach_log(ctx, id)?;
        self.log = Some((id, backend));
        Ok(())
    }
    fn run(&mut self, ctx: &egui::Context, spec: TaskSpec) -> Result<()> {
        let cmd = CommandSpec::from_builder(&xterm_core::platform::task_shell());
        let req = if self.desktop {
            Request::RunNotified(spec, cmd)
        } else {
            Request::RunTask(spec, cmd)
        };
        let Reply::Pane(info) = ipc::request(req)? else {
            bail!("Нет ответа о запуске")
        };
        self.refresh = None;
        self.command.clear();
        self.name.clear();
        self.show_log(ctx, info.id)
    }
    fn log_ui(&mut self, ui: &mut Ui, task: &TaskInfo) -> Result<()> {
        use alacritty_terminal::grid::Dimensions;
        use alacritty_terminal::index::{Column, Line, Point};
        let id = task.process.id;
        let mut back = false;
        ui.horizontal(|ui| {
            back = ui.button("← Все задачи").clicked();
            ui.strong(&task.spec.name);
            ui.monospace(duration(task.elapsed));
            ui.label(task.process.exit.as_deref().unwrap_or("Выполняется"));
        });
        if back {
            self.log = None;
            return Ok(());
        }
        ui.add(egui::Label::new(task.spec.cwd.display().to_string()).truncate());
        ui.add(egui::Label::new(RichText::new(&task.spec.command).monospace()).truncate())
            .on_hover_text(&task.spec.command);
        let backend = &mut self.log.as_mut().unwrap().1;
        let text = backend.with_term(|term| {
            let first = term.topmost_line().max(Line(-1000));
            term.bounds_to_string(
                Point::new(first, Column(0)),
                Point::new(term.bottommost_line(), term.last_column()),
            )
        });
        let height = (ui.ctx().content_rect().height() - 255.).clamp(60., 340.);
        egui::Frame::new()
            .fill(colors::BACKGROUND)
            .inner_margin(6.)
            .show(ui, |ui| {
                egui::ScrollArea::both()
                    .id_salt(("log", id))
                    .stick_to_bottom(true)
                    .max_height(height)
                    .show(ui, |ui| {
                        ui.set_min_width(ui.available_width());
                        ui.add(
                            egui::Label::new(RichText::new(text.trim_end()).monospace())
                                .selectable(true)
                                .extend(),
                        );
                    });
            });
        if task.process.exit.is_none() {
            if ui.button("Остановить…").clicked() {
                self.pending = Some(Intent::Stop(id));
            }
        } else {
            ui.horizontal(|ui| {
                if ui.button("Повторить").clicked() {
                    self.run(ui.ctx(), task.spec.clone())?;
                }
                if ui.button("Удалить запись…").clicked() {
                    self.pending = Some(Intent::Remove(id));
                }
                Ok::<_, anyhow::Error>(())
            })
            .inner?;
        }
        Ok(())
    }
    fn tasks(&mut self, ui: &mut Ui, en: bool) -> Result<()> {
        let data = self.data.as_ref().unwrap();
        if let Some((id, _)) = &self.log {
            if let Some(task) = data.tasks.iter().find(|t| t.process.id == *id).cloned() {
                return self.log_ui(ui, &task);
            }
            self.log = None;
        }
        ui.horizontal_wrapped(|ui| {
            ui.selectable_value(
                &mut self.planning,
                false,
                format!(
                    "{} · {}",
                    if en { "Runs" } else { "Запуски" },
                    data.tasks.len()
                ),
            );
            if let Some(s) = &self.schedules {
                ui.selectable_value(
                    &mut self.planning,
                    true,
                    format!(
                        "{} · {}",
                        if en {
                            "Schedules"
                        } else {
                            "Планировщик"
                        },
                        s.len()
                    ),
                );
                ui.checkbox(
                    &mut self.desktop,
                    if en {
                        "Desktop notification"
                    } else {
                        "Системное уведомление"
                    },
                )
                .on_hover_text("notify-send передаст название и статус задачи рабочему столу");
            } else {
                ui.small("Для планировщика обновите демон");
            }
        });
        ui.small(if en{"Commands run locally. Schedules last until the daemon stops."}else{"Команды локальной оболочки на этом компьютере. Расписания действуют до остановки демона."});
        egui::Grid::new("new-task").num_columns(2).show(ui, |ui| {
            for (label, field, hint) in [
                (
                    if en { "Name" } else { "Название" },
                    &mut self.name,
                    if en { "Build" } else { "Сборка" },
                ),
                (
                    if en { "Directory" } else { "Каталог" },
                    &mut self.dir,
                    if en {
                        "Absolute path"
                    } else {
                        "Абсолютный путь"
                    },
                ),
                (
                    if en { "Command" } else { "Команда" },
                    &mut self.command,
                    "cargo build --release",
                ),
            ] {
                ui.label(label);
                ui.add(
                    egui::TextEdit::singleline(field)
                        .hint_text(hint)
                        .desired_width(ui.available_width().min(500.)),
                );
                ui.end_row();
            }
        });
        if self.planning {
            ui.horizontal_wrapped(|ui| {
                ui.label("Запуск через");
                ui.add(
                    egui::DragValue::new(&mut self.delay)
                        .range(0..=31536000)
                        .suffix(" с"),
                );
                ui.label("Повтор после завершения");
                ui.add(
                    egui::DragValue::new(&mut self.interval)
                        .range(0..=31536000)
                        .suffix(" с"),
                );
                ui.small("0 — один раз, иначе от 5 с");
            });
        }
        if ui
            .add_enabled(
                !self.command.trim().is_empty(),
                egui::Button::new(if self.planning {
                    if en {
                        "Schedule"
                    } else {
                        "Запланировать"
                    }
                } else {
                    if en {
                        "Run in background"
                    } else {
                        "Запустить в фоне"
                    }
                }),
            )
            .clicked()
        {
            let name = if self.name.trim().is_empty() {
                "Задача"
            } else {
                self.name.trim()
            };
            let task = TaskSpec {
                name: name.into(),
                command: self.command.clone(),
                cwd: self.dir.clone().into(),
            };
            if !self.planning {
                return self.run(ui.ctx(), task);
            }
            ipc::request(Request::Schedule(
                ScheduleSpec {
                    task,
                    delay: self.delay,
                    interval: (self.interval > 0).then_some(self.interval),
                    desktop: self.desktop,
                },
                CommandSpec::from_builder(&xterm_core::platform::task_shell()),
            ))?;
            self.command.clear();
            self.name.clear();
            self.refresh = None;
            return Ok(());
        }
        ui.separator();
        if self.planning {
            let mut toggle = None;
            egui::ScrollArea::vertical()
                .id_salt("plans")
                .max_height(240.)
                .show(ui, |ui| {
                    for e in self.schedules.iter().flatten() {
                        ui.push_id(e.id, |ui| {
                            ui.horizontal_wrapped(|ui| {
                                ui.strong(format!("#{} {}", e.id, e.task.name));
                                if let Some(job) = e.running {
                                    ui.label(format!("Запуск #{job}"));
                                } else {
                                    ui.label(format!("через {}", duration(e.remaining)));
                                }
                                ui.label(
                                    e.interval
                                        .map(|i| format!("повтор +{}", duration(i)))
                                        .unwrap_or_else(|| "однократно".into()),
                                );
                                if e.desktop {
                                    ui.small("Уведомления");
                                }
                                if ui
                                    .button(if e.paused {
                                        "Продолжить"
                                    } else {
                                        "Пауза"
                                    })
                                    .clicked()
                                {
                                    toggle = Some((e.id, !e.paused))
                                }
                                if ui.button("Отменить…").clicked() {
                                    self.pending = Some(Intent::Cancel(e.id))
                                }
                            });
                            ui.add(
                                egui::Label::new(RichText::new(&e.task.command).monospace())
                                    .truncate(),
                            )
                            .on_hover_text(e.task.cwd.display().to_string());
                            if let Some(err) = &e.error {
                                ui.colored_label(Color32::LIGHT_RED, err);
                            }
                        });
                    }
                });
            if let Some((id, pause)) = toggle {
                ipc::request(Request::PauseSchedule(id, pause))?;
                self.refresh = None;
            }
            return Ok(());
        }
        let mut open = None;
        if data.tasks.is_empty() {
            ui.label(if en {
                "No runs yet"
            } else {
                "Пока нет запусков"
            });
        }
        egui::ScrollArea::vertical()
            .max_height((ui.ctx().content_rect().height() - 285.).clamp(70., 280.))
            .show(ui, |ui| {
                for task in data.tasks.iter().rev() {
                    let p = &task.process;
                    ui.push_id(p.id, |ui| {
                        ui.horizontal_wrapped(|ui| {
                            if ui.button(if en { "Output" } else { "Вывод" }).clicked() {
                                open = Some(p.id);
                            }
                            ui.strong(format!("#{}  {}", p.id, task.spec.name));
                            ui.monospace(duration(task.elapsed));
                            if let Some(exit) = &p.exit {
                                ui.label(exit);
                                if ui
                                    .small_button(if en {
                                        "Remove…"
                                    } else {
                                        "Удалить…"
                                    })
                                    .clicked()
                                {
                                    self.pending = Some(Intent::Remove(p.id));
                                }
                            } else {
                                ui.colored_label(
                                    Color32::LIGHT_GREEN,
                                    format!("PID {}", p.pid.unwrap_or_default()),
                                );
                                if ui
                                    .small_button(if en { "Stop…" } else { "Стоп…" })
                                    .clicked()
                                {
                                    self.pending = Some(Intent::Stop(p.id));
                                }
                            }
                        });
                    });
                }
            });
        if let Some(id) = open {
            self.show_log(ui.ctx(), id)?;
        }
        Ok(())
    }
}
impl TerminalApp {
    pub(super) fn manage(&mut self, ui: &mut Ui, kind: Action) -> Result<bool> {
        let en = self.extras.prefs.appearance.english;
        let m = &mut self.extras.manager;
        if let Some(intent) = m.pending {
            let warning=match intent{
                Intent::Cancel(id)=>format!("Отменить расписание #{id}? Уже запущенная задача продолжит работу."),
                Intent::Stop(id)=>format!("Остановить задачу #{id} и её группу процессов? Вывод останется доступен."),
                Intent::Remove(id)=>format!("Удалить завершённый запуск #{id} и его вывод?"),
                Intent::Shutdown=>"Завершить все панели и задачи во всех пространствах, остановить демон и закрыть окно? Расписания, несохранённые данные и журналы будут потеряны.".into(),
                Intent::Restart=>"Завершить все процессы и перезапустить демон? Раскладка откроется с новыми оболочками. Задачи, расписания и их вывод будут потеряны.".into(),
            };
            let decision = confirm(
                ui.ctx(),
                "task-intent",
                "Confirm action",
                &warning,
                "Confirm",
            );
            if decision.is_some() {
                m.pending = None;
            }
            if decision == Some(true) {
                m.refresh = None;
                match intent {
                    Intent::Cancel(id) => {
                        ipc::request(Request::CancelSchedule(id))?;
                    }
                    Intent::Stop(id) => {
                        ipc::request(Request::StopTask(id))?;
                    }
                    Intent::Remove(id) => {
                        ipc::request(Request::RemoveTask(id))?;
                        m.log = None;
                    }
                    Intent::Shutdown => {
                        ipc::request(Request::Stop)?;
                        m.quitting = true;
                        ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
                        return Ok(true);
                    }
                    Intent::Restart => {
                        let state = self
                            .snapshot()
                            .or_else(|_| self.layout(|p| Ok(p.origin.clone())))?;
                        self.stop_live();
                        ipc::restart()?;
                        self.extras.layout = None;
                        self.restore(ui.ctx(), state)?;
                        self.extras.notice = "Демон перезапущен".into();
                        return Ok(true);
                    }
                }
            }
            return Ok(false);
        }
        if let Err(e) = m.refresh(ui.ctx()) {
            if kind == Daemon
                && ui
                    .button("Запустить демон и восстановить раскладку…")
                    .clicked()
            {
                m.pending = Some(Intent::Restart);
            }
            return Err(e);
        }
        if kind == Tasks {
            egui::ScrollArea::vertical()
                .id_salt("task-form")
                .max_height((ui.ctx().content_rect().height() - 130.).max(95.))
                .show(ui, |ui| m.tasks(ui, en))
                .inner?;
            return Ok(false);
        }
        let data = m.data.as_ref().unwrap();
        let running = data
            .tasks
            .iter()
            .filter(|t| t.process.exit.is_none())
            .count();
        ui.horizontal_wrapped(|ui| {
            ui.colored_label(
                Color32::LIGHT_GREEN,
                if en {
                    "● Running"
                } else {
                    "● Работает"
                },
            );
            ui.monospace(format!("PID {}   ·   {}", data.pid, duration(data.uptime)));
        });
        ui.label(format!(
            "{} {}    ·    {} {}/{}    ·    {} {:.1} MiB",
            if en { "Panes" } else { "Панелей" },
            data.panels.len(),
            if en {
                "Running tasks"
            } else {
                "Задач в работе"
            },
            running,
            data.tasks.len(),
            if en { "Buffer" } else { "Буфер" },
            data.history_bytes as f64 / 1048576.
        ));
        ui.small(xterm_core::Endpoint::current()?.0.display().to_string());
        egui::ScrollArea::vertical()
            .max_height(165.)
            .show(ui, |ui| {
                for p in &data.panels {
                    ui.horizontal_wrapped(|ui| {
                        ui.monospace(format!("#{}   {}", p.id, p.label));
                        if let Some(exit) = &p.exit {
                            ui.label(exit);
                        } else {
                            ui.label(format!("PID {}", p.pid.unwrap_or_default()));
                        }
                    });
                }
            });
        ui.horizontal_wrapped(|ui| {
            if ui
                .button(if en {
                    "Detach window"
                } else {
                    "Отсоединить окно"
                })
                .clicked()
            {
                m.quitting = true;
                ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
            }
            if ui
                .button(if en {
                    "Restart…"
                } else {
                    "Перезапустить…"
                })
                .clicked()
            {
                m.pending = Some(Intent::Restart);
            }
            if ui
                .button(if en {
                    "Stop and exit…"
                } else {
                    "Остановить и выйти…"
                })
                .clicked()
            {
                m.pending = Some(Intent::Shutdown);
            }
        });
        Ok(false)
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::thread;

    fn spec(command: &str) -> TaskSpec {
        TaskSpec {
            name: "Тест".into(),
            cwd: "/tmp".into(),
            command: command.into(),
        }
    }
    #[test]
    fn background_task_survives_viewer_and_retains_output() {
        let ctx = egui::Context::default();
        let mut manager = Manager::default();
        manager
            .run(&ctx, spec("sleep 0.1; pwd; printf task-done; exit 7"))
            .unwrap();
        let id = manager.log.as_ref().unwrap().0;
        drop(manager);
        assert!(ipc::list().unwrap().0.is_empty());
        let deadline = Instant::now() + Duration::from_secs(5);
        let task = loop {
            let t = ipc::dashboard().unwrap().tasks.remove(0);
            if t.process.exit.is_some() {
                break t;
            }
            assert!(Instant::now() < deadline);
            thread::sleep(Duration::from_millis(10));
        };
        assert_eq!(task.process.id, id);
        assert!(task.process.exit.as_ref().unwrap().contains('7'));
        let mut manager = Manager::default();
        manager.show_log(&ctx, id).unwrap();
        let backend = &mut manager.log.as_mut().unwrap().1;
        while backend.poll_child().is_none() {
            assert!(Instant::now() < deadline);
            thread::sleep(Duration::from_millis(10));
        }
        let text = backend.with_term(|t| {
            use alacritty_terminal::index::{Column, Line, Point};
            t.bounds_to_string(
                Point::new(Line(0), Column(0)),
                Point::new(Line(1), Column(119)),
            )
        });
        assert!(
            text.contains("/tmp") && text.contains("task-done"),
            "{text}"
        );
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            manager.log_ui(ui, &task).unwrap()
        });
        out.textures_delta.clear();
        manager.run(&ctx, task.spec).unwrap();
        assert_eq!(ipc::dashboard().unwrap().tasks.len(), 2);
        ipc::request(Request::RemoveTask(id)).unwrap();
        assert_eq!(ipc::dashboard().unwrap().tasks.len(), 1);
    }
    #[test]
    fn stop_task_keeps_record_and_never_targets_a_panel() {
        let ctx = egui::Context::default();
        let p = Pane::new(&ctx, 1, vec!["/bin/cat".into()], "").unwrap();
        let mut manager = Manager::default();
        manager.run(&ctx, spec("sleep 60")).unwrap();
        let id = manager.log.as_ref().unwrap().0;
        assert!(ipc::request(Request::RemoveTask(id)).is_err());
        assert!(ipc::request(Request::StopTask(p.backend.handle.unwrap())).is_err());
        ipc::request(Request::StopTask(id)).unwrap();
        let dashboard = ipc::dashboard().unwrap();
        assert_eq!(
            dashboard.tasks[0].process.exit.as_deref(),
            Some("Остановлена")
        );
        assert_eq!(dashboard.panels[0].pid, p.backend.pid());
        ipc::request(Request::RemoveTask(id)).unwrap();
        assert!(ipc::dashboard().unwrap().tasks.is_empty());
    }
}
