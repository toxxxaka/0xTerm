//! Диалог управления контейнерами: движки, контейнеры, образы, создание.
//!
//! Все операции с движком выполняются в фоновых потоках
//! ([`crate::containers::spawn_job`]); UI только опрашивает результаты.
use super::*;
use crate::containers::{self, Container, CreateSpec, Image, PortMapping};
use crate::profile::Engine;
use anyhow::Result;
use egui::{Color32, RichText, Ui};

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
}

#[derive(Default)]
pub(super) struct Manager {
    statuses: Vec<crate::containers::EngineStatus>,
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
            .find(|s| s.program.is_some())
            .map(|s| s.engine)
            .unwrap_or(Engine::Docker)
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
    if app.extras.containers.statuses.is_empty() {
        app.extras.containers.statuses = containers::available_engines();
        app.extras.containers.refresh();
    }
    // Открыть панель созданного контейнера.
    if let Some((engine, id)) = app.extras.containers.pending_open.take() {
        app.open_profile(ui.ctx(), crate::profile::Profile::Container { engine, id })?;
        return Ok(true);
    }
    if app.extras.containers.busy() {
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
    for status in &m.statuses {
        ui.horizontal_wrapped(|ui| {
            let (icon, color) = if status.server_ok {
                ("●", Color32::LIGHT_GREEN)
            } else if status.program.is_some() {
                ("◐", Color32::YELLOW)
            } else {
                ("○", Color32::GRAY)
            };
            ui.colored_label(color, icon);
            ui.label(format!(
                "{} — {}",
                status.engine.bin(),
                if status.program.is_some() {
                    if status.server_ok {
                        if en {
                            "connected"
                        } else {
                            "подключён"
                        }
                    } else {
                        if en {
                            "daemon unavailable"
                        } else {
                            "демон недоступен"
                        }
                    }
                } else {
                    if en {
                        "missing"
                    } else {
                        "не найден"
                    }
                }
            ));
            if !status.client_version.is_empty() {
                ui.weak(status.client_version.clone());
            }
            if let Some(hint) = &status.hint {
                ui.weak(
                    RichText::new(if en && status.program.is_none() {
                        "Install the engine or add it to PATH".to_string()
                    } else {
                        hint.clone()
                    })
                    .small(),
                );
            }
        });
    }
}

fn view_switch(m: &mut Manager, ui: &mut Ui, en: bool) {
    ui.horizontal(|ui| {
        for (view, title) in [
            (
                View::Containers,
                if en {
                    "Containers"
                } else {
                    "Контейнеры"
                },
            ),
            (View::Images, if en { "Images" } else { "Образы" }),
            (View::Create, if en { "Create" } else { "Создать" }),
        ] {
            if ui
                .add(egui::Button::new(title).selected(m.view == view))
                .clicked()
            {
                m.view = view;
                m.output.clear();
                m.inspect = None;
            }
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if !m.busy() && ui.button(if en { "Refresh" } else { "Обновить" }).clicked() {
                m.statuses = containers::available_engines();
                m.refresh();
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

fn containers_list(app: &mut TerminalApp, ui: &mut Ui) -> Result<()> {
    let en = app.extras.prefs.appearance.english;
    let items = app.extras.containers.list.clone();
    let query = app.extras.containers.search.to_lowercase();
    let engine = app.extras.containers.detected();
    let busy = app.extras.containers.busy();

    ui.horizontal(|ui| {
        ui.label(if en { "Search" } else { "Поиск:" });
        ui.text_edit_singleline(&mut app.extras.containers.search);
    });
    if items.is_empty() {
        ui.weak(if en {
            "No containers to display. Check engine availability above."
        } else {
            "Контейнеров нет. Создайте на вкладке «Создать» или загрузите образ."
        });
        return Ok(());
    }
    egui::ScrollArea::vertical()
        .max_height(300.)
        .show(ui, |ui| {
            egui::Grid::new("container-rows")
                .num_columns(2)
                .spacing([10., 4.])
                .show(ui, |ui| {
                    for c in items {
                        if !query.is_empty()
                            && !c.name.to_lowercase().contains(&query)
                            && !c.image.to_lowercase().contains(&query)
                        {
                            continue;
                        }
                        ui.vertical(|ui| {
                            ui.horizontal_wrapped(|ui| {
                                let state_color = match c.state.as_str() {
                                    "running" => Color32::LIGHT_GREEN,
                                    "exited" | "created" => Color32::GRAY,
                                    _ => Color32::YELLOW,
                                };
                                ui.colored_label(
                                    state_color,
                                    if c.state == "running" { "▶" } else { "■" },
                                );
                                ui.label(RichText::new(c.name.clone()).strong());
                                ui.weak(format!("{} · {}", c.image, c.status));
                                if c.owned_by_xterm {
                                    ui.colored_label(Color32::LIGHT_BLUE, "0xTerm");
                                }
                                if !c.ports.is_empty() {
                                    ui.weak(c.ports.clone());
                                }
                            });
                        });
                        ui.vertical(|ui| {
                            ui.add_enabled_ui(!busy, |ui| {
                                ui.horizontal_wrapped(|ui| {
                                    let id = c.id.clone();
                                    if c.state == "running" {
                                        if ui.small_button("Стоп").clicked() {
                                            app.extras.containers.start(
                                                Job::Action(id.clone()),
                                                move || {
                                                    containers::simple(engine, "stop", &id)?;
                                                    Ok("Остановлен".into())
                                                },
                                            );
                                        }
                                        let id = c.id.clone();
                                        if ui.small_button("Логи").clicked() {
                                            app.extras
                                                .containers
                                                .start(Job::Logs(id.clone()), move || {
                                                    containers::logs(&id, 200)
                                                });
                                        }
                                        let id = c.id.clone();
                                        if ui.small_button("Inspect").clicked() {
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
                                        if ui.small_button("Exec…").clicked() {
                                            app.extras.containers.exec_target = Some(id);
                                        }
                                        let id = c.id.clone();
                                        if ui.small_button("Подключиться").clicked() {
                                            match containers::full_id(engine, &id) {
                                                Ok(full) => {
                                                    app.extras.containers.pending_open =
                                                        Some((engine, full));
                                                }
                                                Err(e) => app.extras.notice = format!("{e:#}"),
                                            }
                                        }
                                    } else if ui.small_button("Старт").clicked() {
                                        app.extras.containers.start(
                                            Job::Action(id.clone()),
                                            move || {
                                                containers::simple(engine, "start", &id)?;
                                                Ok("Запущен".into())
                                            },
                                        );
                                    }
                                    let id = c.id.clone();
                                    if ui.small_button("Перезапуск").clicked() {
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
                                        .small_button(
                                            RichText::new("Удалить").color(Color32::LIGHT_RED),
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
                        ui.end_row();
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
                                let tag = image.repository.clone();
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
    let engine = app.extras.containers.detected();
    let busy = app.extras.containers.busy();
    let form = &mut app.extras.containers.form;
    ui.label(
        "Изолированная среда: без сети, без привилегий, лимит 1 ГБ памяти и 256 процессов. \
         Обычный контейнер — с указанными портами, томами и сетью.",
    );
    ui.checkbox(
        &mut form.isolated,
        "Изолированная среда (безопасный профиль)",
    );
    egui::Grid::new("container-create")
        .num_columns(2)
        .spacing([8., 6.])
        .show(ui, |ui| {
            ui.label("Образ");
            ui.text_edit_singleline(&mut form.image);
            ui.label("Имя (необязательно)");
            ui.text_edit_singleline(&mut form.name);
            ui.label("Порты (8080:80 — по одному в строке)");
            ui.add(egui::TextEdit::multiline(&mut form.ports).desired_rows(2));
            ui.label("Переменные (KEY=VALUE)");
            ui.add(egui::TextEdit::multiline(&mut form.env).desired_rows(2));
            ui.label("Томы (/хост:/контейнер)");
            ui.add(egui::TextEdit::multiline(&mut form.volumes).desired_rows(2));
            if !form.isolated {
                ui.label("Сеть (необязательно)");
                ui.text_edit_singleline(&mut form.network);
                ui.label("Команда (необязательно)");
                ui.text_edit_singleline(&mut form.command);
            }
        });
    let spec_ok = !form.image.trim().is_empty();
    let spec = build_spec(&app.extras.containers.form);
    if !busy && spec_ok {
        if let Err(e) = validate_spec(&spec) {
            ui.colored_label(Color32::LIGHT_RED, format!("{e:#}"));
        }
    }
    ui.add_enabled_ui(!busy && spec_ok, |ui| {
        if ui.button("Создать контейнер и открыть панель").clicked() {
            app.extras.containers.start(Job::Create(engine), move || {
                containers::create(engine, &spec)
            });
        }
    });
    let output = app.extras.containers.output.clone();
    if !output.is_empty() {
        ui.colored_label(Color32::LIGHT_RED, output);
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
            .env
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .map(str::to_owned)
            .collect(),
        ports: form.ports.lines().filter_map(parse_port_line).collect(),
        volumes: form
            .volumes
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .map(str::to_owned)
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
