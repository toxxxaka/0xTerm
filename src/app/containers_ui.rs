//! Диалог управления контейнерами: движки, контейнеры, образы, создание.
//!
//! Все операции с движком выполняются в фоновых потоках
//! ([`crate::containers::spawn_job`]); UI только опрашивает результаты.
use super::*;
use crate::containers::{self, Container, CreateSpec, Image, PortMapping};
use crate::profile::Engine;
use anyhow::Result;
use egui::{Color32, Frame, RichText, Stroke, Ui};

#[derive(Clone, Copy, PartialEq, Default)]
enum View {
    #[default]
    Containers,
    Images,
    Create,
}

#[derive(Clone, PartialEq)]
enum Job {
    Refresh,
    Action(String),
    Logs(String),
    Inspect(String),
    Exec(String),
    Pull,
    Create(Engine),
}

impl Job {
    fn label(&self) -> String {
        match self {
            Job::Refresh => "Обновление…".into(),
            Job::Action(id) => format!("Операция над {}…", &id[..id.len().min(12)]),
            Job::Logs(id) => format!("Логи {}…", &id[..id.len().min(12)]),
            Job::Inspect(id) => format!("Inspect {}…", &id[..id.len().min(12)]),
            Job::Exec(id) => format!("Выполнение в {}…", &id[..id.len().min(12)]),
            Job::Pull => "Загрузка образа…".into(),
            Job::Create(_) => "Создание контейнера…".into(),
        }
    }
}

#[derive(Default)]
struct Form {
    image: String,
    name: String,
    ports: String,
    env: String,
    volumes: String,
    network: String,
    command: String,
    isolated: bool,
    port_rows: Vec<(String, String, String)>,
    env_rows: Vec<(String, String)>,
    volume_rows: Vec<(String, String)>,
}

#[derive(Default)]
pub(super) struct Manager {
    statuses: Vec<crate::containers::EngineStatus>,
    discovery: Option<std::sync::mpsc::Receiver<Vec<crate::containers::EngineStatus>>>,
    list: Vec<Container>,
    images: Vec<Image>,
    view: View,
    form: Form,
    job: Option<(Job, std::sync::mpsc::Receiver<Result<String>>)>,
    output: String,
    inspect: Option<(String, containers::InspectSummary)>,
    /// Целевой контейнер для одноразового exec и текст команды.
    exec_target: Option<String>,
    exec_command: String,
    /// Ожидает подтверждения удаления (необратимое действие).
    pending_delete: Option<String>,

    /// Контейнер, созданный в фоне: открыть панель после завершения задачи.
    pending_open: Option<(Engine, String)>,
    search: String,
}

impl Manager {
    /// Движок по умолчанию: первый установленный.
    fn detected(&self) -> Engine {
        self.statuses
            .iter()
            .find(|s| s.server_ok)
            .or_else(|| self.statuses.iter().find(|s| s.program.is_some()))
            .map(|s| s.engine)
            .unwrap_or(Engine::Docker)
    }

    fn discover(&mut self, ctx: &egui::Context) {
        let (tx, rx) = std::sync::mpsc::channel();
        self.discovery = Some(rx);
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(containers::available_engines());
            ctx.request_repaint();
        });
    }
    fn busy(&self) -> bool {
        self.job.is_some()
    }

    pub(super) fn clear(&mut self) {
        self.job = None;
        self.output.clear();
    }

    fn start(&mut self, job: Job, operation: impl FnOnce() -> Result<String> + Send + 'static) {
        if self.job.is_none() {
            self.job = Some((job, containers::spawn_job("job", operation)));
        }
    }

    /// Фоновая перезагрузка списков; результат — JSON со списками.
    fn refresh(&mut self) {
        self.start(Job::Refresh, refresh_payload);
    }
}

/// Списки контейнеров и образов одним JSON-результатом.
fn refresh_payload() -> Result<String> {
    let list = containers::list_containers()?;
    let images = containers::list_images()?;
    Ok(serde_json::json!({ "containers": list, "images": images }).to_string())
}

/// Забрать результаты завершённых фоновых задач.
fn collect(m: &mut Manager) {
    let Some((job, rx)) = m.job.take() else {
        return;
    };
    match rx.try_recv() {
        Ok(Ok(result)) => {
            crate::logging::system(
                "INFO",
                "containers",
                "job.done",
                &format!("job={:?}", job_kind(&job)),
            );
            match job {
                Job::Refresh => {
                    if let Ok(value) = serde_json::from_str::<serde_json::Value>(&result) {
                        m.list =
                            serde_json::from_value(value["containers"].clone()).unwrap_or_default();
                        m.images =
                            serde_json::from_value(value["images"].clone()).unwrap_or_default();
                    }
                }
                Job::Logs(_) => m.output = result,
                Job::Inspect(id) => {
                    if let Ok(value) = serde_json::from_str::<serde_json::Value>(&result) {
                        m.inspect = serde_json::from_value(value["summary"].clone())
                            .ok()
                            .map(|s| (id, s));
                        m.output = value["stats"].as_str().unwrap_or_default().to_string();
                    }
                }
                Job::Exec(_) => {
                    m.output = result;
                    m.refresh();
                }
                Job::Create(engine) => {
                    // Результат — полный ID; открыть панель с контейнером.
                    let id = result.trim().to_string();
                    if crate::profile::check_id(&id).is_ok() {
                        m.pending_open = Some((engine, id));
                    } else {
                        m.output = result;
                    }
                }
                Job::Pull | Job::Action(_) => {
                    m.output = result;
                    m.refresh();
                }
            }
        }
        Ok(Err(error)) => {
            let message = format!("{error:#}");
            crate::logging::system("WARN", "containers", "job.failed", &message);
            m.output = message;
            if matches!(job, Job::Action(_)) {
                m.refresh();
            }
        }
        Err(std::sync::mpsc::TryRecvError::Disconnected) => {}
        Err(std::sync::mpsc::TryRecvError::Empty) => m.job = Some((job, rx)),
    }
}

