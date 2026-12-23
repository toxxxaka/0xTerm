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
    pub activity: ActivitySettings,
    pub backup: BackupSettings,
    pub updates: UpdateSettings,
}
/// Проверка обновлений: только уведомление, без загрузки и установки.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
#[serde(default)]
pub struct UpdateSettings {
    pub auto: bool,
    pub every_hours: u32,
    pub channel: crate::updates::Channel,
    /// Explicit consent to automatically download verified updates after a check.
    pub auto_download: bool,
    /// Explicit consent to install a verified update when the application exits.
    pub install_on_exit: bool,
}
impl Default for UpdateSettings {
    fn default() -> Self {
        Self {
            auto: true,
            every_hours: 24,
            channel: crate::updates::Channel::Stable,
            auto_download: false,
            install_on_exit: false,
        }
    }
}
/// Автоматические локальные копии конфигурации.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct BackupSettings {
    pub auto: bool,
    pub every_days: u32,
    pub keep: u32,
}
impl Default for BackupSettings {
    fn default() -> Self {
        Self {
            auto: false,
            every_days: 7,
            keep: 5,
        }
    }
}
fn default_animation_intensity() -> u8 {
    100
}
fn default_glass_intensity() -> u8 {
    60
}
fn default_surface_opacity() -> u8 {
    84
}
fn default_blur_intensity() -> u8 {
    50
}
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum AppearanceMode {
    #[default]
    Solid,
    LiquidGlass,
}
impl AppearanceMode {
    pub fn label(self) -> &'static str {
        match self {
            Self::Solid => "Solid",
            Self::LiquidGlass => "Liquid Glass",
        }
    }
}
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum AppTheme {
    #[default]
    Junction,
    SoftMidnight,
    Graphite,
    Nord,
    Catppuccin,
    TokyoNight,
    Dracula,
    Gruvbox,
    OneDark,
    SolarizedLight,
    HighContrast,
}
impl AppTheme {
    pub const ALL: &'static [AppTheme] = &[
        AppTheme::Junction,
        AppTheme::SoftMidnight,
        AppTheme::Graphite,
        AppTheme::Nord,
        AppTheme::Catppuccin,
        AppTheme::TokyoNight,
        AppTheme::Dracula,
        AppTheme::Gruvbox,
        AppTheme::OneDark,
        AppTheme::SolarizedLight,
        AppTheme::HighContrast,
    ];
    pub fn label(self) -> &'static str {
        match self {
            Self::Junction => "Junction",
            Self::SoftMidnight => "Soft Midnight",
            Self::Graphite => "Graphite",
            Self::Nord => "Nord",
            Self::Catppuccin => "Catppuccin",
            Self::TokyoNight => "Tokyo Night",
            Self::Dracula => "Dracula",
            Self::Gruvbox => "Gruvbox",
            Self::OneDark => "One Dark",
            Self::SolarizedLight => "Solarized Light",
            Self::HighContrast => "High Contrast",
        }
    }
    pub fn dark(self) -> bool {
        !matches!(self, Self::SolarizedLight)
    }
}
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum ThemeMode {
    #[default]
    Dark,
    Light,
    System,
}
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum Density {
    #[default]
    Comfortable,
    Compact,
}
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum PerformanceMode {
    #[default]
    Automatic,
    Maximum,
    Balanced,
    BatterySaver,
    Compatibility,
}
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(default)]
pub struct ActivitySettings {
    pub enabled: bool,
    pub launches: bool,
    pub navigation: bool,
    pub ssh: bool,
    pub snippets: bool,
    pub hosts: bool,
    pub keys: bool,
    pub tunnels: bool,
    pub configuration: bool,
    pub workspaces: bool,
    pub retention_days: u32,
}
impl Default for ActivitySettings {
    fn default() -> Self {
        Self {
            enabled: false,
            launches: true,
            navigation: true,
            ssh: true,
            snippets: true,
            hosts: true,
            keys: true,
            tunnels: true,
            configuration: true,
            workspaces: true,
            retention_days: 30,
        }
    }
}
impl ActivitySettings {
    pub fn allows(&self, category: &str) -> bool {
        match category {
            "launch" => self.launches,
            "navigation" => self.navigation,
            "ssh" => self.ssh,
            "snippet" => self.snippets,
            "host" => self.hosts,
            "key" => self.keys,
            "tunnel" => self.tunnels,
            "config" => self.configuration,
            "workspace" => self.workspaces,
            _ => false,
        }
    }
}
#[derive(Serialize, Deserialize, Clone)]
#[serde(default)]
pub struct Appearance {
    pub sidebar: bool,
    pub compact_rail: bool,
    pub reduce_motion: bool,
    pub status: bool,
    pub font: u8,
    pub line_height: u16,
    pub ui_scale: u16,
    pub font_family: String,
    pub english: bool,
    pub follow_dpi: bool,
    pub tab_zoom: bool,
    pub close_behavior: u8,
    pub scrollback: usize,
    pub confirm: bool,
    pub hooks: bool,
    pub theme_mode: ThemeMode,
    #[serde(default)]
    pub app_theme: AppTheme,
    #[serde(default)]
    pub ui_font: String,
    #[serde(default)]
    pub custom_accent: Option<u32>,
    #[serde(default = "default_animation_intensity")]
    pub animation_intensity: u8,
    pub density: Density,
    pub performance: PerformanceMode,
    #[serde(default)]
    pub appearance_mode: AppearanceMode,
    #[serde(default = "default_glass_intensity")]
    pub glass_intensity: u8,
    #[serde(default = "default_surface_opacity")]
    pub surface_opacity: u8,
    #[serde(default = "default_blur_intensity")]
    pub blur_intensity: u8,
    #[serde(default)]
    pub glass_fallback: bool,
    #[serde(default)]
    pub semantic_hints: bool,
    pub snippet_confirm: bool,
    /// Battery Saver: ограничивать историю НОВЫХ панелей (по умолчанию
    /// выключено — существующая история никогда не усекается молча).
    pub battery_saver_scrollback: bool,
}
impl Default for Appearance {
    fn default() -> Self {
        Self {
            sidebar: true,
            compact_rail: false,
            reduce_motion: false,
            status: true,
            font: 15,
            line_height: 100,
            ui_scale: 100,
            font_family: String::new(),
            english: false,
            follow_dpi: true,
            tab_zoom: true,
            close_behavior: 0,
            scrollback: 10000,
            confirm: false,
            hooks: true,
            theme_mode: ThemeMode::Dark,
            app_theme: AppTheme::Junction,
            ui_font: String::new(),
            custom_accent: None,
            animation_intensity: 100,
            density: Density::Comfortable,
            performance: PerformanceMode::Automatic,
            appearance_mode: AppearanceMode::Solid,
            glass_intensity: default_glass_intensity(),
            surface_opacity: default_surface_opacity(),
            blur_intensity: default_blur_intensity(),
            glass_fallback: false,
            semantic_hints: false,
            snippet_confirm: true,
            battery_saver_scrollback: false,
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
    #[serde(default)]
    pub pinned: bool,
    /// Цвет вкладки как 0x00RRGGBB; None — стандартный цвет.
    #[serde(default)]
    pub color: Option<u32>,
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
mod appearance_tests {
    use super::*;

    #[test]
    fn legacy_preferences_default_to_solid_glass_and_semantic_off() {
        let app: Appearance = serde_json::from_str(r#"{"english":true,"font":16}"#).unwrap();
        assert_eq!(app.appearance_mode, AppearanceMode::Solid);
        assert_eq!(app.glass_intensity, 60);
        assert_eq!(app.surface_opacity, 84);
        assert_eq!(app.blur_intensity, 50);
        assert!(!app.glass_fallback);
        assert!(!app.semantic_hints);
        assert!(app.english);
    }

    #[test]
    fn liquid_glass_settings_roundtrip() {
        let app = Appearance {
            appearance_mode: AppearanceMode::LiquidGlass,
            glass_intensity: 72,
            surface_opacity: 88,
            blur_intensity: 41,
            glass_fallback: true,
            semantic_hints: true,
            ..Default::default()
        };
        let text = serde_json::to_string(&app).unwrap();
        let back: Appearance = serde_json::from_str(&text).unwrap();
        assert_eq!(back.appearance_mode, AppearanceMode::LiquidGlass);
        assert_eq!(back.glass_intensity, 72);
        assert_eq!(back.surface_opacity, 88);
        assert_eq!(back.blur_intensity, 41);
        assert!(back.glass_fallback);
        assert!(back.semantic_hints);
    }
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
