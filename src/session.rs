use crate::{profile::Profile, workspace::Tree};
use anyhow::{ensure, Context, Result};
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use std::{
    collections::HashSet,
    fs,
    io::Write,
    path::{Path, PathBuf},
};

pub const FILE: &str = "session.json";
pub const PREFS: &str = "preferences.json";
#[derive(Default, Serialize, Deserialize, Clone)]
#[serde(default)]
pub struct Preferences {
    pub bindings: crate::shortcuts::Bindings,
    pub appearance: Appearance,
    pub theme: crate::colors::Scheme,
    pub commands: Vec<(String, String)>,
}
#[derive(Serialize, Deserialize, Clone)]
#[serde(default)]
pub struct Appearance {
    pub sidebar: bool,
    pub status: bool,
    pub font: u8,
    pub scrollback: usize,
    pub confirm: bool,
    pub hooks: bool,
}
impl Default for Appearance {
    fn default() -> Self {
        Self {
            sidebar: true,
            status: true,
            font: 15,
            scrollback: 10000,
            confirm: false,
            hooks: true,
        }
    }
}
#[derive(Serialize, Deserialize)]
pub struct Group {
    pub name: String,
    pub count: usize,
    pub current: usize,
}
#[derive(Serialize, Deserialize)]
pub struct Session {
    #[serde(default)]
    pub spaces: Vec<Group>,
    pub version: u32,
    pub current: usize,
    pub tabs: Vec<SavedTab>,
}
#[derive(Serialize, Deserialize)]
pub struct SavedTab {
    pub name: String,
    pub active: usize,
    pub tree: Tree,
    pub panes: Vec<SavedPane>,
}
#[derive(Serialize, Deserialize)]
pub struct SavedPane {
    pub id: usize,
    pub name: String,
    pub cwd: PathBuf,
    pub font: f32,
    pub profile: Profile,
}
impl Session {
    pub fn validate(&self) -> Result<()> {
        ensure!(
            self.version == 1 && self.current < self.tabs.len(),
            "Неизвестный формат сессии"
        );
        if !self.spaces.is_empty() {
            let mut names = HashSet::new();
            let mut left = self.tabs.len();
            for g in &self.spaces {
                ensure!(
                    g.count <= left && g.current < g.count,
                    "Неверная группа вкладок"
                );
                ensure!(
                    valid_name(&g.name) && names.insert(g.name.to_lowercase()),
                    "Недопустимое или повторяющееся имя пространства"
                );
                left -= g.count;
            }
            ensure!(
                left == 0 && self.spaces[0].current == self.current,
                "Неверная раскладка пространств"
            );
        }
        let mut ids = HashSet::new();
        for tab in &self.tabs {
            ensure!(tab.active < tab.panes.len(), "Нет активной панели");
            let mut leaves = HashSet::new();
            validate_tree(&tab.tree, &mut leaves)?;
            for p in &tab.panes {
                if let Profile::Container { id, .. } = &p.profile {
                    crate::profile::check_id(id)?;
                }
                ensure!(
                    ids.insert(p.id)
                        && p.id < usize::MAX / 2
                        && leaves.remove(&p.id)
                        && p.cwd.is_absolute()
                        && (8.0..=32.).contains(&p.font),
                    "Недопустимая панель"
                );
            }
            ensure!(leaves.is_empty(), "Неполная раскладка");
        }
        ensure!(ids.len() <= 128, "Больше 128 панелей");
        Ok(())
    }
}
fn validate_tree(t: &Tree, ids: &mut HashSet<usize>) -> Result<()> {
    match t {
        Tree::Leaf(id) => ensure!(ids.insert(*id), "Повтор панели"),
        Tree::Split {
            fraction, children, ..
        } => {
            ensure!((0.15..=0.85).contains(fraction), "Неверные размеры");
            for child in children.iter() {
                validate_tree(child, ids)?;
            }
        }
    }
    Ok(())
}
pub fn read<T: DeserializeOwned>(name: &str) -> Result<Option<T>> {
    let file = crate::prompt::path()?.with_file_name(name);
    match fs::read(file) {
        Ok(bytes) => Ok(Some(
            serde_json::from_slice(&bytes).context("Не удалось прочитать JSON")?,
        )),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.into()),
    }
}
pub fn write(name: &str, value: &impl Serialize) -> Result<()> {
    let path = crate::prompt::path()?.with_file_name(name);
    atomic(&path, &serde_json::to_vec_pretty(value)?)
}
pub fn atomic(path: &Path, bytes: &[u8]) -> Result<()> {
    use std::sync::atomic::{AtomicU64, Ordering};
    static SERIAL: AtomicU64 = AtomicU64::new(0);
    let parent = path.parent().context("У файла нет каталога")?;
    fs::create_dir_all(parent)?;
    let name = path.file_name().and_then(|s| s.to_str()).unwrap_or("state");
    let temp = parent.join(format!(
        ".{name}.{}.{}.tmp",
        std::process::id(),
        SERIAL.fetch_add(1, Ordering::Relaxed)
    ));
    let mut opts = fs::OpenOptions::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    let mut f = opts.create_new(true).write(true).open(&temp)?;
    let result = (|| {
        f.write_all(bytes)?;
        f.sync_all()?;
        drop(f);
        // On both Unix and Windows `rename` atomically replaces an existing
        // destination file. Never remove the destination first: a crash or
        // power loss between remove and rename would lose the user's config.
        fs::rename(&temp, path)?;
        #[cfg(unix)]
        if let Ok(dir) = fs::File::open(parent) {
            // Persist the directory entry where the filesystem supports it.
            let _ = dir.sync_all();
        }
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_file(temp);
    }
    result
}

pub fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name.trim() == name
        && name.chars().count() <= 40
        && !name.chars().any(char::is_control)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn atomic_write_replaces_existing_without_partial_state() {
        let dir = std::env::temp_dir().join(format!(
            "xterm-session-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("preferences.json");
        atomic(&path, br#"{"old":true}"#).unwrap();
        atomic(&path, br#"{"new":true}"#).unwrap();
        assert_eq!(fs::read(&path).unwrap(), br#"{"new":true}"#);
        let leftovers: Vec<_> = fs::read_dir(&dir)
            .unwrap()
            .filter_map(Result::ok)
            .filter(|e| e.file_name().to_string_lossy().ends_with(".tmp"))
            .collect();
        assert!(leftovers.is_empty(), "temporary files left behind");
        fs::remove_dir_all(&dir).unwrap();
    }
}