fn job_kind(job: &Job) -> String {
    match job {
        Job::Refresh => "refresh".into(),
        Job::Pull => "pull".into(),
        Job::Create(_) => "create".into(),
        Job::Logs(id) | Job::Inspect(id) | Job::Action(id) | Job::Exec(id) => {
            format!("container:{}", &id[..id.len().min(12)])
        }
    }
}

pub(super) fn containers_ui(app: &mut TerminalApp, ui: &mut Ui, _d: &mut Dialog) -> Result<bool> {
    collect(&mut app.extras.containers);
    if app.extras.containers.statuses.is_empty() && app.extras.containers.discovery.is_none() {
        app.extras.containers.discover(ui.ctx());
    }
    let en = app.extras.prefs.appearance.english;
    let m = &mut app.extras.containers;
    if let Some(rx) = &m.discovery {
        match rx.try_recv() {
            Ok(statuses) => {
                m.discovery = None;
                m.statuses = statuses;
                if m.statuses.iter().any(|s| s.server_ok) {
                    m.refresh();
                } else {
                    m.list.clear();
                    m.images.clear();
                }
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => {
                ui.spinner();
                ui.label(if en {
                    "Checking Docker and Podman…"
                } else {
                    "Проверка Docker и Podman…"
                });
                return Ok(false);
            }
            Err(_) => {
                m.discovery = None;
                anyhow::bail!("Container discovery interrupted");
            }
        }
    }
    // Открыть панель созданного контейнера.
    if let Some((engine, id)) = app.extras.containers.pending_open.take() {
        app.open_profile(ui.ctx(), crate::profile::Profile::Container { engine, id })?;
        return Ok(true);
    }
    if app.extras.containers.busy() {
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_millis(100));
        ui.colored_label(
            Color32::YELLOW,
            app.extras.containers.job.as_ref().unwrap().0.label(),
        );
    }
    engine_status_rows(
        &mut app.extras.containers,
        ui,
        app.extras.prefs.appearance.english,
    );
    ui.separator();
    view_switch(
        &mut app.extras.containers,
        ui,
        app.extras.prefs.appearance.english,
    );
    match app.extras.containers.view {
        View::Containers => containers_list(app, ui)?,
        View::Images => images_list(app, ui)?,
        View::Create => create_form(app, ui)?,
    }
    delete_confirm_dialog(app, ui);
    Ok(false)
}

fn engine_status_rows(m: &mut Manager, ui: &mut Ui, en: bool) {
    reference::panel(ui, true).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal_wrapped(|ui| {
            for status in &m.statuses {
                let ink = design::Ink::of(ui);
                let (state, color) = if status.server_ok {
                    (if en { "Connected" } else { "Подключён" }, ink.live)
                } else if status.program.is_some() {
                    (if en { "Daemon unavailable" } else { "Демон недоступен" }, ink.warn)
                } else {
                    (if en { "Not installed" } else { "Не установлен" }, ink.muted)
                };
                ui.label(RichText::new(status.engine.bin()).strong().color(ink.text));
                let response = ui
                    .horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 6.;
                        let (rect, _) = ui.allocate_exact_size(egui::vec2(8., 8.), egui::Sense::hover());
                        ui.painter().circle_filled(rect.center(), 4., color);
                        ui.label(RichText::new(state).size(design::META).color(color));
                    })
                    .response;
                if status.server_ok {
                    response.on_hover_text(&status.client_version);
                } else if let Some(hint) = &status.hint {
                    response.on_hover_text(hint);
                }
                ui.add_space(16.);
            }
        });
        if !m.statuses.iter().any(|s| s.server_ok) {
            ui.add_space(2.);
            ui.weak(if en {
                "Install a container engine or start its daemon, then refresh. Hover over the status for diagnostics."
            } else {
                "Установите движок или запустите демон и обновите список. Наведите указатель на статус для диагностики."
            });
        }
    });
}

