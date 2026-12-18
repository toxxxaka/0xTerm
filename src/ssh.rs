//! Saved SSH endpoints and OpenSSH argument construction. No shell evaluation.
use crate::session;
use anyhow::{ensure, Context, Result};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashSet,
    ffi::OsString,
    net::IpAddr,
    path::{Path, PathBuf},
};

const FILE: &str = "ssh.json";

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum Mode {
    Full,
    Shell,
    Tunnel,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum Direction {
    Local,
    Remote,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum AuthMethod {
    #[default]
    Key,
    Agent,
    Password,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Forward {
    pub direction: Direction,
    #[serde(default = "loopback")]
    pub bind: String,
    pub listen: u16,
    pub host: String,
    pub port: u16,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub group: String,
    #[serde(default)]
    pub favorite: bool,
    #[serde(default = "yes")]
    pub auto_reconnect: bool,
}
pub fn loopback() -> String {
    "127.0.0.1".into()
}
fn yes() -> bool {
    true
}
impl Default for Forward {
    fn default() -> Self {
        Self {
            direction: Direction::Local,
            bind: loopback(),
            listen: 8080,
            host: "127.0.0.1".into(),
            port: 80,
            name: String::new(),
            group: String::new(),
            favorite: false,
            auto_reconnect: true,
        }
    }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Connection {
    pub id: u64,
    pub name: String,
    pub host: String,
    pub port: u16,
    pub user: String,
    pub identity: String,
    #[serde(default)]
    pub auth: AuthMethod,
    #[serde(default)]
    pub proxy_jump: String,
    #[serde(default = "default_timeout")]
    pub timeout: u32,
    #[serde(default = "default_keepalive")]
    pub keepalive: u32,
    #[serde(default)]
    pub startup_dir: String,
    #[serde(default)]
    pub startup_commands: String,
    #[serde(default)]
    pub env_vars: String,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub folder: String,
    #[serde(default)]
    pub notes: String,
    #[serde(default)]
    pub favorite: bool,
    #[serde(default)]
    pub last_used: u64,
    pub forwards: Vec<Forward>,
    pub socks: Option<u16>,
    pub domains: String,
    pub reconnect: bool,
    #[serde(skip)]
    pub password: String,
    #[serde(skip)]
    pub passphrase: String,
}
fn default_timeout() -> u32 {
    15
}
fn default_keepalive() -> u32 {
    20
}
impl Default for Connection {
    fn default() -> Self {
        Self {
            id: 0,
            name: String::new(),
            host: String::new(),
            port: 22,
            user: String::new(),
            identity: String::new(),
            auth: AuthMethod::Key,
            proxy_jump: String::new(),
            timeout: 15,
            keepalive: 20,
            startup_dir: String::new(),
            startup_commands: String::new(),
            env_vars: String::new(),
            tags: vec![],
            folder: String::new(),
            notes: String::new(),
            favorite: false,
            last_used: 0,
            password: String::new(),
            passphrase: String::new(),
            forwards: vec![],
            socks: None,
            domains: String::new(),
            reconnect: true,
        }
    }
}
pub fn load() -> Result<Vec<Connection>> {
    let list: Vec<Connection> = session::read(FILE)?.unwrap_or_default();
    let mut ids = HashSet::new();
    ensure!(
        list.iter().all(|c| c.id != 0 && ids.insert(c.id)),
        "Повтор или отсутствие ID в ssh.json"
    );
    Ok(list)
}
pub fn find(id: u64) -> Result<Connection> {
    let mut c = load()?
        .into_iter()
        .find(|c| c.id == id)
        .context("SSH-профиль удалён или недоступен")?;
    c.password = crate::vault::get_secret(&format!("ssh-password:{id}")).unwrap_or_default();
    c.passphrase = crate::vault::get_secret(&format!("ssh-passphrase:{id}")).unwrap_or_default();
    Ok(c)
}
pub fn store_secrets(c: &Connection) -> Result<()> {
    if c.id == 0 {
        return Ok(());
    }
    if c.password.is_empty() {
        let _ = crate::vault::delete_secret(&format!("ssh-password:{}", c.id));
    } else {
        crate::vault::set_secret(&format!("ssh-password:{}", c.id), &c.password)?;
    }
    if c.passphrase.is_empty() {
        let _ = crate::vault::delete_secret(&format!("ssh-passphrase:{}", c.id));
    } else {
        crate::vault::set_secret(&format!("ssh-passphrase:{}", c.id), &c.passphrase)?;
    }
    Ok(())
}
pub fn save(list: &[Connection]) -> Result<()> {
    session::write(FILE, &list)
}
fn domain(s: &str) -> bool {
    s.len() <= 253
        && s.split('.').all(|label| {
            !label.is_empty()
                && label.len() <= 63
                && !label.starts_with('-')
                && !label.ends_with('-')
                && label
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || c == b'-')
        })
}
fn host(s: &str) -> bool {
    s.parse::<IpAddr>().is_ok() || domain(s.strip_suffix('.').unwrap_or(s))
}
fn target(s: &str) -> String {
    if s.contains(':') {
        format!("[{s}]")
    } else {
        s.to_owned()
    }
}
impl Connection {
    pub fn rules(&self) -> Result<Vec<String>> {
        let mut rules = Vec::new();
        for token in self
            .domains
            .split(|c: char| c == ',' || c.is_whitespace())
            .filter(|s| !s.is_empty())
        {
            let name = token.to_ascii_lowercase();
            ensure!(
                domain(&name),
                "Неверный домен: {token}. Пример: example.org"
            );
            if !rules.contains(&name) {
                rules.push(name);
            }
        }
        Ok(rules)
    }
    pub fn validate(&self) -> Result<()> {
        ensure!(
            !self.name.trim().is_empty()
                && self.name.chars().count() <= 64
                && !self.name.chars().any(char::is_control),
            "Введите название профиля (до 64 символов)"
        );
        ensure!(
            host(&self.host) && self.port > 0,
            "Нужен адрес сервера без логина и ненулевой порт"
        );
        ensure!(
            !self.user.starts_with('-')
                && self
                    .user
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b)),
            "Недопустимый логин"
        );
        ensure!(
            self.identity.is_empty()
                || ((Path::new(&self.identity).is_absolute() || self.identity.starts_with("~/"))
                    && !self.identity.chars().any(char::is_control)),
            "Нужен абсолютный путь к ключу или ~/.ssh/…"
        );
        ensure!(
            self.proxy_jump.is_empty()
                || (self.proxy_jump.len() <= 253
                    && !self.proxy_jump.starts_with('-')
                    && self
                        .proxy_jump
                        .bytes()
                        .all(|b| !b.is_ascii_control() && !b.is_ascii_whitespace())),
            "Недопустимый ProxyJump"
        );
        ensure!(
            (1..=300).contains(&self.timeout) && self.keepalive <= 3600,
            "Таймаут 1–300 с, keepalive 0–3600 с"
        );
        ensure!(
            !self.startup_dir.chars().any(char::is_control)
                && self.startup_commands.len() <= 16384
                && !self.startup_commands.contains('\0'),
            "Недопустимый каталог или команды запуска"
        );
        ensure!(
            self.folder.len() <= 200
                && self.notes.len() <= 4000
                && !self.folder.chars().any(char::is_control),
            "Недопустимая папка или заметки"
        );
        for line in self.env_vars.lines().filter(|l| !l.trim().is_empty()) {
            let Some((k, v)) = line.split_once('=') else {
                anyhow::bail!("Переменные окружения: формат KEY=VALUE");
            };
            ensure!(
                !k.is_empty()
                    && k.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
                    && !v.chars().any(char::is_control),
                "Недопустимая переменная окружения"
            );
        }
        let mut used = HashSet::new();
        if let Some(port) = self.socks {
            ensure!(port > 0, "Некорректный SOCKS-порт");
            used.insert((false, port));
            self.rules()?;
        }
        for f in &self.forwards {
            ensure!(
                f.listen > 0 && f.port > 0 && host(&f.host) && host(&f.bind),
                "Проверьте адрес и порты проброса"
            );
            ensure!(
                used.insert((f.direction == Direction::Remote, f.listen)),
                "Повтор слушающего порта {}",
                f.listen
            );
        }
        Ok(())
    }
    pub fn has_tunnels(&self) -> bool {
        !self.forwards.is_empty() || self.socks.is_some()
    }
    pub fn arguments(&self, mode: Mode) -> Result<Vec<OsString>> {
        self.validate()?;
        ensure!(
            mode != Mode::Tunnel || self.has_tunnels(),
            "Добавьте проброс или SOCKS5"
        );
        // Use explicit settings so an unrelated Host * block cannot add forwards or commands.
        let mut args: Vec<OsString> = vec![
            "ssh".into(),
            "-F".into(),
            "none".into(),
            "-a".into(),
            "-x".into(),
        ];
        for option in [
            "StrictHostKeyChecking=ask".to_string(),
            "ExitOnForwardFailure=yes".to_string(),
            format!("ConnectTimeout={}", self.timeout),
            format!("ServerAliveInterval={}", self.keepalive),
            "ServerAliveCountMax=3".to_string(),
        ] {
            args.push("-o".into());
            args.push(option.into());
        }
        if self.auth == AuthMethod::Password {
            args.extend([
                "-o".into(),
                "PreferredAuthentications=password,keyboard-interactive".into(),
                "-o".into(),
                "PubkeyAuthentication=no".into(),
            ]);
        }
        if !self.proxy_jump.is_empty() {
            args.extend(["-J".into(), self.proxy_jump.clone().into()]);
        }
        args.extend(["-p".into(), self.port.to_string().into()]);
        if !self.user.is_empty() {
            args.extend([OsString::from("-l"), self.user.clone().into()]);
        }
        if self.auth == AuthMethod::Key && !self.identity.is_empty() {
            args.extend([
                "-o".into(),
                "IdentitiesOnly=yes".into(),
                "-i".into(),
                OsString::from(&self.identity),
            ]);
        }
        for line in self.env_vars.lines().filter(|l| !l.trim().is_empty()) {
            args.extend(["-o".into(), format!("SetEnv={}", line.trim()).into()]);
        }
        args.push(if mode == Mode::Tunnel { "-N" } else { "-t" }.into());
        if mode != Mode::Shell {
            for f in &self.forwards {
                args.push(
                    if f.direction == Direction::Local {
                        "-L"
                    } else {
                        "-R"
                    }
                    .into(),
                );
                args.push(format!("{}:{}:{}:{}", f.bind, f.listen, target(&f.host), f.port).into());
            }
            if let Some(port) = self.socks {
                args.push("-D".into());
                args.push(format!("127.0.0.1:{port}").into());
            }
        }
        args.push("--".into());
        args.push(self.host.clone().into());
        if mode != Mode::Tunnel {
            let mut remote = String::new();
            if !self.startup_dir.trim().is_empty() {
                remote.push_str(&format!(
                    "cd -- {} && ",
                    shell_single_quote(self.startup_dir.trim())
                ));
            }
            let commands = self.startup_commands.trim();
            if !commands.is_empty() {
                remote.push_str(commands);
            }
            if !remote.is_empty() {
                args.push(remote.into());
            }
        }
        Ok(args)
    }
    pub fn summary(&self, mode: Mode) -> String {
        let mut parts = vec![format!("{}:{}", target(&self.host), self.port)];
        if mode != Mode::Shell {
            for f in &self.forwards {
                let side = if f.direction == Direction::Local {
                    "L"
                } else {
                    "R"
                };
                parts.push(format!(
                    "{side} {} → {}:{}",
                    f.listen,
                    target(&f.host),
                    f.port
                ));
            }
            if let Some(port) = self.socks {
                parts.push(format!("SOCKS5 127.0.0.1:{port}"));
            }
        }
        parts.join("   ·   ")
    }
    pub fn known_host_fingerprint(&self) -> Option<String> {
        let key = if self.port == 22 {
            self.host.clone()
        } else {
            format!("[{}]:{}", self.host, self.port)
        };
        let keygen = crate::exec::cached("ssh-keygen").ok()?;
        let out = std::process::Command::new(&keygen)
            .args(["-F", &key, "-l"])
            .output()
            .ok()?;
        if !out.status.success() {
            return None;
        }
        let text = String::from_utf8_lossy(&out.stdout);
        let line = text.lines().next()?.trim();
        line.split_whitespace()
            .find(|w| w.contains("SHA256:") || w.contains("MD5:"))
            .map(|w| w.to_string())
    }
    pub fn pac(&self) -> Result<String> {
        self.validate()?;
        let port = self.socks.context("Включите SOCKS5")?;
        let domains = self.rules()?;
        ensure!(!domains.is_empty(), "Добавьте домены для маршрутизации");
        let list = serde_json::to_string(&domains)?;
        Ok(format!(
            r#"function FindProxyForURL(url, host) {{
  host = host.toLowerCase().replace(/\.$/, "");
  var domains = {list};
  for (var i = 0; i < domains.length; i++) {{
    var d = domains[i];
    if (host === d || host.slice(-d.length - 1) === "." + d)
      return "SOCKS5 127.0.0.1:{port}";
  }}
  return "DIRECT";
}}
"#
        ))
    }
    pub fn export(&self) -> Result<PathBuf> {
        let path = crate::prompt::path()?.with_file_name(format!("ssh-{}.pac", self.id));
        session::atomic(&path, self.pac()?.as_bytes())?;
        Ok(path)
    }
}

