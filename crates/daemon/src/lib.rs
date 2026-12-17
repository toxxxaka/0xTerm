mod schedule;
use std::time::Instant;
use xterm_core::{Dashboard, TaskInfo, TaskSpec};
// Headless PTY owner. A client stream is a subscription, never ownership.
use alacritty_terminal::{
    event::{Event, EventListener, WindowSize},
    term::{Config, Osc52},
    vte::ansi::{Processor, StdSyncHandler},
    Term,
};
use anyhow::{ensure, Context, Result};
use portable_pty::{native_pty_system, Child, CommandBuilder, MasterPty};
use std::{
    collections::{BTreeMap, VecDeque},
    io::{self, Read, Write},
    net::Shutdown,
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering},
        Arc, Condvar, Mutex,
    },
    thread,
    time::Duration,
};
use xterm_core::transport::Stream;
use xterm_core::{receive, send, Endpoint, Info, Input, Output, Reply, Request, TerminalSize};

const HISTORY: usize = 4 * 1024 * 1024;
type Writer = Arc<Mutex<Box<dyn Write + Send>>>;

// The actual emulator stays alive to answer queries even without a renderer.
struct Responder {
    writer: Writer,
    size: Arc<Mutex<TerminalSize>>,
}
impl EventListener for Responder {
    fn send_event(&self, event: Event) {
        let response = match event {
            Event::PtyWrite(s) => s,
            Event::TextAreaSizeRequest(format) => {
                let size = *self.size.lock().unwrap();
                format(WindowSize {
                    num_cols: size.columns as u16,
                    num_lines: size.screen_lines as u16,
                    cell_width: 0,
                    cell_height: 0,
                })
            }
            Event::ColorRequest(index, format) => {
                format(xterm_core::palette::indexed_rgb(index.min(255) as u8))
            }
            _ => return,
        };
        let _ = self.writer.lock().unwrap().write_all(response.as_bytes());
    }
}