fn view_switch(m: &mut Manager, ui: &mut Ui, en: bool) {
    ui.horizontal(|ui| {
        let mut view = if m.view == View::Images {
            View::Images
        } else {
            View::Containers
        };
        if reference::tabs(
            ui,
            &mut view,
            &[
                (
                    View::Containers,
                    if en {
                        "Containers"
                    } else {
                        "Контейнеры"
                    },
                ),
                (View::Images, if en { "Images" } else { "Образы" }),
            ],
        ) {
            m.view = view;
            m.output.clear();
            m.inspect = None;
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if !m.busy() && ui.button(if en { "Refresh" } else { "Обновить" }).clicked() {
                m.discover(ui.ctx());
            }
            if ui
                .add(reference::primary_ui(
                    ui,
                    if en { "Create" } else { "Создать" },
                ))
                .clicked()
            {
                m.view = View::Create;
                m.output.clear();
                m.inspect = None;
            }
        });
    });
}

/// Подтверждение необратимого удаления контейнера. Фокус — на безопасной
/// кнопке «Отмена»: случайный Enter не удаляет контейнер.
fn delete_confirm_dialog(app: &mut TerminalApp, ui: &mut Ui) {
    let Some(id) = app.extras.containers.pending_delete.clone() else {
        return;
    };
    let engine = app.extras.containers.detected();
    let Some(yes) = confirm(
        ui.ctx(),
        ("container", &id),
        "Remove container?",
        &format!(
            "Container {} will be removed. This cannot be undone.",
            &id[..id.len().min(12)]
        ),
        "Remove",
    ) else {
        return;
    };
    app.extras.containers.pending_delete = None;
    if yes {
        app.extras
            .containers
            .start(Job::Action(id.clone()), move || {
                containers::simple(engine, "rm", &id)?;
                Ok("Удалён".into())
            });
    }
}

