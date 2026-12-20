//! Интегрированный SFTP-менеджер: двухпанельный браузер и очередь передач.
//!
//! Архитектура: UI никогда не блокируется. Сетевые операции выполняет
//! фоновый воркер ([`crate::sftpnet::Client`]) с собственным tokio-рантаймом;
//! обмен — `tokio::sync::mpsc` (команды) и `std::sync::mpsc` (события).
//! Параллелизм передач 1–4 (семафор), отмена — флаг на передачу,
//! конфликты имён решаются в диалоге перед постановкой в очередь.
use super::*;
use crate::sftpnet::{self, ConnectParams, LocalEntry, RemoteEntry};
use anyhow::Result;
use egui::{Color32, RichText, Ui};
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::sync::{mpsc::Receiver, Arc};

pub enum Cmd {
    Connect(ConnectParams),
    Disconnect,
    List(String),
    Mkdir(String),
    Rename(String, String),
    Delete(String, bool),
    DeployKey(String),
    Upload(TransferJob),
    Download(TransferJob),
}

pub struct TransferJob {
    overwrite: bool,
    pub id: u64,
    pub local: PathBuf,
    pub remote: String,
    pub cancel: Arc<std::sync::atomic::AtomicBool>,
}

pub enum Ev {
    Connected {
        summary: String,
        home: String,
    },
    Listing {
        path: String,
        entries: Vec<RemoteEntry>,
    },
    Started {
        id: u64,
        total: u64,
    },
    Progress {
        id: u64,
        transferred: u64,
        total: u64,
    },
    Finished {
        id: u64,
        outcome: std::result::Result<String, String>,
    },
    Notice(String),
    Disconnected,
}

#[derive(Clone, PartialEq)]
pub enum TransferState {
    Queued,
    Active,
    Done,
    Failed(String),
    Cancelled,
}

#[derive(Clone)]
pub struct Transfer {
    pub id: u64,
    pub kind: &'static str,
    pub from: String,
    pub to: String,
    pub total: u64,
    pub transferred: u64,
    pub state: TransferState,
    pub started_ms: u64,
    pub cancel: Arc<std::sync::atomic::AtomicBool>,
    pub upload: bool,
    /// Оценка скорости (байт/с) по последнему интервалу.
    speed: u64,
    last_sample_ms: u64,
    last_sample_bytes: u64,
}

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

/// Ожидающая решения пачка передач (конфликт имён).
struct ConflictBatch {
    upload: bool,
    target_dir: String,
    sources: Vec<String>,
}

/// Ожидающее подтверждения удаление (необратимое действие).
#[derive(Clone)]
pub struct DeleteTarget {
    pub path: String,
    pub is_dir: bool,
    pub remote: bool,
}

pub(super) struct Manager {
    english: bool,
    pub connected: Option<String>,
    cmd: Option<tokio::sync::mpsc::UnboundedSender<Cmd>>,
    events: Option<Receiver<Ev>>,
    worker: Option<std::thread::JoinHandle<()>>,
    remote_path: String,
    remote_entries: Vec<RemoteEntry>,
    remote_selected: Vec<String>,
    local_path: PathBuf,
    local_entries: Vec<LocalEntry>,
    local_selected: Vec<String>,
    show_hidden: bool,
    filter: String,
    parallel: usize,
    queue: Vec<Transfer>,
    next_id: u64,
    conflict: Option<ConflictBatch>,
    message: String,
    hosts: Vec<crate::ssh::Connection>,
    chosen_host: usize,
    /// Диалог переименования: (удалённое?, путь, текущее имя).
    rename: Option<(bool, String, String)>,
    rename_text: String,
    /// Ожидающее подтверждения удаление.
    confirm_delete: Option<DeleteTarget>,

    /// Свойства выбранного файла (монопольно).
    properties: Option<String>,
}

impl Default for Manager {
    fn default() -> Self {
        Self {
            english: false,
            connected: None,
            confirm_delete: None,

            cmd: None,
            events: None,
            worker: None,
            remote_path: String::new(),
            remote_entries: Vec::new(),
            remote_selected: Vec::new(),
            local_path: std::env::current_dir().unwrap_or_else(|_| PathBuf::from("/")),
            local_entries: Vec::new(),
            local_selected: Vec::new(),
            show_hidden: true,
            filter: String::new(),
            parallel: 2,
            queue: Vec::new(),
            next_id: 1,
            conflict: None,
            message: String::new(),
            hosts: Vec::new(),
            chosen_host: 0,
            rename: None,
            rename_text: String::new(),
            properties: None,
        }
    }
}

impl Manager {
    pub(super) fn choose(&mut self, id: u64) -> Result<()> {
        anyhow::ensure!(
            self.connected.is_none()
                || self.hosts.get(self.chosen_host).is_some_and(|h| h.id == id),
            "Disconnect the active SFTP host before switching"
        );
        self.hosts = crate::ssh::load()?;
        self.chosen_host = self
            .hosts
            .iter()
            .position(|h| h.id == id)
            .context("Host unavailable")?;
        Ok(())
    }
    fn send(&self, cmd: Cmd) {
        if let Some(tx) = &self.cmd {
            let _ = tx.send(cmd);
        }
    }

    fn refresh_local(&mut self) {
        self.local_entries = sftpnet::list_local(&self.local_path).unwrap_or_default();
    }

    fn refresh_remote(&mut self) {
        if self.connected.is_some() {
            let path = self.remote_path.clone();
            self.send(Cmd::List(path));
        }
    }

    fn has_conflict(&self, upload: bool, sources: &[String], target_dir: &str) -> bool {
        sources.iter().any(|src| {
            let name = src.rsplit(['/', '\\']).next().unwrap_or(src);
            if upload {
                self.remote_entries.iter().any(|e| e.name == *name)
            } else {
                PathBuf::from(target_dir).join(name).exists()
            }
        })
    }