struct History {
    readers: Vec<std::sync::Weak<AtomicU64>>,
    frames: VecDeque<Arc<Output>>,
    first: u64,
    bytes: usize,
    initial: TerminalSize,
    info: Info,
    finished: Option<Instant>,
    term: Term<Responder>,
}
fn cost(frame: &Output) -> usize {
    64 + match frame {
        Output::Bytes(bytes) => bytes.len(),
        _ => 0,
    }
}
impl History {
    fn push(&mut self, frame: Output) {
        self.bytes += cost(&frame);
        self.frames.push_back(Arc::new(frame));
        while self.bytes > HISTORY {
            let frame = self.frames.pop_front().unwrap();
            self.bytes -= cost(&frame);
            if let Output::Resize(size) = *frame {
                self.initial = size;
            }
            self.first += 1;
        }
    }
}
struct Journal {
    inner: Mutex<History>,
    ready: Condvar,
    progress: Condvar,
}
impl Journal {
    // Pace the PTY only when eviction would overtake a live reader.
    // A stalled subscriber loses its lease after a bounded grace period.
    fn room(&self, n: usize) -> std::sync::MutexGuard<'_, History> {
        let h = self.inner.lock().unwrap();
        if h.bytes + n <= HISTORY || h.readers.is_empty() {
            return h;
        }
        self.progress
            .wait_timeout_while(h, Duration::from_millis(100), |h| {
                let mut first = h.first;
                let mut bytes = h.bytes + n;
                for frame in &h.frames {
                    if bytes <= HISTORY {
                        break;
                    }
                    bytes -= cost(frame);
                    first += 1;
                }
                let mut behind = false;
                h.readers.retain(|reader| {
                    let Some(pos) = reader.upgrade() else {
                        return false;
                    };
                    let index = pos.load(Ordering::Acquire);
                    if index < h.first {
                        return false;
                    }
                    behind |= index < first;
                    true
                });
                behind
            })
            .unwrap()
            .0
    }
    fn stream(&self, mut socket: &Stream, done: &AtomicBool) -> Result<()> {
        let position = Arc::new(AtomicU64::new(0));
        let (mut cursor, initial) = {
            let mut h = self.inner.lock().unwrap();
            position.store(h.first, Ordering::Release);
            h.readers.retain(|r| r.strong_count() != 0);
            h.readers.push(Arc::downgrade(&position));
            (h.first, h.initial)
        };
        send(&mut socket, &Output::Resize(initial))?;
        while !done.load(Ordering::Acquire) {
            let h = self.inner.lock().unwrap();
            // A disconnected or stalled reader may have missed retained frames.
            ensure!(cursor >= h.first, "Client fell behind");
            if let Some(frame) = h.frames.get((cursor - h.first) as usize).cloned() {
                cursor += 1;
                position.store(cursor, Ordering::Release);
                drop(h);
                self.progress.notify_one();
                send(&mut socket, frame.as_ref())?;
                if matches!(*frame, Output::Exit(_)) {
                    break;
                }
            } else {
                drop(
                    self.ready
                        .wait_while(h, |h| {
                            cursor == h.first + h.frames.len() as u64
                                && !done.load(Ordering::Acquire)
                        })
                        .unwrap(),
                );
            }
        }
        Ok(())
    }
}
struct Process {
    child: Mutex<Option<Box<dyn Child + Send + Sync>>>,
    master: Mutex<Box<dyn MasterPty + Send>>,
    writer: Writer,
    size: Arc<Mutex<TerminalSize>>,
    log: Arc<Journal>,
}
impl Process {
    fn spawn(id: u64, cmd: CommandBuilder, size: TerminalSize, label: String) -> Result<Arc<Self>> {
        let pair = native_pty_system().openpty(size.pty()?)?;
        let mut reader = pair.master.try_clone_reader()?;
        let writer = Arc::new(Mutex::new(pair.master.take_writer()?));
        let child = pair
            .slave
            .spawn_command(cmd)
            .context("Failed to start PTY process")?;
        drop(pair.slave);
        let info = Info {
            id,
            pid: child.process_id(),
            size,
            label,
            exit: None,
        };
        let dimensions = Arc::new(Mutex::new(size));
        let proxy = Responder {
            writer: writer.clone(),
            size: dimensions.clone(),
        };
        let term = Term::new(
            Config {
                osc52: Osc52::Disabled,
                scrolling_history: 0,
                ..Default::default()
            },
            &size,
            proxy,
        );
        let log = Arc::new(Journal {
            inner: Mutex::new(History {
                readers: Vec::new(),
                frames: VecDeque::new(),
                first: 0,
                bytes: 0,
                initial: size,
                info,
                finished: None,
                term,
            }),
            ready: Condvar::new(),
            progress: Condvar::new(),
        });
        let process = Arc::new(Self {
            child: Mutex::new(Some(child)),
            master: Mutex::new(pair.master),
            writer,
            size: dimensions,
            log: log.clone(),
        });
        let weak = Arc::downgrade(&process);
        thread::Builder::new()
            .name(format!("pty-{id}"))
            .spawn(move || {
                let mut parser = Processor::<StdSyncHandler>::new();
                let mut buf = [0; 16384];
                loop {
                    let n = match reader.read(&mut buf) {
                        Ok(0) => break,
                        Ok(n) => n,
                        Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                        Err(_) => break,
                    };
                    if weak.strong_count() == 0 {
                        return;
                    }
                    let mut h = log.room(n + 64);
                    parser.advance(&mut h.term, &buf[..n]);
                    h.push(Output::Bytes(buf[..n].to_vec()));
                    drop(h);
                    log.ready.notify_all();
                }
                while let Some(p) = weak.upgrade() {
                    let mut guard = p.child.lock().unwrap();
                    let Some(child) = guard.as_mut() else { return };
                    let result = child.try_wait();
                    if let Ok(None) = result {
                        drop(guard);
                        drop(p);
                        thread::sleep(Duration::from_millis(30));
                        continue;
                    }
                    let status = match result {
                        Ok(Some(s)) => s.to_string(),
                        Err(e) => e.to_string(),
                        _ => unreachable!(),
                    };
                    guard.take();
                    drop(guard);
                    p.finish(status);
                    break;
                }
            })?;
        Ok(process)
    }
    fn finish(&self, status: String) {
        let mut h = self.log.inner.lock().unwrap();
        if h.info.exit.is_none() {
            h.finished = Some(Instant::now());
            h.info.pid = None;
            h.info.exit = Some(status.clone());
            h.push(Output::Exit(status));
            self.log.ready.notify_all();
        }
    }
    fn terminate(&self) {
        if let Some(mut child) = self.child.lock().unwrap().take() {
            let _ = child.kill();
            let _ = child.wait();
        }
        self.finish("Closed".into());
    }
    fn info(&self) -> Info {
        self.log.inner.lock().unwrap().info.clone()
    }
    fn subscribe(self: Arc<Self>, mut socket: Stream) -> Result<()> {
        let out = socket.try_clone()?;
        let done = Arc::new(AtomicBool::new(false));
        let flag = done.clone();
        let log = self.log.clone();
        thread::spawn(move || {
            let _ = log.stream(&out, &flag);
            let _ = out.shutdown(Shutdown::Both);
        });
        let result = (|| -> Result<()> {
            while let Ok(event) = receive::<Input>(&mut socket) {
                match event {
                    Input::Write(bytes) => self.writer.lock().unwrap().write_all(&bytes)?,
                    Input::Resize(size) => {
                        let pty = size.pty()?;
                        let mut h = self.log.inner.lock().unwrap();
                        if size == h.info.size || h.info.exit.is_some() {
                            continue;
                        }
                        self.master.lock().unwrap().resize(pty)?;
                        *self.size.lock().unwrap() = size;
                        h.term.resize(size);
                        h.info.size = size;
                        h.push(Output::Resize(size));
                        self.log.ready.notify_all();
                    }
                }
            }
            Ok(())
        })();
        let _guard = self.log.inner.lock().unwrap();
        done.store(true, Ordering::Release);
        self.log.ready.notify_all();
        result
    }
}
impl Drop for Process {
    fn drop(&mut self) {
        self.terminate();
    }
}

