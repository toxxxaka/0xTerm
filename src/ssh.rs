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

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Forward {
    pub direction: Direction,
    pub listen: u16,
    pub host: String,
    pub port: u16,
}
impl Default for Forward {
    fn default() -> Self {
        Self {
            direction: Direction::Local,
            listen: 8080,
            host: "127.0.0.1".into(),
            port: 80,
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
    pub forwards: Vec<Forward>,
    pub socks: Option<u16>,
    pub domains: String,
    pub reconnect: bool,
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
    load()?
        .into_iter()
        .find(|c| c.id == id)
        .context("SSH-профиль удалён или недоступен")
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
        let mut used = HashSet::new();
        if let Some(port) = self.socks {
            ensure!(port > 0, "Некорректный SOCKS-порт");
            used.insert((false, port));
            self.rules()?;
        }
        for f in &self.forwards {
            ensure!(
                f.listen > 0 && f.port > 0 && host(&f.host),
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
        let mut args: Vec<OsString> = [
            "ssh",
            "-F",
            "none",
            "-a",
            "-x",
            "-o",
            "StrictHostKeyChecking=ask",
            "-o",
            "ExitOnForwardFailure=yes",
            "-o",
            "ConnectTimeout=15",
            "-o",
            "ServerAliveInterval=20",
            "-o",
            "ServerAliveCountMax=3",
            "-p",
        ]
        .into_iter()
        .map(Into::into)
        .collect();
        args.push(self.port.to_string().into());
        if !self.user.is_empty() {
            args.extend([OsString::from("-l"), self.user.clone().into()]);
        }
        if !self.identity.is_empty() {
            args.extend([
                "-o".into(),
                "IdentitiesOnly=yes".into(),
                "-i".into(),
                OsString::from(&self.identity),
            ]);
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
                args.push(format!("127.0.0.1:{}:{}:{}", f.listen, target(&f.host), f.port).into());
            }
            if let Some(port) = self.socks {
                args.push("-D".into());
                args.push(format!("127.0.0.1:{port}").into());
            }
        }
        args.push("--".into());
        args.push(self.host.clone().into());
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
