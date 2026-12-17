//! Shared terminal dimensions, IPC framing and private per-user endpoints.
use alacritty_terminal::grid::Dimensions;
use anyhow::{ensure, Context, Result};
use bincode::Options;
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use std::{
    fs::{self, File},
    hash::{DefaultHasher, Hash, Hasher},
    io::{self, Read, Write},
    os::unix::{
        fs::{DirBuilderExt, MetadataExt, OpenOptionsExt},
        net::UnixStream,
    },
    path::PathBuf,
};
pub mod palette;
pub mod security;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct TerminalSize {
    pub columns: usize,
    pub screen_lines: usize,
}
impl TerminalSize {
    pub const fn new(columns: usize, screen_lines: usize) -> Self {
        Self {
            columns,
            screen_lines,
        }
    }
    pub fn pty(self) -> Result<portable_pty::PtySize> {
        ensure!(
            (2..=500).contains(&self.columns) && (1..=300).contains(&self.screen_lines),
            "Invalid terminal size"
        );
        Ok(portable_pty::PtySize {
            rows: self.screen_lines as u16,
            cols: self.columns as u16,
            pixel_width: 0,
            pixel_height: 0,
        })
    }
}
impl Dimensions for TerminalSize {
    fn total_lines(&self) -> usize {
        self.screen_lines
    }
    fn screen_lines(&self) -> usize {
        self.screen_lines
    }
    fn columns(&self) -> usize {
        self.columns
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Info {
    pub id: u64,
    pub pid: Option<u32>,
    pub label: String,
    pub size: TerminalSize,
    pub exit: Option<String>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct TaskSpec {
    pub name: String,
    pub command: String,
    pub cwd: PathBuf,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct TaskInfo {
    pub spec: TaskSpec,
    pub process: Info,
    pub elapsed: u64,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Dashboard {
    pub pid: u32,
    pub uptime: u64,
    pub panels: Vec<Info>,
    pub tasks: Vec<TaskInfo>,
    pub history_bytes: usize,
}
#[derive(Serialize, Deserialize)]
pub struct ScheduleSpec {
    pub task: TaskSpec,
    pub delay: u64,
    pub interval: Option<u64>,
    pub desktop: bool,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ScheduleInfo {
    pub id: u64,
    pub task: TaskSpec,
    pub remaining: u64,
    pub interval: Option<u64>,
    pub paused: bool,
    pub running: Option<u64>,
    pub desktop: bool,
    pub error: Option<String>,
}
#[derive(Serialize, Deserialize)]
pub enum Request {
    List,
    Layout(Vec<u8>),
    Spawn(Box<portable_pty::CommandBuilder>, TerminalSize, String),
    Attach(u64),
    Close(u64),
    Stop,
    Dashboard,
    RunTask(TaskSpec, Box<portable_pty::CommandBuilder>),
    StopTask(u64),
    RemoveTask(u64),
    Schedule(ScheduleSpec, Box<portable_pty::CommandBuilder>),
    Schedules,
    PauseSchedule(u64, bool),
    CancelSchedule(u64),
    Notifications,
    RunNotified(TaskSpec, Box<portable_pty::CommandBuilder>),
}
#[derive(Serialize, Deserialize)]
pub enum Reply {
    Ok,
    Error(String),
    Pane(Info),
    State(Vec<Info>, Vec<u8>),
    Dashboard(Dashboard),
    Schedules(Vec<ScheduleInfo>),
    Notifications(Vec<String>),
}
#[derive(Serialize, Deserialize)]
pub enum Input {
    Write(#[serde(with = "payload")] Vec<u8>),
    Resize(TerminalSize),
}
#[derive(Serialize, Deserialize, Debug)]
pub enum Output {
    Bytes(#[serde(with = "payload")] Vec<u8>),
    Resize(TerminalSize),
    Exit(String),
}

// Bincode encodes a byte slice identically to Vec<u8>. The byte-specific
// serde path copies whole frames instead of serializing each byte separately.
mod payload {
    use serde::{Deserialize, Deserializer, Serializer};
    pub fn serialize<S: Serializer>(bytes: &[u8], s: S) -> Result<S::Ok, S::Error> {
        s.serialize_bytes(bytes)
    }
    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<u8>, D::Error> {
        <&[u8]>::deserialize(d).map(<[u8]>::to_vec)
    }
}
const LIMIT: u64 = 16 * 1024 * 1024;
pub fn send(w: &mut impl Write, value: &impl Serialize) -> io::Result<()> {
    let mut data = Vec::with_capacity(64);
    data.extend_from_slice(&[0; 4]);
    bincode::options()
        .with_limit(LIMIT)
        .serialize_into(&mut data, value)
        .map_err(io::Error::other)?;
    let len = (data.len() - 4) as u32;
    data[..4].copy_from_slice(&len.to_be_bytes());
    w.write_all(&data)
}
pub fn receive<T: DeserializeOwned>(r: &mut impl Read) -> io::Result<T> {
    let mut header = [0; 4];
    r.read_exact(&mut header)?;
    let len = u32::from_be_bytes(header) as usize;
    if len as u64 > LIMIT {
        return Err(io::Error::other("IPC frame too large"));
    }
    let mut data = vec![0; len];
    r.read_exact(&mut data)?;
    bincode::options()
        .with_limit(LIMIT)
        .deserialize(&data)
        .map_err(io::Error::other)
}

#[derive(Clone)]
pub struct Endpoint(pub PathBuf);
impl Endpoint {
    pub fn current() -> Result<Self> {
        let uid = rustix::process::geteuid().as_raw();
        let base = std::env::var_os("XDG_RUNTIME_DIR")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute() && p.is_dir())
            .unwrap_or_else(|| PathBuf::from("/tmp"));
        let dir = base.join(format!("xterm-rs-{uid}"));
        match fs::DirBuilder::new().mode(0o700).create(&dir) {
            Err(e) if e.kind() != io::ErrorKind::AlreadyExists => return Err(e.into()),
            _ => {}
        }
        let m = fs::symlink_metadata(&dir)?;
        ensure!(
            m.is_dir() && m.uid() == uid && m.mode() & 0o077 == 0,
            "Небезопасный каталог IPC: {}",
            dir.display()
        );
        let mut hash = DefaultHasher::new();
        std::env::var_os("XDG_CONFIG_HOME").hash(&mut hash);
        Ok(Self(dir.join(format!("v1-{:x}.sock", hash.finish()))))
    }
    pub fn lock(&self, name: &str) -> Result<File> {
        let f = File::options()
            .create(true)
            .truncate(false)
            .mode(0o600)
            .read(true)
            .write(true)
            .open(self.0.with_extension(name))?;
        f.try_lock()
            .with_context(|| format!("xTerm {name} уже запущен"))?;
        Ok(f)
    }
    pub fn connect(&self) -> io::Result<UnixStream> {
        let stream = UnixStream::connect(&self.0)?;
        check_peer(&stream)?;
        Ok(stream)
    }
}
pub fn exchange(stream: &mut UnixStream, req: &Request) -> Result<Reply> {
    send(stream, req)?;
    match receive(stream)? {
        Reply::Error(e) => anyhow::bail!("{e}"),
        reply => Ok(reply),
    }
}

pub fn detach() -> io::Result<()> {
    rustix::process::setsid().map(|_| ()).map_err(Into::into)
}

pub fn check_peer(_stream: &UnixStream) -> io::Result<()> {
    #[cfg(target_os = "linux")]
    if rustix::net::sockopt::socket_peercred(_stream)?.uid != rustix::process::geteuid() {
        return Err(io::Error::from(io::ErrorKind::PermissionDenied));
    }
    Ok(())
}

#[cfg(test)]
mod wire_tests {
    use super::*;
    #[test]
    fn bytes_preserve_legacy_framing() {
        #[derive(Serialize)]
        enum LegacyOutput {
            Bytes(Vec<u8>),
        }
        let bytes: Vec<u8> = (0..=255).cycle().take(16384).collect();
        let mut old = vec![];
        let mut new = vec![];
        send(&mut old, &LegacyOutput::Bytes(bytes.clone())).unwrap();
        send(&mut new, &Output::Bytes(bytes.clone())).unwrap();
        assert_eq!(old, new);
        assert!(
            matches!(receive::<Output>(&mut old.as_slice()).unwrap(),Output::Bytes(v) if v==bytes)
        );
    }
}
