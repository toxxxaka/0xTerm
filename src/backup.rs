//! Резервное копирование и восстановление конфигурации.
//!
//! Формат: контейнер JSON с версией формата, контрольной суммой SHA-256 и
//! опциональным шифрованием пароля (ChaCha20-Poly1305, PBKDF2-HMAC-SHA256).
//! Секреты включаются только в зашифрованный архив и хранятся в открытом
//! виде внутри зашифрованной нагрузки — никогда в открытом архиве.
use crate::session;
use anyhow::{ensure, Context, Result};
use chacha20poly1305::{
    aead::{Aead, KeyInit, Payload},
    ChaCha20Poly1305, Key, Nonce,
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};

pub const FORMAT_VERSION: u32 = 1;
pub const APP_TAG: &str = "0xTerm";
pub const EXTENSION: &str = "xtbak";

/// Категории содержимого архива. `None` — категория не выбрана.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Contents {
    /// preferences.json: настройки, тема, шорткаты, активность.
    #[serde(default)]
    pub preferences: Option<serde_json::Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shells: Option<serde_json::Value>,
    /// snippets.json.
    #[serde(default)]
    pub snippets: Option<serde_json::Value>,
    /// ssh.json: хосты и конфигурации проброса портов.
    #[serde(default)]
    pub ssh_hosts: Option<serde_json::Value>,
    /// keys.json: метаданные SSH-ключей (не сами ключи).
    #[serde(default)]
    pub ssh_keys: Option<serde_json::Value>,
    /// tunnels.json.
    #[serde(default)]
    pub tunnels: Option<serde_json::Value>,
    /// Пользовательское приглашение (prompt).
    #[serde(default)]
    pub prompt: Option<String>,
    /// session.json: сохранённые раскладки рабочих пространств.
    #[serde(default)]
    pub session_layouts: Option<serde_json::Value>,
    /// Секреты (пароли/фразы) в открытом виде — только внутри
    /// зашифрованного архива.
    #[serde(default)]
    pub secrets: Option<std::collections::BTreeMap<String, String>>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Kdf {
    pub salt: String, // hex
    pub iterations: u32,
}

/// Контейнер резервной копии.
#[derive(Serialize, Deserialize)]
pub struct Archive {
    pub app: String,
    pub format: u32,
    pub created: u64,
    pub app_version: String,
    pub encrypted: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kdf: Option<Kdf>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub nonce: Option<String>,
    /// hex шифротекста (encrypted) или канонический JSON содержимого.
    pub payload: String,
    /// SHA-256 открытого содержимого (hex).
    pub checksum: String,
}

fn random_bytes(n: usize) -> Result<Vec<u8>> {
    let mut buf = vec![0u8; n];
    getrandom::fill(&mut buf).context("нет источника случайности")?;
    Ok(buf)
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn unhex(text: &str) -> Result<Vec<u8>> {
    let text = text.trim();
    ensure!(
        text.len().is_multiple_of(2) && text.bytes().all(|b| b.is_ascii_hexdigit()),
        "Повреждённая hex-строка в архиве"
    );
    (0..text.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&text[i..i + 2], 16).map_err(Into::into))
        .collect()
}

fn derive_key(password: &str, kdf: &Kdf) -> Result<[u8; 32]> {
    ensure!(
        (1000..=10_000_000).contains(&kdf.iterations),
        "Недопустимое число итераций KDF"
    );
    let salt = unhex(&kdf.salt)?;
    ensure!(salt.len() >= 16, "Повреждённая соль KDF");
    let mut key = [0u8; 32];
    pbkdf2::pbkdf2_hmac::<Sha256>(password.as_bytes(), &salt, kdf.iterations, &mut key);
    Ok(key)
}

fn contents_bytes(contents: &Contents) -> Result<Vec<u8>> {
    // Канонический сериализованный вид — по нему считается и проверяется
    // контрольная сумма.
    Ok(serde_json::to_vec(contents)?)
}

