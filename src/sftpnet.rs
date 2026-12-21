//! Нативный SSH/SFTP-клиент (russh + russh-sftp): не требует внешних
//! бинарников OpenSSH и работает одинаково на Linux, Windows и macOS.
//!
//! Безопасность:
//! * отпечаток хоста проверяется по TOFU-хранилищу `known-hosts` в каталоге
//!   конфигурации; несовпадение — отказ соединения (защита от MITM);
//! * секреты не попадают в логи; пароли передаются только в канал аутентификации.
//!
//! Все операции асинхронные (tokio). Графический интерфейс общается с
//! выделенным воркером каналами `std::sync::mpsc` и никогда не блокируется.
use crate::ssh::AuthMethod;
use anyhow::{anyhow, bail, ensure, Context, Result};
use russh::client::{Handle, Handler};
use russh::keys::{PrivateKey, PrivateKeyWithHashAlg};
use russh_sftp::client::SftpSession;
use russh_sftp::protocol::FileAttributes;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

pub const KNOWN_HOSTS_FILE: &str = "known-hosts";

/// Параметры соединения из сохранённого профиля.
#[derive(Clone, Debug)]
pub struct ConnectParams {
    pub host: String,
    pub port: u16,
    pub user: String,
    pub auth: Auth,
    pub timeout_secs: u32,
    pub keepalive_secs: u32,
}

#[derive(Clone, Debug)]
pub enum Auth {
    Password(String),
    Key {
        path: String,
        passphrase: Option<String>,
    },
    Agent,
}

impl Auth {
    pub fn from_saved(
        method: AuthMethod,
        password: &str,
        identity: &str,
        passphrase: &str,
    ) -> Self {
        match method {
            AuthMethod::Password => Self::Password(password.to_owned()),
            AuthMethod::Agent => Self::Agent,
            AuthMethod::Key => Self::Key {
                path: identity.to_owned(),
                passphrase: (!passphrase.is_empty()).then(|| passphrase.to_owned()),
            },
        }
    }
}

/// Запись TOFU-хранилища.
#[derive(Clone, Debug, PartialEq)]
pub struct HostKeyRecord {
    pub host: String, // "host:port"
    pub fingerprint: String,
}

/// TOFU-хранилище отпечатков хостов.
pub struct KnownHosts {
    records: Vec<HostKeyRecord>,
    path: PathBuf,
    /// Хосты, принятые впервые в этой сессии (для уведомления пользователя).
    pub newly_accepted: Vec<String>,
}

impl KnownHosts {
    pub fn load() -> Result<Self> {
        let path = xterm_core::platform::config_root()?.join(KNOWN_HOSTS_FILE);
        let records = match std::fs::read_to_string(&path) {
            Ok(text) => text
                .lines()
                .filter_map(|l| {
                    let mut parts = l.split_whitespace();
                    Some(HostKeyRecord {
                        host: parts.next()?.to_owned(),
                        fingerprint: parts.next()?.to_owned(),
                    })
                })
                .collect(),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Vec::new(),
            Err(e) => return Err(e).context("Не удалось прочитать known-hosts"),
        };
        Ok(Self {
            records,
            path,
            newly_accepted: Vec::new(),
        })
    }

    #[cfg(test)]
    fn from_records(records: Vec<HostKeyRecord>) -> Self {
        Self {
            records,
            path: std::env::temp_dir().join("xterm-known-hosts-test"),
            newly_accepted: Vec::new(),
        }
    }

    pub fn check(&mut self, host: &str, fingerprint: &str) -> Result<HostKeyDecision> {
        let known = self.records.iter().find(|r| r.host == host);
        match known {
            Some(record) => {
                if record.fingerprint == fingerprint {
                    Ok(HostKeyDecision::Known)
                } else {
                    Ok(HostKeyDecision::Mismatch {
                        expected: record.fingerprint.clone(),
                        actual: fingerprint.to_owned(),
                    })
                }
            }
            None => {
                self.records.push(HostKeyRecord {
                    host: host.to_owned(),
                    fingerprint: fingerprint.to_owned(),
                });
                self.newly_accepted.push(host.to_owned());
                self.persist()?;
                Ok(HostKeyDecision::Accepted)
            }
        }
    }

