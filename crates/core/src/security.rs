//! Policy for operations managed by xTerm. Raw PTY bytes are never logged.
use anyhow::{ensure, Context, Result};
use regex::{Regex, RegexSet, RegexSetBuilder};
use serde::{Deserialize, Serialize};
#[cfg(unix)]
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::{
    fs::{self, OpenOptions},
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::LazyLock,
    time::{SystemTime, UNIX_EPOCH},
};

pub const POLICY: &str = "security.json";
pub const LOG: &str = "audit.jsonl";
pub fn root() -> Result<PathBuf> {
    crate::platform::config_root()
}
static SECRET: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"(?ix)
    -----BEGIN\x20(?:[A-Z0-9]+\x20)*PRIVATE\x20KEY-----
    |(?:gh[pousr]_|github_pat_|sk-(?:proj-)?|xox[baprs]-)[-a-z0-9_]{12,}
    |(?:AKIA|ASIA)[A-Z0-9]{16}
    |eyJ[-a-z0-9_]{6,}\.[-a-z0-9_]{6,}\.[-a-z0-9_]{6,}
    |(?:https?|postgres(?:ql)?|mysql|redis)://[^/\s:]+:[^/\s@]+@
    |(?:\bbearer\s+|(?:password|passwd|secret|api[_-]?key|token|access[_-]?key|authorization)["']?\s*[:=]\s*["']?)\S+
"#).unwrap()
});
pub fn sensitive(s: &str) -> bool {
    SECRET.is_match(s)
}
pub fn redact(s: &str) -> &str {
    if sensitive(s) {
        "[redacted · possible secret]"
    } else {
        s
    }
}
/// Replace every secret-like substring for log/diagnostic output.
pub fn redact_text(s: &str) -> String {
    SECRET.replace_all(s, "[redacted]").into_owned()
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Policy {
    pub deny: Vec<String>,
    pub task_allow: Vec<String>,
    pub block_secrets: bool,
    pub plugins: bool,
    pub audit: bool,
}
impl Default for Policy {
    fn default() -> Self {
        Self {
            deny: vec![r"(?:^|[;&|]\s*|\s)rm\s+-[rfRF]*[rR][rfRF]*\s+/+(?:\s|$)".into()],
            task_allow: vec![],
            block_secrets: true,
            plugins: true,
            audit: true,
        }
    }
}
#[derive(Clone, Copy, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Event {
    Process,
    Task,
    Schedule,
    Repeat,
    Paste,
    Prompt,
    Snippet,
    PluginRun,
    PluginInstall,
    PluginRemove,
    PluginGrants,
    PluginResult,
    Policy,
}
pub struct Rules {
    pub policy: Policy,
    deny: RegexSet,
    allow: RegexSet,
}
fn compile(list: &[String], full: bool) -> Result<RegexSet> {
    ensure!(
        list.len() <= 64 && list.iter().all(|s| !s.trim().is_empty() && s.len() <= 512),
        "До 64 выражений по 512 байт"
    );
    RegexSetBuilder::new(list.iter().map(|s| {
        if full {
            format!(r"\A(?:{s})\z")
        } else {
            s.clone()
        }
    }))
    .size_limit(1024 * 1024)
    .dfa_size_limit(1024 * 1024)
    .build()
    .context("Проверьте регулярные выражения")
}
impl Policy {
    pub fn rules(self) -> Result<Rules> {
        let deny = compile(&self.deny, false)?;
        let allow = compile(&self.task_allow, true)?;
        Ok(Rules {
            policy: self,
            deny,
            allow,
        })
    }
}
impl Rules {
    pub fn refusal(&self, kind: Event, text: &str) -> Option<&'static str> {
        if kind == Event::PluginRun && !self.policy.plugins {
            return Some("Плагины отключены политикой");
        }
        if self.policy.block_secrets && sensitive(text) {
            return Some("Обнаружен возможный секрет");
        }
        if self.deny.is_match(text) {
            return Some("Запрещено правилом выполнения");
        }
        if matches!(kind, Event::Task | Event::Schedule | Event::Repeat)
            && !self.allow.is_empty()
            && !self.allow.is_match(text)
        {
            return Some("Задача вне списка разрешённых команд");
        }
        None
    }
}
#[derive(Default)]
pub struct Engine {
    dir: Option<PathBuf>,
}
impl Engine {
    pub fn new(path: PathBuf) -> Self {
        Self { dir: Some(path) }
    }
    pub fn load(&self) -> Result<Policy> {
        let Some(dir) = &self.dir else {
            return Ok(Policy::default());
        };
        let path = dir.join(POLICY);
        let mut data = vec![];
        match fs::File::open(&path) {
            Ok(f) => {
                ensure!(f.metadata()?.is_file(), "Некорректный файл политики");
                f.take(131073).read_to_end(&mut data)?;
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Policy::default()),
            Err(e) => return Err(e.into()),
        }
        ensure!(data.len() <= 131072, "Файл политики слишком большой");
        serde_json::from_slice(&data).context("Ошибка security.json")
    }
    pub fn check(&self, event: Event, text: &str) -> Result<()> {
        let rules = self.load()?.rules()?;
        let denial = rules.refusal(event, text);
        if rules.policy.audit {
            self.record(event, denial.is_none(), sensitive(text), None)?;
        }
        if let Some(reason) = denial {
            anyhow::bail!("{reason}")
        }
        Ok(())
    }
    // Only structured metadata and an optional module digest may reach disk.
    pub fn record(&self, event: Event, ok: bool, secret: bool, digest: Option<&str>) -> Result<()> {
        let Some(dir) = &self.dir else { return Ok(()) };
        let hash = digest.filter(|s| s.len() == 64 && s.bytes().all(|c| c.is_ascii_hexdigit()));
        let mut row = serde_json::to_vec(
            &serde_json::json!({"time":SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs(),"pid":std::process::id(),"event":event,"ok":ok,"secret":secret,"sha256":hash}),
        )?;
        row.push(b'\n');
        fs::create_dir_all(dir)?;
        let lock = private_lock(&dir.join("audit.lock"))?;
        lock.lock()?;
        let path = dir.join(LOG);
        let mut file = private(&path)?;
        if file.metadata()?.len() + row.len() as u64 > 1024 * 1024 {
            fs::rename(&path, dir.join("audit.previous.jsonl"))?;
            file = private(&path)?;
        }
        file.write_all(&row)?;
        Ok(())
    }
}
#[cfg(unix)]
fn private(path: &Path) -> Result<fs::File> {
    let file = OpenOptions::new()
        .append(true)
        .create(true)
        .mode(0o600)
        .custom_flags(
            rustix::fs::OFlags::NOFOLLOW.bits() as i32 | rustix::fs::OFlags::NONBLOCK.bits() as i32,
        )
        .open(path)?;
    let m = file.metadata()?;
    ensure!(
        m.is_file()
            && m.uid() == rustix::process::geteuid().as_raw()
            && m.nlink() == 1
            && m.mode() & 0o077 == 0,
        "Небезопасные права журнала"
    );
    Ok(file)
}
#[cfg(not(unix))]
fn private_lock(path: &Path) -> Result<fs::File> {
    // Windows LockFileEx rejects handles opened with FILE_APPEND_DATA only
    // (ERROR_ACCESS_DENIED / os error 5), which broke the first shell spawn
    // on physical Windows 11. The lock file is opened read+write; the audit
    // log itself stays append-only.
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(path)?;
    ensure!(file.metadata()?.is_file(), "Некорректный журнал");
    Ok(file)
}
#[cfg(not(unix))]
fn private(path: &Path) -> Result<fs::File> {
    // The audit directory lives inside the per-user configuration directory;
    // Windows inherits the user's profile ACL on files created there.
    let file = OpenOptions::new()
        .read(true)
        .append(true)
        .create(true)
        .open(path)?;
    ensure!(file.metadata()?.is_file(), "Некорректный журнал");
    Ok(file)
}
#[cfg(unix)]
fn private_lock(path: &Path) -> Result<fs::File> {
    private(path)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn detectors() {
        for value in [
            "API_KEY=example",
            "Bearer abcdef",
            "-----BEGIN OPENSSH PRIVATE KEY-----",
            "postgres://user:pass@db",
            "ghp_1234567890123456",
            r#"{"password":"example"}"#,
        ] {
            assert!(sensitive(value), "{value}");
            assert!(!redact(value).contains(value));
        }
        assert!(!sensitive("cargo test --workspace"));
    }
    #[test]
    fn audit_record_creates_locked_log_in_user_directory() {
        let dir = std::env::temp_dir().join(format!(
            "xterm-audit-test-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&dir).unwrap();
        let engine = Engine::new(dir.clone());
        engine.record(Event::Process, true, false, None).unwrap();
        engine.record(Event::Task, true, false, None).unwrap();
        let rows = fs::read_to_string(dir.join(LOG)).unwrap();
        assert_eq!(rows.lines().count(), 2);
        assert!(dir.join("audit.lock").is_file());
        let _ = fs::remove_dir_all(&dir);
    }
    #[test]
    fn task_rules_are_full_matches() {
        let r = Policy {
            task_allow: vec!["cargo .*".into()],
            deny: vec!["publish".into()],
            ..Default::default()
        }
        .rules()
        .unwrap();
        assert!(r.refusal(Event::Task, "cargo test").is_none());
        assert!(r.refusal(Event::Repeat, "cargo publish").is_some());
        assert!(r.refusal(Event::Schedule, "echo cargo test").is_some());
        assert!(r.refusal(Event::Prompt, "echo ok").is_none());
    }
}
