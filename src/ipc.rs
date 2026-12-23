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
            bail!("Нет работающего демона 0xTerm: {e}");
        }
        xterm_core::platform::log_diagnostic("ipc", "daemon not running; starting detached daemon");
        // Only the daemon holding the kernel lock may replace a stale endpoint.
        // Never unlink a locked file: doing so would create a second lock domain.
        spawn_daemon(endpoint)
    } else {
        Ok(())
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
            // A concurrent starter may have acquired the lock first.
            for _ in 0..100 {
                if endpoint.connect().is_ok() {
                    return Ok(());
                }
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
            bail!("Демон 0xTerm завершился: {status}");
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    bail!("Демон 0xTerm не ответил")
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
