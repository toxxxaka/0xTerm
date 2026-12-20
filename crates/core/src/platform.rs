//! Operating-system integration points shared by the client and daemon.
use anyhow::{Context, Result};
use portable_pty::CommandBuilder;
use std::{
    env,
    ffi::OsString,
    fs::OpenOptions,
    io::Write,
    path::PathBuf,
    sync::Mutex,
    time::{SystemTime, UNIX_EPOCH},
};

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

/// Per-user directory for diagnostics and startup logs. Windows keeps logs
/// under LocalAppData (not roaming profiles) so a launch failure can always be
/// inspected even when AppData roaming is synchronized or restricted.
pub fn log_root() -> Result<PathBuf> {
    #[cfg(target_os = "windows")]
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
        Ok(base.join("0xTerm").join("logs"))
    }
    #[cfg(not(target_os = "windows"))]
    {
        Ok(config_root()?.join("logs"))
    }
}

/// Append a diagnostic event to the per-user startup log. Never pass tokens,
/// credentials, environment dumps or terminal contents to this function.
pub fn log_diagnostic(event: &str, detail: &str) {
    static LOG_LOCK: Mutex<()> = Mutex::new(());
    let Ok(root) = log_root() else { return };
    let Ok(_guard) = LOG_LOCK.lock() else { return };
    let _ = std::fs::create_dir_all(&root);
    let path = root.join("startup.log");
    if std::fs::metadata(&path).is_ok_and(|m| m.len() > 512 * 1024) {
        let previous = root.join("startup.previous.log");
        let _ = std::fs::remove_file(&previous);
        let _ = std::fs::rename(&path, &previous);
    }
    let Ok(mut file) = OpenOptions::new().create(true).append(true).open(&path) else {
        return;
    };
    let clean = |s: &str| {
        crate::security::redact_text(s)
            .chars()
            .map(|c| if c.is_control() { ' ' } else { c })
            .take(4096)
            .collect::<String>()
    };
    let seconds = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let _ = writeln!(
        file,
        "time={seconds} pid={} version={} event={} detail={}",
        std::process::id(),
        env!("CARGO_PKG_VERSION"),
        clean(event),
        clean(detail)
    );
}

/// Append a redacted structured system log entry to `application.log`.
/// Sensitive substrings are replaced before writing; callers still must never
/// pass credentials, tokens or terminal contents.
pub fn log_system(component: &str, severity: &str, event: &str, detail: &str) {
    static SYS_LOCK: Mutex<()> = Mutex::new(());
    let Ok(root) = log_root() else { return };
    let Ok(_guard) = SYS_LOCK.lock() else { return };
    let _ = std::fs::create_dir_all(&root);
    let path = root.join("application.log");
    if std::fs::metadata(&path).is_ok_and(|m| m.len() > 2 * 1024 * 1024) {
        let previous = root.join("application.previous.log");
        let _ = std::fs::remove_file(&previous);
        let _ = std::fs::rename(&path, &previous);
    }
    let Ok(mut file) = OpenOptions::new().create(true).append(true).open(&path) else {
        return;
    };
    let clean = |s: &str| {
        crate::security::redact_text(s)
            .chars()
            .map(|c| if c.is_control() { ' ' } else { c })
            .take(2048)
            .collect::<String>()
    };
    let seconds = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let _ = writeln!(
        file,
        "time={seconds} pid={} version={} severity={} component={} event={} detail={}",
        std::process::id(),
        env!("CARGO_PKG_VERSION"),
        clean(severity),
        clean(component),
        clean(event),
        clean(detail)
    );
}

/// True when the host is running on battery power (Windows / Linux sysfs).
/// Returns `None` when the signal is unavailable.
pub fn on_battery() -> Option<bool> {
    #[cfg(target_os = "windows")]
    {
        #[repr(C)]
        struct SystemPowerStatus {
            ac_line_status: u8,
            battery_flag: u8,
            battery_life_percent: u8,
            system_status_flag: u8,
            battery_life_time: u32,
            battery_full_life_time: u32,
            reserved: u8,
        }
        #[link(name = "kernel32")]
        extern "system" {
            fn GetSystemPowerStatus(status: *mut SystemPowerStatus) -> i32;
        }
        let mut status: SystemPowerStatus = unsafe { std::mem::zeroed() };
        let ok = unsafe { GetSystemPowerStatus(&mut status) };
        if ok == 0 {
            return None;
        }
        match status.ac_line_status {
            0 => Some(true),
            1 => Some(false),
            _ => None,
        }
    }
    #[cfg(target_os = "linux")]
    {
        let dir = std::fs::read_dir("/sys/class/power_supply").ok()?;
        for entry in dir.flatten() {
            let name = entry.file_name();
            let name = name.to_string_lossy();
            let ty = std::fs::read_to_string(entry.path().join("type")).ok()?;
            if ty.trim() == "Battery" {
                let status = std::fs::read_to_string(entry.path().join("status")).ok()?;
                let status = status.trim();
                if status == "Discharging" {
                    return Some(true);
                }
                if status == "Charging" || status == "Full" {
                    return Some(false);
                }
            }
            let _ = name;
        }
        None
    }
    #[cfg(not(any(target_os = "windows", target_os = "linux")))]
    {
        None
    }
}