/// Configure SSH_ASKPASS for saved password/key passphrase without putting
/// secrets on the command line, in logs or in terminal output.
pub fn apply_askpass_env(command: &mut portable_pty::CommandBuilder, c: &Connection) {
    let secret = if !c.password.is_empty() {
        Some(c.password.as_str())
    } else if !c.passphrase.is_empty() {
        Some(c.passphrase.as_str())
    } else {
        None
    };
    let Some(secret) = secret else { return };
    if let Ok(exe) = std::env::current_exe() {
        command.env("SSH_ASKPASS", exe);
        command.env("SSH_ASKPASS_REQUIRE", "force");
        command.env("DISPLAY", "0xterm");
        command.env("XTERM_ASKPASS_SECRET", secret);
    } else {
        command.env("SSH_ASKPASS_REQUIRE", "never");
    }
}
fn apply_askpass_std(cmd: &mut std::process::Command, c: &Connection) {
    let secret = if !c.password.is_empty() {
        Some(c.password.as_str())
    } else if !c.passphrase.is_empty() {
        Some(c.passphrase.as_str())
    } else {
        None
    };
    if let (Some(secret), Ok(exe)) = (secret, std::env::current_exe()) {
        cmd.env("SSH_ASKPASS", exe)
            .env("SSH_ASKPASS_REQUIRE", "force")
            .env("DISPLAY", "0xterm")
            .env("XTERM_ASKPASS_SECRET", secret);
    }
}
pub fn run_ssh_command(c: &Connection, extra_after_host: Option<&str>) -> Result<String> {
    let args = c.arguments(Mode::Shell)?;
    // arguments() начинается с литерала "ssh"; выкидываем его.
    let mut owned: Vec<OsString> = args.into_iter().skip(1).collect();
    if let Some(extra) = extra_after_host {
        owned.push(extra.into());
    }
    let ssh = crate::exec::cached("ssh")
        .map_err(|e| anyhow::anyhow!("{e:#}. Установите OpenSSH-клиент для этой операции"))?;
    let mut cmd = std::process::Command::new(&ssh);
    cmd.args(&owned);
    apply_askpass_std(&mut cmd, c);
    let out = cmd.output().context("launch ssh")?;
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    if out.status.success() {
        Ok(text.trim().to_string())
    } else {
        anyhow::bail!("ssh failed ({}): {}", out.status, text.trim())
    }
}