// Reserve the action column first. Hide optional cells before any can collapse.
fn table_columns(width: f32) -> [f32; 6] {
    let mut cols = [0., 0., 110., 0., 0., 100.];
    if width >= 540. {
        cols[1] = width * 0.28;
    }
    if width >= 770. {
        cols[3] = width * 0.19;
    }
    if width >= 970. {
        cols[4] = width * 0.14;
    }
    if width < 380. {
        cols[2] = 0.;
    }
    cols[0] = (width - cols.iter().sum::<f32>() - 12.).max(112.);
    cols
}
fn table_cell(ui: &mut Ui, width: f32, text: &str, color: Color32, header: bool) {
    ui.allocate_ui_with_layout(
        egui::vec2(width, if header { 34. } else { 42. }),
        egui::Layout::left_to_right(egui::Align::Center),
        |ui| {
            ui.set_width(width);
            ui.set_height(if header { 34. } else { 42. });
            ui.add_space(10.);
            ui.add(
                egui::Label::new(
                    RichText::new(text)
                        .size(if header { 14. } else { 15. })
                        .color(color),
                )
                .truncate(),
            )
            .on_hover_text(text);
        },
    );
}
#[test]
fn metadata_never_collapses() {
    for width in 320..1500 {
        let cols = table_columns(width as f32);
        assert!(cols[0] >= 112. && cols.iter().all(|w| *w == 0. || *w >= 100.));
        assert!(cols.iter().sum::<f32>() <= width as f32);
    }
}
fn containers_list(app: &mut TerminalApp, ui: &mut Ui) -> Result<()> {
    let en = app.extras.prefs.appearance.english;

    let m = &mut app.extras.containers;
    let engine = m.detected();
    let busy = m.busy();
    ui.horizontal_wrapped(|ui| {
        ui.add(
            egui::TextEdit::singleline(&mut m.search)
                .hint_text(if en {
                    "Filter by name or image"
                } else {
                    "Поиск по имени или образу"
                })
                .margin(egui::Margin::symmetric(10, 8))
                .desired_width(300.),
        );
        let running = m.list.iter().filter(|c| c.state == "running").count();
        reference::status(
            ui,
            &if en {
                format!("{running} running")
            } else {
                format!("Запущено: {running}")
            },
            design::Ink::of(ui).live,
        );
        ui.weak(format!(
            "·  {} {}",
            m.list.len(),
            if en { "total" } else { "всего" }
        ));
    });
    let query = m.search.trim().to_lowercase();
    let indices: Vec<_> = m
        .list
        .iter()
        .enumerate()
        .filter(|(_, c)| {
            query.is_empty()
                || c.name.to_lowercase().contains(&query)
                || c.image.to_lowercase().contains(&query)
        })
        .map(|(i, _)| i)
        .collect();
    if indices.is_empty() && !busy {
        design::empty(
            ui,
            if en {
                "No matching containers"
            } else {
                "Нет контейнеров"
            },
            if !query.is_empty() {
                if en {
                    "Try another search."
                } else {
                    "Измените запрос."
                }
            } else if m.statuses.iter().any(|s| s.server_ok) {
                if en {
                    "Open Create to run your first image."
                } else {
                    "Откройте вкладку создания."
                }
            } else if en {
                "Start Docker or Podman and refresh the engine list."
            } else {
                "Запустите Docker или Podman и обновите список."
            },
        );
    }
    let outer_width = ui.available_width();
    // Reserve card margins and a dedicated right gutter for the floating
    // scrollbar so it never covers the Actions column or creates horizontal
    // overflow.
    let inner_full = (outer_width - 34.).max(300.);
    let table_width = (inner_full - 12.).max(280.);
    let columns = table_columns(table_width);
    let headers = if en {
        ["Name", "Image", "Status", "Ports", "Uptime", "Actions"]
    } else {
        ["Имя", "Образ", "Статус", "Порты", "Время", "Действия"]
    };
    let ink = design::Ink::of(ui);
    ui.style_mut().spacing.scroll.floating_allocated_width = 0.0;
    ui.add_space(4.);
    design::card_frame(ui, ink.card, ink.border, 12).show(ui, |ui| {
        ui.set_width(inner_full);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 0.;
            egui::Frame::NONE
                .fill(ink.raised)
                .stroke(egui::Stroke::new(1., ink.border_strong))
                .corner_radius(9)
                .inner_margin(egui::Margin::symmetric(4, 0))
                .show(ui, |ui| {
                    ui.set_width(table_width);
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 0.;
                        for (&w, title) in columns.iter().zip(headers) {
                            if w > 0. {
                                table_cell(ui, w, title, ink.text.gamma_multiply(0.78), true);
                            }
                        }
                    });
                });
        });
        ui.add_space(6.);
        egui::ScrollArea::vertical()
            .id_salt(("containers", &query))
            .max_height((ui.available_height() - 4.).clamp(210., 560.))
            .show_rows(ui, 48., indices.len(), |ui, range| {
                ui.set_width(table_width);
                for &idx in &indices[range] {
                    let c = app.extras.containers.list[idx].clone();
                    let state = if c.state == "running" {
                        ink.live
                    } else {
                        ink.muted
                    };
                    let uptime = if c.state == "running" {
                        c.status.strip_prefix("Up ").unwrap_or(&c.status)
                    } else {
                        "—"
                    };
                    let values = [
                        c.name.as_str(),
                        &c.image,
                        &c.state,
                        if c.ports.is_empty() { "—" } else { &c.ports },
                        uptime,
                    ];
                    ui.push_id(&c.id, |ui| {
                        let rect = egui::Rect::from_min_size(
                            ui.next_widget_position(),
                            egui::vec2(table_width, 42.),
                        );
                        let hovered = ui.rect_contains_pointer(rect);
                        ui.painter().rect_filled(
                            rect,
                            8,
                            if hovered {
                                ink.hover.lerp_to_gamma(ink.primary, 0.08)
                            } else {
                                ink.surface
                            },
                        );
                        ui.painter().rect_stroke(
                            rect,
                            8,
                            egui::Stroke::new(
                                1.,
                                if hovered {
                                    ink.border_strong
                                } else {
                                    ink.border.gamma_multiply(0.75)
                                },
                            ),
                            egui::StrokeKind::Inside,
                        );
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 0.;
                            ui.set_height(42.);
                            ui.add_space(4.);
                            for (i, v) in values.iter().enumerate() {
                                if columns[i] > 0. {
                                    table_cell(
                                        ui,
                                        columns[i],
                                        v,
                                        if i == 2 {
                                            state
                                        } else if i == 0 {
                                            ink.text
                                        } else {
                                            ink.muted
                                        },
                                        false,
                                    );
                                }
                            }
                            ui.add_space(4.);
                            ui.add_enabled_ui(!busy, |ui| {
                                ui.menu_button(if en { "More" } else { "Меню" }, |ui| {
                                    ui.set_width(268.);
                                    ui.add(
                                        egui::Label::new(RichText::new(&c.name).strong()).wrap(),
                                    );
                                    ui.monospace(&c.image);
                                    ui.label(&c.status);
                                    if c.owned_by_xterm {
                                        ui.label("0xTerm");
                                    }
                                    if !c.ports.is_empty() {
                                        ui.label(&c.ports);
                                    }
                                    ui.separator();
                                    let id = c.id.clone();
                                    if c.state == "running" {
                                        if ui.button(if en { "Stop" } else { "Стоп" }).clicked()
                                        {
                                            ui.close();
                                            app.extras.containers.start(
                                                Job::Action(id.clone()),
                                                move || {
                                                    containers::simple(engine, "stop", &id)?;
                                                    Ok("Остановлен".into())
                                                },
                                            );
                                        }
                                        let id = c.id.clone();
                                        if ui.button(if en { "Logs" } else { "Логи" }).clicked()
                                        {
                                            ui.close();
                                            app.extras
                                                .containers
                                                .start(Job::Logs(id.clone()), move || {
                                                    containers::logs(&id, 200)
                                                });
                                        }
                                        let id = c.id.clone();
                                        if ui.button("Inspect").clicked() {
                                            ui.close();
                                            app.extras.containers.start(
                                                Job::Inspect(id.clone()),
                                                move || {
                                                    let summary = containers::inspect_summary(&id)?;
                                                    let stats =
                                                        containers::stats(&id)?.unwrap_or_default();
                                                    Ok(serde_json::json!({
                                                        "summary": summary,
                                                        "stats": stats
                                                    })
                                                    .to_string())
                                                },
                                            );
                                        }
                                        let id = c.id.clone();
                                        if ui.button("Exec…").clicked() {
                                            ui.close();
                                            app.extras.containers.exec_target = Some(id);
                                        }
                                        let id = c.id.clone();
                                        if c.owned_by_xterm
                                            && ui
                                                .button(if en {
                                                    "Open shell"
                                                } else {
                                                    "Подключиться"
                                                })
                                                .clicked()
                                        {
                                            app.extras.containers.pending_open = Some((engine, id));
                                        }
                                    } else if ui
                                        .button(if en { "Start" } else { "Старт" })
                                        .clicked()
                                    {
                                        ui.close();
                                        app.extras.containers.start(
                                            Job::Action(id.clone()),
                                            move || {
                                                containers::simple(engine, "start", &id)?;
                                                Ok("Запущен".into())
                                            },
                                        );
                                    }
                                    let id = c.id.clone();
                                    if ui
                                        .button(if en {
                                            "Restart"
                                        } else {
                                            "Перезапуск"
                                        })
                                        .clicked()
                                    {
                                        ui.close();
                                        app.extras.containers.start(
                                            Job::Action(id.clone()),
                                            move || {
                                                containers::simple(engine, "restart", &id)?;
                                                Ok("Перезапущен".into())
                                            },
                                        );
                                    }
                                    let id = c.id.clone();
                                    if ui
                                        .button(
                                            RichText::new(if en {
                                                "Delete"
                                            } else {
                                                "Удалить"
                                            })
                                            .color(design::Ink::of(ui).danger),
                                        )
                                        .clicked()
                                    {
                                        // Необратимое действие: требуется явное
                                        // подтверждение отдельным диалогом.
                                        app.extras.containers.pending_delete = Some(id);
                                    }
                                });
                            });
                        });
                    });
                }
            });
    });
    // Одноразовое выполнение команды в выбранном контейнере.
    if let Some(target) = app.extras.containers.exec_target.clone() {
        ui.separator();
        ui.horizontal_wrapped(|ui| {
            ui.label(format!("Команда в {}:", &target[..target.len().min(12)]));
            let command = app.extras.containers.exec_command.clone();
            ui.text_edit_singleline(&mut app.extras.containers.exec_command);
            ui.add_enabled_ui(!busy && !command.trim().is_empty(), |ui| {
                if ui.small_button("Выполнить").clicked() {
                    let command = command.trim().to_owned();
                    app.extras
                        .containers
                        .start(Job::Exec(target.clone()), move || {
                            containers::exec_capture(&target, &command)
                        });
                }
                if ui.small_button("Отмена").clicked() {
                    app.extras.containers.exec_target = None;
                }
            });
        });
    }
    let inspect = app.extras.containers.inspect.clone();
    let output = app.extras.containers.output.clone();
    if let Some((id, summary)) = inspect {
        ui.separator();
        ui.strong(format!("Inspect {id}"));
        ui.monospace(format!(
            "state={} image={} ip={}\nports: {}\nmounts: {}\nenv: {}",
            summary.state,
            summary.image,
            summary.ip,
            summary.ports.join(", "),
            summary.mounts.join(", "),
            summary
                .env
                .iter()
                .take(12)
                .cloned()
                .collect::<Vec<_>>()
                .join(", ")
        ));
    }
    if !output.is_empty() {
        ui.separator();
        egui::ScrollArea::vertical()
            .max_height(160.)
            .show(ui, |ui| {
                ui.monospace(output);
            });
    }
    Ok(())
}

