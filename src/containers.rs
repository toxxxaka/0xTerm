//! Управление контейнерами Docker и Podman поверх CLI движка.
//!
//! Все вызовы идут через [`crate::exec`]: единое обнаружение исполняемых
//! файлов и категоризированные ошибки. Пользовательские строки никогда не
//! проходят через оболочку — только аргументы процесса.
//!
//! Асинхронность: длинные операции выполняются в фоновом потоке и отдают
//! результат через `std::sync::mpsc::Receiver`, UI опрашивает его в кадре.

use crate::profile::{check_id, Engine};
use anyhow::{bail, ensure, Context, Result};
use serde::{Deserialize, Serialize};
use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver};

/// Состояние обнаруженного движка.
#[derive(Clone, Debug, PartialEq)]
pub struct EngineStatus {
    pub engine: Engine,
    pub program: Option<PathBuf>,
    pub client_version: String,
    /// Демон/сокет доступен (`version` вернул успех).
    pub server_ok: bool,
    /// Подсказка пользователю (сокет не найден, нет прав и т.п.).
    pub hint: Option<String>,
}

pub fn engine_status(engine: Engine) -> EngineStatus {
    let program = crate::exec::find(engine.bin()).ok();
    let (client_version, server_ok, hint) = match &program {
        None => (
            String::new(),
            false,
            Some(format!(
                "Исполняемый файл «{}» не найден. Установите движок или укажите путь в PATH",
                engine.bin()
            )),
        ),
        Some(program) => match crate::exec::run(program, &["version".as_ref()]) {
            Ok(out) if out.status.success() => {
                let text = String::from_utf8_lossy(&out.stdout);
                let version = text
                    .lines()
                    .find(|l| l.contains("version"))
                    .unwrap_or("version ?")
                    .trim()
                    .trim_end_matches(',')
                    .to_string();
                (
                    version,
                    true,
                    crate::exec::container_socket_hint(engine.bin()),
                )
            }
            Ok(out) => {
                let stderr = String::from_utf8_lossy(&out.stderr);
                let hint = crate::exec::container_socket_hint(engine.bin()).unwrap_or_else(|| {
                    format!(
                        "Движок отвечает ошибкой: {}",
                        stderr.chars().take(300).collect::<String>()
                    )
                });
                (
                    String::from_utf8_lossy(&out.stdout)
                        .lines()
                        .next()
                        .unwrap_or_default()
                        .to_string(),
                    false,
                    Some(hint),
                )
            }
            Err(e) => (String::new(), false, Some(format!("{e:#}"))),
        },
    };
    EngineStatus {
        engine,
        program,
        client_version,
        server_ok,
        hint,
    }
}

/// Доступные движки в порядке предпочтения (podman — без демона).
pub fn available_engines() -> Vec<EngineStatus> {
    [Engine::Podman, Engine::Docker]
        .into_iter()
        .map(engine_status)
        .collect()
}

/// Запустить длительную операцию в фоновом потоке.
pub fn spawn_job(
    name: &'static str,
    operation: impl FnOnce() -> Result<String> + Send + 'static,
) -> Receiver<Result<String>> {
    let (tx, rx) = channel();
    std::thread::Builder::new()
        .name(format!("xterm-container-{name}"))
        .spawn(move || {
            let result = operation();
            let _ = tx.send(result);
        })
        .context("spawn container job thread")
        .expect("thread spawn");
    rx
}

/// Контейнер в списке.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Container {
    pub id: String,
    pub name: String,
    pub image: String,
    pub state: String,
    pub status: String,
    pub ports: String,
    /// Метка xterm.session — контейнер, созданный 0xTerm.
    pub owned_by_xterm: bool,
}

/// Образ в списке.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Image {
    pub repository: String,
    pub tag: String,
    pub id: String,
    pub size: String,
}

fn engine() -> Result<(Engine, PathBuf)> {
    #[cfg(test)]
    if std::env::var("XTERM_DOCKER_FIXTURE").as_deref() == Ok("1") {
        return Ok((Engine::Docker, crate::exec::cached("docker")?));
    }
    let statuses = available_engines();
    if let Some(status) = statuses
        .iter()
        .find(|s| s.server_ok)
        .or_else(|| statuses.iter().find(|s| s.program.is_some()))
    {
        if let Some(program) = &status.program {
            return Ok((status.engine, program.clone()));
        }
    }
    bail!("Ни docker, ни podman не найдены. Установите контейнерный движок и повторите")
}

