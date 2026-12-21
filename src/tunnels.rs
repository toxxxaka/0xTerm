//! Persistent daemon-owned SSH port forwarding rules (local, remote, SOCKS5).
use crate::session;
use crate::ssh::{self, Connection, Direction, Forward, Mode};
use anyhow::{ensure, Context, Result};
use serde::{Deserialize, Serialize};
use std::net::TcpListener;

const FILE: &str = "tunnels.json";
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum TunnelKind {
    #[default]
    Local,
    Remote,
    Socks,
}
#[derive(Clone, Debug, Serialize, Deserialize, Default)]
#[serde(default, deny_unknown_fields)]
pub struct TunnelRule {
    pub id: u64,
    pub name: String,
    pub host_id: u64,
    pub kind: TunnelKind,
    pub bind: String,
    pub listen: u16,
    pub dest_host: String,
    pub dest_port: u16,
    pub group: String,
    pub favorite: bool,
    pub auto_reconnect: bool,
    pub on_startup: bool,
}
impl TunnelRule {
    pub fn task_name(&self) -> String {
        format!(
            "forward/{:016x} {}",
            self.id,
            self.name.chars().take(12).collect::<String>()
        )
    }
    pub fn new(host_id: u64, index: usize) -> Self {
        Self {
            id: 0,
            name: format!("Tunnel {index}"),
            host_id,
            kind: TunnelKind::Local,
            bind: "127.0.0.1".into(),
            listen: 8080,
            dest_host: "127.0.0.1".into(),
            dest_port: 80,
            group: String::new(),
            favorite: false,
            on_startup: false,
            auto_reconnect: true,
        }
    }
    pub fn validate(&self, host: &Connection) -> Result<()> {
        ensure!(
            !self.name.trim().is_empty()
                && self.name.len() <= 80
                && !self.name.chars().any(char::is_control),
            "Tunnel name must be 1–80 visible characters"
        );
        ensure!(self.host_id == host.id, "Tunnel host mismatch");
        ensure!((2..=65535).contains(&self.listen), "Invalid listen port");
        ensure!(
            self.bind == "127.0.0.1"
                || self.bind == "::1"
                || self.bind == "localhost"
                || self.bind.parse::<std::net::IpAddr>().is_ok(),
            "Bind address must be a valid IP or localhost (default 127.0.0.1)"
        );
        ensure!(
            self.group.len() <= 80 && !self.group.chars().any(char::is_control),
            "Invalid tunnel group"
        );
        match self.kind {
            TunnelKind::Socks => ensure!(self.listen > 0, "Invalid SOCKS port"),
            TunnelKind::Local | TunnelKind::Remote => {
                ensure!(
                    (1..=65535).contains(&self.dest_port),
                    "Invalid destination port"
                );
                ensure!(
                    !self.dest_host.is_empty()
                        && !self.dest_host.starts_with('-')
                        && !self
                            .dest_host
                            .chars()
                            .any(|c| c.is_control() || c.is_whitespace()),
                    "Invalid destination host"
                );
            }
        }
        Ok(())
    }
    pub fn partial_connection(&self, host: &Connection) -> Connection {
        let mut c = host.clone();
        c.forwards.clear();
        c.socks = None;
        c.startup_commands.clear();
        c.startup_dir.clear();
        c.env_vars.clear();
        match self.kind {
            TunnelKind::Socks => c.socks = Some(self.listen),
            TunnelKind::Local => c.forwards.push(Forward {
                direction: Direction::Local,
                bind: self.bind.clone(),
                listen: self.listen,
                host: self.dest_host.clone(),
                port: self.dest_port,
                name: self.name.clone(),
                group: self.group.clone(),
                favorite: self.favorite,
                auto_reconnect: self.auto_reconnect,
            }),
            TunnelKind::Remote => c.forwards.push(Forward {
                direction: Direction::Remote,
                bind: self.bind.clone(),
                listen: self.listen,
                host: self.dest_host.clone(),
                port: self.dest_port,
                name: self.name.clone(),
                group: self.group.clone(),
                favorite: self.favorite,
                auto_reconnect: self.auto_reconnect,
            }),
        }
        c
    }
    /// Verify the listening socket can be bound locally when applicable; catches
    /// local port conflicts before spawning ssh.
    pub fn check_port_available(&self) -> Result<()> {
        if matches!(self.kind, TunnelKind::Local | TunnelKind::Socks)
            && self.bind != "0.0.0.0"
            && self.bind != "::"
        {
            TcpListener::bind((self.bind.as_str(), self.listen)).with_context(|| {
                format!(
                    "Bind address {}:{} is already in use or unavailable",
                    self.bind, self.listen
                )
            })?;
        }
        Ok(())
    }
    pub fn loopback_bind(&self) -> bool {
        matches!(self.bind.as_str(), "127.0.0.1" | "::1" | "localhost")
    }
    /// Copyable OpenSSH equivalent for the assistant.
    pub fn preview_command(&self, host: &Connection) -> String {
        let user = if host.user.trim().is_empty() {
            "user"
        } else {
            host.user.trim()
        };
        let mut cmd = String::from("ssh -N");
        if host.port != 22 {
            cmd.push_str(&format!(" -p {}", host.port));
        }
        match self.kind {
            TunnelKind::Local => cmd.push_str(&format!(
                " -L {}:{}:{}:{}",
                self.bind, self.listen, self.dest_host, self.dest_port
            )),
            TunnelKind::Remote => cmd.push_str(&format!(
                " -R {}:{}:{}:{}",
                self.bind, self.listen, self.dest_host, self.dest_port
            )),
            TunnelKind::Socks => cmd.push_str(&format!(" -D {}:{}", self.bind, self.listen)),
        }
        cmd.push_str(&format!(" {}@{}", user, host.host));
        cmd
    }
    pub fn summary(&self) -> String {
        match self.kind {
            TunnelKind::Socks => format!("SOCKS5 {}:{}", self.bind, self.listen),
            TunnelKind::Local => format!(
                "L {}:{} → {}:{}",
                self.bind, self.listen, self.dest_host, self.dest_port
            ),
            TunnelKind::Remote => format!(
                "R {}:{} → {}:{}",
                self.bind, self.listen, self.dest_host, self.dest_port
            ),
        }
    }
}
pub fn load() -> Result<Vec<TunnelRule>> {
    let list: Vec<TunnelRule> = session::read(FILE)?.unwrap_or_default();
    let mut ids = std::collections::HashSet::new();
    for r in &list {
        ensure!(
            r.id != 0 && ids.insert(r.id),
            "Duplicate or missing tunnel id"
        );
    }
    Ok(list)
}
pub fn save(list: &[TunnelRule]) -> Result<()> {
    session::write(FILE, &list.to_vec())
}
pub fn new_id(list: &[TunnelRule]) -> u64 {
    let mut id = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(1)
        .max(1);
    while list.iter().any(|r| r.id == id) {
        id += 1;
    }
    id
}
pub fn build_command(host: &Connection, rule: &TunnelRule) -> Result<portable_pty::CommandBuilder> {
    let c = rule.partial_connection(host);
    let mut args = c.arguments(Mode::Tunnel)?;
    if rule.kind == TunnelKind::Socks {
        let i = args
            .iter()
            .position(|a| a == "-D")
            .context("Missing SOCKS option")?;
        args[i + 1] = if rule.bind.contains(':') {
            format!("[{}]:{}", rule.bind, rule.listen)
        } else {
            format!("{}:{}", rule.bind, rule.listen)
        }
        .into();
    }
    let mut builder = portable_pty::CommandBuilder::new(crate::exec::cached("ssh")?);
    for a in &args[1..] {
        builder.arg(a);
    }
    ssh::apply_askpass_env(&mut builder, host);
    Ok(builder)
}
pub fn start(rule: &TunnelRule) -> Result<u64> {
    let host = ssh::find(rule.host_id)?;
    rule.validate(&host)?;
    rule.check_port_available()?;
    let builder = build_command(&host, rule)?;
    let spec = xterm_core::CommandSpec::from_builder(&builder);
    let Reply::Pane(info) =
        crate::ipc::request(xterm_core::Request::RunTunnel(rule.task_name(), spec))?
    else {
        anyhow::bail!("Unexpected tunnel start reply");
    };
    crate::logging::system(
        "INFO",
        "tunnel",
        "tunnel.start",
        &format!("rule={} task={} host={}", rule.name, info.id, rule.host_id),
    );
    Ok(info.id)
}
pub fn stop(task_id: u64) -> Result<()> {
    crate::ipc::request(xterm_core::Request::StopTask(task_id))?;
    crate::logging::system("INFO", "tunnel", "tunnel.stop", &format!("task={task_id}"));
    Ok(())
}
use xterm_core::Reply;
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rule_validation_and_summary() {
        let host = Connection {
            id: 9,
            name: "h".into(),
            host: "srv.example".into(),
            user: "u".into(),
            ..Default::default()
        };
        let mut r = TunnelRule {
            id: 1,
            name: "web".into(),
            host_id: 9,
            kind: TunnelKind::Local,
            bind: "127.0.0.1".into(),
            listen: 18080,
            dest_host: "127.0.0.1".into(),
            dest_port: 80,
            on_startup: false,
            auto_reconnect: true,
            ..Default::default()
        };
        assert!(r.validate(&host).is_ok());
        assert!(r.summary().contains("L 127.0.0.1:18080"));
        r.bind = "-oProxyCommand=bad".into();
        assert!(r.validate(&host).is_err());
        r.bind = "127.0.0.1".into();
        // Binding an already-used ephemeral port must produce an actionable error.
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        r.listen = listener.local_addr().unwrap().port();
        assert!(r.check_port_available().is_err());
    }
}