    fn persist(&self) -> Result<()> {
        let mut text = String::new();
        for r in &self.records {
            text.push_str(&format!("{} {}\n", r.host, r.fingerprint));
        }
        crate::session::atomic(&self.path, text.as_bytes())
    }

    /// Забыть запись (действие пользователя в SSH-диалоге).
    #[allow(dead_code)] // используется тестами и SSH-диалогом
    pub fn forget(&mut self, host: &str) -> Result<()> {
        self.records.retain(|r| r.host != host);
        self.persist()
    }
}

pub enum HostKeyDecision {
    Known,
    Accepted,
    Mismatch { expected: String, actual: String },
}

/// Fingerprint отпечатка публичного ключа сервера (SHA256, формат OpenSSH).
pub fn safe_component(name: &str) -> bool {
    !matches!(name, "" | "." | "..")
        && !name.contains(['/', '\\', ':', '\0'])
        && !name.chars().any(char::is_control)
}
fn fingerprint(key: &russh::keys::PublicKey) -> String {
    key.fingerprint(russh::keys::HashAlg::Sha256).to_string()
}

struct ClientHandler {
    host_key: String, // "host:port"
    known_hosts: Arc<std::sync::Mutex<KnownHosts>>,
}

impl Handler for ClientHandler {
    type Error = anyhow::Error;

    async fn check_server_key(
        &mut self,
        server_public_key: &russh::keys::PublicKey,
    ) -> Result<bool, Self::Error> {
        let fp = fingerprint(server_public_key);
        let mut store = self
            .known_hosts
            .lock()
            .map_err(|_| anyhow!("known-hosts заблокирован"))?;
        match store.check(&self.host_key, &fp)? {
            HostKeyDecision::Known | HostKeyDecision::Accepted => Ok(true),
            HostKeyDecision::Mismatch { expected, actual } => {
                xterm_core::platform::log_diagnostic(
                    "ssh.hostkey",
                    &format!(
                        "mismatch for {} expected={} actual={}",
                        self.host_key, expected, actual
                    ),
                );
                bail!(
                    "Отпечаток хоста {} изменился! Возможна атака «человек посередине» \
                     или переустановка сервера. Ожидаемый: {} · фактический: {}",
                    self.host_key,
                    expected,
                    actual
                );
            }
        }
    }
}

/// Активное SSH-соединение с SFTP-подсистемой.
/// Wait while a transfer is paused; cancellation exits promptly.
async fn pause_gate(pause: &AtomicBool, cancel: &AtomicBool) -> Result<()> {
    while pause.load(Ordering::Relaxed) {
        if cancel.load(Ordering::Relaxed) {
            bail!("Передача отменена");
        }
        tokio::time::sleep(std::time::Duration::from_millis(80)).await;
    }
    ensure!(!cancel.load(Ordering::Relaxed), "Передача отменена");
    Ok(())
}

pub struct Client {
    session: Handle<ClientHandler>,
    sftp: Option<SftpSession>,
}

fn error_text(e: &impl std::fmt::Display) -> String {
    format!("{e}")
}