fn columns(line: &str) -> Vec<&str> {
    line.split('\t').map(|c| c.trim()).collect()
}

/// Разбор строки `ps --format` в структуру. `labels` — вывод фильтра
/// по метке xterm.session (полные ID с новой строки).
pub fn parse_ps_line(line: &str, labels: &str) -> Option<Container> {
    let parts = columns(line);
    if parts.len() < 6 {
        return None;
    }
    let id = parts[0].to_owned();
    let owned_by_xterm = labels.lines().any(|owned| owned.starts_with(&id));
    Some(Container {
        id,
        name: parts[1].to_string(),
        image: parts[2].to_string(),
        state: parts[3].to_string(),
        status: parts[4].to_string(),
        ports: parts[5].to_string(),
        owned_by_xterm,
    })
}

/// Список контейнеров (все, включая остановленные).
pub fn list_containers() -> Result<Vec<Container>> {
    let (engine, program) = engine()?;
    let out = crate::exec::run(
        &program,
        &[
            "ps".as_ref(),
            "-a".as_ref(),
            "--no-trunc".as_ref(),
            "--format".as_ref(),
            "{{.ID}}\t{{.Names}}\t{{.Image}}\t{{.State}}\t{{.Status}}\t{{.Ports}}".as_ref(),
        ],
    )
    .map_err(|e| e.context("Не удалось получить список контейнеров"))?;
    ensure!(
        out.status.success(),
        "{} ps: {}",
        engine.bin(),
        String::from_utf8_lossy(&out.stderr)
            .chars()
            .take(400)
            .collect::<String>()
    );
    let labels = owned_labels(&engine, &program);
    let text = String::from_utf8_lossy(&out.stdout);
    Ok(text
        .lines()
        .filter_map(|l| parse_ps_line(l, &labels))
        .collect())
}

/// ID контейнеров, созданных 0xTerm (метка xterm.session=1).
fn owned_labels(engine: &Engine, program: &Path) -> String {
    let Ok(out) = crate::exec::run(
        program,
        &[
            "ps".as_ref(),
            "-a".as_ref(),
            "--no-trunc".as_ref(),
            "--filter".as_ref(),
            "label=xterm.session=1".as_ref(),
            "--format".as_ref(),
            "{{.ID}}".as_ref(),
        ],
    ) else {
        return String::new();
    };
    if !out.status.success() {
        xterm_core::platform::log_diagnostic(
            "containers.list",
            &format!("{}: label filter failed", engine.bin()),
        );
        return String::new();
    }
    String::from_utf8_lossy(&out.stdout).into_owned()
}
/// Список образов.
pub fn list_images() -> Result<Vec<Image>> {
    let (engine, program) = engine()?;
    let out = crate::exec::run(
        &program,
        &[
            "images".as_ref(),
            "--format".as_ref(),
            "{{.Repository}}\t{{.Tag}}\t{{.ID}}\t{{.Size}}".as_ref(),
        ],
    )
    .map_err(|e| e.context("Не удалось получить список образов"))?;
    ensure!(
        out.status.success(),
        "{} images: {}",
        engine.bin(),
        String::from_utf8_lossy(&out.stderr)
            .chars()
            .take(400)
            .collect::<String>()
    );
    let text = String::from_utf8_lossy(&out.stdout);
    Ok(text
        .lines()
        .filter_map(|l| {
            let p = columns(l);
            if p.len() < 4 || p[0] == "<none>" {
                return None;
            }
            Some(Image {
                repository: p[0].to_string(),
                tag: p[1].to_string(),
                id: p[2].chars().take(12).collect(),
                size: p[3].to_string(),
            })
        })
        .collect())
}