    /// Постановка передач в очередь. Без overwrite существующие цели
    /// отправляются в диалог конфликта.
    fn enqueue(&mut self, upload: bool, sources: Vec<String>, target_dir: String, overwrite: bool) {
        if !overwrite && self.has_conflict(upload, &sources, &target_dir) {
            self.conflict = Some(ConflictBatch {
                upload,
                target_dir,
                sources,
            });
            return;
        }
        self.queue_sources(upload, sources, target_dir, overwrite);
    }
    fn queue_sources(
        &mut self,
        upload: bool,
        sources: Vec<String>,
        target_dir: String,
        overwrite: bool,
    ) {
        let mut count = 0;
        for src in sources {
            let name = src.rsplit(['/', '\\']).next().unwrap_or(&src).to_string();
            let target = if upload {
                format!("{}/{}", target_dir.trim_end_matches('/'), name)
            } else {
                PathBuf::from(&target_dir).join(&name).display().to_string()
            };
            let exists = if upload {
                self.remote_entries.iter().any(|e| e.name == name)
            } else {
                PathBuf::from(&target).exists()
            };
            if exists && !overwrite {
                continue;
            }
            let id = self.next_id;
            self.next_id += 1;
            let (local, remote) = if upload {
                (PathBuf::from(&src), target.clone())
            } else {
                (PathBuf::from(&target), src.clone())
            };
            let job = TransferJob {
                overwrite,
                id,
                local: local.clone(),
                remote,
                cancel: Arc::new(std::sync::atomic::AtomicBool::new(false)),
            };
            self.queue.push(Transfer {
                id,
                kind: if upload { "→" } else { "←" },
                from: src,
                to: target,
                total: 0,
                transferred: 0,
                state: TransferState::Queued,
                started_ms: now_ms(),
                cancel: job.cancel.clone(),
                upload,
                speed: 0,
                last_sample_ms: now_ms(),
                last_sample_bytes: 0,
            });
            self.send(if upload {
                Cmd::Upload(job)
            } else {
                Cmd::Download(job)
            });
            count += 1;
        }
        if count > 0 {
            crate::logging::system(
                "INFO",
                "sftp",
                "transfer.enqueued",
                &format!("upload={upload} count={count}"),
            );
        } else {
            self.message = "Нечего передавать".into();
        }
    }

    pub(super) fn disconnect_ui(&mut self) {
        for t in &self.queue {
            t.cancel.store(true, Ordering::Relaxed);
        }
        self.send(Cmd::Disconnect);
        self.connected = None;
        self.remote_entries.clear();
        self.remote_selected.clear();
        for t in &mut self.queue {
            if t.state == TransferState::Queued {
                t.state = TransferState::Cancelled;
            }
        }
        crate::logging::system("INFO", "sftp", "disconnect", "user requested");
    }

    fn start_worker(&mut self, params: ConnectParams) {
        let (cmd_tx, cmd_rx) = tokio::sync::mpsc::unbounded_channel::<Cmd>();
        let (ev_tx, ev_rx) = std::sync::mpsc::channel::<Ev>();
        let parallel = self.parallel.clamp(1, 4);
        let handle = std::thread::Builder::new()
            .name("xterm-sftp".into())
            .spawn(move || {
                let rt = tokio::runtime::Builder::new_multi_thread()
                    .worker_threads(2)
                    .enable_all()
                    .build();
                match rt {
                    Ok(rt) => rt.block_on(worker_loop(cmd_rx, ev_tx, parallel)),
                    Err(e) => {
                        let _ =
                            ev_tx.send(Ev::Notice(format!("Не удалось запустить рантайм: {e}")));
                    }
                }
            });
        self.worker = match handle {
            Ok(h) => Some(h),
            Err(e) => {
                self.message = format!("Не удалось запустить поток: {e}");
                None
            }
        };
        self.cmd = Some(cmd_tx);
        self.events = Some(ev_rx);
        self.send(Cmd::Connect(params));
        crate::logging::system("INFO", "sftp", "connect", "worker started");
    }

    /// Опрос событий воркера — каждый кадр.
    fn poll(&mut self) {
        while let Some(Ok(event)) = self.events.as_ref().map(|rx| rx.try_recv()) {
            match event {
                Ev::Connected { summary, home } => {
                    self.refresh_local();
                    self.message.clear();
                    self.connected = Some(summary);
                    self.remote_path = home.clone();
                    self.send(Cmd::List(home));
                }
                Ev::Listing { path, entries } => {
                    self.remote_path = path;
                    self.remote_entries = entries;
                    self.remote_selected.clear();
                }
                Ev::Started { id, total } => {
                    if let Some(t) = self.queue.iter_mut().find(|t| t.id == id) {
                        t.state = TransferState::Active;
                        t.total = total;
                        t.started_ms = now_ms();
                        t.last_sample_ms = now_ms();
                        t.last_sample_bytes = 0;
                    }
                }
                Ev::Progress {
                    id,
                    transferred,
                    total,
                } => {
                    if let Some(t) = self.queue.iter_mut().find(|t| t.id == id) {
                        let now = now_ms();
                        let dt_ms = now.saturating_sub(t.last_sample_ms);
                        if dt_ms >= 500 {
                            let delta = transferred.saturating_sub(t.last_sample_bytes);
                            t.speed = delta * 1000 / dt_ms;
                            t.last_sample_ms = now;
                            t.last_sample_bytes = transferred;
                        }
                        t.transferred = transferred;
                        t.total = total;
                    }
                }
                Ev::Finished { id, outcome } => {
                    if id == 0 {
                        // Операция файловой системы: показать результат и обновить списки.
                        match outcome {
                            Ok(message) => self.message = message,
                            Err(error) => self.message = error,
                        }
                        self.refresh_local();
                        self.refresh_remote();
                    } else if let Some(t) = self.queue.iter_mut().find(|t| t.id == id) {
                        t.state = match outcome {
                            Ok(message) => {
                                self.message = if self.english {
                                    message.replacen("Загружено", "Uploaded", 1).replacen(
                                        "Скачано",
                                        "Downloaded",
                                        1,
                                    )
                                } else {
                                    message
                                };
                                TransferState::Done
                            }
                            Err(error) => {
                                if error.contains("отменена") {
                                    TransferState::Cancelled
                                } else {
                                    TransferState::Failed(error.clone())
                                }
                            }
                        };
                        self.refresh_local();
                        self.refresh_remote();
                    }
                }
                Ev::Notice(text) => self.message = text,
                Ev::Disconnected => {
                    self.connected = None;
                    self.remote_entries.clear();
                }
            }
        }
    }
}

