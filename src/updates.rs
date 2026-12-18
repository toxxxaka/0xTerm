//! Проверка доступности обновлений через официальный GitHub releases API.
//!
//! Запросы асинхронные (фоновый поток), приложение не блокируется на старте.
//! Ничего не скачивается и не устанавливается — только уведомление и ссылки.
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

pub const RELEASES_URL: &str = "https://api.github.com/repos/toxxxaka/0xTerm/releases";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum Channel {
    #[default]
    Stable,
    Pre,
}

/// Что показывать пользователю.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Release {
    pub version: String,
    pub prerelease: bool,
    pub notes: String,
    pub url: String,
    pub published: String,
}

/// Сравнение версий вида "1.2.3" (префикс v игнорируется).
pub fn version_tuple(version: &str) -> Option<(u64, u64, u64)> {
    let v = version.trim().trim_start_matches(['v', 'V']);
    let mut parts = v.split('.');
    let major = parts.next()?.parse().ok()?;
    let minor = parts.next().unwrap_or("0").parse().ok()?;
    let patch = parts
        .next()
        .unwrap_or("0")
        .split(['-', '+'])
        .next()?
        .parse()
        .ok()?;
    Some((major, minor, patch))
}

pub fn is_newer(available: &str, installed: &str) -> bool {
    match (version_tuple(available), version_tuple(installed)) {
        (Some(a), Some(b)) => a > b,
        _ => false,
    }
}

/// Разбор элемента ответа GitHub releases API.
#[derive(Deserialize)]
struct GhRelease {
    tag_name: String,
    #[serde(default)]
    prerelease: bool,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    body: String,
    #[serde(default)]
    html_url: String,
    #[serde(default)]
    published_at: Option<String>,
}

impl GhRelease {
    fn into_release(self) -> Release {
        Release {
            version: self.tag_name,
            prerelease: self.prerelease,
            notes: self.body.chars().take(4000).collect(),
            url: self.html_url,
            published: self.published_at.unwrap_or_default(),
        }
    }
}

/// Разбор тела ответа releases (список) с выбором по каналу.
pub fn parse_releases(body: &str, channel: Channel) -> Result<Option<Release>> {
    let list: Vec<GhRelease> =
        serde_json::from_str(body).context("Некорректный ответ GitHub releases")?;
    let release = match channel {
        Channel::Pre => list
            .into_iter()
            .find(|r| !r.draft)
            .map(GhRelease::into_release),
        Channel::Stable => list
            .into_iter()
            .find(|r| !r.draft && !r.prerelease)
            .map(GhRelease::into_release),
    };
    Ok(release)
}

/// Признак исчерпания лимита GitHub API (HTTP 403 c X-RateLimit-Remaining: 0).
fn rate_limited(response: &ureq::Response) -> bool {
    response.status() == 403 && response.header("X-RateLimit-Remaining") == Some("0")
}

pub fn fetch_latest(channel: Channel) -> Result<Release> {
    let agent = ureq::AgentBuilder::new()
        .timeout(std::time::Duration::from_secs(15))
        .build();
    let response = agent
        .get(RELEASES_URL)
        .set("Accept", "application/vnd.github+json")
        .set("User-Agent", "0xTerm-update-checker")
        .call()
        .map_err(|error| match &error {
            ureq::Error::Status(code, response) => {
                if *code == 403 && rate_limited(response) {
                    anyhow::anyhow!("Достигнут лимит запросов GitHub, повторите позже")
                } else {
                    anyhow::anyhow!("GitHub ответил {code}")
                }
            }
            ureq::Error::Transport(t) => {
                anyhow::anyhow!(
                    "Сеть недоступна: {}",
                    t.to_string().chars().take(160).collect::<String>()
                )
            }
        })?;
    let body = response.into_string().context("Пустой ответ GitHub")?;
    parse_releases(&body, channel)?.context("GitHub не вернул релизов для канала")
}

/// Результат проверки для UI.
pub enum CheckResult {
    UpToDate,
    Update(Release),
    Failed(String),
}

/// Асинхронная проверка: фоновый поток + канал результата.
pub fn spawn_check(channel: Channel) -> std::sync::mpsc::Receiver<CheckResult> {
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::Builder::new()
        .name("xterm-update-check".into())
        .spawn(move || {
            let result = match fetch_latest(channel) {
                Ok(release) => {
                    if is_newer(&release.version, env!("CARGO_PKG_VERSION")) {
                        CheckResult::Update(release)
                    } else {
                        CheckResult::UpToDate
                    }
                }
                Err(e) => CheckResult::Failed(format!("{e:#}")),
            };
            let _ = tx.send(result);
        })
        .ok();
    rx
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r#"[
        {"tag_name":"v1.1.0","prerelease":true,"draft":false,"body":"beta notes","html_url":"https://github.com/toxxxaka/0xTerm/releases/tag/v1.1.0","published_at":"2026-12-01T10:00:00Z"},
        {"tag_name":"v1.0.7","prerelease":false,"draft":false,"body":"stable notes","html_url":"https://github.com/toxxxaka/0xTerm/releases/tag/v1.0.7","published_at":"2026-11-20T10:00:00Z"},
        {"tag_name":"v1.0.8","prerelease":false,"draft":true,"body":"draft","html_url":"","published_at":null}
    ]"#;

    #[test]
    fn parse_releases_by_channel() {
        let stable = parse_releases(SAMPLE, Channel::Stable).unwrap().unwrap();
        assert_eq!(stable.version, "v1.0.7");
        assert!(!stable.prerelease);
        assert!(stable.notes.contains("stable notes"));
        let pre = parse_releases(SAMPLE, Channel::Pre).unwrap().unwrap();
        assert_eq!(pre.version, "v1.1.0");
        assert!(pre.prerelease);
        // Пустой список и битый JSON.
        assert!(parse_releases("[]", Channel::Stable).unwrap().is_none());
        assert!(parse_releases("{broken", Channel::Stable).is_err());
    }

    #[test]
    fn version_comparison() {
        assert!(is_newer("v1.0.7", "1.0.6"));
        assert!(is_newer("1.1.0", "v1.0.99"));
        assert!(!is_newer("1.0.6", "1.0.6"));
        assert!(!is_newer("1.0", "1.0.6"));
        assert!(is_newer("2.0.0-rc1", "1.9.9"));
        assert!(!is_newer("abc", "1.0.0"));
        assert_eq!(version_tuple("v1.2.3"), Some((1, 2, 3)));
        assert_eq!(version_tuple("1.2"), Some((1, 2, 0)));
    }

    #[test]
    fn release_notes_are_truncated() {
        let entry = format!(
            r#"{{"tag_name":"v9.0.0","prerelease":false,"draft":false,"body":"{}","html_url":"","published_at":null}}"#,
            "x".repeat(10_000)
        );
        let inner = SAMPLE.trim_start_matches('[').trim_end_matches(']');
        let long = format!("[{entry}, {inner}]");
        let release = parse_releases(&long, Channel::Stable).unwrap().unwrap();
        assert_eq!(release.version, "v9.0.0");
        assert!(release.notes.chars().count() <= 4000);
    }
}