/// Логи контейнера (последние `tail` строк).
pub fn logs(id: &str, tail: u32) -> Result<String> {
    let (engine, program) = engine()?;
    check_id(id)?;
    let tail_str = tail.to_string();
    let out = crate::exec::run(
        &program,
        &[
            "logs".as_ref(),
            "--tail".as_ref(),
            tail_str.as_ref(),
            id.as_ref(),
        ],
    )?;
    ensure!(
        out.status.success(),
        "{} logs: {}",
        engine.bin(),
        String::from_utf8_lossy(&out.stderr)
            .chars()
            .take(400)
            .collect::<String>()
    );
    Ok(format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    ))
}

/// Ресурсы контейнера (stats --no-stream). Возвращает строку статистики
/// или None, если движок её не отдаёт.
pub fn stats(id: &str) -> Result<Option<String>> {
    let (engine, program) = engine()?;
    check_id(id)?;
    let out = crate::exec::run(
        &program,
        &["stats".as_ref(), "--no-stream".as_ref(), id.as_ref()],
    );
    match out {
        Ok(out) if out.status.success() => {
            let text = String::from_utf8_lossy(&out.stdout).into_owned();
            Ok(text.lines().last().map(str::to_owned))
        }
        Ok(out) => {
            let stderr = String::from_utf8_lossy(&out.stderr);
            xterm_core::platform::log_diagnostic(
                "containers.stats",
                &format!(
                    "{}: {}",
                    engine.bin(),
                    stderr.chars().take(200).collect::<String>()
                ),
            );
            Ok(None)
        }
        Err(e) => Err(e),
    }
}

/// Краткая сводка inspect: состояние, образ, ip, маунты.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct InspectSummary {
    pub state: String,
    pub image: String,
    pub ip: String,
    pub ports: Vec<String>,
    pub mounts: Vec<String>,
    pub env: Vec<String>,
}

pub fn inspect_summary(id: &str) -> Result<InspectSummary> {
    let (engine, program) = engine()?;
    check_id(id)?;
    let out = crate::exec::run(&program, &["inspect".as_ref(), id.as_ref()])?;
    ensure!(
        out.status.success(),
        "{} inspect: {}",
        engine.bin(),
        String::from_utf8_lossy(&out.stderr)
            .chars()
            .take(400)
            .collect::<String>()
    );
    let json: serde_json::Value =
        serde_json::from_slice(&out.stdout).context("inspect вернул некорректный JSON")?;
    let item = json
        .as_array()
        .and_then(|a| a.first())
        .cloned()
        .unwrap_or_default();
    Ok(InspectSummary {
        state: item["State"]["Status"].as_str().unwrap_or("?").into(),
        image: item["Config"]["Image"].as_str().unwrap_or("?").into(),
        ip: item["NetworkSettings"]["IPAddress"]
            .as_str()
            .unwrap_or("")
            .into(),
        ports: item["NetworkSettings"]["Ports"]
            .as_object()
            .map(|m| m.keys().cloned().collect())
            .unwrap_or_default(),
        mounts: item["Mounts"]
            .as_array()
            .map(|a| {
                a.iter()
                    .map(|m| {
                        format!(
                            "{} → {}",
                            m["Source"].as_str().unwrap_or("?"),
                            m["Destination"].as_str().unwrap_or("?")
                        )
                    })
                    .collect()
            })
            .unwrap_or_default(),
        env: item["Config"]["Env"]
            .as_array()
            .map(|a| {
                a.iter()
                    .filter_map(|v| v.as_str().map(str::to_owned))
                    .collect()
            })
            .unwrap_or_default(),
    })
}

