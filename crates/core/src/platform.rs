//! Operating-system integration points shared by the client and daemon.
use anyhow::{Context, Result};
use portable_pty::CommandBuilder;
use std::{env, ffi::OsString, path::PathBuf};

/// Per-user configuration directory used for settings, sessions, SSH profiles
/// and audit data. Existing Linux installations keep the historical
/// `xterm-rs` directory so upgrades preserve their data.
pub fn config_root() -> Result<PathBuf> {
    #[cfg(target_os = "windows")]
    {
        let base = env::var_os("APPDATA")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .or_else(|| {
                env::var_os("USERPROFILE").map(|h| PathBuf::from(h).join("AppData").join("Roaming"))
            })
            .context("APPDATA is not set")?;
        Ok(base.join("0xTerm"))
    }
    #[cfg(target_os = "macos")]
    {
        let base = env::var_os("HOME")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .context("HOME is not set")?;
        Ok(base
            .join("Library")
            .join("Application Support")
            .join("0xTerm"))
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let base = env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .or_else(|| env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
            .context("Нет каталога настроек")?;
        Ok(base.join("xterm-rs"))
    }
}

/// Private per-user runtime directory for IPC endpoints and lock files.
pub fn runtime_root() -> Result<PathBuf> {
    #[cfg(unix)]
    {
        let uid = rustix::process::geteuid().as_raw();
        let base = env::var_os("XDG_RUNTIME_DIR")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute() && p.is_dir())
            .unwrap_or_else(|| PathBuf::from("/tmp"));
        Ok(base.join(format!("xterm-rs-{uid}")))
    }
    #[cfg(windows)]
    {
        let base = env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .or_else(|| {
                env::var_os("TEMP")
                    .map(PathBuf::from)
                    .filter(|p| p.is_absolute())
            })
            .context("LOCALAPPDATA is not set")?;
        Ok(base.join("0xTerm").join("runtime"))
    }
}

fn non_empty(value: Option<OsString>) -> Option<OsString> {
    value.filter(|v| !v.is_empty())
}

/// Interactive shell used when the user did not select another profile.
pub fn default_shell() -> OsString {
    if let Some(shell) = non_empty(env::var_os("XTERM_SHELL")) {
        return shell;
    }
    #[cfg(windows)]
    {
        // Prefer PowerShell 7, then the always-present Windows PowerShell.
        for candidate in ["pwsh.exe", "powershell.exe"] {
            if in_path(candidate) {
                return candidate.into();
            }
        }
        non_empty(env::var_os("COMSPEC")).unwrap_or_else(|| OsString::from("cmd.exe"))
    }
    #[cfg(not(windows))]
    {
        non_empty(env::var_os("SHELL")).unwrap_or_else(|| OsString::from("/bin/sh"))
    }
}

#[cfg(windows)]
fn in_path(program: &str) -> bool {
    env::var_os("PATH")
        .map(|path| env::split_paths(&path).any(|dir| dir.join(program).is_file()))
        .unwrap_or(false)
}

/// Shell command used for background tasks and project jobs.
///
/// Unix uses `/bin/sh -c`; Windows uses PowerShell with `-Command` so the
/// same task definitions work on every supported desktop.
pub fn task_shell() -> CommandBuilder {
    #[cfg(windows)]
    {
        let program = if in_path("pwsh.exe") {
            "pwsh.exe"
        } else {
            "powershell.exe"
        };
        CommandBuilder::new(program)
    }
    #[cfg(not(windows))]
    {
        CommandBuilder::new("/bin/sh")
    }
}

/// Append the platform-appropriate arguments required to run `script`.
pub fn append_script(command: &mut CommandBuilder, script: &str) {
    #[cfg(windows)]
    command.args(["-NoLogo", "-NoProfile", "-Command", script]);
    #[cfg(not(windows))]
    command.args(["-c", script]);
}

#[cfg(windows)]
#[link(name = "kernel32")]
extern "system" {
    fn AttachConsole(process_id: u32) -> i32;
}

/// Attach a GUI-subsystem process to its parent console on Windows so CLI
/// flags such as `--version` and `--help` can write to the invoking terminal.
/// When launched from Explorer there is no parent console and this is a no-op.
pub fn attach_parent_console() {
    #[cfg(windows)]
    {
        const ATTACH_PARENT_PROCESS: u32 = u32::MAX;
        unsafe {
            AttachConsole(ATTACH_PARENT_PROCESS);
        }
    }
}
