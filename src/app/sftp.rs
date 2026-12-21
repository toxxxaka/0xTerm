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
use egui::{vec2, RichText, Ui};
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
    pub pause: Arc<std::sync::atomic::AtomicBool>,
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
    pub pause: Arc<std::sync::atomic::AtomicBool>,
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

#[derive(Clone, Copy, PartialEq, Eq, Default)]
enum AuthChoice {
    #[default]
    Host,
    Keychain,
    KeyFile,
    Password,
    Agent,
}

#[derive(Clone, Default)]
struct AuthOverride {
    choice: AuthChoice,
    key_id: Option<u64>,
    key_path: String,
    password: String,
    passphrase: String,
    save_to_host: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub enum SortKey {
    #[default]
    Name,
    Size,
    Modified,
}

const STATE_FILE: &str = "sftp.json";

/// Small persisted navigation state: last local folder, selected host and
/// per-host remote folders. Never stores credentials (those live in the
/// vault/Keychain only).
#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
struct SavedState {
    local_path: String,
    host_id: u64,
    remote_paths: std::collections::BTreeMap<String, String>,
    show_hidden: Option<bool>,
    split_ratio: Option<f32>,
}

pub(super) struct Manager {
    english: bool,
    started: bool,
    connecting: bool,
    pub connected: Option<String>,
    cmd: Option<tokio::sync::mpsc::UnboundedSender<Cmd>>,
    events: Option<Receiver<Ev>>,
    worker: Option<std::thread::JoinHandle<()>>,
    remote_path: String,
    remote_entries: Vec<RemoteEntry>,
    remote_selected: Vec<String>,
    remote_hist: Vec<String>,
    remote_hist_pos: usize,
    local_path: PathBuf,
    local_entries: Vec<LocalEntry>,
    local_hist: Vec<PathBuf>,
    local_hist_pos: usize,
    sort_key: SortKey,
    sort_asc: bool,
    local_scan: Option<Receiver<Result<Vec<LocalEntry>>>>,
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
    auth_override: AuthOverride,
    remote_home: String,
    remote_paths: std::collections::BTreeMap<String, String>,
    saved_host_id: u64,
    split_ratio: f32,
    local_edit: Option<String>,
    remote_edit: Option<String>,
    local_edit_focus: bool,
    remote_edit_focus: bool,
    local_anchor: Option<String>,
    remote_anchor: Option<String>,
    local_focus: Option<String>,
    remote_focus: Option<String>,
    local_focus_pending: bool,
    remote_focus_pending: bool,
}

impl Default for Manager {
    fn default() -> Self {
        let saved = crate::session::read::<SavedState>(STATE_FILE)
            .ok()
            .flatten()
            .unwrap_or_default();
        let local_path = if std::path::Path::new(&saved.local_path).is_dir() {
            PathBuf::from(&saved.local_path)
        } else {
            default_local_dir()
        };
        Self {
            english: false,
            started: false,
            connecting: false,
            connected: None,
            confirm_delete: None,

            cmd: None,
            events: None,
            worker: None,
            remote_path: String::new(),
            remote_entries: Vec::new(),
            remote_selected: Vec::new(),
            remote_hist: Vec::new(),
            remote_hist_pos: 0,
            local_path,
            local_entries: Vec::new(),
            local_hist: Vec::new(),
            local_hist_pos: 0,
            sort_key: SortKey::Name,
            sort_asc: true,
            local_scan: None,
            local_selected: Vec::new(),
            show_hidden: saved.show_hidden.unwrap_or(true),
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
            auth_override: AuthOverride::default(),
            remote_home: String::new(),
            remote_paths: saved.remote_paths,
            saved_host_id: saved.host_id,
            split_ratio: saved.split_ratio.unwrap_or(0.5).clamp(0.25, 0.75),
            local_edit: None,
            remote_edit: None,
            local_edit_focus: false,
            remote_edit_focus: false,
            local_anchor: None,
            remote_anchor: None,
            local_focus: None,
            remote_focus: None,
            local_focus_pending: false,
            remote_focus_pending: false,
        }
    }
}

/// User home directory (not the installation folder).
fn user_home() -> Option<PathBuf> {
    #[cfg(windows)]
    let home = std::env::var_os("USERPROFILE")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| {
            let drive = std::env::var_os("HOMEDRIVE")?;
            let path = std::env::var_os("HOMEPATH")?;
            Some(PathBuf::from(drive).join(path))
        });
    #[cfg(not(windows))]
    let home = std::env::var_os("HOME").map(PathBuf::from);
    home.filter(|p| p.is_dir())
}

/// Local start directory: Documents when present, otherwise home. Never
/// defaults to the current process directory, so installation/build files
/// are not exposed by accident.
fn default_local_dir() -> PathBuf {
    if let Some(home) = user_home() {
        let documents = home.join("Documents");
        if documents.is_dir() {
            return documents;
        }
        return home;
    }
    PathBuf::from(std::path::MAIN_SEPARATOR.to_string())
}

/// Resolve an edited path bar entry (supports `~` and `~/…`).
fn resolve_local_path(text: &str) -> Result<PathBuf> {
    let trimmed = text.trim();
    anyhow::ensure!(!trimmed.is_empty(), "Enter a folder path");
    if trimmed == "~" {
        return user_home().context("Home directory is unavailable");
    }
    if let Some(rest) = trimmed
        .strip_prefix("~/")
        .or_else(|| trimmed.strip_prefix("~\\"))
    {
        let home = user_home().context("Home directory is unavailable")?;
        return Ok(home.join(rest));
    }
    Ok(PathBuf::from(trimmed))
}

impl Manager {
    fn persist(&mut self) {
        if let Some(h) = self.hosts.get(self.chosen_host) {
            self.saved_host_id = h.id;
            if !self.remote_path.is_empty() {
                self.remote_paths
                    .insert(h.id.to_string(), self.remote_path.clone());
            }
        }
        let state = SavedState {
            local_path: self.local_path.display().to_string(),
            host_id: self.saved_host_id,
            remote_paths: self.remote_paths.clone(),
            show_hidden: Some(self.show_hidden),
            split_ratio: Some(self.split_ratio),
        };
        let _ = crate::session::write(STATE_FILE, &state);
    }