fn private_key_path(path: &str) -> Result<String> {
    ensure!(!path.trim().is_empty(),"No private key selected. Edit the SSH host and choose a private key or another authentication method.");
    let resolved = expand_home(path)?;
    let file = Path::new(&resolved);
    ensure!(
        file.is_absolute(),
        "SFTP needs an absolute private key path or ~/… . Edit the SSH host."
    );
    let meta=std::fs::metadata(file).with_context(||format!("Cannot access SSH private key at {resolved}. Check the saved host path and permissions"))?;
    ensure!(
        meta.is_file(),
        "SSH identity must be a private key file, not a directory: {resolved}"
    );
    Ok(resolved)
}
#[test]
fn sftp_identity_diagnostics() {
    assert!(private_key_path("")
        .unwrap_err()
        .to_string()
        .contains("No private key"));
    let dir = std::env::temp_dir();
    assert!(private_key_path(&dir.to_string_lossy())
        .unwrap_err()
        .to_string()
        .contains("directory"));
    let missing = dir.join(format!("0xterm-missing-{}", std::process::id()));
    assert!(private_key_path(&missing.to_string_lossy())
        .unwrap_err()
        .to_string()
        .contains("Cannot access SSH private key"));
}
impl Client {
    /// Подключиться и открыть SFTP-подсистему.
    pub async fn connect(
        params: &ConnectParams,
        known_hosts: Arc<std::sync::Mutex<KnownHosts>>,
    ) -> Result<Self> {
        ensure!(!params.host.trim().is_empty(), "Не указан хост");
        ensure!(params.user.chars().count() <= 64, "Слишком длинный логин");
        let identity = match &params.auth {
            Auth::Key { path, .. } => Some(private_key_path(path)?),
            _ => None,
        };
        let config = russh::client::Config {
            inactivity_timeout: None,
            keepalive_interval: if params.keepalive_secs > 0 {
                Some(std::time::Duration::from_secs(params.keepalive_secs as u64))
            } else {
                None
            },
            keepalive_max: 3,
            ..Default::default()
        };
        let host_key = format!("{}:{}", params.host, params.port);
        let handler = ClientHandler {
            host_key: host_key.clone(),
            known_hosts,
        };
        let connect =
            russh::client::connect(Arc::new(config), (params.host.trim(), params.port), handler);
        let session = tokio::time::timeout(
            std::time::Duration::from_secs(params.timeout_secs.max(1) as u64),
            connect,
        )
        .await
        .map_err(|_| {
            anyhow!(
                "Таймаут подключения к {}:{} — проверьте адрес и доступность",
                params.host,
                params.port
            )
        })?
        .map_err(|e| {
            anyhow!(
                "Не удалось подключиться к {}: {}: {}",
                params.host,
                params.port,
                e
            )
        })?;

        let mut session = session;
        match &params.auth {
            Auth::Password(password) => {
                let result = session
                    .authenticate_password(params.user.trim(), password)
                    .await
                    .map_err(|e| anyhow!("Ошибка аутентификации: {}", error_text(&e)))?;
                ensure!(result.success(), "Неверный пароль или логин");
            }
            Auth::Key { path, passphrase } => {
                let resolved = identity.context("No SFTP identity")?;
                let key: PrivateKey =
                    russh::keys::load_secret_key(&resolved, passphrase.as_deref()).map_err(
                        |e| {
                            anyhow!(
                        "Не удалось загрузить ключ {}: {} (для зашифрованного ключа нужна фраза)",
                        path,
                        e
                    )
                        },
                    )?;
                let hash = session
                    .best_supported_rsa_hash()
                    .await
                    .map_err(|e| anyhow!("Согласование хеша: {}", error_text(&e)))?
                    .flatten();
                let result = session
                    .authenticate_publickey(
                        params.user.trim(),
                        PrivateKeyWithHashAlg::new(Arc::new(key), hash),
                    )
                    .await
                    .map_err(|e| anyhow!("Ошибка аутентификации: {}", error_text(&e)))?;
                ensure!(result.success(), "Сервер отклонил ключ {}", path);
            }
            Auth::Agent => {
                // Unix: агент через SSH_AUTH_SOCK (Unix-сокет).
                // Windows: сначала официальный OpenSSH Agent (именованный
                // канал), затем Pageant. Типы потоков различаются, поэтому
                // каждая платформа использует свой поток аутентификации.
                #[cfg(unix)]
                {
                    let mut agent = russh::keys::agent::client::AgentClient::connect_env()
                        .await
                        .map_err(|_| {
                            anyhow!(
                                "SSH-агент недоступен (SSH_AUTH_SOCK не задан или сокет закрыт)"
                            )
                        })?;
                    agent_auth_flow(&mut agent, &mut session, params).await?;
                }
                #[cfg(windows)]
                {
                    let pipe_path = "\\.\\pipe\\openssh-ssh-agent";
                    match russh::keys::agent::client::AgentClient::connect_named_pipe(pipe_path)
                        .await
                    {
                        Ok(mut agent) => {
                            agent_auth_flow(&mut agent, &mut session, params).await?;
                        }
                        Err(_) => {
                            let mut agent =
                                russh::keys::agent::client::AgentClient::connect_pageant().await;
                            agent_auth_flow(&mut agent, &mut session, params).await?;
                        }
                    }
                }
            }
        }
        // Открыть SFTP.
        let channel = session
            .channel_open_session()
            .await
            .map_err(|e| anyhow!("Не удалось открыть канал: {}", error_text(&e)))?;
        channel
            .request_subsystem(true, "sftp")
            .await
            .context("Request SFTP subsystem")?;
        let sftp = SftpSession::new(channel.into_stream())
            .await
            .map_err(|e| anyhow!("SFTP-подсистема недоступна: {e}"))?;
        xterm_core::platform::log_diagnostic(
            "ssh.connect",
            &format!("connected host={}", host_key),
        );
        Ok(Self {
            session,
            sftp: Some(sftp),
        })
    }