fn images_list(app: &mut TerminalApp, ui: &mut Ui) -> Result<()> {
    let images = app.extras.containers.images.clone();
    let engine = app.extras.containers.detected();
    let busy = app.extras.containers.busy();
    if images.is_empty() {
        ui.weak("Образов нет. Загрузите образ ниже.");
    }
    egui::ScrollArea::vertical()
        .max_height(220.)
        .show(ui, |ui| {
            egui::Grid::new("image-rows")
                .num_columns(2)
                .spacing([10., 4.])
                .show(ui, |ui| {
                    for image in images {
                        ui.horizontal_wrapped(|ui| {
                            ui.label(
                                RichText::new(format!("{}:{}", image.repository, image.tag))
                                    .strong(),
                            );
                            ui.weak(format!("{} · {}", image.id, image.size));
                        });
                        ui.add_enabled_ui(!busy, |ui| {
                            if ui.small_button("Запустить изолированно").clicked()
                            {
                                let tag = format!("{}:{}", image.repository, image.tag);
                                app.extras.containers.start(Job::Create(engine), move || {
                                    let id = containers::create(
                                        engine,
                                        &CreateSpec {
                                            image: tag,
                                            isolated: true,
                                            // Тот же безопасный профиль, что и быстрый Isolate.
                                            ..Default::default()
                                        },
                                    )?;
                                    Ok(id)
                                });
                            }
                        });
                        ui.end_row();
                    }
                });
        });
    ui.separator();
    ui.horizontal(|ui| {
        ui.label("Образ:");
        let image_text = app.extras.containers.form.image.clone();
        ui.text_edit_singleline(&mut app.extras.containers.form.image);
        ui.add_enabled_ui(!busy && !image_text.trim().is_empty(), |ui| {
            if ui.button("Загрузить (pull)").clicked() {
                let image = image_text.trim().to_owned();
                app.extras
                    .containers
                    .start(Job::Pull, move || containers::pull(&image));
            }
        });
    });
    let output = app.extras.containers.output.clone();
    if !output.is_empty() {
        egui::ScrollArea::vertical()
            .max_height(120.)
            .show(ui, |ui| {
                ui.monospace(output);
            });
    }
    Ok(())
}