    pub(super) fn reload_hosts(&mut self) -> Result<()> {
        if self.connecting {
            return Ok(());
        }
        let id = self
            .hosts
            .get(self.chosen_host)
            .map(|h| h.id)
            .unwrap_or(self.saved_host_id);
        self.hosts = crate::ssh::load()?;
        self.chosen_host = self
            .hosts
            .iter()
            .position(|h| h.id == id)
            .unwrap_or_default();
        self.message.clear();
        self.started = false;
        Ok(())
    }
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
        self.saved_host_id = id;
        self.local_edit = None;
        self.remote_edit = None;
        self.persist();
        Ok(())
    }
    fn send(&self, cmd: Cmd) {
        if let Some(tx) = &self.cmd {
            let _ = tx.send(cmd);
        }
    }

    fn refresh_local(&mut self) {
        if self.local_hist.is_empty() {
            self.local_hist.push(self.local_path.clone());
            self.local_hist_pos = 0;
        }
        let dir = self.local_path.clone();
        let (tx, rx) = std::sync::mpsc::channel();
        self.local_scan = Some(rx);
        self.local_entries.clear();
        std::thread::spawn(move || {
            let _ = tx.send(sftpnet::list_local(&dir));
        });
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
            let cancel = Arc::new(std::sync::atomic::AtomicBool::new(false));
            let pause = Arc::new(std::sync::atomic::AtomicBool::new(false));
            let job = TransferJob {
                overwrite,
                id,
                local: local.clone(),
                remote,
                cancel: cancel.clone(),
                pause: pause.clone(),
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
                cancel,
                pause,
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
        self.cmd = None;
        self.events = None;
        self.worker = None;
        self.connecting = false;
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
        if self.worker.is_none() {
            return;
        }
        self.connecting = true;
        self.message.clear();
        self.cmd = Some(cmd_tx);
        self.events = Some(ev_rx);
        self.send(Cmd::Connect(params));
        crate::logging::system("INFO", "sftp", "connect", "worker started");
    }

    /// Опрос событий воркера — каждый кадр.
    fn toggle_sort(&mut self, key: SortKey) {
        if self.sort_key == key {
            self.sort_asc = !self.sort_asc;
        } else {
            self.sort_key = key;
            self.sort_asc = key == SortKey::Name;
        }
        self.sort();
    }

    fn sort(&mut self) {
        let key = self.sort_key;
        let asc = self.sort_asc;
        let cmp_entries = |a_dir: bool,
                           a_key: (u64, u64, String),
                           b_dir: bool,
                           b_key: (u64, u64, String)|
         -> std::cmp::Ordering {
            use std::cmp::Ordering;
            // Directories always first.
            if a_dir != b_dir {
                return if a_dir {
                    Ordering::Less
                } else {
                    Ordering::Greater
                };
            }
            let ord = match key {
                SortKey::Name => a_key.2.to_lowercase().cmp(&b_key.2.to_lowercase()),
                SortKey::Size => a_key.1.cmp(&b_key.1),
                SortKey::Modified => a_key.0.cmp(&b_key.0),
            };
            if asc {
                ord
            } else {
                ord.reverse()
            }
        };
        self.local_entries.sort_by(|a, b| {
            cmp_entries(
                a.is_dir,
                (a.modified, a.size, a.name.clone()),
                b.is_dir,
                (b.modified, b.size, b.name.clone()),
            )
        });
        self.remote_entries.sort_by(|a, b| {
            cmp_entries(
                a.is_dir,
                (a.modified, a.size, a.name.clone()),
                b.is_dir,
                (b.modified, b.size, b.name.clone()),
            )
        });
    }

    fn local_go(&mut self, path: PathBuf, record: bool) {
        if record {
            if !self.local_hist.is_empty() && self.local_hist_pos + 1 < self.local_hist.len() {
                self.local_hist.truncate(self.local_hist_pos + 1);
            }
            if self.local_hist.last() != Some(&path) {
                self.local_hist.push(path.clone());
                self.local_hist_pos = self.local_hist.len() - 1;
            }
        }
        self.local_selected.clear();
        self.local_anchor = None;
        self.local_edit = None;
        self.local_path = path;
        self.refresh_local();
        self.persist();
    }

    fn local_step(&mut self, delta: isize) {
        let next = self.local_hist_pos as isize + delta;
        if next >= 0 && (next as usize) < self.local_hist.len() {
            let path = self.local_hist[next as usize].clone();
            self.local_hist_pos = next as usize;
            self.local_go(path, false);
            self.local_hist_pos = next as usize;
        }
    }

    fn remote_go(&mut self, path: String, record: bool) {
        if !path.starts_with('/') {
            self.message = "Remote path must start with /".into();
            return;
        }
        let path = if path.len() > 1 {
            path.trim_end_matches('/').to_owned()
        } else {
            path
        };
        if record {
            if !self.remote_hist.is_empty() && self.remote_hist_pos + 1 < self.remote_hist.len() {
                self.remote_hist.truncate(self.remote_hist_pos + 1);
            }
            if self.remote_hist.last() != Some(&path) {
                self.remote_hist.push(path.clone());
                self.remote_hist_pos = self.remote_hist.len() - 1;
            }
        }
        self.remote_edit = None;
        self.send(Cmd::List(path));
    }

    fn remote_step(&mut self, delta: isize) {
        let next = self.remote_hist_pos as isize + delta;
        if next >= 0 && (next as usize) < self.remote_hist.len() {
            self.remote_hist_pos = next as usize;
            let path = self.remote_hist[self.remote_hist_pos].clone();
            self.send(Cmd::List(path));
        }
    }
    fn poll(&mut self) {
        if let Some(rx) = &self.local_scan {
            match rx.try_recv() {
                Ok(Ok(entries)) => {
                    self.local_entries = entries;
                    self.local_selected
                        .retain(|name| self.local_entries.iter().any(|e| &e.name == name));
                    self.local_scan = None;
                    self.sort();
                }
                Ok(Err(err)) => {
                    self.message = err.to_string();
                    self.local_scan = None;
                }
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    self.local_scan = None;
                    self.message = "Directory scan interrupted".into();
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => {}
            }
        }
        while let Some(Ok(event)) = self.events.as_ref().map(|rx| rx.try_recv()) {
            match event {
                Ev::Connected { summary, home } => {
                    self.connecting = false;
                    self.refresh_local();
                    self.message.clear();
                    crate::logging::system(
                        "INFO",
                        "sftp",
                        "connected",
                        &format!(
                            "endpoint={summary} auth={:?}",
                            std::mem::discriminant(&self.auth_override.choice)
                        ),
                    );
                    self.connected = Some(summary);
                    self.remote_home = home.clone();
                    self.remote_hist.clear();
                    self.remote_hist_pos = 0;
                    let saved = self
                        .hosts
                        .get(self.chosen_host)
                        .and_then(|h| self.remote_paths.get(&h.id.to_string()).cloned())
                        .filter(|p| p.starts_with('/'));
                    self.remote_go(saved.unwrap_or(home), true);
                }
                Ev::Listing { path, entries } => {
                    self.remote_path = path.clone();
                    self.remote_entries = entries;
                    self.sort();
                    self.remote_selected.clear();
                    self.remote_anchor = None;
                    self.message.clear();
                    if let Some(h) = self.hosts.get(self.chosen_host) {
                        self.remote_paths.insert(h.id.to_string(), path);
                    }
                    self.persist();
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
                    self.connecting = false;
                    self.worker = None;
                    self.cmd = None;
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
                        let _ = ev_tx.send(Ev::Disconnected);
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
                &job.pause,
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
                &job.pause,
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
                &job.pause,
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
                &job.pause,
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
    let m = &mut app.extras.sftp_manager;
    if !m.started {
        m.started = true;
        m.refresh_local();
    }
    if m.local_scan.is_some() || m.worker.is_some() {
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_millis(250));
    }

    let en = m.english;
    let tr = |en_text: &'static str, ru: &'static str| if en { en_text } else { ru };
    let mut edit_host = None;
    let mut open_hosts = false;
    // Connection toolbar: saved host, live status, effective auth method,
    // refresh and disconnect. The auth label never contains secret material.
    let auth_summary = sftp_auth_summary(m);
    let host_name = m
        .hosts
        .get(m.chosen_host)
        .map(|h| h.name.clone())
        .unwrap_or_default();
    if m.connected.is_some() {
        ui.horizontal_wrapped(|ui| {
            reference::status(
                ui,
                m.connected.as_deref().unwrap_or_default(),
                design::Ink::of(ui).live,
            );
            if !host_name.is_empty() {
                ui.label(
                    RichText::new(&host_name)
                        .font(design::display(design::SECTION))
                        .color(design::Ink::of(ui).text),
                );
            }
            ui.label(
                RichText::new(auth_summary)
                    .size(design::SMALL)
                    .color(design::Ink::of(ui).muted),
            );
            if ui.button(tr("Refresh", "Обновить")).clicked() {
                m.refresh_remote();
            }
            if ui.button(tr("Disconnect", "Отключиться")).clicked() {
                m.disconnect_ui();
            }
            if ui.button(tr("Deploy key", "Установить ключ")).clicked() {
                match deploy_key_cmd(m) {
                    Ok(cmd) => m.send(cmd),
                    Err(e) => m.message = format!("{e:#}"),
                }
            }
        });
        ui.label(
            RichText::new(tr(
                "File transfer · session active. Both panes support multi-select, drag and drop, and transfer queue.",
                "Передача файлов · сессия активна. Обе панели поддерживают множественный выбор, перетаскивание и очередь передач.",
            ))
            .size(design::SMALL)
            .color(design::Ink::of(ui).muted),
        );
    } else {
        ui.label(
            RichText::new(tr("File transfer", "Передача файлов"))
                .size(design::META)
                .color(design::Ink::of(ui).muted),
        );
        ui.weak(tr(
            "Choose a destination to start a secure session.",
            "Выберите сервер для защищённого подключения.",
        ));
    }
    ui.add_space(10.);
    ui.horizontal_wrapped(|ui| {
        ui.add(
            egui::TextEdit::singleline(&mut m.filter)
                .desired_width(200.)
                .hint_text(tr("Filter files", "Фильтр файлов")),
        );
        ui.checkbox(&mut m.show_hidden, tr("Hidden", "Скрытые"));
        ui.weak(tr("Parallel", "Потоков"));
        ui.add(egui::DragValue::new(&mut m.parallel).range(1..=4));
        ui.weak(tr("Sort", "Сортировка"));
        for (key, label) in [
            (SortKey::Name, tr("Name", "Имя")),
            (SortKey::Size, tr("Size", "Размер")),
            (SortKey::Modified, tr("Modified", "Изменён")),
        ] {
            let arrow = if m.sort_key == key {
                if m.sort_asc {
                    " ↑"
                } else {
                    " ↓"
                }
            } else {
                ""
            };
            if ui
                .selectable_label(m.sort_key == key, format!("{label}{arrow}"))
                .clicked()
            {
                m.toggle_sort(key);
            }
        }
    });
    ui.add_space(10.);
    let mut result = Ok(());
    let width = ui.available_width();
    let gap = 12.0;
    let split_ratio = app.extras.sftp_manager.split_ratio.clamp(0.25, 0.75);
    if width >= 720. {
        let left = ((width - gap) * split_ratio).round();
        let right = (width - left - gap).max(240.);
        let mut drag_to: Option<f32> = None;
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 0.;
            ui.vertical(|ui| {
                ui.set_width(left);
                ui.spacing_mut().item_spacing.x = 10.;
                local_panel(app, ui, left);
            });
            let (hrect, hresp) = ui.allocate_exact_size(vec2(gap, 380.), Sense::drag());
            let ink = design::Ink::of(ui);
            let active = hresp.dragged() || hresp.hovered();
            let cx = hrect.center().x;
            ui.painter().line_segment(
                [
                    egui::pos2(cx, hrect.top() + 8.),
                    egui::pos2(cx, hrect.bottom() - 8.),
                ],
                egui::Stroke::new(
                    if active { 2. } else { 1. },
                    if active { ink.primary } else { ink.border },
                ),
            );
            ui.painter().circle_filled(
                hrect.center(),
                2.5,
                if active {
                    ink.primary
                } else {
                    ink.border_strong
                },
            );
            if hresp.dragged() {
                drag_to =
                    Some((split_ratio + hresp.drag_delta().x / (width - gap)).clamp(0.25, 0.75));
            }
            ui.vertical(|ui| {
                ui.set_width(right);
                ui.spacing_mut().item_spacing.x = 10.;
                if app.extras.sftp_manager.connected.is_some() {
                    result = remote_panel(app, ui, right);
                } else {
                    sftp_connect_form(app, ui, &mut open_hosts, &mut edit_host);
                }
            });
        });
        if let Some(next) = drag_to {
            app.extras.sftp_manager.split_ratio = next;
            app.extras.sftp_manager.persist();
        }
    } else {
        local_panel(app, ui, width);
        ui.add_space(6.);
        if app.extras.sftp_manager.connected.is_some() {
            result = remote_panel(app, ui, width);
        } else {
            sftp_connect_form(app, ui, &mut open_hosts, &mut edit_host);
        }
    }
    result?;
    if open_hosts || edit_host.is_some() {
        app.execute(Ssh, ui.ctx())?;
        if let Some(id) = edit_host {
            app.extras.ssh.edit_saved(id);
        }
        return Ok(true);
    }
    if app.extras.sftp_manager.connected.is_some() {
        ui.separator();
        drop_zone(app, ui)?;
        queue_panel(app, ui);
        let msg = &app.extras.sftp_manager.message;
        if !msg.is_empty() {
            ui.colored_label(design::Ink::of(ui).accent, msg);
        }
    }
    rename_dialog(app, ui);
    conflict_dialog(app, ui);
    delete_confirm_dialog(app, ui);
    properties_dialog(app, ui);
    Ok(false)
}

fn sftp_connect_form(
    app: &mut TerminalApp,
    ui: &mut Ui,
    open_hosts: &mut bool,
    edit_host: &mut Option<u64>,
) {
    let en = app.extras.prefs.appearance.english;
    let tr = |en_text: &'static str, ru: &'static str| if en { en_text } else { ru };
    let m = &mut app.extras.sftp_manager;
    let ink = design::Ink::of(ui);
    reference::panel(ui, true).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.label(
            RichText::new(tr("REMOTE", "СЕРВЕР"))
                .size(design::SMALL)
                .color(ink.subtle)
                .strong(),
        );
        reference::section(ui, tr("Connect to a host", "Подключение к узлу"));
        ui.weak(tr(
            "Browse the server side by side with this computer.",
            "Открывайте файлы сервера рядом с локальными.",
        ));
        ui.add_space(8.);
        if m.hosts.is_empty() {
            ui.label(
                RichText::new(tr("No saved hosts yet", "Пока нет сохранённых узлов"))
                    .strong(),
            );
            ui.weak(tr(
                "Save an SSH host to reuse its address and credentials here.",
                "Добавьте SSH-узел, чтобы использовать его адрес и данные входа.",
            ));
            ui.add_space(8.);
            *open_hosts = ui
                .add(reference::primary_ui(ui, tr("Open Hosts", "Открыть узлы")))
                .clicked();
        } else {
            m.chosen_host = m.chosen_host.min(m.hosts.len() - 1);
            let old = m.chosen_host;
            reference::caption(ui, tr("Host", "Узел"));
            ui.add_enabled_ui(!m.connecting, |ui| {
                egui::ComboBox::from_id_salt("sftp-host")
                    .width(ui.available_width())
                    .selected_text(&m.hosts[m.chosen_host].name)
                    .show_ui(ui, |ui| {
                        for (i, h) in m.hosts.iter().enumerate() {
                            ui.selectable_value(
                                &mut m.chosen_host,
                                i,
                                format!("{}  ·  {}", h.name, h.host),
                            );
                        }
                    });
            });
            if old != m.chosen_host {
                m.message.clear();
                m.auth_override = AuthOverride::default();
            }
            let id = m.hosts[m.chosen_host].id;
            // `ssh::load()` intentionally strips credentials; hydrate the
            // chosen host from the local vault so saved passwords are
            // recognised instead of reported as missing.
            let snapshot = crate::ssh::find(id)
                .unwrap_or_else(|_| m.hosts[m.chosen_host].clone());
            ui.add_space(4.);
            reference::property(
                ui,
                tr("Address", "Адрес"),
                &format!(
                    "{}{}{}:{}",
                    snapshot.user,
                    if snapshot.user.is_empty() { "" } else { "@" },
                    snapshot.host,
                    snapshot.port
                ),
                true,
            );
            use crate::ssh::AuthMethod;
            ui.add_space(6.);
            reference::caption(ui, tr("AUTHENTICATION", "АУТЕНТИФИКАЦИЯ"));
            egui::ComboBox::from_id_salt("sftp-auth-choice")
                .width(ui.available_width())
                .selected_text(match m.auth_override.choice {
                    AuthChoice::Host => tr("Use host configuration", "Как в настройках узла"),
                    AuthChoice::Keychain => tr("Keychain identity", "Ключ из Keychain"),
                    AuthChoice::KeyFile => tr("Private key file…", "Файл закрытого ключа…"),
                    AuthChoice::Password => tr("Password…", "Пароль…"),
                    AuthChoice::Agent => "SSH agent",
                })
                .show_ui(ui, |ui| {
                    ui.selectable_value(
                        &mut m.auth_override.choice,
                        AuthChoice::Host,
                        tr("Use host configuration", "Как в настройках узла"),
                    );
                    ui.selectable_value(
                        &mut m.auth_override.choice,
                        AuthChoice::Keychain,
                        tr("Keychain identity", "Ключ из Keychain"),
                    );
                    ui.selectable_value(
                        &mut m.auth_override.choice,
                        AuthChoice::KeyFile,
                        tr("Private key file…", "Файл закрытого ключа…"),
                    );
                    ui.selectable_value(
                        &mut m.auth_override.choice,
                        AuthChoice::Password,
                        tr("Password…", "Пароль…"),
                    );
                    ui.selectable_value(
                        &mut m.auth_override.choice,
                        AuthChoice::Agent,
                        "SSH agent",
                    );
                });
            let keys = crate::sshkeys::load().unwrap_or_default();
            let mut missing = false;
            let mut missing_reason = String::new();
            match m.auth_override.choice {
                AuthChoice::Host => match snapshot.auth {
                    AuthMethod::Key => {
                        let (ok, detail, err) = if snapshot.key_id != 0 {
                            match keys.iter().find(|k| k.id == snapshot.key_id) {
                                Some(k) if !k.private_path.is_empty() => (
                                    true,
                                    format!("Keychain · {}", k.name),
                                    String::new(),
                                ),
                                Some(k) => (
                                    false,
                                    String::new(),
                                    format!(
                                        "Keychain identity «{}» has no private key. Choose another identity for this session.",
                                        k.name
                                    ),
                                ),
                                None => (
                                    false,
                                    String::new(),
                                    "The saved Keychain identity was removed. Choose an identity below (temporary) or edit the host.".into(),
                                ),
                            }
                        } else if snapshot.identity.trim().is_empty() {
                            (
                                false,
                                String::new(),
                                tr(
                                    "Key authentication is selected without a key. Choose a Keychain identity, a key file or another method for this session.",
                                    "Для входа по ключу ключ не выбран. Выберите ключ из Keychain, файл ключа или другой способ на эту сессию.",
                                )
                                .into(),
                            )
                        } else {
                            (true, tr("Private key file", "Файл ключа").into(), String::new())
                        };
                        missing = !ok;
                        missing_reason = err;
                        if ok {
                            ui.label(
                                RichText::new(detail).size(design::SMALL).color(ink.live),
                            );
                        }
                    }
                    AuthMethod::Password => {
                        if snapshot.password.is_empty() {
                            missing = true;
                            missing_reason = tr(
                                "No saved password for this host. Enter a temporary password or edit the host.",
                                "Пароль для узла не сохранён. Введите временный пароль или измените узел.",
                            )
                            .into();
                        } else {
                            ui.label(
                                RichText::new(tr(
                                    "Saved password from the local vault",
                                    "Сохранённый пароль из локального хранилища",
                                ))
                                .size(design::SMALL)
                                .color(ink.live),
                            );
                        }
                    }
                    AuthMethod::Agent => {
                        ui.label(
                            RichText::new(tr(
                                "SSH agent authentication",
                                "Аутентификация через SSH-агент",
                            ))
                            .size(design::SMALL)
                            .color(ink.muted),
                        );
                    }
                },
                AuthChoice::Keychain => {
                    let selected = m
                        .auth_override
                        .key_id
                        .and_then(|id| keys.iter().find(|k| k.id == id).cloned());
                    egui::ComboBox::from_id_salt("sftp-keychain")
                        .width(ui.available_width())
                        .selected_text(match &selected {
                            Some(k) => k.name.clone(),
                            None => tr("Choose a Keychain identity", "Выберите ключ из Keychain").into(),
                        })
                        .show_ui(ui, |ui| {
                            for k in keys.iter().filter(|k| !k.private_path.is_empty()) {
                                ui.selectable_value(
                                    &mut m.auth_override.key_id,
                                    Some(k.id),
                                    format!("{} · {}", k.name, k.key_type),
                                );
                            }
                        });
                    if let Some(k) = &selected {
                        ui.label(
                            RichText::new(format!(
                                "{} · {}",
                                k.name, k.key_type
                            ))
                            .size(design::SMALL)
                            .color(ink.text),
                        );
                        if !k.fingerprint.is_empty() {
                            ui.add(
                                egui::Label::new(
                                    RichText::new(&k.fingerprint)
                                        .font(design::mono(10.))
                                        .color(ink.muted),
                                )
                                .truncate(),
                            )
                            .on_hover_text(&k.fingerprint);
                        }
                        ui.add(
                            egui::Label::new(
                                RichText::new(&k.private_path)
                                    .font(design::mono(10.))
                                    .color(ink.subtle),
                            )
                            .truncate(),
                        )
                        .on_hover_text(&k.private_path);
                        if k.encrypted {
                            ui.label(
                                RichText::new(tr(
                                    "Encrypted key · passphrase required",
                                    "Зашифрованный ключ · нужна парольная фраза",
                                ))
                                .size(design::SMALL)
                                .color(ink.warn),
                            );
                        }
                    } else {
                        missing = true;
                        missing_reason = tr(
                            "Select a Keychain identity with a private key.",
                            "Выберите ключ из Keychain с закрытым ключом.",
                        )
                        .into();
                    }
                    if selected.is_some() {
                        reference::field(
                            ui,
                            tr("Passphrase (not saved)", "Парольная фраза (не сохраняется)"),
                            &mut m.auth_override.passphrase,
                            true,
                        );
                    }
                }
                AuthChoice::KeyFile => {
                    reference::field(
                        ui,
                        tr("Private key path", "Путь к закрытому ключу"),
                        &mut m.auth_override.key_path,
                        false,
                    );
                    reference::field(
                        ui,
                        tr("Passphrase (not saved)", "Парольная фраза (не сохраняется)"),
                        &mut m.auth_override.passphrase,
                        true,
                    );
                    let key_path = m.auth_override.key_path.trim().to_owned();
                    if key_path.is_empty() {
                        missing = true;
                        missing_reason = tr(
                            "Enter an absolute private key path or ~/.ssh/…",
                            "Укажите абсолютный путь к ключу или ~/.ssh/…",
                        )
                        .into();
                    } else {
                        match sftpnet::expand_home(&key_path) {
                            Ok(resolved) if Path::new(&resolved).is_file() => {
                                let encrypted = std::fs::read_to_string(&resolved)
                                    .map(|t| t.contains("ENCRYPTED"))
                                    .unwrap_or(false);
                                ui.label(
                                    RichText::new(tr(
                                        "Key file found",
                                        "Файл ключа найден",
                                    ))
                                    .size(design::SMALL)
                                    .color(ink.live),
                                );
                                if encrypted
                                    && !m.auth_override.passphrase.is_empty()
                                {
                                    ui.label(
                                        RichText::new(tr(
                                            "Encrypted key · passphrase provided",
                                            "Зашифрованный ключ · фраза указана",
                                        ))
                                        .size(design::SMALL)
                                        .color(ink.muted),
                                    );
                                }
                            }
                            Ok(resolved) => {
                                missing = true;
                                missing_reason = format!(
                                    "{}: {resolved}",
                                    tr(
                                        "Private key file not found",
                                        "Файл ключа не найден",
                                    )
                                );
                            }
                            Err(e) => {
                                missing = true;
                                missing_reason = format!("{e:#}");
                            }
                        }
                    }
                }
                AuthChoice::Password => {
                    reference::field(
                        ui,
                        tr("Password (not saved)", "Пароль (не сохраняется)"),
                        &mut m.auth_override.password,
                        true,
                    );
                    if m.auth_override.password.is_empty() {
                        missing = true;
                        missing_reason = tr(
                            "Enter a password for this session.",
                            "Введите пароль для этой сессии.",
                        )
                        .into();
                    }
                }
                AuthChoice::Agent => {
                    ui.label(
                        RichText::new(tr(
                            "Authenticate with the running SSH agent.",
                            "Аутентификация через запущенный SSH-агент.",
                        ))
                        .size(design::SMALL)
                        .color(ink.muted),
                    );
                }
            }
            ui.add_space(4.);
            if m.auth_override.choice != AuthChoice::Host {
                ui.checkbox(
                    &mut m.auth_override.save_to_host,
                    tr(
                        "Save this authentication to the host (explicit change)",
                        "Сохранить этот способ входа в узле (изменение настроек)",
                    ),
                );
                if m.auth_override.save_to_host {
                    ui.label(
                        RichText::new(tr(
                            "Without this checkbox the choice applies to the current SFTP connection only.",
                            "Без этой галочки выбор действует только на текущее подключение SFTP.",
                        ))
                        .size(design::SMALL)
                        .color(ink.subtle),
                    );
                }
            }
            if missing {
                let warn = ink.warn;
                egui::Frame::NONE
                    .fill(ink.control)
                    .stroke(egui::Stroke::new(1., warn))
                    .corner_radius(design::RADIUS_CONTROL)
                    .inner_margin(egui::Margin::symmetric(12, 10))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.label(
                            RichText::new(tr(
                                "Authentication needs attention",
                                "Проверьте параметры входа",
                            ))
                            .color(warn)
                            .strong(),
                        );
                        ui.add(
                            egui::Label::new(
                                RichText::new(&missing_reason).color(ink.muted),
                            )
                            .wrap(),
                        );
                    });
            }
            ui.add_space(12.);
            reference::actions(ui, |ui| {
                if m.connecting {
                    ui.spinner();
                    ui.label(tr("Connecting…", "Подключение…"));
                } else {
                    if ui
                        .add_enabled(
                            !missing,
                            reference::primary_ui(ui, tr("Connect SFTP", "Подключить SFTP")),
                        )
                        .clicked()
                    {
                        let over = m.auth_override.clone();
                        match crate::ssh::find(id)
                            .and_then(|host| connect_params_with(host, Some(&over)))
                        {
                            Ok(params) => {
                                if over.choice != AuthChoice::Host && over.save_to_host {
                                    match save_sftp_auth(&snapshot, &over) {
                                        Ok(()) => {
                                            if let Ok(list) = crate::ssh::load() {
                                                m.hosts = list;
                                            }
                                            m.auth_override.save_to_host = false;
                                            m.auth_override.password.clear();
                                            m.auth_override.passphrase.clear();
                                        }
                                        Err(e) => m.message = format!("{e:#}"),
                                    }
                                }
                                if m.message.is_empty() {
                                    m.queue.clear();
                                    m.start_worker(params);
                                }
                            }
                            Err(e) => m.message = format!("{e:#}"),
                        }
                    }
                    if ui.button(tr("Edit host", "Изменить узел")).clicked() {
                        *edit_host = Some(id);
                    }
                }
            });
        }
        if !m.message.is_empty() {
            ui.add_space(6.);
            ui.colored_label(design::Ink::of(ui).danger, &m.message);
        }
    });
}