fn checksum(bytes: &[u8]) -> String {
    hex(&Sha256::digest(bytes))
}

/// Создать архив из каталога конфигурации.
/// `include_secrets` требует пароль: секреты не хранятся в открытом архиве.
pub fn create(base: &Path, selection: &Selection, password: Option<&str>) -> Result<Archive> {
    let mut contents = Contents::default();
    let read_json = |name: &str| -> Result<Option<serde_json::Value>> {
        let path = base.join(name);
        match std::fs::read(&path) {
            Ok(bytes) => Ok(Some(
                serde_json::from_slice(&bytes)
                    .with_context(|| format!("Не удалось разобрать {name}"))?,
            )),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e).with_context(|| format!("Не удалось прочитать {name}")),
        }
    };
    if selection.preferences {
        contents.preferences = read_json("preferences.json")?;
        contents.shells = read_json("shells.json")?;
    }
    if selection.snippets {
        contents.snippets = read_json("snippets.json")?;
    }
    if selection.ssh_hosts {
        contents.ssh_hosts = read_json("ssh.json")?;
    }
    if selection.ssh_keys {
        contents.ssh_keys = read_json("keys.json")?;
    }
    if selection.tunnels {
        contents.tunnels = read_json("tunnels.json")?;
    }
    if selection.session_layouts {
        contents.session_layouts = read_json("session.json")?;
    }
    if selection.prompt {
        match std::fs::read_to_string(base.join("prompt")) {
            Ok(text) => contents.prompt = Some(text),
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                return Err(e).context("Не удалось прочитать prompt");
            }
            _ => {}
        }
    }
    if selection.secrets {
        let password = password
            .filter(|p| !p.is_empty())
            .context("Секреты включаются только в зашифрованный архив — задайте пароль")?;
        contents.secrets = Some(crate::vault::export_all()?);
        // пароль используется ниже при шифровании
        let _ = password;
    }
    let plain = contents_bytes(&contents)?;
    let checksum = checksum(&plain);
    let encrypted = password.is_some_and(|p| !p.is_empty());
    let (payload, kdf, nonce) = if encrypted {
        let password = password.unwrap_or_default();
        let kdf = Kdf {
            salt: hex(&random_bytes(16)?),
            iterations: 600_000,
        };
        let key = derive_key(password, &kdf)?;
        let nonce_bytes = random_bytes(12)?;
        let cipher = ChaCha20Poly1305::new(Key::from_slice(&key));
        let ciphertext = cipher
            .encrypt(
                Nonce::from_slice(&nonce_bytes),
                Payload {
                    msg: &plain,
                    aad: checksum.as_bytes(),
                },
            )
            .map_err(|_| anyhow::anyhow!("Шифрование не удалось"))?;
        (hex(&ciphertext), Some(kdf), Some(hex(&nonce_bytes)))
    } else {
        ensure!(
            !selection.secrets,
            "Секреты включаются только в зашифрованный архив"
        );
        (
            String::from_utf8(plain).context("Содержимое не является UTF-8")?,
            None,
            None,
        )
    };
    Ok(Archive {
        app: APP_TAG.into(),
        format: FORMAT_VERSION,
        created: std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs(),
        app_version: env!("CARGO_PKG_VERSION").into(),
        encrypted,
        kdf,
        nonce,
        payload,
        checksum,
    })
}