/// Команда деплоя публичного ключа выбранного профиля (<ключ>.pub).
fn deploy_key_cmd(m: &Manager) -> Result<Cmd> {
    let host = m
        .hosts
        .get(m.chosen_host)
        .ok_or_else(|| anyhow::anyhow!("Выберите профиль SSH"))?;
    anyhow::ensure!(
        !host.identity.is_empty(),
        "В профиле не указан путь к ключу"
    );
    let path = sftpnet::expand_home(&host.identity)?;
    let pub_path = format!("{path}.pub");
    let text = std::fs::read_to_string(&pub_path)
        .with_context(|| format!("Не удалось прочитать {pub_path}"))?;
    Ok(Cmd::DeployKey(text))
}

async fn worker_loop(
    mut cmd_rx: tokio::sync::mpsc::UnboundedReceiver<Cmd>,
    ev_tx: std::sync::mpsc::Sender<Ev>,
    parallel: usize,
) {
    use tokio::sync::Semaphore;
    let semaphore = Arc::new(Semaphore::new(parallel));
    let mut client: Option<Arc<sftpnet::Client>> = None;
    while let Some(cmd) = cmd_rx.recv().await {
        match cmd {
            Cmd::Connect(params) => {
                let store = match sftpnet::KnownHosts::load() {
                    Ok(store) => Arc::new(std::sync::Mutex::new(store)),
                    Err(e) => {
                        let _ = ev_tx.send(Ev::Notice(format!("{e:#}")));
                        continue;
                    }
                };
                match sftpnet::Client::connect(&params, store).await {
                    Ok(connected) => {
                        let home = connected.home().await.unwrap_or_else(|_| "/".into());
                        client = Some(Arc::new(connected));
                        let summary = format!("{}@{}:{}", params.user, params.host, params.port);
                        let _ = ev_tx.send(Ev::Connected { summary, home });
                    }
                    Err(e) => {
                        let _ = ev_tx.send(Ev::Notice(format!("{e:#}")));
                        let _ = ev_tx.send(Ev::Disconnected);
                    }
                }
            }
            Cmd::Disconnect => {
                if let Some(client) = client.take() {
                    client.disconnect().await;
                }
                let _ = ev_tx.send(Ev::Disconnected);
            }
            // (см. sftpnet: disconnect принимает &self)
            Cmd::List(path) => {
                let Some(c) = &client else { continue };
                match c.list(&path).await {
                    Ok(entries) => {
                        let _ = ev_tx.send(Ev::Listing { path, entries });
                    }
                    Err(e) => {
                        let _ = ev_tx.send(Ev::Notice(format!("{e:#}")));
                    }
                }
            }
            Cmd::Mkdir(path) => {
                let Some(c) = &client else { continue };
                let outcome = c
                    .mkdir(&path)
                    .await
                    .map(|_| format!("Каталог создан: {path}"))
                    .map_err(|e| format!("{e:#}"));
                let _ = ev_tx.send(Ev::Finished { id: 0, outcome });
            }
            Cmd::Rename(from, to) => {
                let Some(c) = &client else { continue };
                let outcome = c
                    .rename(&from, &to)
                    .await
                    .map(|_| format!("Переименовано: {from} → {to}"))
                    .map_err(|e| format!("{e:#}"));
                let _ = ev_tx.send(Ev::Finished { id: 0, outcome });
            }
            Cmd::Delete(path, is_dir) => {
                let Some(c) = &client else { continue };
                let outcome = c
                    .remove_recursive(&path, is_dir)
                    .await
                    .map(|_| format!("Удалено: {path}"))
                    .map_err(|e| format!("{e:#}"));
                let _ = ev_tx.send(Ev::Finished { id: 0, outcome });
            }
            Cmd::DeployKey(key) => {
                let Some(c) = &client else { continue };
                let outcome = c
                    .deploy_public_key(&key)
                    .await
                    .map_err(|e| format!("{e:#}"));
                let _ = ev_tx.send(Ev::Finished { id: 0, outcome });
            }
            Cmd::Upload(job) => {
                let Some(c) = client.clone() else { continue };
                let semaphore = semaphore.clone();
                let ev_tx = ev_tx.clone();
                tokio::spawn(async move {
                    let permit = semaphore.acquire_owned().await;
                    let _ = ev_tx.send(Ev::Started {
                        id: job.id,
                        total: 0,
                    });
                    let outcome = run_upload(&c, &job, &ev_tx).await;
                    let _ = ev_tx.send(Ev::Finished {
                        id: job.id,
                        outcome,
                    });
                    drop(permit);
                });
            }
            Cmd::Download(job) => {
                let Some(c) = client.clone() else { continue };
                let semaphore = semaphore.clone();
                let ev_tx = ev_tx.clone();
                tokio::spawn(async move {
                    let permit = semaphore.acquire_owned().await;
                    let _ = ev_tx.send(Ev::Started {
                        id: job.id,
                        total: 0,
                    });
                    let outcome = run_download(&c, &job, &ev_tx).await;
                    let _ = ev_tx.send(Ev::Finished {
                        id: job.id,
                        outcome,
                    });
                    drop(permit);
                });
            }
        }
    }
}

fn throttle_progress(
    ev_tx: &std::sync::mpsc::Sender<Ev>,
    id: u64,
) -> impl Fn(u64, u64) + Send + Sync {
    let last_report = Arc::new(std::sync::atomic::AtomicU64::new(0));
    let ev = ev_tx.clone();
    move |done: u64, total: u64| {
        let now = now_ms();
        let last = last_report.load(Ordering::Relaxed);
        if now.saturating_sub(last) > 250 {
            last_report.store(now, Ordering::Relaxed);
            let _ = ev.send(Ev::Progress {
                id,
                transferred: done,
                total,
            });
        }
    }
}