fn create_form(app: &mut TerminalApp, ui: &mut Ui) -> Result<()> {
    let en = app.extras.prefs.appearance.english;
    let engine = app.extras.containers.detected();
    let busy = app.extras.containers.busy();
    let images = app.extras.containers.images.clone();
    let form = &mut app.extras.containers.form;
    let ink = design::Ink::of(ui);
    let mut remove_port = None;
    let mut remove_env = None;
    let mut remove_volume = None;
    let mut create_spec: Option<CreateSpec> = None;

    reference::section(
        ui,
        if en {
            "Create a container"
        } else {
            "Создание контейнера"
        },
    );
    ui.label(
        RichText::new(if en {
            "Fill the sections below or keep the safe defaults. The container is created only after you review the configuration and press Create."
        } else {
            "Заполните разделы ниже или оставьте безопасные значения по умолчанию. Контейнер создаётся только после проверки конфигурации и нажатия «Создать»."
        })
        .size(design::SMALL)
        .color(ink.muted),
    );
    ui.add_space(8.);

    // 1 · Image
    reference::panel(ui, false).show(ui, |ui| {
        ui.set_width(ui.available_width());
        reference::caption(ui, if en { "1 · IMAGE" } else { "1 · ОБРАЗ" });
        ui.horizontal(|ui| {
            ui.add(
                egui::TextEdit::singleline(&mut form.image)
                    .hint_text("nginx:stable-alpine")
                    .desired_width(260.)
                    .background_color(ink.field),
            );
            if !images.is_empty() {
                egui::ComboBox::from_id_salt("container-image-pick")
                    .selected_text(if en { "Local images…" } else { "Локальные образы…" })
                    .show_ui(ui, |ui| {
                        for img in &images {
                            let tag = format!("{}:{}", img.repository, img.tag);
                            if ui.selectable_label(form.image == tag, &tag).clicked() {
                                form.image = tag;
                            }
                        }
                    });
            }
        });
        ui.label(
            RichText::new(if en {
                "Use any local image name. Pull missing images on the Images tab before creating."
            } else {
                "Используйте локальное имя образа. Недостающие образы загрузите на вкладке «Образы»."
            })
            .size(design::SMALL)
            .color(ink.subtle),
        );
    });
    ui.add_space(8.);
    // 2 · Name
    reference::panel(ui, false).show(ui, |ui| {
        ui.set_width(ui.available_width());
        reference::caption(
            ui,
            if en {
                "2 · CONTAINER NAME"
            } else {
                "2 · ИМЯ КОНТЕЙНЕРА"
            },
        );
        ui.add(
            egui::TextEdit::singleline(&mut form.name)
                .hint_text(if en {
                    "optional, e.g. web-dev"
                } else {
                    "необязательно, например web-dev"
                })
                .desired_width(300.)
                .background_color(ink.field),
        );
    });
    ui.add_space(8.);
    // 3 · Network and ports
    reference::panel(ui, false).show(ui, |ui| {
        ui.set_width(ui.available_width());
        reference::caption(ui, if en { "3 · NETWORK AND PORTS" } else { "3 · СЕТЬ И ПОРТЫ" });
        ui.label(
            RichText::new(if en {
                "Map host port to container port. Bind 127.0.0.1 to keep the service local."
            } else {
                "Сопоставьте порт хоста и порт контейнера. Привязка 127.0.0.1 оставляет сервис локальным."
            })
            .size(design::SMALL)
            .color(ink.subtle),
        );
        if form.port_rows.is_empty() {
            form.port_rows.push(("127.0.0.1".into(), "8080".into(), "80".into()));
        }
        for (i, row) in form.port_rows.iter_mut().enumerate() {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.;
                ui.add(egui::TextEdit::singleline(&mut row.0).hint_text(if en { "bind (optional)" } else { "адрес (необяз.)" }).desired_width(120.).background_color(ink.field));
                ui.label(":");
                ui.add(egui::TextEdit::singleline(&mut row.1).hint_text("8080").desired_width(64.).background_color(ink.field));
                ui.label("→");
                ui.add(egui::TextEdit::singleline(&mut row.2).hint_text("80").desired_width(64.).background_color(ink.field));
                if ui.small_button("×").clicked() {
                    remove_port = Some(i);
                }
            });
        }
        if ui.small_button(if en { "+ Add port mapping" } else { "+ Добавить порт" }).clicked() {
            form.port_rows.push((String::new(), String::new(), String::new()));
        }
        if !form.isolated {
            ui.add_space(6.);
            reference::field(
                ui,
                if en { "Docker network (optional)" } else { "Сеть Docker (необязательно)" },
                &mut form.network,
                false,
            );
        }
    });
    ui.add_space(8.);
    // 4 · Environment
    reference::panel(ui, false).show(ui, |ui| {
        ui.set_width(ui.available_width());
        reference::caption(
            ui,
            if en {
                "4 · ENVIRONMENT VARIABLES"
            } else {
                "4 · ПЕРЕМЕННЫЕ ОКРУЖЕНИЯ"
            },
        );
        for (i, row) in form.env_rows.iter_mut().enumerate() {
            ui.horizontal(|ui| {
                ui.add(
                    egui::TextEdit::singleline(&mut row.0)
                        .hint_text("KEY")
                        .desired_width(150.)
                        .background_color(ink.field),
                );
                ui.label("=");
                ui.add(
                    egui::TextEdit::singleline(&mut row.1)
                        .hint_text("value")
                        .desired_width(220.)
                        .background_color(ink.field),
                );
                if ui.small_button("×").clicked() {
                    remove_env = Some(i);
                }
            });
        }
        if ui
            .small_button(if en {
                "+ Add variable"
            } else {
                "+ Добавить переменную"
            })
            .clicked()
        {
            form.env_rows.push((String::new(), String::new()));
        }
        ui.label(
            RichText::new(if en {
                "Do not paste long-lived secrets here; they become visible in Docker inspect."
            } else {
                "Не вставляйте сюда долгоживущие секреты: они видны в docker inspect."
            })
            .size(design::SMALL)
            .color(ink.subtle),
        );
    });
    ui.add_space(8.);
    // 5 · Volumes
    reference::panel(ui, false).show(ui, |ui| {
        ui.set_width(ui.available_width());
        reference::caption(ui, if en { "5 · VOLUMES" } else { "5 · ТОМА" });
        for (i, row) in form.volume_rows.iter_mut().enumerate() {
            ui.horizontal(|ui| {
                ui.add(
                    egui::TextEdit::singleline(&mut row.0)
                        .hint_text(if en {
                            "host path or named volume"
                        } else {
                            "путь хоста или том"
                        })
                        .desired_width(220.)
                        .background_color(ink.field),
                );
                ui.label("→");
                ui.add(
                    egui::TextEdit::singleline(&mut row.1)
                        .hint_text("/data")
                        .desired_width(150.)
                        .background_color(ink.field),
                );
                if ui.small_button("×").clicked() {
                    remove_volume = Some(i);
                }
            });
        }
        if ui
            .small_button(if en {
                "+ Add volume"
            } else {
                "+ Добавить том"
            })
            .clicked()
        {
            form.volume_rows.push((String::new(), String::new()));
        }
    });
    ui.add_space(8.);
    // 6-8 · Limits, security profile and review
    reference::panel(ui, false).show(ui, |ui| {
        ui.set_width(ui.available_width());
        reference::caption(ui, if en { "6 · RESOURCE LIMITS AND SECURITY PROFILE" } else { "6 · ЛИМИТЫ И ПРОФИЛЬ БЕЗОПАСНОСТИ" });
        ui.checkbox(
            &mut form.isolated,
            if en {
                "Isolated sandbox profile: no network, all capabilities dropped, 1 GiB RAM, 256 processes"
            } else {
                "Изолированный профиль: без сети, все capabilities сняты, 1 ГиБ памяти, 256 процессов"
            },
        );
        if form.isolated {
            ui.label(
                RichText::new(if en {
                    "Recommended for untrusted images. The container stays on disk after closing the pane; open it later from Containers to stop or remove it."
                } else {
                    "Рекомендуется для недоверенных образов. Контейнер остаётся на диске после закрытия панели; остановить или удалить его можно позже в разделе «Контейнеры»."
                })
                .size(design::SMALL)
                .color(ink.subtle),
            );
        } else {
            ui.label(
                RichText::new(if en {
                    "Standard container: network and port mappings are enabled. Resource limits are not enforced by 0xTerm in this mode."
                } else {
                    "Обычный контейнер: сеть и проброс портов включены. Лимиты ресурсов в этом режиме 0xTerm не применяет."
                })
                .size(design::SMALL)
                .color(ink.warn),
            );
            reference::field(
                ui,
                if en { "Command override (optional)" } else { "Переопределение команды (необязательно)" },
                &mut form.command,
                false,
            );
        }
    });
    if let Some(i) = remove_port {
        if i < form.port_rows.len() {
            form.port_rows.remove(i);
        }
    }
    if let Some(i) = remove_env {
        if i < form.env_rows.len() {
            form.env_rows.remove(i);
        }
    }
    if let Some(i) = remove_volume {
        if i < form.volume_rows.len() {
            form.volume_rows.remove(i);
        }
    }

    ui.add_space(10.);
    ui.horizontal_wrapped(|ui| {
        let spec_ok = !form.image.trim().is_empty();
        if let Err(e) = validate_spec(&build_spec(form)) {
            ui.colored_label(
                ink.warn,
                format!(
                    "{} · {e:#}",
                    if en {
                        "Check configuration"
                    } else {
                        "Проверьте конфигурацию"
                    }
                ),
            );
        } else if spec_ok {
            reference::status(
                ui,
                if en {
                    "Configuration valid"
                } else {
                    "Конфигурация корректна"
                },
                ink.live,
            );
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.add_enabled_ui(!busy && spec_ok, |ui| {
                if ui
                    .add(reference::primary_ui(
                        ui,
                        if en {
                            "8 · Review and create"
                        } else {
                            "8 · Проверить и создать"
                        },
                    ))
                    .clicked()
                {
                    create_spec = Some(build_spec(form));
                }
            });
            if ui
                .button(if en { "Clear form" } else { "Очистить" })
                .clicked()
            {
                *form = Form {
                    isolated: form.isolated,
                    ..Default::default()
                };
            }
        });
    });
    if let Some(spec) = create_spec {
        app.extras.containers.start(Job::Create(engine), move || {
            containers::create(engine, &spec)
        });
    }
    let output = app.extras.containers.output.clone();
    if !output.is_empty() {
        Frame::NONE
            .fill(ink.field)
            .stroke(Stroke::new(1., ink.border))
            .corner_radius(design::RADIUS_CONTROL)
            .inner_margin(8)
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.colored_label(ink.danger, output);
            });
    }
    Ok(())
}