fn sftp_auth_summary(m: &Manager) -> String {
    let en = m.english;
    let label = match m.auth_override.choice {
        AuthChoice::Host => {
            let host = m
                .hosts
                .get(m.chosen_host)
                .and_then(|h| crate::ssh::find(h.id).ok());
            match host.map(|h| h.auth) {
                Some(crate::ssh::AuthMethod::Password) => {
                    tr_dyn(en, "Saved password", "Сохранённый пароль")
                }
                Some(crate::ssh::AuthMethod::Key) => tr_dyn(en, "Key", "Ключ"),
                Some(crate::ssh::AuthMethod::Agent) => "SSH agent",
                None => tr_dyn(en, "Host configuration", "Настройки узла"),
            }
        }
        AuthChoice::Keychain => tr_dyn(en, "Keychain identity", "Ключ из Keychain"),
        AuthChoice::KeyFile => tr_dyn(en, "Key file", "Файл ключа"),
        AuthChoice::Password => tr_dyn(en, "Temporary password", "Временный пароль"),
        AuthChoice::Agent => "SSH agent",
    };
    format!("· {label}")
}

fn properties_dialog(app: &mut TerminalApp, ui: &mut Ui) {
    let Some(text) = app.extras.sftp_manager.properties.clone() else {
        return;
    };
    let en = app.extras.sftp_manager.english;
    let r = egui::Modal::new(egui::Id::unique("sftp-properties")).show(ui.ctx(), |ui| {
        ui.set_width(460.);
        ui.heading(if en { "Properties" } else { "Свойства" });
        ui.add_space(4.);
        ui.add(egui::Label::new(RichText::new(&text).font(design::mono(11.))).selectable(true));
        ui.add_space(8.);
        if ui.button(if en { "Close" } else { "Закрыть" }).clicked() {
            ui.close();
        }
    });
    if r.should_close() {
        app.extras.sftp_manager.properties = None;
    }
}