async fn run_upload(
    client: &sftpnet::Client,
    job: &TransferJob,
    ev_tx: &std::sync::mpsc::Sender<Ev>,
) -> std::result::Result<String, String> {
    let sftp = client.sftp_new().await.map_err(|e| format!("{e:#}"))?;
    let is_dir = std::fs::metadata(&job.local)
        .map(|m| m.is_dir())
        .unwrap_or(false);
    let name = job
        .local
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let progress = throttle_progress(ev_tx, job.id);
    let result = if is_dir {
        client
            .upload_dir(
                &sftp,
                &job.local,
                &job.remote,
                &job.cancel,
                &progress,
                job.overwrite,
            )
            .await
    } else {
        client
            .upload(
                &sftp,
                &job.local,
                &job.remote,
                &job.cancel,
                &progress,
                job.overwrite,
            )
            .await
    };
    result
        .map(|_| format!("Загружено: {name}"))
        .map_err(|e| format!("{e:#}"))
}

async fn run_download(
    client: &sftpnet::Client,
    job: &TransferJob,
    ev_tx: &std::sync::mpsc::Sender<Ev>,
) -> std::result::Result<String, String> {
    let sftp = client.sftp_new().await.map_err(|e| format!("{e:#}"))?;
    let is_dir = client
        .metadata(&job.remote)
        .await
        .map(|m| m.is_dir())
        .unwrap_or(false);
    let name = job
        .remote
        .rsplit('/')
        .next()
        .unwrap_or(&job.remote)
        .to_string();
    let progress = throttle_progress(ev_tx, job.id);
    let result = if is_dir {
        client
            .download_dir(
                &sftp,
                &job.remote,
                &job.local,
                &job.cancel,
                &progress,
                job.overwrite,
            )
            .await
    } else {
        client
            .download(
                &sftp,
                &job.remote,
                &job.local,
                &job.cancel,
                &progress,
                job.overwrite,
            )
            .await
    };
    result
        .map(|_| format!("Скачано: {name}"))
        .map_err(|e| format!("{e:#}"))
}

/// Подтверждение необратимого удаления (локального и удалённого).
/// Фокус — на безопасной кнопке «Отмена»: случайный Enter не удаляет файл.
fn delete_confirm_dialog(app: &mut TerminalApp, ui: &mut Ui) {
    let Some(target) = app.extras.sftp_manager.confirm_delete.clone() else {
        return;
    };
    let Some(yes) = confirm(
        ui.ctx(),
        ("sftp", &target.path),
        "Delete file or directory?",
        &target.path,
        "Delete permanently",
    ) else {
        return;
    };
    app.extras.sftp_manager.confirm_delete = None;
    if yes {
        if target.remote {
            app.extras
                .sftp_manager
                .send(Cmd::Delete(target.path.clone(), target.is_dir));
        } else {
            let path = std::path::PathBuf::from(&target.path);
            let result = if target.is_dir {
                std::fs::remove_dir_all(&path)
            } else {
                std::fs::remove_file(&path)
            };
            let m = &mut app.extras.sftp_manager;
            match result {
                Ok(()) => {
                    m.message = format!("Удалено: {}", target.path);
                    m.refresh_local();
                }
                Err(e) => m.message = format!("Не удалось удалить: {e}"),
            }
        }
        crate::logging::system(
            "INFO",
            "sftp",
            "delete.confirmed",
            &format!("remote={} dir={}", target.remote, target.is_dir),
        );
    }
}

pub(super) fn sftp_ui(app: &mut TerminalApp, ui: &mut Ui) -> Result<bool> {
    app.extras.sftp_manager.english = app.extras.prefs.appearance.english;
    app.extras.sftp_manager.poll();
    if app.extras.sftp_manager.worker.is_some() {
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_millis(250));
    }

    // Панель подключения и общие настройки (без заимствования менеджера).
    let mut settings_changed = false;
    {
        let m = &mut app.extras.sftp_manager;
        ui.horizontal_wrapped(|ui| {
            if m.connected.is_some() {
                ui.colored_label(
                    Color32::LIGHT_GREEN,
                    format!("● {}", m.connected.as_deref().unwrap_or("")),
                );
                if ui
                    .small_button(if m.english {
                        "Disconnect"
                    } else {
                        "Отключиться"
                    })
                    .clicked()
                {
                    m.disconnect_ui();
                }
                if ui
                    .small_button(if m.english {
                        "Deploy key"
                    } else {
                        "Deploy ключ"
                    })
                    .on_hover_text("Добавить публичный ключ профиля в authorized_keys на сервере")
                    .clicked()
                {
                    match deploy_key_cmd(m) {
                        Ok(cmd) => m.send(cmd),
                        Err(e) => m.message = format!("{e:#}"),
                    }
                }
            } else {
                ui.label(if m.english {
                    "Connection"
                } else {
                    "Подключение:"
                });
                if m.hosts.is_empty() {
                    m.hosts = crate::ssh::load().unwrap_or_default();
                }
                let options: Vec<String> = m
                    .hosts
                    .iter()
                    .map(|h| format!("{} ({}@{}:{})", h.name, h.user, h.host, h.port))
                    .collect();
                egui::ComboBox::from_id_salt("sftp-host")
                    .selected_text(if m.chosen_host < options.len() {
                        options[m.chosen_host].clone()
                    } else {
                        (if m.english {
                            "Choose a host"
                        } else {
                            "Выберите хост"
                        })
                        .into()
                    })
                    .show_ui(ui, |ui| {
                        for (i, title) in options.iter().enumerate() {
                            ui.selectable_value(&mut m.chosen_host, i, title);
                        }
                    });
                if ui
                    .button(if m.english {
                        "Connect SFTP"
                    } else {
                        "Подключить SFTP"
                    })
                    .clicked()
                {
                    let chosen = m
                        .hosts
                        .get(m.chosen_host)
                        .map(|host| crate::ssh::find(host.id))
                        .transpose();
                    match chosen.and_then(connect_params) {
                        Ok(params) => {
                            m.queue.clear();
                            m.start_worker(params);
                        }
                        Err(e) => m.message = format!("{e:#}"),
                    }
                }
            }
            ui.separator();
            ui.checkbox(
                &mut m.show_hidden,
                if m.english {
                    "Hidden"
                } else {
                    "Скрытые"
                },
            );
            ui.label(if m.english { "Filter" } else { "Фильтр:" });
            ui.text_edit_singleline(&mut m.filter);
            ui.label(if m.english {
                "Parallel"
            } else {
                "Потоков:"
            });
            if ui
                .add(egui::DragValue::new(&mut m.parallel).range(1..=4))
                .changed()
            {
                settings_changed = true;
            }
        });
        if !m.message.is_empty() {
            ui.colored_label(Color32::LIGHT_BLUE, &m.message);
        }
    }
    if settings_changed {
        // Параллелизм применяется к следующему воркеру; сохранять нечего.
    }

    if app.extras.sftp_manager.connected.is_some() {
        let avail = ui.available_size();
        let half = ((avail.x - 24.) / 2.).max(220.);
        if avail.x > 640. {
            ui.columns(2, |cols| {
                local_panel(app, &mut cols[0], half);
                remote_panel(app, &mut cols[1], half)
            })?;
        } else {
            local_panel(app, ui, half);
            ui.separator();
            remote_panel(app, ui, half)?;
        }
        ui.separator();
        drop_zone(app, ui)?;
        queue_panel(app, ui);
        rename_dialog(app, ui);
        conflict_dialog(app, ui);
        delete_confirm_dialog(app, ui);
    }
    Ok(false)
}

