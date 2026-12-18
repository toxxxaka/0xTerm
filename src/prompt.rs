use anyhow::{ensure, Result};
use portable_pty::CommandBuilder;
use std::{
    fs,
    path::{Path, PathBuf},
};

pub fn path() -> Result<PathBuf> {
    Ok(xterm_core::platform::config_root()?.join("prompt"))
}
pub fn load() -> Result<String> {
    match fs::read_to_string(path()?) {
        Ok(text) => {
            validate(&text)?;
            Ok(text)
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(String::new()),
        Err(e) => Err(e.into()),
    }
}
pub fn save(text: &str) -> Result<()> {
    validate(text)?;
    crate::session::atomic(&path()?, text.as_bytes())
}
pub(crate) fn validate(text: &str) -> Result<()> {
    ensure!(
        text.chars().count() <= 100 && !text.chars().any(|c| c.is_control() || matches!(c, '$' | '\\' | '\u{200b}' | '\u{60}' | '!' | '%')),
        "До 100 символов, без управляющих символов, $, обратных кавычек, обратной косой черты, ! и %"
    );
    Ok(())
}
pub fn configure(
    command: &mut CommandBuilder,
    shell: &Path,
    text: &str,
    hooks: bool,
) -> Result<()> {
    if text.is_empty() && !hooks {
        return Ok(());
    }
    validate(text)?;
    let name = shell
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or_default();
    let bash = name == "bash" || shell.canonicalize().is_ok_and(|p| p.ends_with("bash"));
    if !bash && !matches!(name, "sh" | "dash") {
        return Ok(());
    }
    if text.is_empty() && !bash {
        return Ok(());
    }
    let mut ps = text.to_owned();
    if ps.contains("{ip}") {
        let ip = std::net::UdpSocket::bind("0.0.0.0:0")
            .and_then(|socket| {
                socket.connect("192.0.2.1:9")?;
                socket.local_addr()
            })
            .map(|addr| addr.ip().to_string())
            .unwrap_or_else(|_| "offline".into());
        ps = ps.replace("{ip}", &ip);
    }
    if bash {
        ps = ps
            .replace("{user}", "\\u")
            .replace("{host}", "\\h")
            .replace("{cwd}", "\\w")
            .replace("{dir}", "\\W");
        ps = ps
            .replace(
                "{branch}",
                "$(command git symbolic-ref --quiet --short HEAD 2>/dev/null)",
            )
            .replace(
                "{commit}",
                "$(command git rev-parse --short HEAD 2>/dev/null)",
            );
        if hooks {
            let before = r"\[\e]133;D;$?;$EPOCHREALTIME\a\e]133;A\a\]";
            let after = r"\[\e]133;B\a\]";
            command.env("PS0", r"\e]133;C;$EPOCHREALTIME\a");
            if name == "bash" {
                command.env("XTERM_PS1", &ps);
                command.env("PROMPT_COMMAND",format!(r#"PS1='{before}'"${{XTERM_PS1:-$PS1}}"'{after}'; unset PROMPT_COMMAND XTERM_PS1"#));
                return Ok(());
            }
            if ps.is_empty() {
                ps = r"\s-\v\$ ".into();
            }
            ps = format!("{before}{ps}{after}");
        } else if name == "bash" {
            // Interactive bashrc commonly resets PS1. Apply once after startup.
            command.env("XTERM_PS1", &ps);
            command.env(
                "PROMPT_COMMAND",
                "PS1=$XTERM_PS1; unset PROMPT_COMMAND XTERM_PS1",
            );
        }
    }
    command.env("PS1", ps);
    Ok(())
}

#[cfg(test)]
mod tests {
    #[cfg(unix)]
    #[test]
    fn interactive_prompt() {
        use std::{
            io::{Read, Write},
            path::Path,
        };
        let pair = portable_pty::native_pty_system()
            .openpty(Default::default())
            .unwrap();
        let mut cmd = portable_pty::CommandBuilder::new("/bin/sh");
        cmd.env_remove("ENV");
        super::configure(&mut cmd, Path::new("/bin/sh"), "xt-ready> ", true).unwrap();
        let mut child = pair.slave.spawn_command(cmd).unwrap();
        drop(pair.slave);
        let mut writer = pair.master.take_writer().unwrap();
        let mut reader = pair.master.try_clone_reader().unwrap();
        writer.write_all(b"exit\n").unwrap();
        let mut buf = Vec::new();
        let _ = reader.read_to_end(&mut buf);
        child.wait().unwrap();
        assert!(String::from_utf8_lossy(&buf).contains("xt-ready> "));
    }

    #[test]
    fn bash_command_status() {
        use super::*;
        use std::io::{Read, Write};
        for path in ["/bin/bash", "/bin/sh"] {
            let shell = Path::new(path);
            if !shell.canonicalize().is_ok_and(|p| p.ends_with("bash")) {
                continue;
            }
            let modern = std::process::Command::new(path)
                .args([
                    "-c",
                    "(( BASH_VERSINFO[0] > 4 || (BASH_VERSINFO[0] == 4 && BASH_VERSINFO[1] >= 4) ))",
                ])
                .status()
                .is_ok_and(|status| status.success());
            if !modern {
                // PS0 and EPOCHREALTIME used by the bash hooks require 4.4+.
                continue;
            }
            let pair = portable_pty::native_pty_system()
                .openpty(portable_pty::PtySize {
                    rows: 24,
                    cols: 80,
                    ..Default::default()
                })
                .unwrap();
            let mut cmd = CommandBuilder::new(path);
            cmd.env_remove("ENV");
            cmd.env("HISTFILE", "/dev/null");
            cmd.arg("--norc");
            cmd.arg("-i");
            configure(&mut cmd, shell, "ready> ", true).unwrap();
            let mut child = pair.slave.spawn_command(cmd).unwrap();
            drop(pair.slave);
            let mut writer = pair.master.take_writer().unwrap();
            let mut reader = pair.master.try_clone_reader().unwrap();
            let mut data = vec![];
            let mut buf = [0; 512];
            while !data.windows(5).any(|s| s == b"133;B") {
                let n = reader.read(&mut buf).unwrap();
                assert!(n > 0);
                data.extend_from_slice(&buf[..n]);
                if data.windows(7).any(|s| s == b"ready> ") {
                    break;
                }
            }
            writer.write_all(b"echo works && false\nexit\n").unwrap();
            let _ = reader.read_to_end(&mut data);
            child.wait().unwrap();
            let mut h = crate::blocks::History::default();
            alacritty_terminal::vte::Parser::new().advance(&mut h, &data);
            assert!(
                h.items.iter().any(|b| b.command == "echo works && false"
                    && b.output.contains("works")
                    && b.exit == Some(1)),
                "{path} {:?}",
                String::from_utf8_lossy(&data)
            );
        }
    }

    #[test]
    fn prompt_is_data() {
        assert!(super::validate("{user}@{host} {cwd} ❯ ").is_ok());
        for text in ["$(id)", "\\044(id)", "\u{60}id\u{60}", "a\nb"] {
            assert!(super::validate(text).is_err());
        }
    }
}