/// Простая операция start/stop/restart/remove.
pub fn simple(engine: Engine, action: &str, id: &str) -> Result<String> {
    check_id(id)?;
    let program = crate::exec::cached(engine.bin())?;
    ensure!(
        matches!(action, "start" | "stop" | "restart" | "rm" | "pull"),
        "Недопустимая операция {action}"
    );
    let mut args: Vec<&OsStr> = vec![action.as_ref()];
    if action == "rm" {
        args.push("-f".as_ref()); // удаление только по явному действию пользователя
    }
    args.push(id.as_ref());
    let out = crate::exec::run(&program, &args)?;
    ensure!(
        out.status.success(),
        "{} {}: {}",
        engine.bin(),
        action,
        String::from_utf8_lossy(&out.stderr)
            .chars()
            .take(400)
            .collect::<String>()
    );
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

/// Загрузить образ (`pull`). Долгая — вызывать через spawn_job.
pub fn pull(image: &str) -> Result<String> {
    let spec = ImageSpec::parse(image)?;
    let (_, program) = engine()?;
    let full = spec.full();
    let out = crate::exec::run(&program, &["pull".as_ref(), full.as_ref()])?;
    ensure!(
        out.status.success(),
        "Не удалось загрузить образ {}: {}",
        full,
        String::from_utf8_lossy(&out.stderr)
            .chars()
            .take(400)
            .collect::<String>()
    );
    Ok(String::from_utf8_lossy(&out.stdout)
        .lines()
        .last()
        .unwrap_or("")
        .to_string())
}

/// Проверенный спецификатор образа.
#[derive(Clone, Debug, PartialEq)]
pub struct ImageSpec {
    pub registry_host: Option<String>,
    pub path: String,
    pub tag: String,
}
impl ImageSpec {
    pub fn parse(raw: &str) -> Result<Self> {
        let raw = raw.trim();
        ensure!(
            !raw.is_empty()
                && !raw.starts_with('-')
                && raw
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || "._:/-".contains(c)),
            "Недопустимое имя образа: {raw}"
        );
        let (ref_part, tag) = match raw.rsplit_once(':') {
            Some((r, t))
                if !r.ends_with('/')
                    && t.chars()
                        .all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-' || c == '_')
                    && !t.is_empty() =>
            {
                (r, t.to_string())
            }
            _ => (raw, "latest".to_string()),
        };
        ensure!(
            ref_part.chars().count() <= 200,
            "Слишком длинное имя образа"
        );
        // Реестр с портом: host:port/path — только если первый сегмент похож
        // на хост (localhost, содержит точку или порт).
        let (registry_host, path) = match ref_part.split_once('/') {
            Some((host, rest))
                if host == "localhost" || host.contains('.') || host.contains(':') =>
            {
                ensure!(
                    host.chars()
                        .all(|c| c.is_ascii_alphanumeric() || "._:-".contains(c)),
                    "Недопустимый реестр: {host}"
                );
                (Some(host.to_string()), rest.to_string())
            }
            Some((_, _)) => (None, ref_part.to_owned()),
            None => (None, ref_part.to_owned()),
        };
        Ok(Self {
            registry_host,
            path,
            tag,
        })
    }
    pub fn full(&self) -> String {
        match &self.registry_host {
            Some(host) => format!("{host}/{}:{}", self.path, self.tag),
            None => format!("{}:{}", self.path, self.tag),
        }
    }
}

/// Проверка одной буквы имени контейнера.
fn valid_container_name(name: &str) -> bool {
    let mut chars = name.chars();
    match chars.next() {
        Some(first) if first.is_ascii_alphanumeric() => {}
        _ => return false,
    }
    name.len() <= 64 && chars.all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '-'))
}

/// Ошибка недоступности движка (категория для сообщений).
pub const ERR_ENGINE_UNAVAILABLE: &str = "движок контейнеров недоступен";