fn connect_params(saved: Option<crate::ssh::Connection>) -> Result<ConnectParams> {
    let host = saved.ok_or_else(|| anyhow::anyhow!("Выберите сохранённый SSH-хост"))?;
    anyhow::ensure!(
        host.proxy_jump.is_empty(),
        "Native SFTP cannot route through ProxyJump. No direct connection was attempted."
    );
    Ok(ConnectParams {
        host: host.host.clone(),
        port: host.port,
        user: if host.user.is_empty() {
            std::env::var(if cfg!(windows) { "USERNAME" } else { "USER" })
                .context("Set a username for SFTP")?
        } else {
            host.user.clone()
        },
        auth: sftpnet::Auth::from_saved(
            host.auth,
            &host.password,
            &host.identity,
            &host.passphrase,
        ),
        timeout_secs: host.timeout,
        keepalive_secs: host.keepalive,
    })
}

fn matches_filter(name: &str, filter: &str, hidden: bool) -> bool {
    if !hidden && name.starts_with('.') {
        return false;
    }
    filter.is_empty() || name.to_lowercase().contains(&filter.to_lowercase())
}

fn local_panel(app: &mut TerminalApp, ui: &mut Ui, width: f32) {
    #[allow(clippy::needless_borrow)]
    let m = &mut app.extras.sftp_manager;
    ui.vertical(|ui| {
        ui.horizontal_wrapped(|ui| {
            ui.strong(if m.english {
                "Local"
            } else {
                "Локально"
            });
            if ui
                .add_enabled(
                    !m.local_selected.is_empty(),
                    egui::Button::new(if m.english {
                        "Upload"
                    } else {
                        "Загрузить"
                    }),
                )
                .clicked()
            {
                m.enqueue(
                    true,
                    m.local_selected
                        .iter()
                        .map(|n| m.local_path.join(n).display().to_string())
                        .collect(),
                    m.remote_path.clone(),
                    false,
                );
            }
        });
        ui.horizontal(|ui| {
            if ui
                .small_button("⬆")
                .on_hover_text(if m.english { "Up" } else { "Вверх" })
                .clicked()
            {
                if let Some(parent) = m.local_path.parent() {
                    m.local_path = parent.to_path_buf();
                    m.refresh_local();
                }
            }
            if ui
                .small_button(if m.english {
                    "Refresh"
                } else {
                    "Обновить"
                })
                .clicked()
            {
                m.refresh_local();
            }
            if ui
                .small_button(if m.english {
                    "New folder"
                } else {
                    "Создать каталог"
                })
                .on_hover_text("Новый каталог в текущем")
                .clicked()
            {
                let stamp = now_ms() % 10_000;
                let target = m.local_path.join(format!("новый-каталог-{stamp}"));
                match std::fs::create_dir(&target) {
                    Ok(()) => m.refresh_local(),
                    Err(e) => m.message = format!("{e}"),
                }
            }
            ui.add(egui::Label::new(short_path(&m.local_path.display().to_string())).truncate());
        });
        egui::ScrollArea::vertical()
            .id_salt("sftp-local")
            .max_height(300.)
            .show(ui, |ui| {
                ui.set_min_width(width);
                let entries = m.local_entries.clone();
                let selected = m.local_selected.clone();
                let mut navigate: Option<PathBuf> = None;
                let mut new_selection = selected.clone();
                for e in entries {
                    if !matches_filter(&e.name, &m.filter, m.show_hidden) {
                        continue;
                    }
                    let path = m.local_path.join(&e.name);
                    let is_selected = new_selection.contains(&e.name);
                    ui.horizontal(|ui| {
                        let label = format!(
                            "{} {}{}",
                            if e.is_dir { "📁" } else { "📄" },
                            e.name,
                            if e.is_dir { "/" } else { "" }
                        );
                        let r = ui
                            .selectable_label(is_selected, label)
                            .on_hover_text(path.display().to_string());
                        if e.is_dir && r.double_clicked() {
                            navigate = Some(path.clone());
                        }
                        if r.clicked() {
                            new_selection = vec![e.name.clone()];
                        }
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if !e.is_dir {
                                ui.weak(format_size(e.size));
                            }
                        });
                        let menu_path = path.clone();
                        let menu_name = e.name.clone();
                        let menu_is_dir = e.is_dir;
                        r.context_menu(|ui| {
                            local_entry_menu(m, ui, &menu_name, &menu_path, menu_is_dir)
                        });
                    });
                }
                if let Some(path) = navigate {
                    m.local_path = path;
                    m.refresh_local();
                }
                m.local_selected = new_selection;
            });
    });
}