    /// Отдельная SFTP-подсистема (для параллельных передач).
    pub async fn sftp_new(&self) -> Result<SftpSession> {
        let channel = self
            .session
            .channel_open_session()
            .await
            .map_err(|e| anyhow!("Не удалось открыть канал: {}", error_text(&e)))?;
        channel
            .request_subsystem(true, "sftp")
            .await
            .context("Request transfer subsystem")?;
        SftpSession::new(channel.into_stream())
            .await
            .map_err(|e| anyhow!("SFTP-подсистема недоступна: {e}"))
    }

    /// Домашний каталог удалённого пользователя.
    pub async fn home(&self) -> Result<String> {
        let sftp = self.sftp.as_ref().context("SFTP не открыт")?;
        sftp.canonicalize(".")
            .await
            .map_err(|e| anyhow!("Не удалось определить каталог: {e}"))
    }

    pub async fn list(&self, path: &str) -> Result<Vec<RemoteEntry>> {
        let sftp = self.sftp.as_ref().context("SFTP не открыт")?;
        let mut out = Vec::new();
        let entries = sftp
            .read_dir(path)
            .await
            .map_err(|e| anyhow!("Не удалось прочитать {path}: {e}"))?;
        for entry in entries {
            if !safe_component(&entry.file_name()) {
                continue;
            }
            let meta = entry.metadata();
            out.push(RemoteEntry {
                name: entry.file_name(),
                is_dir: meta.is_dir(),
                is_link: meta.is_symlink(),
                size: meta.len(),
                mode: meta.permissions.unwrap_or(0) & 0o7777,
                modified: meta.modified().ok().map(system_time_to_secs).unwrap_or(0),
            });
        }
        Ok(out)
    }

    pub async fn metadata(&self, path: &str) -> Result<FileAttributes> {
        let sftp = self.sftp.as_ref().context("SFTP не открыт")?;
        sftp.metadata(path)
            .await
            .map_err(|e| anyhow!("Нет данных о {path}: {e}"))
    }

    pub async fn mkdir(&self, path: &str) -> Result<()> {
        let sftp = self.sftp.as_ref().context("SFTP не открыт")?;
        sftp.create_dir(path)
            .await
            .map_err(|e| anyhow!("Не удалось создать каталог {path}: {e}"))
    }

    pub async fn rename(&self, from: &str, to: &str) -> Result<()> {
        let sftp = self.sftp.as_ref().context("SFTP не открыт")?;
        sftp.rename(from, to)
            .await
            .map_err(|e| anyhow!("Не удалось переименовать {from}: {e}"))
    }

    pub async fn remove_file(&self, path: &str) -> Result<()> {
        let sftp = self.sftp.as_ref().context("SFTP не открыт")?;
        sftp.remove_file(path)
            .await
            .map_err(|e| anyhow!("Не удалось удалить {path}: {e}"))
    }

    pub async fn remove_dir(&self, path: &str) -> Result<()> {
        let sftp = self.sftp.as_ref().context("SFTP не открыт")?;
        sftp.remove_dir(path)
            .await
            .map_err(|e| anyhow!("Не удалось удалить каталог {path}: {e}"))
    }