impl Archive {
    /// Раскрыть содержимое: проверка формата, контрольной суммы и пароля.
    pub fn open(&self, password: Option<&str>) -> Result<Contents> {
        ensure!(
            self.app == APP_TAG,
            "Это не архив 0xTerm (app={})",
            self.app
        );
        ensure!(
            self.format <= FORMAT_VERSION,
            "Формат архива {} новее приложения (поддерживается {}): обновите 0xTerm",
            self.format,
            FORMAT_VERSION
        );
        let contents = if self.encrypted {
            let password = password
                .filter(|p| !p.is_empty())
                .context("Архив зашифрован — введите пароль")?;
            let kdf = self.kdf.as_ref().context("Повреждён архив: нет KDF")?;
            let nonce_hex = self.nonce.as_ref().context("Повреждён архив: нет nonce")?;
            let key = derive_key(password, kdf)?;
            let nonce = unhex(nonce_hex)?;
            ensure!(nonce.len() == 12, "Повреждённый nonce");
            let ciphertext = unhex(&self.payload)?;
            let cipher = ChaCha20Poly1305::new(Key::from_slice(&key));
            cipher
                .decrypt(
                    Nonce::from_slice(&nonce),
                    Payload {
                        msg: &ciphertext,
                        aad: self.checksum.as_bytes(),
                    },
                )
                .map_err(|_| {
                    anyhow::anyhow!("Не удалось расшифровать: неверный пароль или архив повреждён")
                })?
        } else {
            self.payload.clone().into_bytes()
        };
        ensure!(
            checksum(&contents) == self.checksum,
            "Контрольная сумма не совпадает — архив повреждён или подменён"
        );
        let parsed: Contents =
            serde_json::from_slice(&contents).context("Повреждённое содержимое архива")?;
        ensure!(
            self.encrypted || parsed.secrets.is_none(),
            "Unencrypted archives cannot contain vault entries"
        );
        Ok(parsed)
    }

    pub fn save(&self, path: &Path) -> Result<()> {
        session::atomic(path, &serde_json::to_vec_pretty(self)?)
    }

    pub fn load(path: &Path) -> Result<Archive> {
        let bytes = std::fs::read(path)
            .with_context(|| format!("Не удалось прочитать {}", path.display()))?;
        serde_json::from_slice(&bytes).context("Не удалось разобрать файл архива")
    }
}

/// Выбор категорий для создания копии.
#[derive(Clone, Debug, Default)]
pub struct Selection {
    pub preferences: bool,
    pub snippets: bool,
    pub ssh_hosts: bool,
    pub ssh_keys: bool,
    pub tunnels: bool,
    pub prompt: bool,
    pub session_layouts: bool,
    pub secrets: bool,
}
impl Selection {
    pub fn any(&self) -> bool {
        self.preferences
            || self.snippets
            || self.ssh_hosts
            || self.ssh_keys
            || self.tunnels
            || self.prompt
            || self.session_layouts
            || self.secrets
    }
}

/// Выбор категорий при восстановлении.
#[derive(Clone, Debug, Default)]
pub struct RestoreSelection {
    pub preferences: bool,
    pub snippets: bool,
    pub ssh_hosts: bool,
    pub ssh_keys: bool,
    pub tunnels: bool,
    pub prompt: bool,
    pub session_layouts: bool,
    pub secrets: bool,
}

fn restore_json(base: &Path, name: &str, value: Option<&serde_json::Value>) -> Result<usize> {
    let Some(value) = value else { return Ok(0) };
    let bytes = serde_json::to_vec_pretty(value)?;
    // Валидация перед записью: повреждённые категории пропускаем с ошибкой.
    session::atomic(&base.join(name), &bytes)
        .with_context(|| format!("Не удалось записать {name}"))?;
    Ok(1)
}