fn save_sftp_auth(host: &crate::ssh::Connection, over: &AuthOverride) -> Result<()> {
    use crate::ssh::AuthMethod;
    let keys = crate::sshkeys::load().unwrap_or_default();
    match over.choice {
        AuthChoice::Host => Ok(()),
        AuthChoice::Keychain => {
            let k = over
                .key_id
                .and_then(|id| keys.iter().find(|k| k.id == id))
                .ok_or_else(|| anyhow::anyhow!("Keychain identity no longer exists"))?;
            crate::ssh::update_auth(
                host.id,
                AuthMethod::Key,
                k.id,
                k.private_path.clone(),
                None,
                (!over.passphrase.is_empty()).then_some(over.passphrase.as_str()),
            )
        }
        AuthChoice::KeyFile => crate::ssh::update_auth(
            host.id,
            AuthMethod::Key,
            0,
            over.key_path.trim().to_owned(),
            None,
            (!over.passphrase.is_empty()).then_some(over.passphrase.as_str()),
        ),
        AuthChoice::Password => crate::ssh::update_auth(
            host.id,
            AuthMethod::Password,
            0,
            host.identity.clone(),
            Some(&over.password),
            None,
        ),
        AuthChoice::Agent => crate::ssh::update_auth(
            host.id,
            AuthMethod::Agent,
            0,
            host.identity.clone(),
            None,
            None,
        ),
    }
}