struct Task {
    desktop: bool,
    reported: bool,
    scheduled: bool,
    spec: TaskSpec,
    started: Instant,
    process: Arc<Process>,
}
impl Task {
    fn info(&self) -> TaskInfo {
        let history = self.process.log.inner.lock().unwrap();
        TaskInfo {
            spec: self.spec.clone(),
            process: history.info.clone(),
            elapsed: history
                .finished
                .unwrap_or_else(Instant::now)
                .saturating_duration_since(self.started)
                .as_secs(),
        }
    }
    fn stop(&self) {
        // Stop the whole foreground pipeline, not only the shell process.
        let mut guard = self.process.child.lock().unwrap();
        if let Some(mut child) = guard.take() {
            #[cfg(unix)]
            if let Some(group) = child
                .process_id()
                .and_then(|n| rustix::process::Pid::from_raw(n as i32))
            {
                let _ = rustix::process::kill_process_group(group, rustix::process::Signal::TERM);
                thread::sleep(Duration::from_millis(80));
                let _ = rustix::process::kill_process_group(group, rustix::process::Signal::KILL);
            }
            #[cfg(windows)]
            if let Some(pid) = child.process_id() {
                use std::os::windows::process::CommandExt;
                let _ = std::process::Command::new("taskkill.exe")
                    .args(["/PID", &pid.to_string(), "/T", "/F"])
                    .stdin(std::process::Stdio::null())
                    .stdout(std::process::Stdio::null())
                    .stderr(std::process::Stdio::null())
                    .creation_flags(0x0800_0000)
                    .status();
            }
            let _ = child.kill();
            let _ = child.wait();
            self.process.finish("Остановлена".into());
        }
    }
}
pub struct Server {
    security: xterm_core::security::Engine,
    schedules: BTreeMap<u64, schedule::Entry>,
    notices: VecDeque<String>,
    processes: BTreeMap<u64, Arc<Process>>,
    tasks: BTreeMap<u64, Task>,
    started: Instant,
    serial: u64,
    layout: Vec<u8>,
}
impl Default for Server {
    fn default() -> Self {
        Self {
            security: Default::default(),
            processes: BTreeMap::new(),
            tasks: BTreeMap::new(),
            schedules: Default::default(),
            notices: Default::default(),
            started: Instant::now(),
            serial: 0,
            layout: vec![],
        }
    }
}
impl Server {
    fn process(&self, id: u64) -> Option<&Arc<Process>> {
        self.processes
            .get(&id)
            .or_else(|| self.tasks.get(&id).map(|t| &t.process))
    }
    fn task(&self, id: u64) -> Result<&Task> {
        self.tasks.get(&id).context("Задача не найдена")
    }
    fn request(&mut self, req: Request) -> Result<Reply> {
        match req {
            Request::Dashboard => {
                return Ok(Reply::Dashboard(Dashboard {
                    pid: std::process::id(),
                    uptime: self.started.elapsed().as_secs(),
                    panels: self.processes.values().map(|p| p.info()).collect(),
                    tasks: self.tasks.values().map(Task::info).collect(),
                    history_bytes: self
                        .processes
                        .values()
                        .chain(self.tasks.values().map(|t| &t.process))
                        .map(|p| p.log.inner.lock().unwrap().bytes)
                        .sum(),
                }))
            }
            Request::RunTask(spec, cmd) => {
                return self
                    .launch(spec, cmd.into_builder(), false, false)
                    .map(Reply::Pane)
            }
            Request::RunNotified(spec, cmd) => {
                return self
                    .launch(spec, cmd.into_builder(), true, false)
                    .map(Reply::Pane)
            }
            Request::Schedule(spec, cmd) => self.schedule(spec, cmd.into_builder())?,
            Request::Schedules => {
                return Ok(Reply::Schedules(
                    self.schedules.iter().map(|(&id, e)| e.info(id)).collect(),
                ))
            }
            Request::PauseSchedule(id, pause) => self
                .schedules
                .get_mut(&id)
                .context("Расписание не найдено")?
                .pause(pause),
            Request::CancelSchedule(id) => {
                self.schedules
                    .remove(&id)
                    .context("Расписание не найдено")?;
            }
            Request::Notifications => {
                return Ok(Reply::Notifications(self.notices.drain(..).collect()))
            }
            Request::StopTask(id) => self.task(id)?.stop(),
            Request::RemoveTask(id) => {
                ensure!(
                    self.task(id)?.process.info().exit.is_some(),
                    "Сначала остановите задачу"
                );
                self.tasks.remove(&id);
            }
            Request::List => {
                return Ok(Reply::State(
                    self.processes.values().map(|p| p.info()).collect(),
                    self.layout.clone(),
                ))
            }
            Request::Layout(data) => self.layout = data,
            Request::Spawn(spec, size, label) => {
                let cmd = spec.into_builder();
                let line = cmd
                    .get_argv()
                    .iter()
                    .map(|v| v.to_string_lossy())
                    .collect::<Vec<_>>()
                    .join(" ");
                self.security
                    .check(xterm_core::security::Event::Process, &line)?;
                ensure!(self.processes.len() < 128, "Лимит 128 панелей");
                self.serial += 1;
                let process = Process::spawn(self.serial, cmd, size, label)?;
                let info = process.info();
                self.processes.insert(info.id, process);
                return Ok(Reply::Pane(info));
            }
            Request::Close(id) => {
                let p = self.processes.remove(&id).context("Unknown terminal")?;
                p.terminate();
                if self.processes.is_empty() {
                    self.layout.clear();
                }
            }
            Request::Stop => {
                for t in self.tasks.values() {
                    t.stop();
                }
                self.tasks.clear();
                for p in self.processes.values() {
                    p.terminate();
                }
                self.processes.clear();
            }
            Request::Attach(id) => {
                return Ok(Reply::Pane(
                    self.process(id).context("Unknown terminal")?.info(),
                ))
            }
        }
        Ok(Reply::Ok)
    }
    pub fn handle(&mut self, mut stream: Stream) -> Result<bool> {
        xterm_core::check_peer(&stream)?;
        stream.set_read_timeout(Some(Duration::from_secs(3)))?;
        stream.set_write_timeout(Some(Duration::from_secs(5)))?;
        let request = receive::<Request>(&mut stream)?;
        let stop = matches!(request, Request::Stop);
        let attach = if let Request::Attach(id) = request {
            self.process(id).cloned()
        } else {
            None
        };
        let response = self
            .request(request)
            .unwrap_or_else(|e| Reply::Error(format!("{e:#}")));
        send(&mut stream, &response)?;
        if let Some(process) = attach {
            stream.set_read_timeout(None)?;
            thread::spawn(move || {
                let _ = process.subscribe(stream);
            });
        }
        Ok(stop)
    }
}
pub fn run() -> Result<()> {
    let endpoint = Endpoint::current()?;
    let _lock = endpoint.lock("daemon")?;
    if endpoint.exists() {
        endpoint.cleanup();
    }
    let listener = endpoint.bind()?;
    let mut server = Server {
        security: xterm_core::security::Engine::new(xterm_core::security::root()?),
        ..Default::default()
    };
    loop {
        server.tick();
        match listener.accept() {
            Ok(stream) => {
                if server.handle(stream).unwrap_or(false) {
                    break;
                }
            }
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                let pause = if server.timed() { 20 } else { 50 };
                thread::sleep(Duration::from_millis(pause));
            }
            Err(e)
                if matches!(
                    e.kind(),
                    io::ErrorKind::ConnectionAborted
                        | io::ErrorKind::ConnectionReset
                        | io::ErrorKind::PermissionDenied
                        | io::ErrorKind::TimedOut
                        | io::ErrorKind::InvalidData
                ) =>
            {
                // Reject malformed or unauthenticated local probes without
                // stopping the daemon.
                continue;
            }
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(e.into()),
        }
    }
    endpoint.cleanup();
    Ok(())
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::time::Instant;

    #[test]
    fn cursor_query_without_client_and_replay_after_exit() {
        let mut cmd = CommandBuilder::new("/bin/sh");
        cmd.args([
            "-c",
            r#"stty raw -echo; printf '\033[6n'; dd bs=1 count=6 2>/dev/null"#,
        ]);
        let p = Process::spawn(1, cmd, TerminalSize::new(80, 24), "sh".into()).unwrap();
        let deadline = Instant::now() + Duration::from_secs(5);
        while p.info().exit.is_none() {
            assert!(
                Instant::now() < deadline,
                "Detached terminal did not answer DSR"
            );
            thread::sleep(Duration::from_millis(10));
        }
        let (mut client, server) = xterm_core::transport::pair().unwrap();
        client
            .set_read_timeout(Some(Duration::from_secs(3)))
            .unwrap();
        thread::spawn(move || p.subscribe(server).unwrap());
        let mut data = vec![];
        loop {
            match receive::<Output>(&mut client).unwrap() {
                Output::Bytes(bytes) => data.extend(bytes),
                Output::Resize(size) => assert_eq!(size, TerminalSize::new(80, 24)),
                Output::Exit(_) => break,
            }
        }
        assert_eq!(data, b"\x1b[6n\x1b[1;1R");
    }
}