/// Создать контейнер из формы. Возвращает ID (64 hex).
/// `isolated` применяет прежний профиль жёсткой изоляции 0xTerm.
pub fn create(engine: Engine, spec: &CreateSpec) -> Result<String> {
    // Сначала валидация пользовательского ввода (детерминированная, не
    // зависит от окружения), затем обнаружение движка.
    let image = ImageSpec::parse(&spec.image)?;
    ensure!(
        !spec.ports.iter().any(|p| p.guest == 0 || p.host == 0),
        "Порты должны быть от 1 до 65535"
    );
    if let Some(name) = &spec.name {
        ensure!(
            valid_container_name(name),
            "Имя контейнера: буквы/цифры/._- , начинается с буквы или цифры"
        );
    }
    for e in &spec.env {
        let Some((k, v)) = e.split_once('=') else {
            bail!("Переменная окружения: формат KEY=VALUE ({e})");
        };
        ensure!(
            !k.is_empty()
                && k.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
                && !v.chars().any(char::is_control)
                && v.len() <= 4096,
            "Недопустимая переменная окружения {k}"
        );
    }
    for v in &spec.volumes {
        // Skip a Windows drive prefix when finding the bind separator.
        let skip = if cfg!(windows) && v.as_bytes().get(1) == Some(&b':') {
            2
        } else {
            0
        };
        let Some(separator) = v[skip..].find(':').map(|i| i + skip) else {
            bail!("Том: формат /хост:/контейнер[:ro] ({v})");
        };
        ensure!(
            Path::new(&v[..separator]).is_absolute() && v[separator + 1..].starts_with('/'),
            "Хост-путь тома должен быть абсолютным ({v})"
        );
    }
    let mut args: Vec<String> = vec!["create".into(), "--label".into(), "xterm.session=1".into()];
    if let Some(name) = &spec.name {
        args.push("--name".into());
        args.push(name.clone());
    }
    for e in &spec.env {
        args.push("--env".into());
        args.push(e.clone());
    }
    let bindings: Vec<String> = spec
        .ports
        .iter()
        .map(|p| {
            if p.host_bind.is_empty() {
                format!("{}:{}", p.host, p.guest)
            } else {
                format!("{}:{}:{}", p.host_bind, p.host, p.guest)
            }
        })
        .collect();
    for b in &bindings {
        args.push("--publish".into());
        args.push(b.clone());
    }
    for v in &spec.volumes {
        args.push("--volume".into());
        args.push(v.clone());
    }
    if let Some(network) = &spec.network {
        ensure!(
            network
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || "._-".contains(c)),
            "Недопустимое имя сети"
        );
        args.push("--network".into());
        args.push(network.clone());
    }
    if spec.isolated {
        args.extend([
            "--network=none".to_owned(),
            "--cap-drop=ALL".to_owned(),
            "--security-opt=no-new-privileges".to_owned(),
            "--pids-limit=256".to_owned(),
            "--memory=1g".to_owned(),
            "--pull=never".to_owned(),
        ]);
    }
    let image_full = image.full();
    let command_owned = spec.command.clone();
    if spec.isolated && command_owned.is_none() {
        // Изолированная среда без команды: удерживаем контейнер живым тем же
        // способом, что и быстрый Isolate-профиль (проверено временем).
        args.extend(["--entrypoint".to_owned(), "/bin/sh".to_owned()]);
        args.push(image_full.clone());
        args.push("-c".into());
        args.push("while sleep 3600; do :; done".into());
    } else {
        args.push(image_full.clone());
        if let Some(command) = &command_owned {
            ensure!(
                !command.contains('\0') && command.len() <= 8192,
                "Недопустимая команда"
            );
            // Команда идёт отдельными аргументами после имени образа — без оболочки.
            args.extend(command.split_whitespace().map(str::to_owned));
        }
    }
    let program = crate::exec::cached(engine.bin())
        .map_err(|e| anyhow::anyhow!("{e:#} — {ERR_ENGINE_UNAVAILABLE}"))?;
    let refs: Vec<&OsStr> = args.iter().map(AsRef::as_ref).collect();
    let out = crate::exec::run(&program, &refs)?;
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr);
        if stderr.contains("No such image")
            || stderr.contains("not found")
            || stderr.contains("does not exist")
        {
            bail!(
                "Образ {} недоступен локально — загрузите его (pull): {}",
                image_full,
                stderr.chars().take(300).collect::<String>()
            );
        }
        bail!(
            "{} create: {}",
            engine.bin(),
            stderr.chars().take(400).collect::<String>()
        );
    }
    let id = String::from_utf8_lossy(&out.stdout).trim().to_string();
    check_id(&id)?;
    Ok(id)
}

#[derive(Clone, Debug, PartialEq)]
pub struct PortMapping {
    pub host_bind: String,
    pub host: u16,
    pub guest: u16,
}

/// Параметры создания контейнера.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CreateSpec {
    pub image: String,
    pub name: Option<String>,
    pub env: Vec<String>,
    pub ports: Vec<PortMapping>,
    pub volumes: Vec<String>,
    pub network: Option<String>,
    pub command: Option<String>,
    pub isolated: bool,
}