    /// Рекурсивное удаление (файлы и каталоги). Рекурсия через Box::pin —
    /// глубина каталогов неизвестна заранее.
    pub fn remove_recursive<'a>(
        &'a self,
        path: &'a str,
        is_dir: bool,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<()>> + Send + 'a>> {
        Box::pin(async move {
            if !is_dir {
                return self.remove_file(path).await;
            }
            for entry in self.list(path).await? {
                let child = format!("{}/{}", path.trim_end_matches('/'), entry.name);
                self.remove_recursive(&child, entry.is_dir).await?;
            }
            self.remove_dir(path).await
        })
    }

    /// Скачать файл с прогрессом (передано, всего) и проверкой размера.
    /// `pause` приостанавливает передачу между блоками; отмена во время
    /// паузы немедленно завершает операцию.
    #[allow(clippy::too_many_arguments)]
    pub async fn download(
        &self,
        sftp: &SftpSession,
        remote: &str,
        local: &Path,
        cancel: &AtomicBool,
        pause: &AtomicBool,
        progress: &(dyn Fn(u64, u64) + Send + Sync),
        overwrite: bool,
    ) -> Result<()> {
        let meta = self.metadata(remote).await?;
        let total = meta.len();
        if meta.is_dir() {
            bail!("{remote} — каталог, скачивание каталога выполняется рекурсивно");
        }
        let mut file = sftp
            .open(remote)
            .await
            .map_err(|e| anyhow!("Не удалось открыть {remote}: {e}"))?;
        if let Some(parent) = local.parent() {
            std::fs::create_dir_all(parent)
                .with_context(|| format!("Не удалось создать каталог {}", parent.display()))?;
        }
        let mut random = [0u8; 16];
        getrandom::fill(&mut random)?;
        let tmp =
            local.with_file_name(format!(".0xterm-{:032x}.part", u128::from_le_bytes(random)));
        let mut options = std::fs::OpenOptions::new();
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let mut local_file = options
            .create_new(true)
            .write(true)
            .open(&tmp)
            .with_context(|| format!("Не удалось создать {}", local.display()))?;
        let mut buffer = vec![0u8; 128 * 1024];
        let mut transferred: u64 = 0;
        use std::io::Write as _;
        use tokio::io::AsyncReadExt;
        loop {
            if let Err(e) = pause_gate(pause, cancel).await {
                drop(local_file);
                let _ = std::fs::remove_file(&tmp);
                return Err(e);
            }
            if cancel.load(Ordering::Relaxed) {
                drop(local_file);
                let _ = std::fs::remove_file(&tmp);
                bail!("Передача отменена");
            }
            let read = file
                .read(&mut buffer)
                .await
                .map_err(|e| anyhow!("Ошибка чтения {remote}: {e}"))?;
            if read == 0 {
                break;
            }
            local_file
                .write_all(&buffer[..read])
                .with_context(|| format!("Ошибка записи {}", local.display()))?;
            transferred += read as u64;
            progress(transferred, total);
        }
        local_file.sync_all()?;
        drop(local_file);
        // Целостность: сравнение размеров (SFTP-записи подтверждаются
        // сервером покомандно).
        ensure!(
            transferred == total,
            "Размер не совпал: получено {transferred} из {total}"
        );
        if overwrite {
            std::fs::rename(&tmp, local)?;
        } else {
            // A destination created after the listing must not be overwritten.
            let result = std::fs::hard_link(&tmp, local);
            let _ = std::fs::remove_file(&tmp);
            result?;
        }
        Ok(())
    }

    /// Загрузить файл с прогрессом и проверкой размера.
    #[allow(clippy::too_many_arguments)]
    pub async fn upload(
        &self,
        sftp: &SftpSession,
        local: &Path,
        remote: &str,
        cancel: &AtomicBool,
        pause: &AtomicBool,
        progress: &(dyn Fn(u64, u64) + Send + Sync),
        overwrite: bool,
    ) -> Result<()> {
        let mut local_file = std::fs::File::open(local)
            .with_context(|| format!("Не удалось открыть {}", local.display()))?;
        let total = local_file.metadata()?.len();
        let mut random = [0u8; 16];
        getrandom::fill(&mut random)?;
        let tmp = format!("{remote}.{:032x}.part", u128::from_le_bytes(random));
        let mut file = sftp
            .open_with_flags(
                tmp.as_str(),
                russh_sftp::protocol::OpenFlags::CREATE
                    | russh_sftp::protocol::OpenFlags::WRITE
                    | russh_sftp::protocol::OpenFlags::EXCLUDE,
            )
            .await
            .map_err(|e| anyhow!("Не удалось создать {remote}: {e}"))?;
        let mut buffer = vec![0u8; 128 * 1024];
        let mut transferred: u64 = 0;
        use tokio::io::AsyncWriteExt;
        let result: Result<()> = async {
            loop {
                pause_gate(pause, cancel).await?;
                if cancel.load(Ordering::Relaxed) {
                    file.shutdown().await.ok();

                    bail!("Передача отменена");
                }
                let read = local_file.read(&mut buffer)?;
                if read == 0 {
                    break;
                }
                file.write_all(&buffer[..read])
                    .await
                    .map_err(|e| anyhow!("Ошибка записи {remote}: {e}"))?;
                transferred += read as u64;
                progress(transferred, total);
            }
            file.flush().await?;
            file.shutdown().await?;
            ensure!(
                transferred == total,
                "Размер не совпал: отправлено {transferred} из {total}"
            );
            ensure!(!cancel.load(Ordering::Relaxed), "Transfer cancelled");
            ensure!(
                sftp.metadata(tmp.as_str()).await?.len() == total,
                "Server reported a different size"
            );
            if sftp.try_exists(remote).await? {
                ensure!(overwrite, "Destination already exists");
                let attrs = sftp.symlink_metadata(remote).await?;
                ensure!(
                    !attrs.is_dir() && !attrs.is_symlink(),
                    "Refusing to overwrite a directory or link"
                );
                // SFTP v3 rename cannot portably replace a destination. Retain
                // the old data until the completed upload has been installed.
                let backup = format!("{tmp}.original");
                sftp.rename(remote, backup.as_str()).await?;
                if let Err(e) = sftp.rename(tmp.as_str(), remote).await {
                    sftp.rename(backup.as_str(), remote)
                        .await
                        .with_context(|| format!("Restore original from {backup}"))?;
                    return Err(e.into());
                }
                sftp.remove_file(backup.as_str())
                    .await
                    .with_context(|| format!("Upload complete. Original remains at {backup}"))?;
            } else {
                sftp.rename(tmp.as_str(), remote).await?;
            }
            Ok(())
        }
        .await;
        if result.is_err() {
            let _ = sftp.remove_file(tmp.as_str()).await;
        }
        result
    }

    /// Рекурсивная передача каталога (в одном направлении).
    #[allow(clippy::too_many_arguments)]
    pub fn download_dir<'a>(
        &'a self,
        sftp: &'a SftpSession,
        remote: &'a str,
        local: &'a Path,
        cancel: &'a AtomicBool,
        pause: &'a AtomicBool,
        progress: &'a (dyn Fn(u64, u64) + Send + Sync),
        overwrite: bool,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<()>> + Send + 'a>> {
        Box::pin(async move {
            ensure!(!local.is_symlink(), "Refusing to follow directory symlink");
            std::fs::create_dir_all(local)?;
            for entry in self.list(remote).await? {
                pause_gate(pause, cancel).await?;
                if cancel.load(Ordering::Relaxed) {
                    bail!("Передача отменена");
                }
                let child_remote = format!("{}/{}", remote.trim_end_matches('/'), entry.name);
                let child_local = local.join(&entry.name);
                if entry.is_dir {
                    self.download_dir(
                        sftp,
                        &child_remote,
                        &child_local,
                        cancel,
                        pause,
                        progress,
                        overwrite,
                    )
                    .await?;
                } else {
                    self.download(
                        sftp,
                        &child_remote,
                        &child_local,
                        cancel,
                        pause,
                        progress,
                        overwrite,
                    )
                    .await?;
                }
            }
            Ok(())
        })
    }

    #[allow(clippy::too_many_arguments)]
    pub fn upload_dir<'a>(
        &'a self,
        sftp: &'a SftpSession,
        local: &'a Path,
        remote: &'a str,
        cancel: &'a AtomicBool,
        pause: &'a AtomicBool,
        progress: &'a (dyn Fn(u64, u64) + Send + Sync),
        overwrite: bool,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<()>> + Send + 'a>> {
        Box::pin(async move {
            if sftp.try_exists(remote).await? {
                ensure!(
                    sftp.symlink_metadata(remote).await?.is_dir(),
                    "Destination must be a directory"
                );
            } else {
                self.mkdir(remote).await?;
            }
            for entry in std::fs::read_dir(local)
                .with_context(|| format!("Не удалось прочитать {}", local.display()))?
            {
                pause_gate(pause, cancel).await?;
                if cancel.load(Ordering::Relaxed) {
                    bail!("Передача отменена");
                }
                let entry = entry?;
                if entry.file_type()?.is_symlink() {
                    continue;
                }
                let child_local = entry.path();
                let child_remote = format!(
                    "{}/{}",
                    remote.trim_end_matches('/'),
                    entry.file_name().to_string_lossy()
                );
                if entry.file_type()?.is_dir() {
                    self.upload_dir(
                        sftp,
                        &child_local,
                        &child_remote,
                        cancel,
                        pause,
                        progress,
                        overwrite,
                    )
                    .await?;
                } else {
                    self.upload(
                        sftp,
                        &child_local,
                        &child_remote,
                        cancel,
                        pause,
                        progress,
                        overwrite,
                    )
                    .await?;
                }
            }
            Ok(())
        })
    }

    /// Деплой публичного ключа в authorized_keys (без дубликатов).
    pub async fn deploy_public_key(&self, public_key_text: &str) -> Result<String> {
        let sftp = self.sftp.as_ref().context("SFTP не открыт")?;
        let home = self.home().await?;
        ensure!(
            public_key_text.trim().starts_with("ssh-")
                || public_key_text.trim().starts_with("ecdsa-")
                || public_key_text.trim().starts_with("sk-"),
            "Строка не похожа на публичный ключ OpenSSH"
        );
        let dir = format!("{home}/.ssh");
        let path = format!("{dir}/authorized_keys");
        let existing = match sftp.read(&path).await {
            Ok(bytes) => String::from_utf8_lossy(&bytes).into_owned(),
            Err(_) => String::new(),
        };
        let line = public_key_text.trim();
        if existing.lines().any(|l| l.trim() == line) {
            return Ok("Ключ уже есть в authorized_keys".into());
        }
        sftp.create_dir(&dir).await.ok(); // может уже существовать
        let mut new_text = existing.clone();
        if !new_text.is_empty() && !new_text.ends_with('\n') {
            new_text.push('\n');
        }
        new_text.push_str(line);
        new_text.push('\n');
        sftp.write(&path, new_text.as_bytes())
            .await
            .map_err(|e| anyhow!("Не удалось записать {path}: {e}"))?;
        Ok(format!("Ключ добавлен в {path}"))
    }

    pub async fn disconnect(&self) {
        let _ = self
            .session
            .disconnect(russh::Disconnect::ByApplication, "bye", "en")
            .await;
    }
}

