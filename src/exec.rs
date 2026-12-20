//! Централизованное обнаружение исполняемых файлов и запуск процессов.
//!
//! Все компоненты приложения (движки контейнеров, ssh, ssh-keygen и т.д.)
//! обязаны получать исполняемые файлы только через [`find`], а запускать
//! внешние процессы — через [`run`]. Это гарантирует:
//!
//! * поиск не только по `PATH` текущего процесса (GUI-процесс, запущенный
//!   из лаунчера рабочего стола, часто имеет урезанный `PATH`), но и по
//!   стандартным системным каталогам Linux/macOS/Windows;
//! * различимые ошибки: «файл не найден», «нет прав», «недопустимый путь»,
//!   вместо сырого `os error 2`;
//! * диагностику в логе (пути и каталоги поиска, без секретов).

use anyhow::{bail, Context, Result};
use std::collections::HashSet;
use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// Каталоги, которые проверяются в дополнение к `PATH` процесса.
#[cfg(not(windows))]
const SYSTEM_DIRS: &[&str] = &[
    "/usr/local/bin",
    "/usr/local/sbin",
    "/usr/bin",
    "/usr/sbin",
    "/bin",
    "/sbin",
    "/opt/local/bin",
    "/opt/homebrew/bin",
    "/opt/homebrew/sbin",
    "/snap/bin",
    "/usr/local/opt/bin",
];

/// Плоские каталоги известных установок на Windows (PATH лаунчеров часто
/// не содержит Docker Desktop / OpenSSH / Git).
#[cfg(windows)]
const SYSTEM_DIRS: &[&str] = &[
    r"C:\Windows\System32\OpenSSH",
    r"C:\Program Files\OpenSSH",
    r"C:\Program Files\Docker\Docker\resources\bin",
    r"C:\Program Files (x86)\Docker\Docker\resources\bin",
    r"C:\Program Files\Podman",
    r"C:\Program Files\Git\cmd",
    r"C:\Program Files\Git\usr\bin",
    r"C:\Program Files\Git\bin",
    r"C:\ProgramData\chocolatey\bin",
];

#[cfg(windows)]
fn windows_user_dirs() -> Vec<PathBuf> {
    let mut out = Vec::new();
    for var in ["ProgramFiles", "ProgramFiles(x86)", "ProgramW6432"] {
        if let Some(base) = std::env::var_os(var) {
            let base = PathBuf::from(base);
            for tail in [
                r"Docker\Docker\resources\bin",
                r"OpenSSH",
                r"Podman",
                r"Git\cmd",
                r"Git\usr\bin",
            ] {
                out.push(base.join(tail));
            }
        }
    }
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        let local = PathBuf::from(local);
        out.push(local.join(r"Microsoft\WindowsApps"));
        out.push(local.join(r"Programs\Docker\Docker\resources\bin"));
    }
    if let Some(profile) = std::env::var_os("USERPROFILE") {
        out.push(PathBuf::from(profile).join(r"scoop\shims"));
    }
    out
}

#[cfg(not(windows))]
fn windows_user_dirs() -> Vec<PathBuf> {
    Vec::new()
}

fn home() -> Option<PathBuf> {
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
}

/// Каталоги со встроенными инструментами (self-contained поставка):
/// рядом с исполняемым файлом приложения — `OpenSSH/` и `bin/`.
/// Имеют высший приоритет: пакет не зависит от системного OpenSSH.
fn bundled_dirs() -> Vec<PathBuf> {
    let mut out = Vec::new();
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            out.push(dir.join("OpenSSH"));
            out.push(dir.join("bin"));
            if let Some(parent) = dir.parent() {
                out.push(parent.join("OpenSSH"));
                out.push(parent.join("bin"));
            }
        }
    }
    out
}

