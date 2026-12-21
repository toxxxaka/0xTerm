use super::*;
use crate::{ipc, terminal::TerminalBackend};
use anyhow::bail;
use egui::{Frame, Stroke};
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
    fn log_ui(&mut self, ui: &mut Ui, task: &TaskInfo, en: bool) -> Result<()> {
        use alacritty_terminal::grid::Dimensions;
        use alacritty_terminal::index::{Column, Line, Point};
        let ink = design::Ink::of(ui);
        let id = task.process.id;
        let mut back = false;
        let mut stop = false;
        let mut repeat = false;
        let mut remove = false;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 10.;
            if ui
                .add(
                    egui::Button::new(
                        RichText::new(if en {
                            "← All tasks"
                        } else {
                            "← Все задачи"
                        })
                        .size(design::META)
                        .color(ink.muted),
                    )
                    .frame(false),
                )
                .clicked()
            {
                back = true;
            }
            ui.label(
                RichText::new(&task.spec.name)
                    .font(design::display(19.))
                    .color(ink.text),
            );
            ui.label(
                RichText::new(format!("#{id}  ·  {}", duration(task.elapsed)))
                    .font(design::mono(11.5))
                    .color(ink.subtle),
            );
            let (tone, label) = match &task.process.exit {
                Some(exit) => (ink.danger, exit.clone()),
                None => (
                    ink.live,
                    if en {
                        "Running"
                    } else {
                        "Выполняется"
                    }
                    .into(),
                ),
            };
            reference::status(ui, &label, tone);
        });
        if back {
            self.log = None;
            return Ok(());
        }
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(task.spec.cwd.display().to_string())
                    .font(design::mono(11.))
                    .color(ink.subtle),
            );
            ui.separator();
            ui.add(
                egui::Label::new(
                    RichText::new(&task.spec.command)
                        .font(design::mono(11.))
                        .color(ink.muted),
                )
                .truncate(),
            )
            .on_hover_text(&task.spec.command);
        });
        ui.add_space(4.);
        let backend = &mut self.log.as_mut().unwrap().1;
        let text = backend.with_term(|term| {
            let first = term.topmost_line().max(Line(-1000));
            term.bounds_to_string(
                Point::new(first, Column(0)),
                Point::new(term.bottommost_line(), term.last_column()),
            )
        });
        let height = (ui.ctx().content_rect().height() - 320.).clamp(90., 380.);
        Frame::NONE
            .fill(colors::BACKGROUND)
            .stroke(Stroke::new(1., ink.border_strong))
            .corner_radius(design::RADIUS)
            .inner_margin(4)
            .show(ui, |ui| {
                egui::ScrollArea::both()
                    .id_salt(("log", id))
                    .stick_to_bottom(true)
                    .max_height(height)
                    .show(ui, |ui| {
                        ui.set_min_width(ui.available_width());
                        ui.add(
                            egui::Label::new(
                                RichText::new(text.trim_end())
                                    .font(design::mono(12.5))
                                    .color(colors::FOREGROUND),
                            )
                            .selectable(true)
                            .extend(),
                        );
                    });
            });
        reference::actions(ui, |ui| {
            if task.process.exit.is_none() {
                if ui
                    .add(design::danger_button(
                        ui,
                        if en {
                            "Stop…"
                        } else {
                            "Остановить…"
                        },
                    ))
                    .clicked()
                {
                    stop = true;
                }
            } else {
                if ui
                    .add(reference::primary_ui(
                        ui,
                        if en { "Repeat" } else { "Повторить" },
                    ))
                    .clicked()
                {
                    repeat = true;
                }
                if ui
                    .add(egui::Button::new(
                        RichText::new(if en {
                            "Remove record…"
                        } else {
                            "Удалить запись…"
                        })
                        .color(ink.danger),
                    ))
                    .clicked()
                {
                    remove = true;
                }
            }
        });
        if stop {
            self.pending = Some(Intent::Stop(id));
        }
        if remove {
            self.pending = Some(Intent::Remove(id));
        }
        if repeat {
            self.run(ui.ctx(), task.spec.clone())?;
        }
        Ok(())
    }
    fn tasks(&mut self, ui: &mut Ui, en: bool) -> Result<()> {
        let data = self.data.as_ref().unwrap();
        if let Some((id, _)) = &self.log {
            if let Some(task) = data.tasks.iter().find(|t| t.process.id == *id).cloned() {
                return self.log_ui(ui, &task, en);
            }
            self.log = None;
        }
        let tasks: Vec<TaskInfo> = data.tasks.clone();
        let schedules: Option<Vec<ScheduleInfo>> = self.schedules.clone();
        let ink = design::Ink::of(ui);
        let rc = design::route(Tasks).color_ui(ui);
        ui.horizontal(|ui| {
            let runs = format!("{} · {}", if en { "Runs" } else { "Запуски" }, tasks.len());
            let mut planning = self.planning;
            let changed = if let Some(list) = &schedules {
                let plans = format!(
                    "{} · {}",
                    if en {
                        "Schedules"
                    } else {
                        "Планировщик"
                    },
                    list.len()
                );
                reference::tabs(
                    ui,
                    &mut planning,
                    &[(false, runs.as_str()), (true, plans.as_str())],
                )
            } else {
                reference::tabs(ui, &mut planning, &[(false, runs.as_str())])
            };
            if changed {
                self.planning = planning;
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if schedules.is_some() {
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
                    ui.label(
                        RichText::new(if en {
                            "Update the daemon to enable schedules"
                        } else {
                            "Для планировщика обновите демон"
                        })
                        .size(design::SMALL)
                        .color(ink.warn),
                    );
                }
            });
        });
        ui.label(
            RichText::new(if en {
                "Commands run locally. Schedules last until the daemon stops."
            } else {
                "Команды локальной оболочки на этом компьютере. Расписания действуют до остановки демона."
            })
            .size(design::SMALL)
            .color(ink.muted),
        );
        ui.add_space(8.);
        let mut launch = false;
        reference::panel(ui, true).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                let (tile, _) = ui.allocate_exact_size(egui::vec2(30., 30.), Sense::hover());
                ui.painter()
                    .rect_filled(tile, 8, ink.surface.lerp_to_gamma(rc, 0.18));
                chrome::glyph(ui, Tasks, tile.center(), rc);
                ui.label(
                    RichText::new(if self.planning {
                        if en {
                            "New schedule"
                        } else {
                            "Новое расписание"
                        }
                    } else if en {
                        "New background task"
                    } else {
                        "Новая фоновая задача"
                    })
                    .font(design::display(16.))
                    .color(ink.text),
                );
            });
            ui.add_space(8.);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = egui::vec2(10., 8.);
                ui.vertical(|ui| {
                    ui.set_width(170.);
                    reference::caption(ui, if en { "NAME" } else { "НАЗВАНИЕ" });
                    ui.add(
                        egui::TextEdit::singleline(&mut self.name)
                            .hint_text(if en { "Build" } else { "Сборка" })
                            .desired_width(170.)
                            .background_color(ink.field)
                            .margin(egui::Margin::symmetric(9, 7)),
                    );
                });
                ui.vertical(|ui| {
                    ui.set_width(230.);
                    reference::caption(ui, if en { "DIRECTORY" } else { "КАТАЛОГ" });
                    ui.add(
                        egui::TextEdit::singleline(&mut self.dir)
                            .hint_text(if en {
                                "Absolute path"
                            } else {
                                "Абсолютный путь"
                            })
                            .desired_width(230.)
                            .background_color(ink.field)
                            .margin(egui::Margin::symmetric(9, 7)),
                    );
                });
                ui.vertical(|ui| {
                    ui.set_width((ui.available_width() - 10.).max(180.));
                    reference::caption(ui, if en { "COMMAND" } else { "КОМАНДА" });
                    ui.add(
                        egui::TextEdit::singleline(&mut self.command)
                            .hint_text("cargo build --release")
                            .desired_width(f32::INFINITY)
                            .background_color(ink.field)
                            .margin(egui::Margin::symmetric(9, 7)),
                    );
                });
            });
            if self.planning {
                ui.add_space(6.);
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = egui::vec2(8., 4.);
                    ui.label(if en {
                        "Start in"
                    } else {
                        "Запуск через"
                    });
                    ui.add(
                        egui::DragValue::new(&mut self.delay)
                            .range(0..=31536000)
                            .suffix(" s"),
                    );
                    ui.label(if en {
                        "Repeat every"
                    } else {
                        "Повтор после завершения"
                    });
                    ui.add(
                        egui::DragValue::new(&mut self.interval)
                            .range(0..=31536000)
                            .suffix(" s"),
                    );
                    ui.label(
                        RichText::new(if en {
                            "0 = once, otherwise at least 5 s"
                        } else {
                            "0 — один раз, иначе от 5 с"
                        })
                        .size(design::SMALL)
                        .color(ink.subtle),
                    );
                });
            }
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(if en {
                        "Output opens in this workspace when the task starts."
                    } else {
                        "Вывод откроется в этом пространстве после запуска задачи."
                    })
                    .size(design::SMALL)
                    .color(ink.subtle),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui
                        .add_enabled(
                            !self.command.trim().is_empty(),
                            design::primary_button(
                                ui,
                                if self.planning {
                                    if en {
                                        "Schedule"
                                    } else {
                                        "Запланировать"
                                    }
                                } else if en {
                                    "Run in background"
                                } else {
                                    "Запустить в фоне"
                                },
                            ),
                        )
                        .clicked()
                    {
                        launch = true;
                    }
                });
            });
        });
        if launch {
            let name = if self.name.trim().is_empty() {
                if en { "Task" } else { "Задача" }.to_owned()
            } else {
                self.name.trim().to_owned()
            };
            let task = TaskSpec {
                name,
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
        ui.add_space(10.);
        if self.planning {
            let mut toggle = None;
            reference::panel(ui, false).show(ui, |ui| {
                ui.set_width(ui.available_width());
                reference::section(
                    ui,
                    if en {
                        "Schedules"
                    } else {
                        "Расписания"
                    },
                );
                ui.add_space(6.);
                let list = schedules.clone().unwrap_or_default();
                if list.is_empty() {
                    design::empty(
                        ui,
                        if en {
                            "No schedules"
                        } else {
                            "Нет расписаний"
                        },
                        if en {
                            "Schedule a task above; it stays until the daemon stops."
                        } else {
                            "Запланируйте задачу выше; она действует до остановки демона."
                        },
                    );
                }
                egui::ScrollArea::vertical()
                    .id_salt("plans")
                    .max_height(260.)
                    .show(ui, |ui| {
                        for e in &list {
                            ui.push_id(e.id, |ui| {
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
                                                    RichText::new(format!(
                                                        "#{} {}",
                                                        e.id, e.task.name
                                                    ))
                                                    .font(design::display(14.5))
                                                    .color(ink.text),
                                                );
                                                let state = if let Some(job) = e.running {
                                                    format!(
                                                        "{} #{job}",
                                                        if en { "Running" } else { "Запуск" }
                                                    )
                                                } else if e.paused {
                                                    if en {
                                                        "Paused".into()
                                                    } else {
                                                        "Пауза".into()
                                                    }
                                                } else {
                                                    format!(
                                                        "{} {}",
                                                        if en { "in" } else { "через" },
                                                        duration(e.remaining)
                                                    )
                                                };
                                                ui.label(
                                                    RichText::new(state)
                                                        .font(design::mono(10.5))
                                                        .color(if e.running.is_some() {
                                                            ink.live
                                                        } else {
                                                            ink.subtle
                                                        }),
                                                );
                                                ui.label(
                                                    RichText::new(
                                                        e.interval
                                                            .map(|i| format!("+{}", duration(i)))
                                                            .unwrap_or_else(|| {
                                                                if en {
                                                                    "once"
                                                                } else {
                                                                    "однократно"
                                                                }
                                                                .into()
                                                            }),
                                                    )
                                                    .size(design::SMALL)
                                                    .color(ink.muted),
                                                );
                                                if e.desktop {
                                                    design::kicker_text(
                                                        ui,
                                                        if en {
                                                            "DESKTOP"
                                                        } else {
                                                            "УВЕДОМЛЕНИЯ"
                                                        },
                                                        ink.accent,
                                                    );
                                                }
                                            });
                                            ui.with_layout(
                                                egui::Layout::right_to_left(egui::Align::Center),
                                                |ui| {
                                                    if ui
                                                        .add(egui::Button::new(
                                                            RichText::new(if en {
                                                                "Cancel…"
                                                            } else {
                                                                "Отменить…"
                                                            })
                                                            .size(design::SMALL)
                                                            .color(ink.danger),
                                                        ))
                                                        .clicked()
                                                    {
                                                        self.pending = Some(Intent::Cancel(e.id));
                                                    }
                                                    if ui
                                                        .add(egui::Button::new(
                                                            RichText::new(if e.paused {
                                                                if en {
                                                                    "Resume"
                                                                } else {
                                                                    "Продолжить"
                                                                }
                                                            } else if en {
                                                                "Pause"
                                                            } else {
                                                                "Пауза"
                                                            })
                                                            .size(design::SMALL),
                                                        ))
                                                        .clicked()
                                                    {
                                                        toggle = Some((e.id, !e.paused));
                                                    }
                                                },
                                            );
                                        });
                                        ui.add(
                                            egui::Label::new(
                                                RichText::new(&e.task.command)
                                                    .font(design::mono(11.))
                                                    .color(ink.muted),
                                            )
                                            .truncate(),
                                        )
                                        .on_hover_text(e.task.cwd.display().to_string());
                                        if let Some(err) = &e.error {
                                            ui.colored_label(ink.danger, err);
                                        }
                                    });
                                ui.add_space(6.);
                            });
                        }
                    });
            });
            if let Some((id, pause)) = toggle {
                ipc::request(Request::PauseSchedule(id, pause))?;
                self.refresh = None;
            }
            return Ok(());
        }
        let mut open = None;
        reference::panel(ui, false).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                reference::section(ui, if en { "Runs" } else { "Запуски" });
                ui.label(
                    RichText::new(format!("{}", tasks.len()))
                        .font(design::mono(11.))
                        .color(ink.subtle),
                );
            });
            ui.add_space(6.);
            if tasks.is_empty() {
                design::empty(
                    ui,
                    if en {
                        "No runs yet"
                    } else {
                        "Пока нет запусков"
                    },
                    if en {
                        "Start a background task above; its output stays available here."
                    } else {
                        "Запустите фоновую задачу выше; её вывод останется здесь."
                    },
                );
            }
            egui::ScrollArea::vertical()
                .id_salt("runs")
                .max_height((ui.ctx().content_rect().height() - 390.).clamp(90., 300.))
                .show(ui, |ui| {
                    for task in tasks.iter().rev() {
                        let p = &task.process;
                        ui.push_id(p.id, |ui| {
                            let running = p.exit.is_none();
                            Frame::NONE
                                .fill(ink.surface)
                                .stroke(Stroke::new(1., ink.border))
                                .corner_radius(design::RADIUS)
                                .inner_margin(10)
                                .show(ui, |ui| {
                                    ui.set_width(ui.available_width());
                                    ui.horizontal(|ui| {
                                        let (dot, _) = ui.allocate_exact_size(
                                            egui::vec2(8., 8.),
                                            Sense::hover(),
                                        );
                                        let ok = running
                                            || p.exit.as_deref().is_some_and(|e| {
                                                e.contains("Success") || e.contains("0")
                                            });
                                        ui.painter().circle_filled(
                                            dot.center(),
                                            3.5,
                                            if ok { ink.live } else { ink.danger },
                                        );
                                        ui.vertical(|ui| {
                                            ui.spacing_mut().item_spacing.y = 0.;
                                            ui.label(
                                                RichText::new(format!(
                                                    "#{}  {}",
                                                    p.id, task.spec.name
                                                ))
                                                .font(design::display(14.))
                                                .color(ink.text),
                                            );
                                            ui.add(
                                                egui::Label::new(
                                                    RichText::new(&task.spec.command)
                                                        .font(design::mono(10.5))
                                                        .color(ink.muted),
                                                )
                                                .truncate(),
                                            )
                                            .on_hover_text(&task.spec.command);
                                        });
                                        ui.with_layout(
                                            egui::Layout::right_to_left(egui::Align::Center),
                                            |ui| {
                                                if running {
                                                    if ui
                                                        .add(egui::Button::new(
                                                            RichText::new(if en {
                                                                "Stop…"
                                                            } else {
                                                                "Стоп…"
                                                            })
                                                            .size(design::SMALL)
                                                            .color(ink.danger),
                                                        ))
                                                        .clicked()
                                                    {
                                                        self.pending = Some(Intent::Stop(p.id));
                                                    }
                                                } else if ui
                                                    .add(egui::Button::new(
                                                        RichText::new(if en {
                                                            "Remove…"
                                                        } else {
                                                            "Удалить…"
                                                        })
                                                        .size(design::SMALL)
                                                        .color(ink.danger),
                                                    ))
                                                    .clicked()
                                                {
                                                    self.pending = Some(Intent::Remove(p.id));
                                                }
                                                if ui
                                                    .add(egui::Button::new(
                                                        RichText::new(if en {
                                                            "Output"
                                                        } else {
                                                            "Вывод"
                                                        })
                                                        .size(design::SMALL),
                                                    ))
                                                    .clicked()
                                                {
                                                    open = Some(p.id);
                                                }
                                                ui.label(
                                                    RichText::new(duration(task.elapsed))
                                                        .font(design::mono(11.))
                                                        .color(ink.subtle),
                                                );
                                                if let Some(exit) = &p.exit {
                                                    ui.label(
                                                        RichText::new(exit)
                                                            .size(design::SMALL)
                                                            .color(ink.muted),
                                                    );
                                                } else {
                                                    ui.label(
                                                        RichText::new(format!(
                                                            "PID {}",
                                                            p.pid.unwrap_or_default()
                                                        ))
                                                        .font(design::mono(10.5))
                                                        .color(ink.live),
                                                    );
                                                }
                                            },
                                        );
                                    });
                                });
                            ui.add_space(6.);
                        });
                    }
                });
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
            let height = (ui.ctx().content_rect().height() - 150.).max(120.);
            egui::ScrollArea::vertical()
                .id_salt("task-form")
                .max_height(height)
                .auto_shrink([false, false])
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
        let total = data.tasks.len();
        let panes = data.panels.len();
        let buffer = data.history_bytes;
        let pid = data.pid;
        let uptime = duration(data.uptime);
        let endpoint = xterm_core::Endpoint::current()?.0.display().to_string();
        let panel_rows: Vec<_> = data
            .panels
            .iter()
            .map(|p| (p.id, p.label.clone(), p.pid, p.exit.clone()))
            .collect();
        let ink = design::Ink::of(ui);
        let rc = design::route(Daemon).color_ui(ui);
        reference::panel(ui, true).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 12.;
                let (tile, _) = ui.allocate_exact_size(egui::vec2(44., 44.), Sense::hover());
                ui.painter()
                    .rect_filled(tile, 11, ink.surface.lerp_to_gamma(rc, 0.18));
                chrome::glyph(ui, Daemon, tile.center(), rc);
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 0.;
                    design::kicker_text(ui, "SESSION STATUS", ink.subtle);
                    ui.label(
                        RichText::new(if en {
                            "Session daemon"
                        } else {
                            "Демон сеансов"
                        })
                        .font(design::display(23.))
                        .color(ink.text),
                    );
                    ui.label(
                        RichText::new(format!("PID {pid}   ·   {uptime}"))
                            .font(design::mono(11.))
                            .color(ink.subtle),
                    );
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    reference::status(ui, if en { "Running" } else { "Работает" }, ink.live);
                });
            });
            ui.add_space(10.);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 10.;
                reference::metric(
                    ui,
                    if en { "PANES" } else { "ПАНЕЛИ" },
                    &panes.to_string(),
                    rc,
                );
                reference::metric(
                    ui,
                    if en {
                        "RUNNING TASKS"
                    } else {
                        "ЗАДАЧ В РАБОТЕ"
                    },
                    &format!("{running}/{total}"),
                    ink.live,
                );
                reference::metric(
                    ui,
                    if en { "BUFFER" } else { "БУФЕР" },
                    &format!("{:.1} MiB", buffer as f64 / 1048576.),
                    ink.accent,
                );
            });
            ui.add_space(4.);
            ui.label(
                RichText::new(endpoint)
                    .font(design::mono(10.5))
                    .color(ink.subtle),
            );
        });
        ui.add_space(12.);
        reference::pair(ui, 0.58, |ui, right| {
            if !right {
                reference::panel(ui, false).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    reference::section(
                        ui,
                        if en {
                            "Open panes"
                        } else {
                            "Открытые панели"
                        },
                    );
                    ui.add_space(6.);
                    egui::ScrollArea::vertical()
                        .id_salt("daemon-panels")
                        .max_height(210.)
                        .show(ui, |ui| {
                            for (id, label, pid, exit) in &panel_rows {
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 8.;
                                    ui.label(
                                        RichText::new(format!("#{id}"))
                                            .font(design::mono(11.))
                                            .color(ink.subtle),
                                    );
                                    ui.label(
                                        RichText::new(label).size(design::META).color(ink.text),
                                    );
                                    if let Some(exit) = exit {
                                        ui.label(
                                            RichText::new(exit)
                                                .size(design::SMALL)
                                                .color(ink.danger),
                                        );
                                    } else {
                                        ui.label(
                                            RichText::new(format!(
                                                "PID {}",
                                                pid.unwrap_or_default()
                                            ))
                                            .font(design::mono(10.5))
                                            .color(ink.live),
                                        );
                                    }
                                });
                            }
                        });
                });
            } else {
                reference::panel(ui, false).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    reference::section(ui, if en { "Daemon controls" } else { "Управление демоном" });
                    ui.add_space(8.);
                    ui.label(
                        RichText::new(if en {
                            "Detach keeps every session running in the background. Restart rebuilds the layout with fresh shells."
                        } else {
                            "Отсоединение сохранит все сеансы в фоне. Перезапуск откроет раскладку с новыми оболочками."
                        })
                        .size(design::SMALL)
                        .color(ink.muted),
                    );
                    ui.add_space(6.);
                    reference::actions(ui, |ui| {
                        if ui
                            .add(reference::primary_ui(
                                ui,
                                if en { "Detach window" } else { "Отсоединить окно" },
                            ))
                            .clicked()
                        {
                            m.quitting = true;
                            ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
                        }
                        if ui
                            .button(if en { "Restart…" } else { "Перезапустить…" })
                            .clicked()
                        {
                            m.pending = Some(Intent::Restart);
                        }
                    });
                    ui.add_space(4.);
                    if ui
                        .add(design::danger_button(
                            ui,
                            if en { "Stop and exit…" } else { "Остановить и выйти…" },
                        ))
                        .clicked()
                    {
                        m.pending = Some(Intent::Shutdown);
                    }
                });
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
            manager.log_ui(ui, &task, true).unwrap()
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