fn local_entry_menu(m: &mut Manager, ui: &mut Ui, name: &str, path: &Path, is_dir: bool) {
    if ui
        .button(if m.english {
            "Upload"
        } else {
            "Загрузить на сервер"
        })
        .clicked()
    {
        ui.close();
        let sources = vec![path.display().to_string()];
        let target = m.remote_path.clone();
        m.enqueue(true, sources, target, false);
    }
    if ui
        .button(if m.english {
            "Rename…"
        } else {
            "Переименовать…"
        })
        .clicked()
    {
        ui.close();
        m.rename = Some((false, path.display().to_string(), name.to_owned()));
        m.rename_text = name.to_owned();
    }
    if ui
        .button(if m.english {
            "Delete"
        } else {
            "Удалить"
        })
        .clicked()
    {
        ui.close();
        // Необратимое действие — через подтверждение.
        m.confirm_delete = Some(DeleteTarget {
            path: path.display().to_string(),
            is_dir,
            remote: false,
        });
    }
    if ui
        .button(if m.english {
            "Properties"
        } else {
            "Свойства"
        })
        .clicked()
    {
        ui.close();
        let meta = std::fs::metadata(path).ok();
        m.properties = Some(format!(
            "{}\nТип: {}\nРазмер: {}\nПуть: {}",
            name,
            if is_dir { "каталог" } else { "файл" },
            format_size(meta.as_ref().map(|m| m.len()).unwrap_or(0)),
            path.display()
        ));
    }
}

fn remote_panel(app: &mut TerminalApp, ui: &mut Ui, width: f32) -> Result<()> {
    let m = &mut app.extras.sftp_manager;
    let mut open_terminal: Option<(u64, String)> = None;
    ui.vertical(|ui| {
        ui.horizontal_wrapped(|ui| {
            ui.strong(if m.english {
                "Remote (SFTP)"
            } else {
                "Удалённо (SFTP)"
            });
            if ui
                .add_enabled(
                    !m.remote_selected.is_empty(),
                    egui::Button::new(if m.english {
                        "Download"
                    } else {
                        "Скачать"
                    }),
                )
                .clicked()
            {
                m.enqueue(
                    false,
                    m.remote_selected
                        .iter()
                        .map(|n| format!("{}/{}", m.remote_path.trim_end_matches('/'), n))
                        .collect(),
                    m.local_path.display().to_string(),
                    false,
                );
            }
        });
        ui.horizontal(|ui| {
            if ui
                .small_button("⬆")
                .on_hover_text(if m.english { "Up" } else { "Вверх" })
                .clicked()
            {
                let parent = m
                    .remote_path
                    .trim_end_matches('/')
                    .rsplit_once('/')
                    .map(|(p, _)| p.to_string())
                    .unwrap_or_else(|| "/".into());
                let parent = if parent.is_empty() {
                    "/".into()
                } else {
                    parent
                };
                m.remote_path = parent;
                m.refresh_remote();
            }
            if ui
                .small_button(if m.english {
                    "Refresh"
                } else {
                    "Обновить"
                })
                .clicked()
            {
                m.refresh_remote();
            }
            if ui
                .small_button(if m.english {
                    "New folder…"
                } else {
                    "Каталог…"
                })
                .on_hover_text(if m.english {
                    "New folder"
                } else {
                    "Создать каталог"
                })
                .clicked()
            {
                let stamp = now_ms() % 10_000;
                let target = format!(
                    "{}/новый-каталог-{stamp}",
                    m.remote_path.trim_end_matches('/')
                );
                m.send(Cmd::Mkdir(target));
            }
            if ui
                .small_button(if m.english {
                    "Terminal"
                } else {
                    "Терминал"
                })
                .on_hover_text("Открыть SSH-панель в этом каталоге")
                .clicked()
            {
                let host_id = m.hosts.get(m.chosen_host).map(|h| h.id);
                if let Some(id) = host_id {
                    open_terminal = Some((id, m.remote_path.clone()));
                }
            }
            ui.add(egui::Label::new(short_path(&m.remote_path)).truncate());
        });
        egui::ScrollArea::vertical()
            .id_salt("sftp-remote")
            .max_height(300.)
            .show(ui, |ui| {
                ui.set_min_width(width);
                let entries = m.remote_entries.clone();
                let mut navigate: Option<String> = None;
                let mut new_selection = m.remote_selected.clone();
                for e in entries {
                    if !matches_filter(&e.name, &m.filter, m.show_hidden) {
                        continue;
                    }
                    let path = format!("{}/{}", m.remote_path.trim_end_matches('/'), e.name);
                    let is_selected = new_selection.contains(&e.name);
                    ui.horizontal(|ui| {
                        let label = format!(
                            "{} {}{}",
                            if e.is_dir {
                                "📁"
                            } else if e.is_link {
                                "🔗"
                            } else {
                                "📄"
                            },
                            e.name,
                            if e.is_dir { "/" } else { "" }
                        );
                        let r = ui
                            .selectable_label(is_selected, label)
                            .on_hover_text(path.clone());
                        if e.is_dir && r.double_clicked() {
                            navigate = Some(path.clone());
                        }
                        if r.clicked() {
                            new_selection = vec![e.name.clone()];
                        }
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if !e.is_dir {
                                ui.weak(format_size(e.size));
                            }
                            ui.weak(e.permissions_text());
                        });
                        r.context_menu(|ui| {
                            remote_entry_menu(m, ui, &e, &path);
                        });
                    });
                }
                if let Some(path) = navigate {
                    m.remote_path = path.clone();
                    m.send(Cmd::List(path));
                }
                m.remote_selected = new_selection;
            });
    });
    // Открыть SSH-панель после отрисовки (без вложенных заимствований).
    if let Some((id, dir)) = open_terminal {
        open_terminal_here(app, ui.ctx(), id, &dir)?;
    }
    Ok(())
}