fn connect_params_with(
    host: crate::ssh::Connection,
    over: Option<&AuthOverride>,
) -> Result<ConnectParams> {
    anyhow::ensure!(
        host.proxy_jump.is_empty(),
        "Native SFTP cannot route through ProxyJump. No direct connection was attempted."
    );
    let user = if host.user.is_empty() {
        std::env::var(if cfg!(windows) { "USERNAME" } else { "USER" })
            .context("Set a username for SFTP")?
    } else {
        host.user.clone()
    };
    let auth = match over.map(|o| o.choice).unwrap_or(AuthChoice::Host) {
        AuthChoice::Host => {
            let identity = if host.auth == crate::ssh::AuthMethod::Key {
                host.resolved_identity()?
            } else {
                host.identity.clone()
            };
            sftpnet::Auth::from_saved(host.auth, &host.password, &identity, &host.passphrase)
        }
        AuthChoice::Keychain => {
            let o = over.unwrap();
            let k = o
                .key_id
                .and_then(|id| {
                    crate::sshkeys::load()
                        .ok()?
                        .into_iter()
                        .find(|k| k.id == id)
                })
                .context("Select a Keychain identity with a private key")?;
            anyhow::ensure!(
                !k.private_path.is_empty(),
                "Selected Keychain identity contains only a public key"
            );
            sftpnet::Auth::from_saved(
                crate::ssh::AuthMethod::Key,
                "",
                &k.private_path,
                &o.passphrase,
            )
        }
        AuthChoice::KeyFile => {
            let o = over.unwrap();
            sftpnet::Auth::from_saved(
                crate::ssh::AuthMethod::Key,
                "",
                o.key_path.trim(),
                &o.passphrase,
            )
        }
        AuthChoice::Password => {
            let o = over.unwrap();
            sftpnet::Auth::Password(o.password.clone())
        }
        AuthChoice::Agent => sftpnet::Auth::Agent,
    };
    Ok(ConnectParams {
        host: host.host,
        port: host.port,
        user,
        auth,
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

/// Format Unix seconds as `YYYY-MM-DD HH:MM` in UTC (deterministic across
/// locales; tooltips label the timezone).
fn format_modified(secs: u64) -> String {
    if secs == 0 {
        return "—".into();
    }
    let days = (secs / 86_400) as i64;
    let rem = secs % 86_400;
    let (h, m) = (rem / 3600, (rem % 3600) / 60);
    // Howard Hinnant's civil-from-days algorithm.
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if month <= 2 { y + 1 } else { y };
    format!("{year:04}-{month:02}-{d:02} {h:02}:{m:02}")
}

fn type_label(name: &str, is_dir: bool, is_link: bool, en: bool) -> String {
    if is_link {
        return if en { "Link" } else { "Ссылка" }.into();
    }
    if is_dir {
        return if en { "Folder" } else { "Папка" }.into();
    }
    match name.rsplit_once('.') {
        Some((_, ext))
            if !ext.is_empty()
                && ext.len() <= 5
                && ext.chars().all(|c| c.is_ascii_alphanumeric()) =>
        {
            ext.to_ascii_uppercase()
        }
        _ => if en { "File" } else { "Файл" }.into(),
    }
}

fn range_selection(start: &str, end: &str, visible: &[String], selected: &mut Vec<String>) {
    let a = visible.iter().position(|n| n == start);
    let b = visible.iter().position(|n| n == end);
    if let (Some(a), Some(b)) = (a, b) {
        let (lo, hi) = if a <= b { (a, b) } else { (b, a) };
        *selected = visible[lo..=hi].to_vec();
    } else {
        *selected = vec![end.to_owned()];
    }
}

fn toggle_selection(name: &str, selected: &mut Vec<String>) {
    if let Some(pos) = selected.iter().position(|n| n == name) {
        selected.remove(pos);
    } else {
        selected.push(name.to_owned());
    }
}

fn name_cell(
    ui: &mut Ui,
    width: f32,
    text: &str,
    is_dir: bool,
    selected: bool,
    ink: design::Ink,
) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(vec2(width, 27.), Sense::click());
    if selected {
        ui.painter().rect_filled(rect, 4, ink.selected);
    } else if response.hovered() {
        ui.painter().rect_filled(rect, 4, ink.hover);
    }
    let icon = egui::pos2(rect.left() + 12., rect.center().y);
    if is_dir {
        chrome::glyph(ui, Projects, icon, ink.accent);
    } else {
        chrome::glyph(ui, Logs, icon, ink.muted);
    }
    let mut job = egui::text::LayoutJob::simple_singleline(
        text.to_owned(),
        design::body(design::BODY),
        ink.text,
    );
    job.wrap = egui::text::TextWrapping {
        max_width: (width - 30.).max(20.),
        max_rows: 1,
        break_anywhere: true,
        overflow_character: Some('…'),
    };
    let galley = ui.painter().fonts_mut(|f| f.layout_job(job));
    let pos = egui::pos2(rect.left() + 26., rect.center().y - galley.size().y / 2.);
    ui.painter().galley(pos, galley, ink.text);
    response
}

const COL_SIZE: f32 = 78.;
const COL_MODE: f32 = 54.;
const COL_TYPE: f32 = 56.;
const COL_TIME: f32 = 122.;
const COL_GAP: f32 = 6.;

fn column_visibility(width: f32) -> (bool, bool) {
    (width >= 600., width >= 480.)
}

/// Width reserved by the leading Name column (including the row icon).
fn first_column_width(width: f32, remote: bool) -> (bool, bool, f32) {
    let (show_time, show_type) = column_visibility(width);
    let mut sum = COL_SIZE;
    let mut columns = 1usize;
    if remote {
        sum += COL_MODE;
        columns += 1;
    }
    if show_type {
        sum += COL_TYPE;
        columns += 1;
    }
    if show_time {
        sum += COL_TIME;
        columns += 1;
    }
    let first = (width - sum - COL_GAP * columns as f32).max(120.);
    (show_time, show_type, first)
}

fn paint_cell(ui: &mut Ui, width: f32, text: String, font: egui::FontId, color: Color32) {
    let (rect, _) = ui.allocate_exact_size(vec2(width, 27.), Sense::hover());
    let galley = ui.painter().layout_no_wrap(text, font, color);
    if galley.size().x <= width {
        ui.painter().galley(
            egui::pos2(
                rect.right() - galley.size().x,
                rect.center().y - galley.size().y / 2.,
            ),
            galley,
            color,
        );
    }
}

fn header_cell(
    ui: &mut Ui,
    width: f32,
    text: String,
    active: bool,
    muted: Color32,
    info: Color32,
) -> bool {
    let (rect, response) = ui.allocate_exact_size(vec2(width, 24.), Sense::click());
    let color = if response.hovered() || active {
        info
    } else {
        muted
    };
    let galley = ui
        .painter()
        .layout_no_wrap(text, design::body(design::SMALL), color);
    ui.painter().galley(
        egui::pos2(
            rect.right() - galley.size().x - 2.,
            rect.center().y - galley.size().y / 2.,
        ),
        galley,
        color,
    );
    response.clicked()
}

fn file_header(ui: &mut Ui, en: bool, remote: bool, m: &mut Manager) {
    let ink = design::Ink::of(ui);
    let arrow = |m: &Manager, k: SortKey| {
        if m.sort_key == k {
            if m.sort_asc {
                " ↑"
            } else {
                " ↓"
            }
        } else {
            ""
        }
    };
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = COL_GAP;
        let (show_time, show_type, first) = first_column_width(ui.available_width(), remote);
        let name_text = format!(
            "{}{}",
            if en { "Name" } else { "Имя" },
            arrow(m, SortKey::Name)
        );
        let name_active = m.sort_key == SortKey::Name;
        let (rect, response) = ui.allocate_exact_size(vec2(first, 24.), Sense::click());
        let color = if response.hovered() || name_active {
            ink.text
        } else {
            ink.muted
        };
        let galley = ui
            .painter()
            .layout_no_wrap(name_text, design::body(design::SMALL), color);
        ui.painter().galley(
            egui::pos2(rect.left() + 24., rect.center().y - galley.size().y / 2.),
            galley,
            color,
        );
        if response.clicked() {
            m.toggle_sort(SortKey::Name);
        }
        let mut sort_click = None;
        if header_cell(
            ui,
            COL_SIZE,
            format!(
                "{}{}",
                if en { "Size" } else { "Размер" },
                arrow(m, SortKey::Size)
            ),
            m.sort_key == SortKey::Size,
            ink.muted,
            ink.text,
        ) {
            sort_click = Some(SortKey::Size);
        }
        if remote {
            let (r, _) = ui.allocate_exact_size(vec2(COL_MODE, 24.), Sense::hover());
            let g = ui.painter().layout_no_wrap(
                if en { "Mode" } else { "Права" }.into(),
                design::body(design::SMALL),
                ink.muted,
            );
            ui.painter().galley(
                egui::pos2(r.right() - g.size().x - 2., r.center().y - g.size().y / 2.),
                g,
                ink.muted,
            );
        }
        if show_type {
            let (r, _) = ui.allocate_exact_size(vec2(COL_TYPE, 24.), Sense::hover());
            let g = ui.painter().layout_no_wrap(
                if en { "Type" } else { "Тип" }.into(),
                design::body(design::SMALL),
                ink.muted,
            );
            ui.painter().galley(
                egui::pos2(r.right() - g.size().x - 2., r.center().y - g.size().y / 2.),
                g,
                ink.muted,
            );
        }
        if show_time
            && header_cell(
                ui,
                COL_TIME,
                format!(
                    "{}{}",
                    if en { "Modified" } else { "Изменён" },
                    arrow(m, SortKey::Modified)
                ),
                m.sort_key == SortKey::Modified,
                ink.muted,
                ink.text,
            )
        {
            sort_click = Some(SortKey::Modified);
        }
        if let Some(key) = sort_click {
            m.toggle_sort(key);
        }
    });
    ui.separator();
}
fn local_panel(app: &mut TerminalApp, ui: &mut Ui, _width: f32) {
    let m = &mut app.extras.sftp_manager;
    let mut open_local: Option<PathBuf> = None;
    reference::panel(ui, false).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.vertical(|ui| {
            ui.set_min_height(240.);
            ui.horizontal_wrapped(|ui| {
                reference::section(
                    ui,
                    if m.english {
                        "Local"
                    } else {
                        "Локально"
                    },
                );
                if ui
                    .add_enabled(
                        m.connected.is_some() && !m.local_selected.is_empty(),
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
                if ui
                    .button(if m.english {
                        "Terminal"
                    } else {
                        "Терминал"
                    })
                    .on_hover_text(if m.english {
                        "Open a local terminal in this folder"
                    } else {
                        "Открыть локальный терминал в этом каталоге"
                    })
                    .clicked()
                {
                    open_local = Some(m.local_path.clone());
                }
            });
            ui.horizontal_wrapped(|ui| {
                if ui
                    .add_enabled(m.local_hist_pos > 0, egui::Button::new("◀"))
                    .on_hover_text(if m.english { "Back" } else { "Назад" })
                    .clicked()
                {
                    m.local_step(-1);
                }
                if ui
                    .add_enabled(
                        m.local_hist_pos + 1 < m.local_hist.len(),
                        egui::Button::new("▶"),
                    )
                    .on_hover_text(if m.english { "Forward" } else { "Вперёд" })
                    .clicked()
                {
                    m.local_step(1);
                }
                if ui
                    .button("⬆")
                    .on_hover_text(if m.english {
                        "Parent folder"
                    } else {
                        "На уровень выше"
                    })
                    .clicked()
                {
                    if let Some(parent) = m.local_path.parent() {
                        let parent = parent.to_path_buf();
                        m.local_go(parent, true);
                    }
                }
                if ui
                    .button("⌂")
                    .on_hover_text(if m.english {
                        "Home"
                    } else {
                        "Домашний каталог"
                    })
                    .clicked()
                {
                    m.local_go(default_local_dir(), true);
                }
                if ui
                    .button(if m.english {
                        "Refresh"
                    } else {
                        "Обновить"
                    })
                    .clicked()
                {
                    m.refresh_local();
                }
                if ui
                    .button(if m.english {
                        "New folder"
                    } else {
                        "Создать каталог"
                    })
                    .on_hover_text(if m.english {
                        "New folder in the current directory"
                    } else {
                        "Новый каталог в текущем"
                    })
                    .clicked()
                {
                    let stamp = now_ms() % 10_000;
                    let target = m.local_path.join(format!("новый-каталог-{stamp}"));
                    match std::fs::create_dir(&target) {
                        Ok(()) => m.refresh_local(),
                        Err(e) => m.message = format!("{e}"),
                    }
                }
            });
            let mut navigate: Option<(PathBuf, bool)> = None;
            if let Some(mut text) = m.local_edit.take() {
                let mut submit = false;
                let mut cancel = false;
                ui.horizontal(|ui| {
                    let resp = ui.add(
                        egui::TextEdit::singleline(&mut text)
                            .desired_width((ui.available_width() - 128.).max(120.))
                            .hint_text(tr_dyn(
                                m.english,
                                "Absolute path or ~/…",
                                "Абсолютный путь или ~/…",
                            )),
                    );
                    if m.local_edit_focus {
                        resp.request_focus();
                        m.local_edit_focus = false;
                    }
                    if resp.has_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                        submit = true;
                    }
                    if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                        cancel = true;
                    }
                    submit |= ui
                        .button(if m.english { "Go" } else { "Перейти" })
                        .clicked();
                    cancel |= ui
                        .button(if m.english { "Cancel" } else { "Отмена" })
                        .clicked();
                });
                if submit {
                    match resolve_local_path(&text) {
                        Ok(path) => navigate = Some((path, true)),
                        Err(e) => {
                            m.message = format!("{e:#}");
                            m.local_edit = Some(text);
                        }
                    }
                } else if !cancel {
                    m.local_edit = Some(text);
                }
            } else {
                ui.horizontal(|ui| {
                    let path = m.local_path.display().to_string();
                    let mut parts = Vec::new();
                    let mut rest = path.trim_end_matches(std::path::MAIN_SEPARATOR);
                    for _ in 0..3 {
                        if rest.is_empty() {
                            break;
                        }
                        let (base, leaf) = rest
                            .rsplit_once(std::path::MAIN_SEPARATOR)
                            .unwrap_or(("", rest));
                        parts.push((rest, leaf));
                        rest = base;
                    }
                    ui.menu_button("…", |ui| {
                        ui.label(short_path(&path)).on_hover_text(&path);
                        if ui
                            .button(if m.english {
                                "Copy path"
                            } else {
                                "Копировать путь"
                            })
                            .clicked()
                        {
                            ui.ctx().copy_text(path.clone());
                            ui.close();
                        }
                        if let Some(root) = m.local_path.ancestors().last() {
                            if ui.button(root.display().to_string()).clicked() {
                                navigate = Some((root.to_owned(), true));
                                ui.close();
                            }
                        }
                    });
                    if parts.is_empty() {
                        ui.weak("/");
                    }
                    for (dest, leaf) in parts.iter().rev() {
                        ui.weak("›");
                        let title = if leaf.chars().count() > 10 {
                            format!("{}…", leaf.chars().take(9).collect::<String>())
                        } else {
                            leaf.to_string()
                        };
                        if ui.link(title).on_hover_text(*dest).clicked() {
                            navigate = Some((
                                if dest.ends_with(':') {
                                    PathBuf::from(format!("{dest}{}", std::path::MAIN_SEPARATOR))
                                } else {
                                    PathBuf::from(dest)
                                },
                                true,
                            ));
                        }
                    }
                    if ui
                        .button(if m.english { "Edit" } else { "Путь" })
                        .on_hover_text(if m.english {
                            "Edit path"
                        } else {
                            "Изменить путь"
                        })
                        .clicked()
                    {
                        m.local_edit = Some(path.clone());
                        m.local_edit_focus = true;
                    }
                });
            }
            file_header(ui, m.english, false, m);
            let indices: Vec<_> = m
                .local_entries
                .iter()
                .enumerate()
                .filter(|(_, e)| matches_filter(&e.name, &m.filter, m.show_hidden))
                .map(|(i, _)| i)
                .collect();
            if indices.is_empty() {
                ui.weak(if m.local_scan.is_some() {
                    "…"
                } else if m.english {
                    "No files"
                } else {
                    "Нет файлов"
                });
            }
            let visible_names: Vec<String> = indices
                .iter()
                .map(|&i| m.local_entries[i].name.clone())
                .collect();
            let panel_width = ui.available_width();
            let (show_time, show_type, first) = first_column_width(panel_width, false);
            let mut new_selection = m.local_selected.clone();
            let mut anchor = m.local_anchor.clone();
            let mut focus_name = m.local_focus.clone();
            egui::ScrollArea::vertical()
                .id_salt("sftp-local")
                .max_height(420.)
                .auto_shrink([false, false])
                .show_rows(ui, 32., indices.len(), |ui, range| {
                    ui.set_min_width(ui.available_width());
                    for &idx in &indices[range] {
                        let e = m.local_entries[idx].clone();
                        let path = m.local_path.join(&e.name);
                        let is_selected = new_selection.contains(&e.name);
                        let ink = design::Ink::of(ui);
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = COL_GAP;
                            let r = name_cell(ui, first, &e.name, e.is_dir, is_selected, ink);
                            if m.local_focus_pending
                                && m.local_focus.as_deref() == Some(e.name.as_str())
                            {
                                r.request_focus();
                                m.local_focus_pending = false;
                            }
                            paint_cell(
                                ui,
                                COL_SIZE,
                                if e.is_dir {
                                    "—".to_string()
                                } else {
                                    format_size(e.size)
                                },
                                design::body(design::SMALL),
                                ink.muted,
                            );
                            if show_type {
                                paint_cell(
                                    ui,
                                    COL_TYPE,
                                    type_label(&e.name, e.is_dir, false, m.english),
                                    design::body(design::SMALL),
                                    ink.muted,
                                );
                            }
                            if show_time {
                                paint_cell(
                                    ui,
                                    COL_TIME,
                                    format_modified(e.modified),
                                    design::body(design::SMALL),
                                    ink.muted,
                                );
                            }
                            let r = r.on_hover_text(path.display().to_string());
                            if e.is_dir && r.double_clicked() {
                                navigate = Some((path.clone(), true));
                            }
                            if r.clicked() {
                                let mods = ui.input(|i| i.modifiers);
                                if mods.shift {
                                    let start = anchor.clone().unwrap_or_else(|| e.name.clone());
                                    range_selection(
                                        &start,
                                        &e.name,
                                        &visible_names,
                                        &mut new_selection,
                                    );
                                } else if mods.command || mods.ctrl {
                                    toggle_selection(&e.name, &mut new_selection);
                                    anchor = Some(e.name.clone());
                                } else {
                                    new_selection = vec![e.name.clone()];
                                    anchor = Some(e.name.clone());
                                }
                                focus_name = Some(e.name.clone());
                                r.request_focus();
                            }
                            if r.has_focus() {
                                let (down, up, enter, back) = ui.input(|i| {
                                    (
                                        i.key_pressed(egui::Key::ArrowDown),
                                        i.key_pressed(egui::Key::ArrowUp),
                                        i.key_pressed(egui::Key::Enter),
                                        i.key_pressed(egui::Key::Backspace),
                                    )
                                });
                                if down || up {
                                    let pos = visible_names
                                        .iter()
                                        .position(|n| n == &e.name)
                                        .unwrap_or(0);
                                    let target = if down {
                                        (pos + 1).min(visible_names.len().saturating_sub(1))
                                    } else {
                                        pos.saturating_sub(1)
                                    };
                                    if let Some(name) = visible_names.get(target) {
                                        let shift = ui.input(|i| i.modifiers.shift);
                                        if shift {
                                            let start =
                                                anchor.clone().unwrap_or_else(|| e.name.clone());
                                            range_selection(
                                                &start,
                                                name,
                                                &visible_names,
                                                &mut new_selection,
                                            );
                                        } else {
                                            new_selection = vec![name.clone()];
                                            anchor = Some(name.clone());
                                        }
                                        focus_name = Some(name.clone());
                                        m.local_focus = focus_name.clone();
                                        m.local_focus_pending = true;
                                    }
                                } else if enter && e.is_dir {
                                    navigate = Some((path.clone(), true));
                                } else if back
                                    && !ui.input(|i| i.modifiers.ctrl || i.modifiers.command)
                                {
                                    if let Some(parent) = m.local_path.parent() {
                                        navigate = Some((parent.to_path_buf(), true));
                                    }
                                }
                            }
                            r.context_menu(|ui| {
                                local_entry_menu(m, ui, &e.name, &path, e.is_dir);
                            });
                        });
                    }
                });
            m.local_selected = new_selection;
            m.local_anchor = anchor;
            m.local_focus = focus_name;
            if let Some((path, record)) = navigate {
                m.local_go(path, record);
            }
        });
    });
    if let Some(dir) = open_local {
        if let Err(e) = open_local_terminal(app, ui.ctx(), &dir) {
            app.extras.sftp_manager.message = format!("{e:#}");
        }
    }
}