/// Каталоги поиска: сначала встроенные инструменты поставки, затем `PATH`
/// текущего процесса, затем системные каталоги и каталоги пользователя.
/// Пустые записи `PATH` (означают текущий каталог) игнорируются сознательно:
/// запуск исполняемых файлов из рабочего каталога — источник инъекций.
fn search_dirs(path_var: Option<&OsStr>) -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    dirs.extend(bundled_dirs());
    if let Some(paths) = path_var.map(std::env::split_paths) {
        dirs.extend(paths.filter(|d| d.is_absolute()));
    }
    dirs.extend(SYSTEM_DIRS.iter().map(PathBuf::from));
    dirs.extend(windows_user_dirs());
    if let Some(home) = home() {
        dirs.push(home.join(".local/bin"));
        dirs.push(home.join("bin"));
        #[cfg(windows)]
        dirs.push(home.join("AppData/Roaming/Python/Scripts"));
    }
    let mut seen = HashSet::new();
    dirs.retain(|d| seen.insert(d.clone()));
    dirs
}

#[cfg(unix)]
fn is_executable(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    std::fs::metadata(path)
        .map(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
        .unwrap_or(false)
}

#[cfg(not(unix))]
fn is_executable(path: &Path) -> bool {
    // Расширение уже подобрано в find_with; существование файла достаточно.
    path.is_file()
}

/// Кандидаты имени файла: на Windows добавляется `.exe`/`.cmd`/`.bat`,
/// если расширение не указано.
#[cfg(windows)]
fn name_candidates(program: &str) -> Vec<String> {
    let lower = program.to_ascii_lowercase();
    if lower.ends_with(".exe") || lower.ends_with(".cmd") || lower.ends_with(".bat") {
        return vec![program.to_owned()];
    }
    vec![format!("{program}.exe"), program.to_owned()]
}

#[cfg(not(windows))]
fn name_candidates(program: &str) -> Vec<String> {
    vec![program.to_owned()]
}

fn describe(dir: &Path) -> String {
    dir.display().to_string()
}

/// Найти исполняемый файл по имени или пути.
///
/// Принимает либо имя (`docker`), либо путь (абсолютный или относительный).
/// Ошибка содержит категорию и полный список каталогов поиска.
pub fn available(program: &str) -> bool {
    let names = name_candidates(program);
    search_dirs(std::env::var_os("PATH").as_deref())
        .iter()
        .any(|dir| names.iter().any(|name| is_executable(&dir.join(name))))
}
pub fn find(program: &str) -> Result<PathBuf> {
    find_with(program, std::env::var_os("PATH"))
}

/// Внутренняя версия с явным значением PATH — для тестов.
fn find_with(program: &str, path_var: Option<OsString>) -> Result<PathBuf> {
    let program = program.trim();
    anyhow::ensure!(
        !program.is_empty() && !program.chars().any(char::is_control) && !program.contains('\0'),
        "Недопустимое имя исполняемого файла: {program:?}"
    );
    let looks_like_path = program.contains(['/', '\\']);
    if looks_like_path {
        return resolve_path(program);
    }
    let dirs = search_dirs(path_var.as_deref());
    let names = name_candidates(program);
    let mut checked_dirs = Vec::new();
    for dir in &dirs {
        for name in &names {
            let candidate = dir.join(name);
            if is_executable(&candidate) {
                log_found(program, &candidate);
                return Ok(candidate);
            }
            #[cfg(unix)]
            if candidate.is_file() {
                // Файл есть, но не помечен исполняемым — отдельная категория ошибки.
                checked_dirs.push(describe(dir));
                log_failure(program, &checked_dirs, path_var.as_deref());
                bail!(
                    "Файл {program} найден в {}, но не имеет прав на выполнение. \
                     Исправьте права: chmod +x {program}",
                    describe(dir)
                );
            }
        }
        checked_dirs.push(describe(dir));
    }
    log_failure(program, &checked_dirs, path_var.as_deref());
    bail!(
        "Исполняемый файл «{program}» не найден. Искал в: {}. \
         Проверьте установку программы и путь к ней",
        if checked_dirs.is_empty() {
            "— (PATH не задан)".into()
        } else {
            checked_dirs.join(", ")
        }
    )
}

fn resolve_path(program: &str) -> Result<PathBuf> {
    let path = Path::new(program);
    if !path.exists() {
        bail!("Путь «{program}» не существует. Укажите существующий исполняемый файл");
    }
    if !path.is_file() {
        bail!("«{program}» — не файл. Укажите путь к исполняемому файлу");
    }
    if !is_executable(path) {
        bail!("Нет прав на выполнение «{program}». Исправьте права: chmod +x {program}");
    }
    let absolute = path
        .canonicalize()
        .with_context(|| format!("Не удалось разрешить путь «{program}»"))?;
    log_found(program, &absolute);
    Ok(absolute)
}

/// Captured helpers must not create or focus a console on Windows.
pub fn background(program: impl AsRef<OsStr>) -> std::process::Command {
    let command = std::process::Command::new(program);
    #[cfg(windows)]
    let command = {
        use std::os::windows::process::CommandExt;
        let mut command = command;
        command.creation_flags(0x08000000); // CREATE_NO_WINDOW
        command
    };
    command
}

/// Запустить найденный исполняемый файл и получить вывод.
/// Ошибки запуска различают «не найден», «нет прав» и прочее.
pub fn run(program: &Path, args: &[&OsStr]) -> Result<std::process::Output> {
    let mut command = background(program);
    command.args(args);
    command.output().map_err(|error| {
        let text = spawn_error_text(&error, program);
        anyhow::Error::new(error).context(text)
    })
}

fn log_found(program: &str, path: &Path) {
    xterm_core::platform::log_diagnostic(
        "exec.discovery",
        &format!("resolved program={program} path={}", path.display()),
    );
}

fn log_failure(program: &str, dirs: &[String], path_var: Option<&OsStr>) {
    let path_env = path_var
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_else(|| "(не задан)".into());
    xterm_core::platform::log_diagnostic(
        "exec.discovery",
        &format!(
            "not found program={program} searched={} path={path_env}",
            dirs.join(", ")
        ),
    );
}

/// Понятная причина неудачного запуска процесса.
fn spawn_error_text(error: &std::io::Error, program: &Path) -> String {
    match error.kind() {
        std::io::ErrorKind::NotFound => format!(
            "Исполняемый файл {} не найден (удалён после обнаружения?)",
            program.display()
        ),
        std::io::ErrorKind::PermissionDenied => {
            format!("Отказано в доступе при запуске {}", program.display())
        }
        _ => format!(
            "Не удалось запустить {}: {} (os error {})",
            program.display(),
            error,
            error.raw_os_error().unwrap_or(0)
        ),
    }
}

/// Кэш найденных программ, чтобы не сканировать каталоги на каждый кадр UI.
pub fn cached(program: &str) -> Result<PathBuf> {
    static CACHE: Mutex<Option<HashSet<(String, PathBuf)>>> = Mutex::new(None);
    {
        let cache = CACHE.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(hit) = cache
            .as_ref()
            .and_then(|set| set.iter().find(|(name, _)| name == program))
        {
            return Ok(hit.1.clone());
        }
    }
    let resolved = find(program)?;
    let mut cache = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    cache
        .get_or_insert_with(HashSet::new)
        .insert((program.to_owned(), resolved.clone()));
    Ok(resolved)
}

/// Проверить, что сокет контейнерного движка доступен. Возвращает подсказку
/// для пользователя, если сокета нет и DOCKER_HOST не настроен.
#[cfg(unix)]
pub fn container_socket_hint(engine: &str) -> Option<String> {
    if std::env::var_os("DOCKER_HOST").is_some_and(|v| !v.is_empty()) {
        return None; // пользователь использует удалённый/нестандартный сокет
    }
    let sockets: Vec<String> = match engine {
        "podman" => vec![
            format!(
                "/run/user/{}/podman/podman.sock",
                rustix::process::geteuid().as_raw()
            ),
            "/run/podman/podman.sock".into(),
        ],
        _ => vec!["/var/run/docker.sock".into()],
    };
    for s in &sockets {
        let path = Path::new(&s);
        if path.exists() {
            // Сокет есть; права проверит сам CLI.
            if let Ok(meta) = std::fs::metadata(path) {
                use std::os::unix::fs::PermissionsExt;
                let mode = meta.permissions().mode();
                if mode & 0o600 == 0 {
                    return Some(format!(
                        "Сокет {s} существует, но недоступен текущему пользователю (права {:o}). \
                         Добавьте пользователя в группу docker/wheel или перезапустите движок",
                        mode & 0o777
                    ));
                }
            }
            return None;
        }
    }
    Some(format!(
        "Сокет движка не найден ({}) и DOCKER_HOST не задан. Похоже, демон {} не запущен: \
         запустите службу (systemctl start docker / podman) или выполните `podman machine start`",
        sockets.join(", "),
        engine
    ))
}

#[cfg(not(unix))]
pub fn container_socket_hint(_engine: &str) -> Option<String> {
    // Windows: именованный канал docker_engine проверять вручную дорого;
    // пользователь получит ошибку напрямую от CLI.
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_root(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "xterm-exec-{tag}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[cfg(unix)]
    #[test]
    fn finds_executable_in_custom_path() {
        let dir = temp_root("find");
        let script = dir.join("xterm-fake-tool");
        std::fs::write(&script, "#!/bin/sh\necho ok\n").unwrap();
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
        // Ищем по имени, PATH указывает на каталог с инструментом.
        let found = find_with("xterm-fake-tool", Some(dir.clone().into_os_string())).unwrap();
        assert_eq!(found, script);
        // Абсолютный путь тоже работает.
        let via_abs = find_with(&script.display().to_string(), None).unwrap();
        assert_eq!(via_abs, script.canonicalize().unwrap());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[cfg(unix)]
    #[test]
    fn non_executable_file_reports_permission() {
        let dir = temp_root("noexec");
        let script = dir.join("xterm-noexec-tool");
        std::fs::write(&script, "#!/bin/sh\n").unwrap();
        let err = find_with(&script.display().to_string(), None).unwrap_err();
        let text = format!("{err:#}");
        assert!(text.contains("прав на выполнение"), "{text}");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn missing_path_reports_not_found_category() {
        let err = find_with("/nonexistent/xterm-tool-xyz", None).unwrap_err();
        let text = format!("{err:#}");
        assert!(text.contains("не существует"), "{text}");
    }

    #[cfg(unix)]
    #[test]
    fn search_miss_lists_directories() {
        let err = find_with(
            "xterm-definitely-not-installed-xyz",
            Some("/opt/only-dirs".into()),
        )
        .unwrap_err();
        let text = format!("{err:#}");
        assert!(text.contains("не найден"), "{text}");
        assert!(text.contains("/opt/only-dirs"), "{text}");
    }

    #[cfg(unix)]
    #[cfg(unix)]
    #[test]
    fn bundled_tools_dir_has_priority() {
        // Рядом с тестовым бинарником создаём OpenSSH/ с инструментом —
        // обнаружение встроенной поставки должно находить его даже если
        // PATH не содержит каталог.
        let exe = std::env::current_exe().unwrap();
        let deps = exe.parent().unwrap();
        let dir = deps.join("OpenSSH");
        std::fs::create_dir_all(&dir).unwrap();
        let tool = dir.join("xterm-bundled-tool");
        std::fs::write(&tool, "#!/bin/sh\nexit 0\n").unwrap();
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&tool, std::fs::Permissions::from_mode(0o755)).unwrap();
        // PATH без каталога инструмента — находим только через встроенный каталог.
        let empty_path = std::ffi::OsString::from("/usr/bin");
        let found = find_with("xterm-bundled-tool", Some(empty_path)).unwrap();
        assert_eq!(found, tool);
        std::fs::remove_file(&tool).ok();
        std::fs::remove_dir(&dir).ok();
    }

    #[test]
    fn rejects_empty_and_control_names() {
        assert!(find_with("", None).is_err());
        assert!(find_with("bad\0name", None).is_err());
    }
}