/// True when running inside a Windows Remote Desktop session.
pub fn is_remote_session() -> bool {
    #[cfg(target_os = "windows")]
    {
        #[link(name = "user32")]
        extern "system" {
            fn GetSystemMetrics(index: i32) -> i32;
        }
        const SM_REMOTESESSION: i32 = 0x1000;
        unsafe { GetSystemMetrics(SM_REMOTESESSION) != 0 }
    }
    #[cfg(not(target_os = "windows"))]
    {
        env::var_os("SSH_CONNECTION").is_some() && env::var_os("DISPLAY").is_some()
    }
}

/// Format a Windows OS error with a stable English message and raw error code
/// so redirected PowerShell output cannot garble localized (for example
/// Russian CP866/CP1251) system text. Non-Windows platforms keep their normal
/// English std::io formatting.
pub fn format_io_error(error: &std::io::Error) -> String {
    #[cfg(target_os = "windows")]
    if let Some(code) = error.raw_os_error() {
        return format!("{} (os error {code})", windows_error_message(code as u32));
    }
    error.to_string()
}

/// Flatten an anyhow error chain into one line, translating raw Windows OS
/// errors through [`format_io_error`] and preserving all context layers.
pub fn format_error(error: &anyhow::Error) -> String {
    let mut out = String::new();
    for cause in error.chain() {
        let text = if let Some(io) = cause.downcast_ref::<std::io::Error>() {
            format_io_error(io)
        } else {
            cause.to_string()
        };
        if !out.is_empty() {
            out.push_str(": ");
        }
        out.push_str(&text);
    }
    out
}

#[cfg(target_os = "windows")]
fn windows_error_message(code: u32) -> String {
    const FORMAT_MESSAGE_FROM_SYSTEM: u32 = 0x0000_1000;
    const FORMAT_MESSAGE_IGNORE_INSERTS: u32 = 0x0000_0200;
    const LANG_ENGLISH_US: u32 = 0x0409;

    #[link(name = "kernel32")]
    extern "system" {
        fn FormatMessageW(
            flags: u32,
            source: *const core::ffi::c_void,
            message_id: u32,
            language_id: u32,
            buffer: *mut u16,
            size: u32,
            arguments: *const *const core::ffi::c_void,
        ) -> u32;
    }

    let mut buffer = [0u16; 512];
    let len = unsafe {
        FormatMessageW(
            FORMAT_MESSAGE_FROM_SYSTEM | FORMAT_MESSAGE_IGNORE_INSERTS,
            std::ptr::null(),
            code,
            LANG_ENGLISH_US,
            buffer.as_mut_ptr(),
            buffer.len() as u32,
            std::ptr::null(),
        )
    };
    if len > 0 {
        let text = String::from_utf16_lossy(&buffer[..len as usize]);
        let text = text.trim();
        if !text.is_empty() {
            return text.to_string();
        }
    }
    let fallback = match code {
        2 => "The system cannot find the file specified.",
        3 => "The system cannot find the path specified.",
        5 => "Access is denied.",
        6 => "The handle is invalid.",
        32 => "The process cannot access the file because it is being used by another process.",
        33 => "The process cannot access the file because another process has locked a portion of the file.",
        87 => "The parameter is incorrect.",
        112 => "There is not enough space on the disk.",
        123 => "The filename, directory name, or volume label syntax is incorrect.",
        145 => "The directory is not empty.",
        183 => "Cannot create a file when that file already exists.",
        225 => "The extended attribute is inconsistent.",
        267 => "The directory name is invalid.",
        _ => "Windows system error.",
    };
    fallback.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn os_error_text_is_stable_ascii_with_code() {
        let err = std::io::Error::from_raw_os_error(5);
        let text = format_io_error(&err);
        assert!(
            text.is_ascii(),
            "OS error text must not depend on console encoding: {text}"
        );
        assert!(text.contains("(os error 5)"), "{text}");
        #[cfg(target_os = "windows")]
        assert!(text.contains("Access is denied"), "{text}");
    }
}