/// Аутентификация через SSH-агент: перебор ключей агента.
/// Generic поверх конкретного типа потока (Unix-сокет / именованный канал /
/// Pageant).
async fn agent_auth_flow<S>(
    agent: &mut russh::keys::agent::client::AgentClient<S>,
    session: &mut russh::client::Handle<impl Handler>,
    params: &ConnectParams,
) -> Result<()>
where
    S: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin + Send + 'static,
{
    let identities = agent
        .request_identities()
        .await
        .map_err(|e| anyhow!("Агент не отдал ключи: {}", error_text(&e)))?;
    ensure!(!identities.is_empty(), "В SSH-агенте нет ключей");
    let mut last_error = String::from("нет попыток");
    for identity in identities {
        match session
            .authenticate_publickey_with(params.user.trim(), identity, None, agent)
            .await
        {
            Ok(answer) if answer.success() => return Ok(()),
            Ok(_) => continue,
            Err(e) => last_error = error_text(&e),
        }
    }
    bail!("Ни один ключ агента не подошёл: {last_error}")
}

fn system_time_to_secs(t: std::time::SystemTime) -> u64 {
    t.duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

pub fn expand_home(path: &str) -> Result<String> {
    if let Some(rest) = path.strip_prefix("~/") {
        let home = std::env::var_os("HOME")
            .or_else(|| std::env::var_os("USERPROFILE"))
            .context("Не удалось определить домашний каталог")?;
        return Ok(Path::new(&home).join(rest).display().to_string());
    }
    Ok(path.to_owned())
}

/// Запись о файле на удалённой стороне.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct RemoteEntry {
    pub name: String,
    pub is_dir: bool,
    pub is_link: bool,
    pub size: u64,
    pub mode: u32,
    pub modified: u64,
}

