//! Permanent local system logs, optional activity history and diagnostic report.
use crate::session::ActivitySettings;
use anyhow::Result;
use serde_json::{json, Value};
use std::{
    fs::{self, OpenOptions},
    io::Write,
    path::PathBuf,
    time::{SystemTime, UNIX_EPOCH},
};

static RENDERER: std::sync::OnceLock<&'static str> = std::sync::OnceLock::new();
pub fn renderer() -> &'static str {
    RENDERER.get().copied().unwrap_or("unavailable")
}
pub fn set_renderer(renderer: &'static str) {
    let _ = RENDERER.set(renderer);
}
fn root() -> Result<PathBuf> {
    let dir = xterm_core::platform::log_root()?;
    fs::create_dir_all(&dir)?;
    Ok(dir)
}
fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}
pub fn system(severity: &str, component: &str, event: &str, detail: &str) {
    xterm_core::platform::log_system(component, severity, event, detail);
}
pub fn activity_file() -> Result<PathBuf> {
    Ok(root()?.join("activity.jsonl"))
}
pub fn activity(settings: &ActivitySettings, category: &str, action: &str, detail: &str) {
    if !settings.enabled || !settings.allows(category) {
        return;
    }
    let Ok(dir) = root() else { return };
    let path = dir.join("activity.jsonl");
    let Ok(mut file) = OpenOptions::new().create(true).append(true).open(&path) else {
        return;
    };
    let row = json!({
        "time": now(),
        "category": category,
        "action": action,
        "detail": xterm_core::security::redact_text(detail),
    });
    let _ = writeln!(file, "{}", row);
    drop(file);
    // Trim on the first write of each run, then hourly or at the size cap.
    static LAST: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    use std::sync::atomic::Ordering;
    if now().saturating_sub(LAST.load(Ordering::Relaxed)) >= 3600
        || fs::metadata(&path).is_ok_and(|m| m.len() > 1024 * 1024)
    {
        LAST.store(now(), Ordering::Relaxed);
        if let Ok(text) = fs::read_to_string(&path) {
            let cutoff = now().saturating_sub(settings.retention_days.clamp(1, 365) as u64 * 86400);
            let mut rows: Vec<_> = text
                .lines()
                .rev()
                .take(2000)
                .filter(|l| {
                    serde_json::from_str::<Value>(l)
                        .ok()
                        .and_then(|v| v["time"].as_u64())
                        .is_none_or(|t| t >= cutoff)
                })
                .collect();
            if rows.len() != text.lines().count() {
                rows.reverse();
                let _ = crate::session::atomic(&path, format!("{}\n", rows.join("\n")).as_bytes());
            }
        }
    }
}

#[derive(Clone)]
pub struct LogEntry {
    pub time: u64,
    pub severity: String,
    pub component: String,
    pub event: String,
    pub detail: String,
    pub source: String,
}

pub fn read_log_file(name: &str, take: usize) -> Vec<LogEntry> {
    let Ok(dir) = root() else { return vec![] };
    let Ok(text) = fs::read_to_string(dir.join(name)) else {
        return vec![];
    };
    let mut rows: Vec<LogEntry> = text
        .lines()
        .rev()
        .take(take)
        .filter_map(|line| parse_line(line, name))
        .collect();
    rows.reverse();
    rows
}
fn field(parts: &[&str], key: &str) -> String {
    parts
        .iter()
        .find_map(|p| p.strip_prefix(&format!("{key}=")))
        .unwrap_or("")
        .to_string()
}
fn parse_line(line: &str, source: &str) -> Option<LogEntry> {
    if !line.starts_with("time=") {
        return None;
    }
    let parts: Vec<&str> = line.split(' ').collect();
    Some(LogEntry {
        time: field(&parts, "time").parse().unwrap_or(0),
        severity: {
            let v = field(&parts, "severity");
            if v.is_empty() {
                if field(&parts, "event") == "fatal" {
                    "ERROR".into()
                } else {
                    "INFO".into()
                }
            } else {
                v.to_uppercase()
            }
        },
        component: {
            let v = field(&parts, "component");
            if v.is_empty() {
                field(&parts, "event")
            } else {
                v
            }
        },
        event: {
            let v = field(&parts, "event");
            if v.is_empty() {
                field(&parts, "detail")
                    .split('=')
                    .next()
                    .unwrap_or("")
                    .into()
            } else {
                v
            }
        },
        detail: xterm_core::security::redact_text(
            line.split_once(" detail=").map_or("", |(_, detail)| detail),
        ),
        source: source.into(),
    })
}
pub fn read_system(take: usize) -> Vec<LogEntry> {
    let mut rows = read_log_file("application.log", take);
    rows.extend(read_log_file("startup.log", take));
    rows.extend(read_log_file("daemon.log", take));
    rows.sort_by_key(|r| r.time);
    if rows.len() > take {
        rows.split_off(rows.len() - take)
    } else {
        rows
    }
}
pub fn clear_logs() -> Result<()> {
    let dir = root()?;
    for name in [
        "application.log",
        "application.previous.log",
        "startup.log",
        "startup.previous.log",
        "daemon.log",
    ] {
        let _ = fs::remove_file(dir.join(name));
    }
    Ok(())
}