/// Восстановить выбранные категории в каталог конфигурации.
/// Возвращает список восстановленных категорий.
pub fn restore(
    base: &Path,
    contents: &Contents,
    selection: &RestoreSelection,
) -> Result<Vec<&'static str>> {
    // Validate all selected data before replacing even the first file.
    if selection.preferences {
        if let Some(value) = &contents.preferences {
            serde_json::from_value::<session::Preferences>(value.clone())?;
        }
        if let Some(value) = &contents.shells {
            serde_json::from_value::<crate::profile::ShellLibrary>(value.clone())?;
        }
    }
    if selection.prompt {
        if let Some(value) = &contents.prompt {
            crate::prompt::validate(value)?;
        }
    }
    if selection.snippets {
        if let Some(value) = &contents.snippets {
            let mut ids = std::collections::HashSet::new();
            for entry in serde_json::from_value::<Vec<crate::snippets::Snippet>>(value.clone())? {
                ensure!(entry.id != 0 && ids.insert(entry.id), "Invalid snippet id");
                entry.validate()?;
            }
        }
    }
    if selection.ssh_hosts {
        if let Some(value) = &contents.ssh_hosts {
            let mut ids = std::collections::HashSet::new();
            let current: Vec<crate::ssh::Connection> = match std::fs::read(base.join("ssh.json")) {
                Ok(data) => serde_json::from_slice(&data)?,
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => vec![],
                Err(e) => return Err(e.into()),
            };
            for entry in serde_json::from_value::<Vec<crate::ssh::Connection>>(value.clone())? {
                ensure!(entry.id != 0 && ids.insert(entry.id), "Invalid host id");
                entry.validate()?;
                if let Some(old) = current.iter().find(|h| h.id == entry.id) {
                    if (entry.host.as_str(), entry.user.as_str(), entry.port)
                        != (old.host.as_str(), old.user.as_str(), old.port)
                    {
                        ensure!(crate::vault::get_secret(&format!("ssh-password:{}",entry.id)).is_none(),"Remove the stored password before changing a host destination via restore");
                    }
                }
            }
        }
    }
    if selection.ssh_keys {
        if let Some(value) = &contents.ssh_keys {
            for key in serde_json::from_value::<Vec<crate::sshkeys::KeyRecord>>(value.clone())? {
                key.validate()?;
            }
        }
    }
    if selection.tunnels {
        if let Some(value) = &contents.tunnels {
            serde_json::from_value::<Vec<crate::tunnels::TunnelRule>>(value.clone())?;
        }
    }
    if selection.session_layouts {
        if let Some(value) = &contents.session_layouts {
            serde_json::from_value::<session::Session>(value.clone())?;
        }
    }
    if selection.secrets {
        let map = contents
            .secrets
            .as_ref()
            .context("No credentials in the selected archive")?;
        ensure!(
            map.keys()
                .all(|key| !key.is_empty() && !key.chars().any(char::is_control)),
            "Invalid vault identifier"
        );
    }
    let mut restored = Vec::new();
    if selection.preferences {
        // Миграция: предпочтения читаются приложением с serde(default),
        // старые поля безвредны.
        restore_json(base, "preferences.json", contents.preferences.as_ref())?;
        restore_json(base, "shells.json", contents.shells.as_ref())?;
        restored.push("настройки");
    }
    if selection.snippets {
        restore_json(base, "snippets.json", contents.snippets.as_ref())?;
        restored.push("snippets");
    }
    if selection.ssh_hosts {
        restore_json(base, "ssh.json", contents.ssh_hosts.as_ref())?;
        restored.push("SSH-хосты");
    }
    if selection.ssh_keys {
        restore_json(base, "keys.json", contents.ssh_keys.as_ref())?;
        restored.push("метаданные ключей");
    }
    if selection.tunnels {
        restore_json(base, "tunnels.json", contents.tunnels.as_ref())?;
        restored.push("туннели");
    }
    if selection.session_layouts {
        restore_json(base, "session.json", contents.session_layouts.as_ref())?;
        restored.push("раскладки");
    }
    if selection.prompt {
        if let Some(text) = &contents.prompt {
            crate::prompt::validate(text)?;
            session::atomic(&base.join("prompt"), text.as_bytes())?;
            restored.push("приглашение");
        }
    }
    if selection.secrets {
        let map = contents
            .secrets
            .as_ref()
            .context("В архиве нет секретов (или архив не расшифрован)")?;
        crate::vault::import_all(map)?;
        restored.push("секреты");
    }
    crate::logging::system(
        "INFO",
        "backup",
        "restore.done",
        &format!("categories={}", restored.join(",")),
    );
    Ok(restored)
}