impl RemoteEntry {
    pub fn permissions_text(&self) -> String {
        format!("{:04o}", self.mode)
    }
}

/// Локальная запись для панели файлов.
#[derive(Clone, Debug, PartialEq)]
pub struct LocalEntry {
    pub name: String,
    pub is_dir: bool,
    pub size: u64,
    pub modified: u64,
}

pub fn list_local(path: &Path) -> Result<Vec<LocalEntry>> {
    let mut out = Vec::new();
    for entry in std::fs::read_dir(path)
        .with_context(|| format!("Не удалось прочитать {}", path.display()))?
    {
        let entry = entry?;
        let (is_dir, size, modified) = match entry
            .metadata()
            .or_else(|_| std::fs::metadata(entry.path()))
        {
            Ok(meta) => (
                meta.is_dir(),
                meta.len(),
                meta.modified().map(system_time_to_secs).unwrap_or(0),
            ),
            Err(_) => (false, 0, 0),
        };
        out.push(LocalEntry {
            name: entry.file_name().to_string_lossy().into_owned(),
            is_dir,
            size,
            modified,
        });
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ssh::AuthMethod;

    #[test]
    fn tofu_known_accepted_and_mismatch() {
        let mut store = KnownHosts::from_records(vec![HostKeyRecord {
            host: "server:22".into(),
            fingerprint: "SHA256:abc".into(),
        }]);
        assert!(matches!(
            store.check("server:22", "SHA256:abc").unwrap(),
            HostKeyDecision::Known
        ));
        assert!(matches!(
            store.check("server:22", "SHA256:xyz").unwrap(),
            HostKeyDecision::Mismatch { .. }
        ));
        // Новый хост — принять и запомнить.
        assert!(matches!(
            store.check("other:2200", "SHA256:def").unwrap(),
            HostKeyDecision::Accepted
        ));
        assert_eq!(store.newly_accepted, vec!["other:2200".to_string()]);
        // Забыть — снова неизвестен.
        store.forget("other:2200").unwrap();
        assert!(store.records.iter().all(|r| r.host != "other:2200"));
    }

    #[test]
    fn auth_from_saved_profiles() {
        let a = Auth::from_saved(AuthMethod::Password, "secret", "", "");
        assert!(matches!(a, Auth::Password(p) if p == "secret"));
        let a = Auth::from_saved(AuthMethod::Key, "", "/home/u/key", "phrase");
        match a {
            Auth::Key { path, passphrase } => {
                assert_eq!(path, "/home/u/key");
                assert_eq!(passphrase.as_deref(), Some("phrase"));
            }
            _ => panic!("key auth expected"),
        }
        let a = Auth::from_saved(AuthMethod::Agent, "", "", "");
        assert!(matches!(a, Auth::Agent));
    }

    #[cfg(unix)]
    #[test]
    fn home_expansion() {
        std::env::set_var("HOME", "/home/test-user");
        assert_eq!(
            expand_home("~/.ssh/id_ed25519").unwrap(),
            "/home/test-user/.ssh/id_ed25519"
        );
        assert_eq!(expand_home("/abs/path").unwrap(), "/abs/path");
    }

    #[test]
    fn expand_absolute_passes_through() {
        assert_eq!(expand_home("/abs/path").unwrap(), "/abs/path");
        assert_eq!(expand_home("relative").unwrap(), "relative");
        assert_eq!(expand_home("C:\\abs\\path").unwrap(), "C:\\abs\\path");
    }
}