pub fn activity_rows() -> Vec<Value> {
    let Ok(path) = activity_file() else {
        return vec![];
    };
    let Ok(text) = fs::read_to_string(path) else {
        return vec![];
    };
    text.lines()
        .filter_map(|l| serde_json::from_str::<Value>(l).ok())
        .collect()
}
pub fn clear_activity() -> Result<()> {
    let _ = fs::remove_file(activity_file()?);
    Ok(())
}
pub fn export_activity(path: &std::path::Path) -> Result<usize> {
    let rows = activity_rows();
    let text: String = rows.iter().map(|v| format!("{v}\n")).collect();
    crate::session::atomic(path, text.as_bytes())?;
    Ok(rows.len())
}

/// One-click redacted diagnostic report: environment, runtime, sanitized
/// recent logs, daemon status and sanitized config summary. Never includes
/// vault contents, tokens, terminal output or raw credentials.
pub fn diagnostic_report() -> Result<(PathBuf, String)> {
    let mut report = String::new();
    report.push_str("0xTerm diagnostic report\n========================\n");
    report.push_str(&format!("version: {}\n", env!("CARGO_PKG_VERSION")));
    report.push_str(&format!("timestamp: {}\n", now()));
    report.push_str(&format!(
        "os: {} {}\n",
        std::env::consts::OS,
        std::env::consts::ARCH
    ));
    report.push_str(&format!(
        "renderer: {}\n",
        RENDERER.get().unwrap_or(&"unknown")
    ));
    report.push_str(&format!("gui_pid: {}\n", std::process::id()));
    for program in ["ssh", "ssh-keygen", "docker", "podman"] {
        report.push_str(&format!(
            "{program}: {}\n",
            if crate::exec::available(program) {
                "available"
            } else {
                "missing"
            }
        ));
    }
    report.push_str(&format!("vault: {}\n", crate::vault::vault_kind()));
    report.push_str(&format!(
        "on_battery: {:?}\n",
        xterm_core::platform::on_battery()
    ));
    report.push_str(&format!(
        "remote_session: {}\n",
        xterm_core::platform::is_remote_session()
    ));
    for key in [
        "PROCESSOR_IDENTIFIER",
        "PROCESSOR_ARCHITECTURE",
        "NUMBER_OF_PROCESSORS",
        "OS",
    ] {
        if let Ok(v) = std::env::var(key) {
            report.push_str(&format!(
                "{key}: {}\n",
                xterm_core::security::redact_text(&v)
            ));
        }
    }
    if let Ok(cpu) = fs::read_to_string("/proc/cpuinfo") {
        if let Some(line) = cpu.lines().find(|l| l.starts_with("model name")) {
            report.push_str(&format!("cpu: {}\n", line.trim()));
        }
    }
    if let Ok(Some(prefs)) =
        crate::session::read::<crate::session::Preferences>(crate::session::PREFS)
    {
        report.push_str(&format!(
            "settings: theme={:?} theme_mode={:?} density={:?} performance={:?} activity_enabled={}\n",
            prefs.theme, prefs.appearance.theme_mode, prefs.appearance.density,
            prefs.appearance.performance, prefs.activity.enabled
        ));
    }
    if let Ok(d) = crate::ipc::dashboard() {
        report.push_str(&format!(
            "daemon: pid={} uptime={}s panels={} tasks={} history_bytes={}\n",
            d.pid,
            d.uptime,
            d.panels.len(),
            d.tasks.len(),
            d.history_bytes
        ));
    } else {
        report.push_str("daemon: unavailable\n");
    }
    report.push_str("\nRecent application logs (sanitized)\n---------------------------------\n");
    for row in read_system(200) {
        report.push_str(&format!(
            "{:?} [{}] {} {} {}: {}\n",
            row.time,
            row.severity,
            row.component,
            row.event,
            row.source,
            xterm_core::security::redact_text(&row.detail)
        ));
    }
    let path = root()?.join(format!("diagnostic-{}.txt", now()));
    crate::session::atomic(&path, report.as_bytes())?;
    Ok((path, report))
}