/// Описание содержимого архива для предпросмотра.
pub struct Preview {
    /// (категория, количество записей)
    pub items: Vec<(&'static str, usize)>,
}

pub fn preview(contents: &Contents) -> Preview {
    let count = |v: &Option<serde_json::Value>| -> usize {
        v.as_ref()
            .map(|v| match v {
                serde_json::Value::Array(a) => a.len(),
                serde_json::Value::Object(o) => o.len(),
                _ => 1,
            })
            .unwrap_or(0)
    };
    let mut items = Vec::new();
    if contents.preferences.is_some() {
        items.push(("настройки", count(&contents.preferences)));
    }
    if contents.snippets.is_some() {
        items.push(("snippets", count(&contents.snippets)));
    }
    if contents.ssh_hosts.is_some() {
        items.push(("SSH-хосты", count(&contents.ssh_hosts)));
    }
    if contents.ssh_keys.is_some() {
        items.push(("метаданные ключей", count(&contents.ssh_keys)));
    }
    if contents.tunnels.is_some() {
        items.push(("туннели", count(&contents.tunnels)));
    }
    if contents.session_layouts.is_some() {
        items.push(("раскладки", count(&contents.session_layouts)));
    }
    if contents.prompt.is_some() {
        items.push(("приглашение", 1));
    }
    if contents.secrets.is_some() {
        items.push(("секреты", contents.secrets.as_ref().map_or(0, |m| m.len())));
    }
    Preview { items }
}

/// Каталог по умолчанию для автоматических копий.
pub fn default_dir() -> Result<PathBuf> {
    Ok(xterm_core::platform::config_root()?.join("backups"))
}

/// Автоматическая локальная копия: создаётся, если последняя старше
/// `every_days` дней; удерживаются `keep` последних файлов.
/// Вызывается из фонового потока, ошибки только логируются.
pub fn auto_backup(every_days: u32, keep: u32) -> Result<PathBuf> {
    let dir = default_dir()?;
    std::fs::create_dir_all(&dir)?;
    // Самый свежий архив.
    let newest = std::fs::read_dir(&dir)?
        .flatten()
        .filter(|e| automatic_archive(&e.path()))
        .filter_map(|e| {
            e.metadata()
                .ok()
                .and_then(|m| m.modified().ok())
                .map(|t| (e.path(), t))
        })
        .max_by_key(|(_, modified)| *modified);
    if let Some((_, modified)) = newest {
        if let Ok(age) = modified.elapsed() {
            if age < std::time::Duration::from_secs((every_days.max(1) as u64) * 24 * 3600) {
                return Ok(PathBuf::new()); // рано
            }
        }
    }
    let stamp = time_stamp();
    let path = dir.join(format!("0xterm-auto-{stamp}.{EXTENSION}"));
    let selection = Selection {
        preferences: true,
        snippets: true,
        ssh_hosts: true,
        ssh_keys: true,
        tunnels: true,
        prompt: true,
        session_layouts: true,
        secrets: false, // автоматические копии без секретов
    };
    let archive = create(&config_base()?, &selection, None)?;
    archive.save(&path)?;
    enforce_retention(&dir, keep)?;
    crate::logging::system(
        "INFO",
        "backup",
        "auto.created",
        &format!("path={}", path.display()),
    );
    Ok(path)
}

fn time_stamp() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    let days = secs / 86400;
    let rest = secs % 86400;
    // Простой UTC-штамп без внешних зависимостей.
    let (y, m, d) = civil_from_days(days as i64);
    format!(
        "{y:04}{m:02}{d:02}-{rest:02}{:02}{:02}",
        (rest % 3600) / 60,
        rest % 60
    )
}

/// Алгоритм Howard Hinnant для перевода дней в дату.
fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if m <= 2 { y + 1 } else { y }, m, d)
}

