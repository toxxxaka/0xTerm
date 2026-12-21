//! Shared terminal dimensions, IPC framing and private per-user endpoints.
use alacritty_terminal::grid::Dimensions;
use anyhow::{ensure, Context, Result};
use bincode::Options;
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use std::{
    fs::{self, File},
    hash::{DefaultHasher, Hash, Hasher},
    io::{self, Read, Write},
    path::PathBuf,
};
pub mod palette;
/// Single authoritative product version from the workspace manifest.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

pub mod platform;
pub mod security;
pub mod transport;

/// Production Ed25519 public key (raw 32 bytes, hex) used to authenticate
/// update manifests. The private signing key is never stored in this
/// repository. Shared with the updater helper binary.
pub const UPDATE_PUBLIC_KEY_HEX: &str =
    "08a91b00c4ab19b06260121cda1cac67949e08cdcacaccad61ef918b33f0ec73";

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
/// Serializable description of a process to spawn in a PTY.
///
/// Keeping this in the shared crate avoids serializing `portable_pty`'s
/// platform-specific `CommandBuilder` across the IPC boundary.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CommandSpec {
    pub program: String,
    pub args: Vec<String>,
    pub env: Vec<(String, String)>,
    pub cwd: Option<PathBuf>,
}
impl CommandSpec {
    pub fn from_builder(builder: &portable_pty::CommandBuilder) -> Self {
        let argv = builder.get_argv();
        let program = argv
            .first()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        let args = argv
            .iter()
            .skip(1)
            .map(|s| s.to_string_lossy().into_owned())
            .collect();
        let env = builder
            .iter_full_env_as_str()
            .map(|(k, v)| (k.to_owned(), v.to_owned()))
            .collect();
        let cwd = builder
            .get_cwd()
            .map(|c| PathBuf::from(c.to_string_lossy().into_owned()));
        Self {
            program,
            args,
            env,
            cwd,
        }
    }
    pub fn into_builder(self) -> portable_pty::CommandBuilder {
        let mut builder = portable_pty::CommandBuilder::new(&self.program);
        builder.args(&self.args);
        builder.env_clear();
        for (key, value) in self.env {
            builder.env(key, value);
        }
        if let Some(cwd) = self.cwd {
            builder.cwd(cwd);
        }
        builder
    }
}
#[derive(Serialize, Deserialize)]
pub enum Request {
    List,
    Layout(Vec<u8>),
    Spawn(CommandSpec, TerminalSize, String),
    Attach(u64),
    Close(u64),
    Stop,
    Dashboard,
    RunTask(TaskSpec, CommandSpec),
    StopTask(u64),
    RemoveTask(u64),
    Schedule(ScheduleSpec, CommandSpec),
    Schedules,
    PauseSchedule(u64, bool),
    CancelSchedule(u64),
    Notifications,
    RunNotified(TaskSpec, CommandSpec),
    RunTunnel(String, CommandSpec),
    /// Close an empty daemon after the last pane is removed. Appended for
    /// compatibility with existing request discriminants.
    StopIfIdle,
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
        let dir = platform::runtime_root()?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::{DirBuilderExt, MetadataExt};
            let uid = rustix::process::geteuid().as_raw();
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
        }
        #[cfg(not(unix))]
        fs::create_dir_all(&dir)?;
        let mut hash = DefaultHasher::new();
        #[cfg(unix)]
        std::env::var_os("XDG_CONFIG_HOME").hash(&mut hash);
        #[cfg(not(unix))]
        platform::config_root().ok().hash(&mut hash);
        let extension = if cfg!(windows) { "endpoint" } else { "sock" };
        Ok(Self(
            dir.join(format!("v1-{:x}.{extension}", hash.finish())),
        ))
    }
    pub fn lock(&self, name: &str) -> Result<File> {
        let path = self.0.with_extension(name);
        let mut opts = File::options();
        opts.create(true).truncate(false).read(true).write(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(0o600);
        }
        let f = opts.open(path)?;
        f.try_lock()
            .with_context(|| format!("xTerm {name} уже запущен"))?;
        Ok(f)
    }
    pub fn connect(&self) -> io::Result<transport::Stream> {
        transport::connect(&self.0)
    }
    pub fn bind(&self) -> io::Result<transport::Listener> {
        transport::Listener::bind(&self.0)
    }
    pub fn exists(&self) -> bool {
        self.0.exists()
    }
    pub fn cleanup(&self) {
        let _ = fs::remove_file(&self.0);
    }
}
pub fn exchange(stream: &mut transport::Stream, req: &Request) -> Result<Reply> {
    send(stream, req)?;
    match receive(stream)? {
        Reply::Error(e) => anyhow::bail!("{e}"),
        reply => Ok(reply),
    }
}

#[cfg(unix)]
pub fn detach() -> io::Result<()> {
    rustix::process::setsid().map(|_| ()).map_err(Into::into)
}

pub fn check_peer(stream: &transport::Stream) -> io::Result<()> {
    transport::check_peer(stream)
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

#[cfg(test)]
mod version_tests {
    use super::*;

    /// Every label must come from the workspace manifest. If a stale literal
    /// ever sneaks in, this test fails before packaging can ship it.
    #[test]
    fn single_manifest_version() {
        let manifest = include_str!("../../../Cargo.toml");
        let workspace = manifest
            .split_once("[workspace.package]")
            .expect("workspace.package section")
            .1;
        let line = workspace
            .lines()
            .map(str::trim)
            .find(|l| l.starts_with("version = "))
            .expect("workspace version");
        let manifest_version = line.split('"').nth(1).expect("quoted version");
        assert_eq!(VERSION, manifest_version);
        assert_eq!(env!("CARGO_PKG_VERSION"), manifest_version);
        assert!(manifest.contains("version.workspace = true"));
    }
}