/// true — обновить список.
fn remote_entry_menu(m: &mut Manager, ui: &mut Ui, e: &RemoteEntry, path: &str) -> bool {
    let refresh = false;
    ui.vertical(|ui| {
        if ui
            .button(if m.english {
                "Copy path"
            } else {
                "Копировать путь"
            })
            .clicked()
        {
            ui.close();
            ui.ctx().copy_text(path.to_owned());
        }
        if ui
            .button(if m.english {
                "Download"
            } else {
                "Скачать"
            })
            .clicked()
        {
            ui.close();
            let sources = vec![path.to_owned()];
            let target = m.local_path.display().to_string();
            m.enqueue(false, sources, target, false);
        }
        if ui
            .button(if m.english {
                "Rename…"
            } else {
                "Переименовать…"
            })
            .clicked()
        {
            ui.close();
            m.rename = Some((true, path.to_owned(), e.name.clone()));
            m.rename_text = e.name.clone();
        }
        if ui
            .button(if m.english {
                "Delete"
            } else {
                "Удалить"
            })
            .clicked()
        {
            ui.close();
            // Необратимое действие — через подтверждение.
            m.confirm_delete = Some(DeleteTarget {
                path: path.to_owned(),
                is_dir: e.is_dir,
                remote: true,
            });
        }
        if ui
            .button(if m.english {
                "Properties"
            } else {
                "Свойства"
            })
            .clicked()
        {
            ui.close();
            m.properties = Some(format!(
                "{}\nТип: {}\nРазмер: {}\nПрава: {}\nИзменён (unix): {}",
                e.name,
                if e.is_dir {
                    "каталог"
                } else {
                    "файл"
                },
                format_size(e.size),
                e.permissions_text(),
                e.modified
            ));
        }
    });
    refresh
}

fn drop_zone(app: &mut TerminalApp, ui: &mut Ui) -> Result<()> {
    // Приём файлов из ОС: перетащенные на окно файлы загружаются
    // в текущий удалённый каталог.
    let dropped = ui.input(|i| {
        i.raw
            .dropped_files
            .iter()
            .map(|f| f.path().to_path_buf())
            .collect::<Vec<PathBuf>>()
    });
    if !dropped.is_empty() && app.extras.sftp_manager.connected.is_some() {
        let sources = dropped.iter().map(|p| p.display().to_string()).collect();
        let target = app.extras.sftp_manager.remote_path.clone();
        app.extras
            .sftp_manager
            .enqueue(true, sources, target, false);
    }
    Ok(())
}

fn queue_panel(app: &mut TerminalApp, ui: &mut Ui) {
    let m = &mut app.extras.sftp_manager;
    ui.horizontal(|ui| {
        ui.strong(format!(
            "{} ({})",
            if m.english {
                "Transfers"
            } else {
                "Очередь передач"
            },
            m.queue.len()
        ));
        if ui
            .small_button(if m.english {
                "Clear finished"
            } else {
                "Очистить завершённые"
            })
            .clicked()
        {
            m.queue
                .retain(|t| !matches!(t.state, TransferState::Done | TransferState::Cancelled));
        }
        if ui
            .small_button(if m.english {
                "Retry failed"
            } else {
                "Повторить неудачные"
            })
            .clicked()
        {
            let failed: Vec<Transfer> = m
                .queue
                .iter()
                .filter(|t| matches!(t.state, TransferState::Failed(_)))
                .cloned()
                .collect();
            for t in failed {
                let sources = vec![t.from.clone()];
                let target = if t.upload {
                    target_dir_of(&t.to)
                } else {
                    PathBuf::from(target_dir_of(&t.to)).display().to_string()
                };
                m.enqueue(t.upload, sources, target, false);
            }
        }
    });
    egui::ScrollArea::vertical()
        .id_salt("sftp-queue")
        .max_height(150.)
        .show(ui, |ui| {
            for t in m.queue.iter_mut().rev().take(20) {
                ui.horizontal(|ui| {
                    let color = match t.state {
                        TransferState::Active => Color32::YELLOW,
                        TransferState::Done => Color32::LIGHT_GREEN,
                        TransferState::Failed(_) => Color32::LIGHT_RED,
                        TransferState::Cancelled => Color32::GRAY,
                        TransferState::Queued => Color32::LIGHT_BLUE,
                    };
                    ui.colored_label(color, t.kind);
                    ui.label(RichText::new(short_path(&t.from)).small());
                    ui.weak("→");
                    ui.label(RichText::new(short_path(&t.to)).small());
                    if t.state == TransferState::Active && t.total > 0 {
                        let fraction = (t.transferred as f32 / t.total.max(1) as f32).clamp(0., 1.);
                        ui.add(
                            egui::ProgressBar::new(fraction)
                                .desired_width(140.)
                                .show_percentage(),
                        );
                        ui.weak(format!(
                            "{}/{} · {}/с",
                            format_size(t.transferred),
                            format_size(t.total),
                            format_size(t.speed)
                        ));
                        if let Some(remaining) =
                            t.total.saturating_sub(t.transferred).checked_div(t.speed)
                        {
                            ui.weak(format!("осталось ~{remaining}с"));
                        }
                    } else {
                        let text = match &t.state {
                            TransferState::Queued => {
                                if m.english {
                                    "queued"
                                } else {
                                    "в очереди"
                                }
                            }
                            TransferState::Done => {
                                if m.english {
                                    "complete"
                                } else {
                                    "готово"
                                }
                            }
                            TransferState::Cancelled => {
                                if m.english {
                                    "cancelled"
                                } else {
                                    "отменено"
                                }
                            }
                            TransferState::Failed(e) => &e.chars().take(60).collect::<String>(),
                            TransferState::Active => {
                                if m.english {
                                    "transferring…"
                                } else {
                                    "передача…"
                                }
                            }
                        };
                        ui.weak(text);
                    }
                    if matches!(t.state, TransferState::Active | TransferState::Queued)
                        && ui
                            .small_button(if m.english {
                                "Cancel"
                            } else {
                                "Отменить"
                            })
                            .clicked()
                    {
                        t.cancel.store(true, Ordering::Relaxed);
                    }
                });
            }
        });
}