/// Удалить старые копии, оставив `keep` последних по имени/времени.
fn automatic_archive(path: &Path) -> bool {
    path.file_stem()
        .and_then(|s| s.to_str())
        .and_then(|s| s.strip_prefix("0xterm-auto-"))
        .is_some_and(|s| {
            s.len() >= 15
                && s.as_bytes()[8] == b'-'
                && s.bytes()
                    .enumerate()
                    .all(|(i, b)| i == 8 || b.is_ascii_digit())
        })
        && path.extension().is_some_and(|ext| ext == EXTENSION)
}
pub fn enforce_retention(dir: &Path, keep: u32) -> Result<usize> {
    let mut files: Vec<PathBuf> = std::fs::read_dir(dir)?
        .flatten()
        .map(|e| e.path())
        .filter(|p| automatic_archive(p))
        .collect();
    files.sort();
    let keep = keep.max(1) as usize;
    let mut removed = 0;
    if files.len() > keep {
        for path in files.drain(..files.len() - keep) {
            if std::fs::remove_file(&path).is_ok() {
                removed += 1;
            }
        }
    }
    Ok(removed)
}

fn config_base() -> Result<PathBuf> {
    xterm_core::platform::config_root()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "xterm-backup-{tag}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn roundtrip_plain_backup() {
        let base = fixture("plain");
        std::fs::write(
            base.join("preferences.json"),
            br#"{"appearance":{"font":14}}"#,
        )
        .unwrap();
        std::fs::write(
            base.join("ssh.json"),
            br#"[{"id":1,"name":"a","host":"h"}]"#,
        )
        .unwrap();
        std::fs::write(base.join("prompt"), "{dir} › ").unwrap();
        let selection = Selection {
            preferences: true,
            ssh_hosts: true,
            prompt: true,
            ..Default::default()
        };
        let archive = create(&base, &selection, None).unwrap();
        assert!(!archive.encrypted);
        // Проверка открытия и контрольной суммы.
        let contents = archive.open(None).unwrap();
        assert!(contents.ssh_hosts.is_some());
        assert!(contents.prompt.as_deref() == Some("{dir} › "));
        // Подмена содержимого ломает контрольную сумму.
        let mut tampered = serde_json::to_value(&archive).unwrap();
        let payload = tampered["payload"].as_str().unwrap().to_string();
        tampered["payload"] = serde_json::Value::String(payload.replace(":14", ":99"));
        let tampered: Archive = serde_json::from_value(tampered).unwrap();
        assert!(tampered.open(None).is_err(), "checksum must fail");
        // Восстановление в другой каталог.
        let target = fixture("restore");
        let rsel = RestoreSelection {
            preferences: true,
            ssh_hosts: true,
            prompt: true,
            ..Default::default()
        };
        let restored = restore(&target, &contents, &rsel).unwrap();
        assert_eq!(restored, vec!["настройки", "SSH-хосты", "приглашение"]);
        assert_eq!(
            std::fs::read(target.join("prompt")).unwrap(),
            "{dir} › ".as_bytes()
        );
        // Файлы, не выбранные при создании, отсутствуют.
        assert!(!target.join("snippets.json").exists());
        std::fs::remove_dir_all(base).ok();
        std::fs::remove_dir_all(target).ok();
    }

    #[test]
    fn encrypted_roundtrip_with_secrets() {
        let base = fixture("enc");
        std::fs::write(base.join("snippets.json"), br#"[{"id":1,"name":"s"}]"#).unwrap();
        let mut selection = Selection {
            snippets: true,
            secrets: true,
            ..Default::default()
        };
        // Секреты без пароля запрещены.
        assert!(create(&base, &selection, None).is_err());
        // Но без выбора секретов — можно.
        selection.secrets = false;
        assert!(create(&base, &selection, None).is_ok());
        // С секретами и паролем.
        selection.secrets = true;
        let archive = create(&base, &selection, Some("пароль-пароль")).unwrap();
        assert!(archive.encrypted);
        assert!(archive.kdf.is_some());
        // Неверный пароль — ошибка, не паника.
        assert!(archive.open(Some("другой")).is_err());
        assert!(archive.open(None).is_err());
        let contents = archive.open(Some("пароль-пароль")).unwrap();
        assert!(contents.snippets.is_some());
        // restore secrets требует, чтобы в архиве они были
        let target = fixture("enc-restore");
        let rsel = RestoreSelection {
            snippets: true,
            secrets: true,
            ..Default::default()
        };
        // restore secrets: в архиве есть (пустой) набор секретов платформы —
        // категория восстанавливается без ошибки.
        let restored = restore(&target, &contents, &rsel).unwrap();
        assert!(restored.contains(&"секреты"));
        std::fs::remove_dir_all(base).ok();
        std::fs::remove_dir_all(target).ok();
    }

    #[test]
    fn corruption_is_detected() {
        let base = fixture("corrupt");
        let selection = Selection {
            preferences: true,
            ..Default::default()
        };
        let archive = create(&base, &selection, None).unwrap();
        let path = base.join(format!("a.{EXTENSION}"));
        archive.save(&path).unwrap();
        // Битый JSON.
        std::fs::write(&path, b"{not json").unwrap();
        assert!(Archive::load(&path).is_err());
        std::fs::remove_dir_all(base).ok();
    }

    #[test]
    fn retention_keeps_newest() {
        let dir = fixture("retention");
        for name in [
            "0xterm-auto-20260601-000000",
            "0xterm-auto-20260602-000000",
            "0xterm-auto-20260603-000000",
            "0xterm-auto-20260604-000000",
            "manual",
        ] {
            std::fs::write(dir.join(format!("{name}.{EXTENSION}")), b"x").unwrap();
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        enforce_retention(&dir, 2).unwrap();
        let mut left: Vec<String> = std::fs::read_dir(&dir)
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        left.sort();
        assert_eq!(
            left,
            [
                "0xterm-auto-20260603-000000.xtbak",
                "0xterm-auto-20260604-000000.xtbak",
                "manual.xtbak"
            ]
        );
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn malformed_restore_preserves_existing_files() {
        let dir = fixture("preflight");
        let path = dir.join("preferences.json");
        std::fs::write(&path, "original").unwrap();
        let data = Contents {
            preferences: Some(serde_json::json!({})),
            snippets: Some(serde_json::json!([{"id":0,"name":"bad"}])),
            ..Default::default()
        };
        assert!(restore(
            &dir,
            &data,
            &RestoreSelection {
                preferences: true,
                snippets: true,
                ..Default::default()
            }
        )
        .is_err());
        assert_eq!(std::fs::read_to_string(path).unwrap(), "original");
        std::fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn format_version_gate() {
        let base = fixture("format");
        let archive = create(&base, &Selection::default(), None).unwrap();
        let mut newer = archive;
        newer.format = FORMAT_VERSION + 1;
        assert!(newer.open(None).is_err(), "новый формат отклоняется");
        std::fs::remove_dir_all(base).ok();
    }
}

#[cfg(test)]
#[test]
fn legacy_200k_archive_uses_stored_kdf_count() {
    let contents = Contents {
        prompt: Some("legacy".into()),
        ..Default::default()
    };
    let plain = contents_bytes(&contents).unwrap();
    let checksum = checksum(&plain);
    let nonce = [4u8; 12];
    let mut key = [0u8; 32];
    pbkdf2::pbkdf2_hmac::<Sha256>(b"fixture", &[8; 16], 200_000, &mut key);
    let ciphertext = ChaCha20Poly1305::new(Key::from_slice(&key))
        .encrypt(
            Nonce::from_slice(&nonce),
            Payload {
                msg: &plain,
                aad: checksum.as_bytes(),
            },
        )
        .unwrap();
    let legacy = Archive {
        app: APP_TAG.into(),
        app_version: "1.0.6".into(),
        format: 1,
        created: 1,
        encrypted: true,
        kdf: Some(Kdf {
            salt: hex(&[8; 16]),
            iterations: 200_000,
        }),
        nonce: Some(hex(&nonce)),
        payload: hex(&ciphertext),
        checksum,
    };
    assert_eq!(legacy.open(Some("fixture")).unwrap(), contents);
}