fn tr_dyn(en: bool, en_text: &'static str, ru_text: &'static str) -> &'static str {
    if en {
        en_text
    } else {
        ru_text
    }
}

fn local_entry_menu(m: &mut Manager, ui: &mut Ui, name: &str, path: &Path, is_dir: bool) {
    if ui
        .button(if m.english {
            "Copy path"
        } else {
            "Копировать путь"
        })
        .clicked()
    {
        ui.close();
        ui.ctx().copy_text(path.display().to_string());
    }
    if m.connected.is_some()
        && ui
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
        let kind = if m.english {
            if is_dir {
                "folder"
            } else {
                "file"
            }
        } else if is_dir {
            "каталог"
        } else {
            "файл"
        };
        let type_label = if m.english { "Type" } else { "Тип" };
        let size_label = if m.english { "Size" } else { "Размер" };
        let path_label = if m.english { "Path" } else { "Путь" };
        m.properties = Some(format!(
            "{name}\n{type_label}: {kind}\n{size_label}: {}\n{path_label}: {}",
            format_size(meta.as_ref().map(|m| m.len()).unwrap_or(0)),
            path.display()
        ));
    }
}

fn remote_panel(app: &mut TerminalApp, ui: &mut Ui, _width: f32) -> Result<()> {
    let m = &mut app.extras.sftp_manager;
    let mut open_terminal: Option<(u64, String)> = None;
    reference::panel(ui, false).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.vertical(|ui| {
            ui.set_min_height(240.);
            ui.horizontal_wrapped(|ui| {
                reference::section(ui, if m.english { "Remote" } else { "Сервер" });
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
                if ui
                    .button(if m.english {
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
                    .button(if m.english {
                        "Terminal"
                    } else {
                        "Терминал"
                    })
                    .on_hover_text(if m.english {
                        "Open an SSH terminal in this folder"
                    } else {
                        "Открыть SSH-панель в этом каталоге"
                    })
                    .clicked()
                {
                    let host_id = m.hosts.get(m.chosen_host).map(|h| h.id);
                    if let Some(id) = host_id {
                        open_terminal = Some((id, m.remote_path.clone()));
                    }
                }
            });
            ui.horizontal_wrapped(|ui| {
                if ui
                    .add_enabled(m.remote_hist_pos > 0, egui::Button::new("◀"))
                    .on_hover_text(if m.english { "Back" } else { "Назад" })
                    .clicked()
                {
                    m.remote_step(-1);
                }
                if ui
                    .add_enabled(
                        m.remote_hist_pos + 1 < m.remote_hist.len(),
                        egui::Button::new("▶"),
                    )
                    .on_hover_text(if m.english { "Forward" } else { "Вперёд" })
                    .clicked()
                {
                    m.remote_step(1);
                }
                if ui
                    .button("⬆")
                    .on_hover_text(if m.english {
                        "Parent folder"
                    } else {
                        "На уровень выше"
                    })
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
                    m.remote_go(parent, true);
                }
                if ui
                    .button("⌂")
                    .on_hover_text(if m.english {
                        "Remote home"
                    } else {
                        "Домашний каталог на сервере"
                    })
                    .clicked()
                {
                    let home = if m.remote_home.is_empty() {
                        "/".to_string()
                    } else {
                        m.remote_home.clone()
                    };
                    m.remote_go(home, true);
                }
                if ui
                    .button(if m.english {
                        "Refresh"
                    } else {
                        "Обновить"
                    })
                    .clicked()
                {
                    m.refresh_remote();
                }
            });
            let mut navigate: Option<String> = None;
            if let Some(mut text) = m.remote_edit.take() {
                let mut submit = false;
                let mut cancel = false;
                ui.horizontal(|ui| {
                    let resp = ui.add(
                        egui::TextEdit::singleline(&mut text)
                            .desired_width((ui.available_width() - 128.).max(120.))
                            .hint_text("/absolute/remote/path"),
                    );
                    if m.remote_edit_focus {
                        resp.request_focus();
                        m.remote_edit_focus = false;
                    }
                    if resp.has_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                        submit = true;
                    }
                    if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                        cancel = true;
                    }
                    submit |= ui
                        .button(if m.english { "Go" } else { "Перейти" })
                        .clicked();
                    cancel |= ui
                        .button(if m.english { "Cancel" } else { "Отмена" })
                        .clicked();
                });
                if submit {
                    let trimmed = text.trim().to_owned();
                    if trimmed.starts_with('/') {
                        navigate = Some(trimmed);
                    } else {
                        m.message = tr_dyn(
                            m.english,
                            "Remote path must start with /",
                            "Удалённый путь должен начинаться с /",
                        )
                        .into();
                        m.remote_edit = Some(text);
                    }
                } else if !cancel {
                    m.remote_edit = Some(text);
                }
            } else {
                ui.horizontal(|ui| {
                    let path = m.remote_path.clone();
                    let mut parts = Vec::new();
                    let mut rest = path.trim_end_matches('/');
                    for _ in 0..3 {
                        if rest.is_empty() {
                            break;
                        }
                        let (base, leaf) = rest.rsplit_once('/').unwrap_or(("", rest));
                        parts.push((rest, leaf));
                        rest = base;
                    }
                    ui.menu_button("…", |ui| {
                        ui.label(short_path(&path)).on_hover_text(&path);
                        if ui
                            .button(if m.english {
                                "Copy path"
                            } else {
                                "Копировать путь"
                            })
                            .clicked()
                        {
                            ui.ctx().copy_text(path.clone());
                            ui.close();
                        }
                        if ui.button("/").clicked() {
                            navigate = Some("/".to_string());
                            ui.close();
                        }
                    });
                    if parts.is_empty() {
                        ui.weak("/");
                    }
                    for (dest, leaf) in parts.iter().rev() {
                        ui.weak("›");
                        let title = if leaf.chars().count() > 10 {
                            format!("{}…", leaf.chars().take(9).collect::<String>())
                        } else {
                            leaf.to_string()
                        };
                        if ui.link(title).on_hover_text(*dest).clicked() {
                            navigate = Some(dest.to_string());
                        }
                    }
                    if ui
                        .button(if m.english { "Edit" } else { "Путь" })
                        .on_hover_text(if m.english {
                            "Edit path"
                        } else {
                            "Изменить путь"
                        })
                        .clicked()
                    {
                        m.remote_edit = Some(path.clone());
                        m.remote_edit_focus = true;
                    }
                });
            }
            file_header(ui, m.english, true, m);
            let indices: Vec<_> = m
                .remote_entries
                .iter()
                .enumerate()
                .filter(|(_, e)| matches_filter(&e.name, &m.filter, m.show_hidden))
                .map(|(i, _)| i)
                .collect();
            if indices.is_empty() {
                ui.weak(if m.english {
                    "No files"
                } else {
                    "Нет файлов"
                });
            }
            let visible_names: Vec<String> = indices
                .iter()
                .map(|&i| m.remote_entries[i].name.clone())
                .collect();
            let panel_width = ui.available_width();
            let (show_time, show_type, first) = first_column_width(panel_width, true);
            let mut new_selection = m.remote_selected.clone();
            let mut anchor = m.remote_anchor.clone();
            let mut focus_name = m.remote_focus.clone();
            egui::ScrollArea::vertical()
                .id_salt("sftp-remote")
                .max_height(420.)
                .auto_shrink([false, false])
                .show_rows(ui, 32., indices.len(), |ui, range| {
                    ui.set_min_width(ui.available_width());
                    for &idx in &indices[range] {
                        let e = m.remote_entries[idx].clone();
                        let path = format!("{}/{}", m.remote_path.trim_end_matches('/'), e.name);
                        let is_selected = new_selection.contains(&e.name);
                        let ink = design::Ink::of(ui);
                        let label = if e.is_link {
                            format!("{} ↗", e.name)
                        } else {
                            e.name.clone()
                        };
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = COL_GAP;
                            let r = name_cell(ui, first, &label, e.is_dir, is_selected, ink);
                            if m.remote_focus_pending
                                && m.remote_focus.as_deref() == Some(e.name.as_str())
                            {
                                r.request_focus();
                                m.remote_focus_pending = false;
                            }
                            paint_cell(
                                ui,
                                COL_SIZE,
                                if e.is_dir {
                                    "—".to_string()
                                } else {
                                    format_size(e.size)
                                },
                                design::body(design::SMALL),
                                ink.muted,
                            );
                            paint_cell(
                                ui,
                                COL_MODE,
                                e.permissions_text(),
                                design::mono(10.),
                                ink.muted,
                            );
                            if show_type {
                                paint_cell(
                                    ui,
                                    COL_TYPE,
                                    type_label(&e.name, e.is_dir, e.is_link, m.english),
                                    design::body(design::SMALL),
                                    ink.muted,
                                );
                            }
                            if show_time {
                                paint_cell(
                                    ui,
                                    COL_TIME,
                                    format_modified(e.modified),
                                    design::body(design::SMALL),
                                    ink.muted,
                                );
                            }
                            let r = r.on_hover_text(path.clone());
                            if e.is_dir && r.double_clicked() {
                                navigate = Some(path.clone());
                            }
                            if r.clicked() {
                                let mods = ui.input(|i| i.modifiers);
                                if mods.shift {
                                    let start = anchor.clone().unwrap_or_else(|| e.name.clone());
                                    range_selection(
                                        &start,
                                        &e.name,
                                        &visible_names,
                                        &mut new_selection,
                                    );
                                } else if mods.command || mods.ctrl {
                                    toggle_selection(&e.name, &mut new_selection);
                                    anchor = Some(e.name.clone());
                                } else {
                                    new_selection = vec![e.name.clone()];
                                    anchor = Some(e.name.clone());
                                }
                                focus_name = Some(e.name.clone());
                                r.request_focus();
                            }
                            if r.has_focus() {
                                let (down, up, enter, back) = ui.input(|i| {
                                    (
                                        i.key_pressed(egui::Key::ArrowDown),
                                        i.key_pressed(egui::Key::ArrowUp),
                                        i.key_pressed(egui::Key::Enter),
                                        i.key_pressed(egui::Key::Backspace),
                                    )
                                });
                                if down || up {
                                    let pos = visible_names
                                        .iter()
                                        .position(|n| n == &e.name)
                                        .unwrap_or(0);
                                    let target = if down {
                                        (pos + 1).min(visible_names.len().saturating_sub(1))
                                    } else {
                                        pos.saturating_sub(1)
                                    };
                                    if let Some(name) = visible_names.get(target) {
                                        let shift = ui.input(|i| i.modifiers.shift);
                                        if shift {
                                            let start =
                                                anchor.clone().unwrap_or_else(|| e.name.clone());
                                            range_selection(
                                                &start,
                                                name,
                                                &visible_names,
                                                &mut new_selection,
                                            );
                                        } else {
                                            new_selection = vec![name.clone()];
                                            anchor = Some(name.clone());
                                        }
                                        focus_name = Some(name.clone());
                                        m.remote_focus = focus_name.clone();
                                        m.remote_focus_pending = true;
                                    }
                                } else if enter && e.is_dir {
                                    navigate = Some(path.clone());
                                } else if back
                                    && !ui.input(|i| i.modifiers.ctrl || i.modifiers.command)
                                {
                                    let parent = m
                                        .remote_path
                                        .trim_end_matches('/')
                                        .rsplit_once('/')
                                        .map(|(p, _)| p.to_string())
                                        .unwrap_or_else(|| "/".into());
                                    navigate = Some(if parent.is_empty() {
                                        "/".into()
                                    } else {
                                        parent
                                    });
                                }
                            }
                            r.context_menu(|ui| {
                                remote_entry_menu(m, ui, &e, &path);
                            });
                        });
                    }
                });
            m.remote_selected = new_selection;
            m.remote_anchor = anchor;
            m.remote_focus = focus_name;
            if let Some(path) = navigate {
                m.remote_go(path, true);
            }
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
                "{}\n{}\n{}: {}\n{}: {}\n{}: {}",
                e.name,
                if m.english {
                    format!("Type: {}", if e.is_dir { "folder" } else { "file" })
                } else {
                    format!(
                        "Тип: {}",
                        if e.is_dir {
                            "каталог"
                        } else {
                            "файл"
                        }
                    )
                },
                if m.english { "Size" } else { "Размер" },
                format_size(e.size),
                if m.english {
                    "Permissions"
                } else {
                    "Права"
                },
                e.permissions_text(),
                if m.english {
                    "Modified (unix)"
                } else {
                    "Изменён (unix)"
                },
                e.modified
            ));
        }
    });
    refresh
}