fn rename_dialog(app: &mut TerminalApp, ui: &mut Ui) {
    let m = &mut app.extras.sftp_manager;
    let Some((remote, path, _old)) = m.rename.clone() else {
        return;
    };
    ui.separator();
    ui.strong(if remote {
        "Переименовать на сервере"
    } else {
        "Переименовать локально"
    });
    ui.label(short_path(&path));
    ui.text_edit_singleline(&mut m.rename_text);
    ui.horizontal(|ui| {
        if ui
            .button(if m.english {
                "Rename"
            } else {
                "Переименовать"
            })
            .clicked()
        {
            let new_name = m.rename_text.trim().to_owned();
            if sftpnet::safe_component(&new_name) {
                if remote {
                    let parent = path
                        .rsplit_once('/')
                        .map(|(p, _)| p.to_string())
                        .unwrap_or_else(|| "/".into());
                    m.send(Cmd::Rename(path.clone(), format!("{parent}/{new_name}")));
                    m.rename = None;
                    m.refresh_remote();
                } else {
                    let target = PathBuf::from(&path)
                        .parent()
                        .unwrap_or(Path::new("."))
                        .join(&new_name);
                    if target.exists() {
                        m.message = "Destination already exists".into();
                        return;
                    }
                    match std::fs::rename(&path, &target) {
                        Ok(()) => {
                            m.rename = None;
                            m.refresh_local();
                        }
                        Err(e) => m.message = format!("Не удалось переименовать: {e}"),
                    }
                }
            } else {
                m.message = "Недопустимое имя".into();
            }
        }
        if ui
            .button(if m.english { "Cancel" } else { "Отмена" })
            .clicked()
        {
            m.rename = None;
        }
    });
}

fn conflict_dialog(app: &mut TerminalApp, ui: &mut Ui) {
    let Some(batch) = app.extras.sftp_manager.conflict.take() else {
        return;
    };
    let en = app.extras.prefs.appearance.english;
    let mut choice = None;
    let r = egui::Modal::new(egui::Id::unique("sftp-conflict")).show(ui.ctx(), |ui| {
        ui.heading(if en {
            "Destination already exists"
        } else {
            "Целевые файлы уже существуют"
        });
        ui.label(
            batch
                .sources
                .iter()
                .take(5)
                .cloned()
                .collect::<Vec<_>>()
                .join(", "),
        );
        ui.horizontal_wrapped(|ui| {
            if ui.button(if en { "Cancel" } else { "Отмена" }).clicked() {
                ui.close();
            }
            if ui
                .button(if en {
                    "Skip existing"
                } else {
                    "Пропустить существующие"
                })
                .clicked()
            {
                choice = Some(false);
            }
            if ui
                .button(if en {
                    "Replace all"
                } else {
                    "Перезаписать всё"
                })
                .clicked()
            {
                choice = Some(true);
            }
        });
    });
    if r.should_close() {
        return;
    }
    if let Some(overwrite) = choice {
        app.extras.sftp_manager.queue_sources(
            batch.upload,
            batch.sources,
            batch.target_dir,
            overwrite,
        );
    } else {
        app.extras.sftp_manager.conflict = Some(batch);
    }
}

/// Открыть SSH-терминал в выбранном удалённом каталоге.
fn open_terminal_here(
    app: &mut TerminalApp,
    ctx: &egui::Context,
    host_id: u64,
    dir: &str,
) -> Result<()> {
    let mut connection = crate::ssh::find(host_id)?;
    connection.startup_dir = dir.to_string();
    connection.validate()?;
    let profile = crate::profile::Profile::Ssh {
        id: host_id,
        mode: crate::ssh::Mode::Shell,
    };
    let pane = crate::pane::Pane::open(
        ctx,
        app.serial + 1,
        profile,
        app.extras.sftp_manager.local_path.clone(),
        &app.prompt,
    )?;
    app.serial += 1;
    app.current = app.tabs.len();
    app.tabs.push(Tab::new(pane));
    app.reveal = true;
    Ok(())
}

fn target_dir_of(target: &str) -> String {
    match target.rfind('/') {
        Some(idx) if idx > 0 => target[..idx].to_string(),
        _ => target.to_string(),
    }
}

fn short_path(path: &str) -> String {
    let chars: Vec<char> = path.chars().collect();
    if chars.len() > 48 {
        format!("…{}", chars[chars.len() - 44..].iter().collect::<String>())
    } else {
        path.to_owned()
    }
}

fn format_size(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["Б", "КиБ", "МиБ", "ГиБ", "ТиБ"];
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1024. && unit < UNITS.len() - 1 {
        value /= 1024.;
        unit += 1;
    }
    if unit == 0 {
        format!("{bytes} {}", UNITS[0])
    } else {
        format!("{value:.1} {}", UNITS[unit])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn size_formatting() {
        assert_eq!(format_size(512), "512 Б");
        assert_eq!(format_size(2048), "2.0 КиБ");
        assert_eq!(format_size(5 * 1024 * 1024), "5.0 МиБ");
    }

    #[test]
    fn target_dir_extraction() {
        assert_eq!(target_dir_of("/srv/app/bin"), "/srv/app");
        assert_eq!(target_dir_of("relative"), "relative");
    }

    #[test]
    fn path_shortening() {
        assert_eq!(short_path("/a/b"), "/a/b");
        assert!(short_path(&"x".repeat(100)).starts_with('…'));
    }

    #[test]
    fn filter_and_hidden() {
        assert!(matches_filter("test.txt", "", true));
        assert!(!matches_filter(".hidden", "", false));
        assert!(matches_filter(".hidden", "hid", true));
        assert!(!matches_filter("log.txt", "conf", true));
    }
}
