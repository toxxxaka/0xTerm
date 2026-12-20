use anyhow::{ensure, Context, Result};
use serde::{Deserialize, Serialize};
use std::{
    ffi::{OsStr, OsString},
    path::{Path, PathBuf},
};

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq)]
pub enum Engine {
    Podman,
    Docker,
}
impl Engine {
    pub fn bin(self) -> &'static str {
        match self {
            Self::Podman => "podman",
            Self::Docker => "docker",
        }
    }
    fn run(self, args: &[&str]) -> Result<String> {
        let program = crate::exec::cached(self.bin())?;
        let owned: Vec<&OsStr> = args.iter().map(OsStr::new).collect();
        let out = crate::exec::run(&program, &owned)?;
        ensure!(
            out.status.success(),
            "{}: {}",
            self.bin(),
            String::from_utf8_lossy(&out.stderr)
                .chars()
                .take(400)
                .collect::<String>()
        );
        Ok(String::from_utf8(out.stdout)?
            .trim_end_matches('\n')
            .to_owned())
    }
    pub fn stop(self, id: &str) -> Result<()> {
        check_id(id)?;
        self.run(&["stop", "-t", "2", id])?;
        Ok(())
    }
    pub fn create(self, image: &str) -> Result<Profile> {
        ensure!(
            !image.is_empty() && !image.starts_with('-') && !image.chars().any(char::is_whitespace),
            "Укажите локальный образ"
        );
        let id = self.run(&[
            "create",
            "--pull=never",
            "--network=none",
            "--cap-drop=ALL",
            "--security-opt=no-new-privileges",
            "--pids-limit=256",
            "--memory=1g",
            "--label=xterm.session=1",
            "--entrypoint=/bin/sh",
            image,
            "-c",
            "while sleep 3600; do :; done",
        ])?;
        check_id(&id)?;
        Ok(Profile::Container { engine: self, id })
    }
}
pub fn check_id(id: &str) -> Result<()> {
    ensure!(
        id.len() == 64 && id.bytes().all(|c| c.is_ascii_hexdigit()),
        "Неверный ID контейнера"
    );
    Ok(())
}
#[derive(Clone, Debug, Serialize, Deserialize, Default, PartialEq)]
pub enum Profile {
    #[default]
    Default,
    Bash,
    Zsh,
    Fish,
    PowerShell,
    WindowsPowerShell,
    Cmd,
    Wsl,
    Sh,
    Dash,
    Nu,
    Saved(u64),
    Ssh {
        id: u64,
        mode: crate::ssh::Mode,
    },
    Container {
        engine: Engine,
        id: String,
    },
}
impl Profile {
    pub fn choices() -> Vec<(Self, &'static str)> {
        // The palette and profile editor ask on every repaint. Bound PATH
        // probes (including UNC paths) without persisting availability.
        type Choices = Vec<(Profile, &'static str)>;
        thread_local! {
            static CACHE: std::cell::RefCell<Option<(std::time::Instant, Choices)>> =
                const { std::cell::RefCell::new(None) };
        }
        CACHE.with_borrow_mut(|cache| {
            if let Some((at, entries)) = cache {
                if at.elapsed() < std::time::Duration::from_secs(3) {
                    return entries.clone();
                }
            }
            let entries = Self::discover();
            *cache = Some((std::time::Instant::now(), entries.clone()));
            entries
        })
    }

    fn discover() -> Vec<(Self, &'static str)> {
        let mut entries = vec![(Self::Default, "System shell")];
        for (profile, name, bin) in [
            (Self::Bash, "Bash", "bash"),
            (Self::Zsh, "Zsh", "zsh"),
            (Self::Fish, "Fish", "fish"),
            (Self::Sh, "sh", "sh"),
            (Self::Dash, "Dash", "dash"),
            (Self::Nu, "Nushell", "nu"),
            (Self::PowerShell, "PowerShell 7", "pwsh"),
        ] {
            if crate::exec::available(bin) {
                entries.push((profile, name));
            }
        }
        #[cfg(windows)]
        for (profile, name, bin) in [
            (Self::Cmd, "CMD", "cmd.exe"),
            (Self::WindowsPowerShell, "Windows PowerShell", "powershell"),
            (Self::Wsl, "WSL", "wsl.exe"),
        ] {
            if crate::exec::available(bin) {
                entries.push((profile, name));
            }
        }
        entries
    }
    pub fn split_profile(&self) -> Self {
        match self {
            Self::Ssh { id, .. } => Self::Ssh {
                id: *id,
                mode: crate::ssh::Mode::Shell,
            },
            other => other.clone(),
        }
    }
    pub fn isolated(&self) -> bool {
        matches!(self, Self::Container { .. })
    }
    pub fn cwd(
        &self,
        launcher: u32,
        pane: usize,
        pid: Option<u32>,
        fallback: &Path,
    ) -> Result<PathBuf> {
        if let Self::Container { engine, id } = self {
            check_id(id)?;
            if pid.is_none() {
                return Ok(fallback.into());
            }
            let path = engine.run(&[
                "exec",
                id,
                "/bin/sh",
                "-c",
                &format!("readlink /proc/$(cat /tmp/.xterm-{launcher}-{pane})/cwd"),
            ])?;
            ensure!(path.starts_with('/'), "Нет каталога контейнера");
            return Ok(path.into());
        }
        #[cfg(target_os = "linux")]
        if let Some(pid) = pid {
            return std::fs::read_link(format!("/proc/{pid}/cwd"))
                .context("Не удалось прочитать текущий каталог");
        }
        Ok(fallback.into())
    }
    pub fn launch(
        &self,
        pane: usize,
        cwd: &Path,
        restoring: bool,
    ) -> Result<(Vec<OsString>, String)> {
        let bin = match self {
            Self::Default => return Ok((vec![], String::new())),
            Self::Ssh { id, mode } => {
                let c = crate::ssh::find(*id)?;
                ensure!(!restoring || c.reconnect, "Автоподключение SSH выключено");
                let mut args = c.arguments(*mode)?;
                args[0] = crate::exec::cached("ssh")?.into_os_string();
                return Ok((args, c.summary(*mode)));
            }
            Self::Dash => "dash",
            Self::Nu => "nu",
            Self::Saved(id) => return Ok((ShellLibrary::get(*id)?.command()?, String::new())),
            Self::Bash => {
                #[cfg(windows)]
                {
                    if let Some(path) = windows_bash() {
                        return Ok((vec![path], String::new()));
                    }
                }
                "bash"
            }
            Self::Zsh => "zsh",
            Self::Fish => "fish",
            Self::PowerShell => "pwsh",
            Self::WindowsPowerShell => "powershell",
            Self::Cmd => "cmd.exe",
            Self::Wsl => "wsl.exe",
            Self::Sh if cfg!(unix) => "/bin/sh",
            Self::Sh => "sh",
            Self::Container { engine, id } => {
                check_id(id)?;
                let state = engine.run(&[
                    "inspect",
                    "--format",
                    r#"{{index .Config.Labels "xterm.session"}} {{.State.Running}}"#,
                    id,
                ])?;
                ensure!(
                    matches!(state.as_str(), "1 false" | "1 true"),
                    "Контейнер не принадлежит xTerm"
                );
                if state == "1 false" {
                    engine.run(&["start", id])?;
                }
                // Передаём демону абсолютный путь: PATH демона не обязан
                // совпадать с PATH GUI-процесса.
                let program = crate::exec::cached(engine.bin())?;
                return Ok((
                    vec![
                        program.into_os_string(),
                        "exec".into(),
                        "-it".into(),
                        "-w".into(),
                        cwd.into(),
                        "-e".into(),
                        "TERM=xterm-256color".into(),
                        id.into(),
                        "/bin/sh".into(),
                        "-c".into(),
                        format!(
                            "echo $$ > /tmp/.xterm-{}-{pane}; exec /bin/sh -i",
                            std::process::id()
                        )
                        .into(),
                    ],
                    String::new(),
                ));
            }
        };
        Ok((vec![bin.into()], String::new()))
    }
}

/// Resolve Git Bash for Windows without modifying PATH or installing anything.
/// Prefers `bash.exe` already on PATH, then the standard Git for Windows
/// installation directories.
#[cfg(windows)]
fn windows_bash() -> Option<OsString> {
    if let Some(path) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&path) {
            for name in ["bash.exe", "bash"] {
                let candidate = dir.join(name);
                if candidate.is_file() {
                    return Some(candidate.into_os_string());
                }
            }
        }
    }
    let mut candidates = Vec::new();
    if let Some(profile) = std::env::var_os("ProgramFiles") {
        candidates.push(
            PathBuf::from(&profile)
                .join("Git")
                .join("bin")
                .join("bash.exe"),
        );
        candidates.push(
            PathBuf::from(&profile)
                .join("Git")
                .join("usr")
                .join("bin")
                .join("bash.exe"),
        );
    }
    if let Some(profile) = std::env::var_os("ProgramFiles(x86)") {
        candidates.push(
            PathBuf::from(&profile)
                .join("Git")
                .join("bin")
                .join("bash.exe"),
        );
    }
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        candidates.push(
            PathBuf::from(&local)
                .join("Programs")
                .join("Git")
                .join("bin")
                .join("bash.exe"),
        );
    }
    candidates
        .into_iter()
        .find(|p| p.is_file())
        .map(PathBuf::into_os_string)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn container_identity_and_shell_allowlist() {
        assert!(check_id(&"a".repeat(64)).is_ok());
        assert!(check_id("--help").is_err());
        assert!(Engine::Docker.create("--help").is_err());
        assert_eq!(
            Profile::PowerShell
                .launch(1, Path::new("/"), false)
                .unwrap()
                .0,
            vec![OsString::from("pwsh")]
        );
        assert!(serde_json::from_str::<Profile>(r#""/tmp/unknown""#).is_err());
        assert_eq!(
            Profile::Cmd.launch(1, Path::new("/"), false).unwrap().0,
            vec![OsString::from("cmd.exe")]
        );
        assert_eq!(
            Profile::Wsl.launch(1, Path::new("/"), false).unwrap().0,
            vec![OsString::from("wsl.exe")]
        );
    }
}

#[derive(Default, Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ShellSpec {
    pub id: u64,
    pub name: String,
    pub program: String,
    pub args: String,
    pub cwd: String,
    pub environment: String,
    pub login: bool,
    pub interactive: bool,
    pub favorite: bool,
}
impl ShellSpec {
    pub fn command(&self) -> Result<Vec<OsString>> {
        ensure!(
            !self.name.trim().is_empty() && !self.name.chars().any(char::is_control),
            "Enter a profile name"
        );
        ensure!(
            self.cwd.is_empty()
                || (Path::new(&self.cwd).is_absolute() && Path::new(&self.cwd).is_dir()),
            "Choose an absolute working directory"
        );
        ensure!(
            Path::new(&self.program).is_absolute() || !self.program.contains(['/', '\\']),
            "Use an absolute executable path or an installed program name"
        );
        self.env()?;
        let mut argv = vec![crate::exec::cached(&self.program)?.into_os_string()];
        if self.login {
            argv.push("-l".into());
        }
        if self.interactive {
            argv.push("-i".into());
        }
        argv.extend(self.args.lines().map(OsString::from));
        Ok(argv)
    }
    pub fn env(&self) -> Result<crate::project::Env> {
        let mut env = crate::project::Env::default();
        for line in self.environment.lines().filter(|l| !l.is_empty()) {
            let (k, v) = line.split_once('=').context("Expected NAME=value")?;
            ensure!(
                !k.is_empty()
                    && k.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
                    && !v.contains('\0'),
                "Invalid environment variable"
            );
            env.insert(k.into(), v.into());
        }
        Ok(env)
    }
}
#[derive(Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ShellLibrary {
    pub custom: Vec<ShellSpec>,
    pub default: Profile,
    pub recent: Vec<Profile>,
}
impl ShellLibrary {
    pub fn load() -> Result<Self> {
        Ok(crate::session::read("shells.json")?.unwrap_or_default())
    }
    pub fn save(&self) -> Result<()> {
        crate::session::write("shells.json", self)
    }
    pub fn get(id: u64) -> Result<ShellSpec> {
        Self::load()?
            .custom
            .into_iter()
            .find(|s| s.id == id)
            .context("Profile was deleted")
    }
    pub fn entries(&self) -> Vec<(Profile, String)> {
        let mut entries: Vec<_> = Profile::choices()
            .into_iter()
            .map(|(p, n)| (p, n.to_owned()))
            .collect();
        entries.extend(self.custom.iter().map(|s| {
            (
                Profile::Saved(s.id),
                format!("{}{}", if s.favorite { "★ " } else { "" }, s.name),
            )
        }));
        entries.sort_by_key(|(p, n)| {
            (
                !n.starts_with('★'),
                self.recent
                    .iter()
                    .position(|v| v == p)
                    .unwrap_or(usize::MAX),
            )
        });
        entries
    }
}

#[test]
#[ignore = "manual shell discovery benchmark"]
fn shell_picker_cost() {
    let mut samples = Vec::new();
    for _ in 0..501 {
        let start = std::time::Instant::now();
        std::hint::black_box(Profile::choices());
        samples.push(start.elapsed().as_nanos());
    }
    let first = samples.remove(0);
    samples.sort_unstable();
    println!(
        "picker ns first={first} median={} p95={}",
        samples[249], samples[474]
    );
}