fn open_local_terminal(app: &mut TerminalApp, ctx: &egui::Context, dir: &Path) -> Result<()> {
    let profile = crate::profile::Profile::Default;
    let pane =
        crate::pane::Pane::open(ctx, app.serial + 1, profile, dir.to_path_buf(), &app.prompt)?;
    app.serial += 1;
    app.current = app.tabs.len();
    app.tabs.push(Tab::new(pane));
    app.reveal = true;
    Ok(())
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
    if m.queue.is_empty() {
        return;
    }
    let ink = design::Ink::of(ui);
    reference::panel(ui, true).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal_wrapped(|ui| {
            reference::section(
                ui,
                &format!(
                    "{} ({})",
                    if m.english {
                        "Transfers"
                    } else {
                        "Очередь передач"
                    },
                    m.queue.len()
                ),
            );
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
                            TransferState::Active => ink.link,
                            TransferState::Done => ink.accent,
                            TransferState::Failed(_) => ink.danger,
                            TransferState::Cancelled => ink.subtle,
                            TransferState::Queued => ink.muted,
                        };
                        ui.colored_label(color, t.kind);
                        ui.label(RichText::new(short_path(&t.from)).small());
                        ui.weak("→");
                        ui.label(RichText::new(short_path(&t.to)).small());
                        if t.state == TransferState::Active && t.total > 0 {
                            let fraction =
                                (t.transferred as f32 / t.total.max(1) as f32).clamp(0., 1.);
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
                            let paused = t.pause.load(Ordering::Relaxed);
                            if paused {
                                ui.colored_label(
                                    ink.warn,
                                    if m.english { "paused" } else { "пауза" },
                                );
                            }
                            if ui
                                .small_button(if paused {
                                    if m.english {
                                        "Resume"
                                    } else {
                                        "Продолжить"
                                    }
                                } else if m.english {
                                    "Pause"
                                } else {
                                    "Пауза"
                                })
                                .clicked()
                            {
                                t.pause.store(!paused, Ordering::Relaxed);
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

    #[test]
    fn range_and_toggle_selection() {
        let visible: Vec<String> = ["a", "b", "c", "d"]
            .iter()
            .map(|s| (*s).to_owned())
            .collect();
        let mut selected = vec!["a".to_owned()];
        range_selection("a", "c", &visible, &mut selected);
        assert_eq!(selected, vec!["a", "b", "c"]);
        range_selection("c", "a", &visible, &mut selected);
        assert_eq!(selected, vec!["a", "b", "c"]);
        toggle_selection("b", &mut selected);
        assert_eq!(selected, vec!["a", "c"]);
        toggle_selection("b", &mut selected);
        assert_eq!(selected, vec!["a", "c", "b"]);
    }

    #[test]
    fn saved_state_has_no_credentials() {
        let mut state = SavedState {
            local_path: "/home/user/Documents".into(),
            host_id: 7,
            show_hidden: Some(false),
            split_ratio: Some(0.4),
            ..Default::default()
        };
        state.remote_paths.insert("7".into(), "/srv/app".into());
        let json = serde_json::to_string(&state).unwrap();
        assert!(json.contains("/srv/app"));
        for secret in ["password", "passphrase", "secret", "private_key"] {
            assert!(!json.to_lowercase().contains(secret));
        }
        let decoded: SavedState = serde_json::from_str(&json).unwrap();
        assert_eq!(
            decoded.remote_paths.get("7").map(String::as_str),
            Some("/srv/app")
        );
        assert_eq!(decoded.split_ratio, Some(0.4));
    }

    #[test]
    fn local_start_defaults_outside_process_directory() {
        let start = default_local_dir();
        let cwd = std::env::current_dir().unwrap_or_default();
        assert_ne!(
            start, cwd,
            "SFTP must not open in the installation/build folder"
        );
        if let Some(home) = user_home() {
            assert!(start == home || start == home.join("Documents"));
        }
    }

    #[test]
    fn columns_shrink_gracefully() {
        let (time, kind, first) = first_column_width(320., true);
        assert!(!time);
        assert!(!kind);
        assert!(first >= 120.);
        let (time, kind, first) = first_column_width(900., true);
        assert!(time);
        assert!(kind);
        assert!(first > 200.);
    }

    #[test]
    fn remote_input_paths_are_validated() {
        assert!(resolve_local_path("~").is_ok() || user_home().is_none());
        assert!(resolve_local_path("   ").is_err());
    }

    /// Regression: ssh::load() strips vault secrets, so the connect card must
    /// hydrate the chosen host with ssh::find() before checking whether a
    /// saved password is present (previously it reported "not saved" falsely).
    #[test]
    fn sftp_auth_snapshot_is_hydrated_from_vault() {
        let source = include_str!("sftp.rs");
        assert!(source.contains("crate::ssh::find(id)"));
        let bare = concat!("let snapshot = m.hosts[", "m.chosen_host].clone();");
        assert!(!source.contains(bare));
        assert!(source.contains("sftp_auth_summary(m)"));
    }
}