fn shell_single_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "'\\''"))
}

/// Parse simple Host blocks from an OpenSSH config; ignores wildcard blocks.
pub fn import_openssh_config(text: &str) -> Vec<Connection> {
    let mut out: Vec<Connection> = Vec::new();
    let mut current: Option<Connection> = None;
    for raw in text.lines() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let (key, value) = line.split_once(char::is_whitespace).unwrap_or((line, ""));
        let key = key.to_ascii_lowercase();
        let value = value.trim();
        if key == "host" {
            if let Some(c) = current.take() {
                if c.validate().is_ok() {
                    out.push(c);
                }
            }
            if value.is_empty()
                || value.contains('*')
                || value.contains('?')
                || value.contains('!')
                || value.starts_with('-')
            {
                current = None;
                continue;
            }
            current = Some(Connection {
                name: value.to_string(),
                host: value.to_string(),
                id: 1,
                ..Default::default()
            });
            continue;
        }
        let Some(c) = current.as_mut() else { continue };
        match key.as_str() {
            "hostname" if host(value) => c.host = value.to_string(),
            "user" if !value.starts_with('-') => c.user = value.to_string(),
            "port" => {
                if let Ok(p) = value.parse::<u16>() {
                    if p > 0 {
                        c.port = p;
                    }
                }
            }
            "identityfile" => {
                let path = if let Some(rel) = value.strip_prefix("~/") {
                    if cfg!(windows) {
                        std::env::var("USERPROFILE")
                            .map(|h| PathBuf::from(h).join(rel))
                            .unwrap_or_else(|_| PathBuf::from(value))
                    } else {
                        std::env::var("HOME")
                            .map(|h| PathBuf::from(h).join(rel))
                            .unwrap_or_else(|_| PathBuf::from(value))
                    }
                } else {
                    PathBuf::from(value)
                };
                c.identity = path.to_string_lossy().into_owned();
                c.auth = AuthMethod::Key;
            }
            "proxyjump" if !value.starts_with('-') => c.proxy_jump = value.to_string(),
            "connecttimeout" => {
                if let Ok(t) = value.parse::<u32>() {
                    c.timeout = t.clamp(1, 300);
                }
            }
            "serveraliveinterval" => {
                if let Ok(t) = value.parse::<u32>() {
                    c.keepalive = t.min(3600);
                }
            }
            _ => {}
        }
    }
    if let Some(c) = current.take() {
        if c.validate().is_ok() {
            out.push(c);
        }
    }
    // Ensure unique deterministic ids for import preview; caller assigns final ids.
    for (i, c) in out.iter_mut().enumerate() {
        c.id = (i + 1) as u64;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    fn sample() -> Connection {
        Connection {
            id: 7,
            name: "test".into(),
            host: "host.invalid".into(),
            user: "guest".into(),
            port: 2222,
            forwards: vec![
                Forward::default(),
                Forward {
                    direction: Direction::Remote,
                    listen: 9001,
                    host: "::1".into(),
                    port: 5432,
                    ..Default::default()
                },
            ],
            socks: Some(1080),
            domains: "Example.org, internal.example.net".into(),
            ..Default::default()
        }
    }
    #[test]
    fn modes_and_splits() {
        let c = sample();
        let full = c.arguments(Mode::Full).unwrap();
        for arg in [
            "-t",
            "-L",
            "127.0.0.1:8080:127.0.0.1:80",
            "-R",
            "127.0.0.1:9001:[::1]:5432",
            "-D",
            "127.0.0.1:1080",
            "StrictHostKeyChecking=ask",
            "ExitOnForwardFailure=yes",
        ] {
            assert!(full.contains(&OsString::from(arg)));
        }
        let tunnel = c.arguments(Mode::Tunnel).unwrap();
        assert!(tunnel.contains(&OsString::from("-N")));
        let shell = c.arguments(Mode::Shell).unwrap();
        for arg in ["-N", "-L", "-R", "-D"] {
            assert!(!shell.contains(&OsString::from(arg)));
        }
        use crate::profile::Profile;
        assert_eq!(
            Profile::Ssh {
                id: 7,
                mode: Mode::Tunnel
            }
            .split_profile(),
            Profile::Ssh {
                id: 7,
                mode: Mode::Shell
            }
        );
    }
    #[test]
    fn imports_openssh_hosts_and_auth_options() {
        let list = import_openssh_config(
            "Host *\n  User root\nHost prod\n  HostName 10.0.0.5\n  User deploy\n  Port 2200\n  IdentityFile ~/.ssh/id_ed25519\n  ProxyJump bastion\n  ConnectTimeout 25\n",
        );
        assert_eq!(list.len(), 1);
        let c = &list[0];
        assert_eq!(c.host, "10.0.0.5");
        assert_eq!(c.port, 2200);
        assert_eq!(c.user, "deploy");
        assert_eq!(c.proxy_jump, "bastion");
        let args = c.arguments(Mode::Full).unwrap();
        assert!(args.contains(&OsString::from("-J")));
        let mut pw = c.clone();
        pw.auth = AuthMethod::Password;
        pw.password = "secret".into();
        let args = pw.arguments(Mode::Shell).unwrap();
        assert!(args.contains(&OsString::from(
            "PreferredAuthentications=password,keyboard-interactive"
        )));
        assert!(!args.contains(&OsString::from("-i")));
    }
    #[test]
    fn rejects_options_and_conflicting_listeners() {
        let mut c = sample();
        for invalid in [
            "-F",
            "bad host",
            "user@example.net",
            "host:22",
            "foo\nbar",
            "$(echo)",
        ] {
            c.host = invalid.into();
            assert!(c.validate().is_err());
        }
        c.host = "::1".into();
        assert!(c.validate().is_ok());
        c.socks = Some(8080);
        assert!(c.validate().is_err());
        c.socks = None;
        c.forwards.clear();
        assert!(c.arguments(Mode::Tunnel).is_err());
    }
    #[test]
    fn pac_suffixes_and_direct_routes() {
        let mut c = sample();
        assert_eq!(c.rules().unwrap(), ["example.org", "internal.example.net"]);
        let pac = c.pac().unwrap();
        assert!(pac.contains("SOCKS5 127.0.0.1:1080"));
        let test = r#"for (const [host,proxy] of [['example.org',true],['API.EXAMPLE.ORG.',true],['otherexample.org',false],['example.org.evil',false],['localhost',false]]) {
            if(FindProxyForURL('',host)!==(proxy?'SOCKS5 127.0.0.1:1080':'DIRECT')) process.exit(1);
        }"#;
        if let Ok(result) = std::process::Command::new("node")
            .args(["-e", &format!("{pac}\n{test}")])
            .status()
        {
            assert!(result.success());
        }
        c.domains = "sample.invalid\";".into();
        assert!(c.pac().is_err());
    }
    #[test]
    fn profile_roundtrip_and_snapshot_reference() {
        let mut c = sample();
        c.reconnect = false;
        let json = serde_json::to_string(&c).unwrap();
        let read: Connection = serde_json::from_str(&json).unwrap();
        assert!(!read.reconnect);
        assert_eq!(
            read.arguments(Mode::Full).unwrap(),
            c.arguments(Mode::Full).unwrap()
        );
        let reference = crate::profile::Profile::Ssh {
            id: c.id,
            mode: Mode::Full,
        };
        let saved = serde_json::to_string(&reference).unwrap();
        assert!(!saved.contains(&c.host));
        assert_eq!(
            serde_json::from_str::<crate::profile::Profile>(&saved).unwrap(),
            reference
        );
    }
}