/// Выполнить команду в работающем контейнере, вернув вывод (не интерактивно).
pub fn exec_capture(id: &str, command: &str) -> Result<String> {
    check_id(id)?;
    ensure!(
        !command.is_empty() && !command.contains('\0') && command.len() <= 8192,
        "Недопустимая команда"
    );
    let (engine, program) = engine()?;
    let mut args: Vec<&OsStr> = vec!["exec".as_ref(), id.as_ref()];
    for token in command.split_whitespace() {
        args.push(token.as_ref());
    }
    let out = crate::exec::run(&program, &args)?;
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    ensure!(
        out.status.success(),
        "{} exec: {}",
        engine.bin(),
        text.chars().take(500).collect::<String>()
    );
    Ok(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn image_spec_parses_registry_path_and_tag() {
        let s = ImageSpec::parse("alpine:latest").unwrap();
        assert_eq!(s.full(), "alpine:latest");
        let s = ImageSpec::parse("nginx").unwrap();
        assert_eq!(s.full(), "nginx:latest");
        let s = ImageSpec::parse("localhost:5000/app/web:v2").unwrap();
        assert_eq!(s.registry_host.as_deref(), Some("localhost:5000"));
        assert_eq!(s.path, "app/web");
        assert_eq!(s.tag, "v2");
        for bad in ["-x", "a b", "$(x)", "", "a\tb", "x\ny"] {
            assert!(ImageSpec::parse(bad).is_err(), "{bad:?}");
        }
        let s = ImageSpec::parse("repo/app:1.0").unwrap();
        assert_eq!(s.full(), "repo/app:1.0");
    }

    #[test]
    fn container_name_rules() {
        assert!(valid_container_name("web-1"));
        assert!(valid_container_name("App.2_3"));
        assert!(!valid_container_name("-lead"));
        assert!(!valid_container_name("a b"));
        assert!(!valid_container_name(&"x".repeat(65)));
    }

    #[test]
    fn ps_line_parses_tabular_fields() {
        let line = "abc123\tweb\tnginx:latest\trunning\tUp 2 min\t8080->80/tcp";
        let c = parse_ps_line(line, "").unwrap();
        assert_eq!(c.id, "abc123");
        let full = "a".repeat(64);
        let row = parse_ps_line(&line.replace("abc123", &full), &full).unwrap();
        assert!(row.owned_by_xterm);
        check_id(&row.id).unwrap();
        assert_eq!(c.name, "web");
        assert_eq!(c.state, "running");
        assert_eq!(c.ports, "8080->80/tcp");
        assert!(!c.owned_by_xterm);
        assert!(parse_ps_line("too\tfew", "").is_none());
    }

    #[test]
    fn simple_rejects_unknown_action_and_bad_id() {
        assert!(simple(Engine::Docker, "exec", &"a".repeat(64)).is_err());
        assert!(simple(Engine::Docker, "rm", "--help").is_err());
        assert!(simple(Engine::Docker, "start", "short").is_err());
    }

    #[test]
    fn exec_capture_rejects_bad_input() {
        assert!(exec_capture("short", "ls").is_err());
        assert!(exec_capture(&"a".repeat(64), "").is_err());
        assert!(exec_capture(&"a".repeat(64), "cmd\0inj").is_err());
    }

    #[test]
    fn create_validates_input_before_engine() {
        // Ошибки валидации детерминированы и не зависят от наличия движка
        // в окружении (на CI docker может быть установлен, но без демона).
        let bad_image = CreateSpec {
            image: "пробелы недопустимы".into(),
            isolated: true,
            ..Default::default()
        };
        let err = format!("{:#}", create(Engine::Docker, &bad_image).unwrap_err());
        assert!(err.contains("Недопустимое имя образа"), "{err}");
        let bad_name = CreateSpec {
            image: "alpine".into(),
            name: Some("-недопустимое".into()),
            isolated: true,
            ..Default::default()
        };
        assert!(create(Engine::Docker, &bad_name).is_err());
        let bad_port = CreateSpec {
            image: "alpine".into(),
            ports: vec![PortMapping {
                host_bind: String::new(),
                host: 0,
                guest: 80,
            }],
            isolated: false,
            ..Default::default()
        };
        assert!(create(Engine::Docker, &bad_port).is_err());
        let bad_env = CreateSpec {
            image: "alpine".into(),
            env: vec!["БЕЗ_РАВНО".into()],
            ..Default::default()
        };
        assert!(create(Engine::Docker, &bad_env).is_err());
    }

    #[test]
    fn engine_status_reports_missing_gracefully() {
        for mut status in available_engines() {
            if status.program.is_none() {
                assert!(status.hint.is_some());
                assert!(!status.server_ok);
            } else {
                assert!(!status.client_version.is_empty());
            }
            let _ = &mut status;
        }
    }
}

#[cfg(target_os = "linux")]
#[test]
#[ignore = "requires a disposable GitHub-hosted Docker runner"]
fn docker_lifecycle() -> Result<()> {
    ensure!(
        std::env::var("RUNNER_ENVIRONMENT").as_deref() == Ok("github-hosted"),
        "requires a disposable runner"
    );
    ensure!(
        std::env::var("XTERM_DOCKER_FIXTURE").as_deref() == Ok("1"),
        "fixture disabled"
    );
    let docker = Engine::Docker;
    assert!(engine_status(docker).server_ok);
    let image = "docker.io/library/busybox:1.37";
    pull(image)?;
    assert!(list_images()?
        .iter()
        .any(|i| i.repository.ends_with("busybox") && i.tag == "1.37"));
    let root = std::env::temp_dir().join(format!("xterm-fixture-{}", std::process::id()));
    std::fs::create_dir(&root)?;
    std::fs::write(root.join("marker"), "mounted")?;
    let id = create(
        docker,
        &CreateSpec {
            image: image.into(),
            env: vec!["FIXTURE=ready".into()],
            ports: vec![PortMapping {
                host_bind: "127.0.0.1".into(),
                host: 39179,
                guest: 8080,
            }],
            network: Some("bridge".into()),
            volumes: vec![format!("{}:/fixture:ro", root.display())],
            command: Some("sleep 180".into()),
            ..Default::default()
        },
    )?;
    struct Cleanup(String);
    impl Drop for Cleanup {
        fn drop(&mut self) {
            let _ = simple(Engine::Docker, "rm", &self.0);
        }
    }
    let cleanup = Cleanup(id.clone());
    simple(docker, "start", &id)?;
    let row = list_containers()?
        .into_iter()
        .find(|c| c.id == id)
        .context("created container missing")?;
    assert!(row.owned_by_xterm && row.ports.contains("39179"));
    assert_eq!(
        exec_capture(&row.id, "cat /fixture/marker")?.trim(),
        "mounted"
    );
    assert_eq!(exec_capture(&row.id, "printenv FIXTURE")?.trim(), "ready");
    assert_eq!(inspect_summary(&id)?.state, "running");
    assert!(stats(&id)?.is_some());
    logs(&id, 10)?;
    // Launch the same interactive profile as the Attach button. Confirm the
    // shell actually executed the line, independently of terminal echo.
    use portable_pty::{native_pty_system, CommandBuilder, PtySize};
    use std::io::Write;
    let profile = crate::profile::Profile::Container {
        engine: docker,
        id: id.clone(),
    };
    let (argv, _) = profile.launch(1, Path::new("/"), false)?;
    let pty = native_pty_system().openpty(PtySize::default())?;
    let mut command = CommandBuilder::new(&argv[0]);
    command.args(&argv[1..]);
    let mut child = pty.slave.spawn_command(command)?;
    let mut input = pty.master.take_writer()?;
    input.write_all(b"echo connected > /tmp/pty-test\rexit\r")?;
    for _ in 0..100 {
        if child.try_wait()?.is_some() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    assert_eq!(exec_capture(&id, "cat /tmp/pty-test")?.trim(), "connected");
    simple(docker, "restart", &id)?;
    simple(docker, "stop", &id)?;
    drop(cleanup);
    assert!(!list_containers()?.iter().any(|c| c.id == id));
    std::fs::remove_dir_all(root)?;
    Ok(())
}