fn build_spec(form: &Form) -> CreateSpec {
    CreateSpec {
        image: form.image.trim().to_owned(),
        name: {
            let n = form.name.trim().to_owned();
            (!n.is_empty()).then_some(n)
        },
        env: form
            .env_rows
            .iter()
            .filter(|(k, _)| !k.trim().is_empty())
            .map(|(k, v)| format!("{}={}", k.trim(), v.trim()))
            .chain(
                form.env
                    .lines()
                    .map(str::trim)
                    .filter(|l| !l.is_empty())
                    .map(str::to_owned),
            )
            .collect(),
        ports: form
            .port_rows
            .iter()
            .filter(|(_, h, c)| !h.trim().is_empty() && !c.trim().is_empty())
            .filter_map(|(bind, host, guest)| {
                Some(PortMapping {
                    host_bind: bind.trim().to_owned(),
                    host: host.trim().parse().ok()?,
                    guest: guest.trim().parse().ok()?,
                })
            })
            .chain(form.ports.lines().filter_map(parse_port_line))
            .collect(),
        volumes: form
            .volume_rows
            .iter()
            .filter(|(h, c)| !h.trim().is_empty() && !c.trim().is_empty())
            .map(|(h, c)| format!("{}:{}", h.trim(), c.trim()))
            .chain(
                form.volumes
                    .lines()
                    .map(str::trim)
                    .filter(|l| !l.is_empty())
                    .map(str::to_owned),
            )
            .collect(),
        network: {
            let n = form.network.trim().to_owned();
            (!n.is_empty()).then_some(n)
        },
        command: {
            let c = form.command.trim().to_owned();
            (!c.is_empty()).then_some(c)
        },
        isolated: form.isolated,
    }
}

