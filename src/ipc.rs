use anyhow::{bail, Context, Result};
use xterm_core::transport::Stream;
use xterm_core::{exchange, Endpoint, Info, Reply, Request};

#[cfg(not(test))]
fn socket() -> Result<Stream> {
    Ok(Endpoint::current()?.connect()?)
}

// Use the actual wire protocol with a private server for each unit test.
#[cfg(test)]
fn socket() -> Result<Stream> {
    thread_local! {
        static SERVER:std::sync::mpsc::Sender<Stream>={
            let (tx,rx)=std::sync::mpsc::channel();
            std::thread::spawn(move||{
                let mut server=xterm_daemon::Server::default();
                for socket in rx{if server.handle(socket).unwrap_or(false){break;}}
            });
            tx
        };
    }
    let (a, b) = xterm_core::transport::pair()?;
    SERVER.with(|s| s.send(b))?;
    Ok(a)
}
pub fn request(req: Request) -> Result<Reply> {
    exchange(&mut socket()?, &req)
}
pub fn attach(id: u64) -> Result<(Info, Stream)> {
    let mut stream = socket()?;
    let Reply::Pane(info) = exchange(&mut stream, &Request::Attach(id))? else {
        bail!("Invalid attach response")
    };
    Ok((info, stream))
}
pub fn list() -> Result<(Vec<Info>, Vec<u8>)> {
    let Reply::State(info, layout) = request(Request::List)? else {
        bail!("Invalid state response")
    };
    Ok((info, layout))
}

pub fn start(endpoint: &Endpoint, require_live: bool) -> Result<std::fs::File> {
    let lock = endpoint.lock("desktop")?;
    ensure_running(endpoint, require_live)?;
    Ok(lock)
}
pub fn ensure_running(endpoint: &Endpoint, require_live: bool) -> Result<()> {
    if let Err(e) = endpoint.connect() {
        if require_live {
            bail!("Нет работающего демона xTerm: {e}");
        }
        xterm_core::platform::log_diagnostic("ipc", "daemon not running; starting detached daemon");
        match spawn_daemon(endpoint) {
            Ok(()) => Ok(()),
            Err(error) => {
                // Демон мог остаться от аварийного завершения предыдущей
                // сессии: сокет не отвечает, а flock занят. Такой устаревший
                // замок безопасно сбросить — иначе запуск заблокирован
                // навсегда.
                if break_stale_lock(endpoint) {
                    xterm_core::platform::log_diagnostic(
                        "ipc",
                        "stale daemon lock broken; retrying",
                    );
                    spawn_daemon(endpoint).context(error)
                } else {
                    Err(error)
                }
            }
        }
    } else {
        Ok(())
    }
}

/// Сбросить устаревший замок демона. Вызывается только когда сокет не
/// отвечает: сначала повторные попытки подключения (~1 с — демону может
/// требоваться время на привязку), затем проверка flock и удаление файлов
/// замка и сокета. Живой демон с отвечающим сокетом никогда не затрагивается.
fn break_stale_lock(endpoint: &Endpoint) -> bool {
    // Окно на медленный старт: если демон между нашими попытками поднялся,
    // замок не трогаем.
    for _ in 0..5 {
        if endpoint.connect().is_ok() {
            return false; // демон жив
        }
        std::thread::sleep(std::time::Duration::from_millis(200));
    }
    if endpoint.connect().is_ok() {
        return false;
    }
    let lock_path = endpoint.0.with_extension("daemon");
    let held = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(false)
        .open(&lock_path)
        .ok()
        .and_then(|f| f.try_lock().err())
        .is_some();
    if held {
        // Удаление файла замка создаёт новый inode: flock пропавшего
        // процесса больше не мешает.
        let _ = std::fs::remove_file(&lock_path);
        let _ = std::fs::remove_file(&endpoint.0);
        true
    } else {
        false
    }
}

fn spawn_daemon(endpoint: &Endpoint) -> Result<()> {
    use std::process::{Command, Stdio};
    let exe = std::env::current_exe()?;
    let mut cmd = Command::new(exe);
    cmd.arg("--daemon")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        cmd.current_dir("/");
        // Leave the launching terminal's session before exec.
        unsafe {
            cmd.pre_exec(xterm_core::detach);
        }
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        if let Some(dir) = std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(std::path::Path::to_path_buf))
        {
            cmd.current_dir(dir);
        }
        // DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP: the daemon has no
        // console and keeps running after the GUI window closes.
        cmd.creation_flags(0x0000_0008 | 0x0000_0200);
    }
    let mut child = cmd.spawn().context("spawn xterm daemon process")?;
    for _ in 0..150 {
        if endpoint.connect().is_ok() {
            std::thread::spawn(move || {
                let _ = child.wait();
            });
            xterm_core::platform::log_diagnostic("ipc", "daemon endpoint ready");
            return Ok(());
        }
        if let Some(status) = child.try_wait()? {
            bail!("Демон xTerm завершился: {status}");
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    bail!("Демон xTerm не ответил")
}

pub fn dashboard() -> Result<xterm_core::Dashboard> {
    let Reply::Dashboard(d) = request(Request::Dashboard)? else {
        bail!("Обновите демон xTerm")
    };
    Ok(d)
}
pub fn restart() -> Result<()> {
    let endpoint = Endpoint::current()?;
    if endpoint.connect().is_ok() {
        request(Request::Stop)?;
        for _ in 0..100 {
            if !endpoint.exists() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
    }
    ensure_running(&endpoint, false)
}

pub fn has_jobs() -> bool {
    dashboard().is_ok_and(|d| !d.tasks.is_empty())
        || matches!(request(Request::Schedules),Ok(Reply::Schedules(v)) if !v.is_empty())
}