/// Предварительная валидация формы с понятным сообщением (без вызова движка).
fn validate_spec(spec: &CreateSpec) -> Result<()> {
    use anyhow::ensure;
    ensure!(!spec.image.trim().is_empty(), "Укажите образ");
    for p in &spec.ports {
        ensure!(p.host > 0 && p.guest > 0, "Порты должны быть от 1 до 65535");
    }
    Ok(())
}

fn parse_port_line(line: &str) -> Option<PortMapping> {
    let line = line.trim();
    let (host, guest) = line.split_once(':')?;
    let (host_bind, host) = match host.rsplit_once(':') {
        Some((bind, h)) => (bind.to_string(), h.parse().ok()?),
        None => (String::new(), host.parse().ok()?),
    };
    Some(PortMapping {
        host_bind,
        host,
        guest: guest.parse().ok()?,
    })
}

#[test]
fn rendered_cells_reserve_width_for_short_and_long_values() {
    let ctx = egui::Context::default();
    let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
        reference::style(ui);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 0.;
            for value in [
                "x",
                "database-registry.example.invalid/team/service:version-with-very-long-tag",
            ] {
                let before = ui.next_widget_position();
                table_cell(ui, 172., value, Color32::WHITE, false);
                assert!((ui.next_widget_position().x - before.x - 172.).abs() < 1.);
                assert!(ui.min_rect().height() <= 47.);
            }
        });
    });
    output.textures_delta.clear();
}
