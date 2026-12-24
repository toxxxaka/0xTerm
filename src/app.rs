mod backup_ui;
mod chrome;
mod connections;
mod containers_ui;
pub(crate) mod design;
mod management;
mod ops;
mod palette;
mod profiles;
mod projects;
mod reference;
mod sftp;
mod spaces;
mod storage;
mod tools;
mod updates_ui;
use crate::workspace::{self, Action, Tree, COMMANDS};
use crate::{colors, pane::Pane};
use crate::{
    profile::{Engine, Profile},
    session::{self, Preferences},
};
use anyhow::{Context, Result};
use egui::{Color32, FontId, Key, RichText, Sense, TextStyle, Theme, Ui};
use std::ffi::OsString;
use Action::*;

pub(super) fn configure_style(
    context: &egui::Context,
    mode: session::ThemeMode,
    density: session::Density,
    app_theme: session::AppTheme,
    custom_accent: Option<u32>,
) {
    use egui::ThemePreference;
    design::ensure_fonts(context);
    design::set_theme(context, app_theme, custom_accent);
    context.options_mut(|o| {
        o.zoom_with_keyboard = false;
        o.quit_shortcuts.clear();
    });
    let pref = if app_theme == session::AppTheme::Junction {
        match mode {
            session::ThemeMode::Dark => ThemePreference::Dark,
            session::ThemeMode::Light => ThemePreference::Light,
            session::ThemeMode::System => ThemePreference::System,
        }
    } else if app_theme.dark() {
        ThemePreference::Dark
    } else {
        ThemePreference::Light
    };
    context.set_theme(pref);
    for (theme, dark) in [(Theme::Dark, true), (Theme::Light, false)] {
        let mut style = (*context.style_of(theme)).clone();
        design::style_for(
            &mut style,
            dark,
            density == session::Density::Compact,
            app_theme,
            custom_accent,
        );
        context.set_style_of(theme, style);
    }
}
struct Tab {
    name: String,
    panes: Vec<Pane>,
    active: usize,
    tree: Tree,
    /// Закреплённая вкладка: защищена от массового закрытия.
    pinned: bool,
    /// Пользовательский цвет (0x00RRGGBB); None — стандартный.
    color: Option<u32>,
    /// Фоновая активность (появился вывод в неактивной вкладке).
    activity: bool,
    last_rev: std::collections::BTreeMap<usize, u64>,
}
impl Tab {
    fn new(p: Pane) -> Self {
        Self {
            name: p.name.clone(),
            tree: Tree::Leaf(p.id),
            panes: vec![p],
            active: 0,
            pinned: false,
            color: None,
            activity: false,
            last_rev: Default::default(),
        }
    }
    fn rebuild(
        name: String,
        active: usize,
        tree: Tree,
        panes: Vec<Pane>,
        pinned: bool,
        color: Option<u32>,
    ) -> Self {
        Self {
            name,
            panes,
            active,
            tree,
            pinned,
            color,
            activity: false,
            last_rev: Default::default(),
        }
    }
    fn pane(&mut self) -> &mut Pane {
        &mut self.panes[self.active]
    }
    fn draw(&mut self, ui: &mut Ui, enabled: bool, action: &mut Option<Action>) {
        let mut layout = Vec::new();
        self.tree.layout(ui, ui.max_rect(), &mut layout);
        let pressed = ui.input(|i| {
            i.pointer
                .any_pressed()
                .then(|| i.pointer.interact_pos())
                .flatten()
        });
        if enabled {
            if let Some((id, _)) = layout
                .iter()
                .find(|(_, r)| pressed.is_some_and(|p| r.contains(p)))
            {
                self.active = self.panes.iter().position(|p| p.id == *id).unwrap();
            }
        }
        let split = layout.len() > 1;
        for (id, rect) in layout {
            let active = self.panes[self.active].id == id;
            let pane = self.panes.iter_mut().find(|p| p.id == id).unwrap();
            let mut child = ui.new_child(egui::UiBuilder::new().id_salt(id).max_rect(rect));
            child.set_clip_rect(rect);
            let ink = design::Ink::of(ui);
            let tint = if active { ink.primary } else { ink.subtle };
            if split
                || pane.name != self.name
                || pane.recipient
                || pane.process_status.is_some()
                || pane.io_error.is_some()
                || pane.profile.isolated()
                || matches!(pane.profile, Profile::Ssh { .. })
            {
                let header = child.horizontal(|ui| {
                    if pane.recipient {
                        ui.colored_label(ink.danger, "LIVE");
                    }
                    if let Profile::Ssh { mode, .. } = pane.profile {
                        let label = if mode == crate::ssh::Mode::Tunnel {
                            "TUN"
                        } else {
                            "SSH"
                        };
                        if ui
                            .small_button(label)
                            .on_hover_text("Управление SSH")
                            .clicked()
                        {
                            *action = Some(Ssh);
                        }
                    }
                    if pane.profile.isolated() {
                        ui.colored_label(design::route(Containers).color_ui(ui), "BOX");
                    }
                    ui.set_height(22.);
                    ui.label(RichText::new(if active { "●" } else { "○" }).color(tint));
                    let name = ui.add(
                        egui::Label::new(RichText::new(&pane.name).color(tint))
                            .sense(Sense::click())
                            .truncate(),
                    );
                    if name.double_clicked() {
                        *action = Some(Label);
                    }
                    if let Some(status) = pane.io_error.as_ref().or(pane.process_status.as_ref()) {
                        ui.colored_label(ink.danger, status);
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui
                            .small_button("×")
                            .on_hover_text("Закрыть панель")
                            .clicked()
                        {
                            *action = Some(Close);
                        }
                        if ui
                            .small_button("...")
                            .on_hover_text("Палитра команд")
                            .clicked()
                        {
                            *action = Some(Palette);
                        }
                    });
                });
                header
                    .response
                    .container_context_menu(|ui| workspace::menu(ui, false, action));
            }
            if !pane.ssh_info.is_empty() {
                child
                    .add(
                        egui::Label::new(
                            RichText::new(&pane.ssh_info)
                                .small()
                                .color(egui::Color32::LIGHT_BLUE),
                        )
                        .truncate(),
                    )
                    .on_hover_text(format!("Параметры запуска OpenSSH\n{}", pane.ssh_info));
            }
            if child.available_width() > 18. && child.available_height() > 12. {
                pane.draw_terminal_panel(&mut child, active, enabled, action);
            }
        }
    }
}

/// Снимок закрытой вкладки для повторного открытия.
/// Сеансы панелей завершены при закрытии: reopen запускает замену
/// (replacement shell), а не подключение к живому демону.
struct ClosedPane {
    profile: Profile,
    cwd: std::path::PathBuf,
}
struct ClosedTab {
    name: String,
    pinned: bool,
    color: Option<u32>,
    panes: Vec<ClosedPane>,
}

#[derive(Default, Clone)]
pub(super) struct DiagSnapshot {
    pub daemon_rss_kib: Option<u64>,
    pub daemon_pid: Option<u32>,
    pub daemon_uptime: u64,
    pub daemon_tasks: usize,
    pub daemon_panels: usize,
}
#[derive(Default)]
struct Extras {
    motion: design::Motion,
    startup_ms: u128,
    frame_ema_us: f32,
    diag: Option<(std::time::Instant, DiagSnapshot)>,
    diag_cpu: Option<(std::time::Instant, u64)>,
    host_options: std::sync::Arc<Vec<crate::ssh::Connection>>,
    #[cfg(windows)]
    native_dark: Option<bool>,
    #[cfg_attr(not(windows), allow(dead_code))]
    native_glass: bool,
    projects: projects::ProjectsUi,
    profiles: profiles::Editor,
    capture: Option<(Action, Option<usize>)>,
    shortcut_search: String,
    shortcut_import: String,
    alerts: Option<std::sync::mpsc::Receiver<String>>,
    blocks: bool,
    draft: Preferences,
    spaces: spaces::Collection,
    manager: management::Manager,
    containers: containers_ui::Manager,
    backup: backup_ui::Manager,
    updates: updates_ui::Manager,
    sftp_manager: sftp::Manager,
    /// Уведомления автопроверки обновлений.
    update_notices: Option<std::sync::mpsc::Receiver<String>>,
    prefs: Preferences,
    notice: String,
    live: bool,
    windows: Vec<usize>,
    ssh: connections::Manager,
    snippets: ops::SnippetsUi,
    snippets_open: bool,
    keys: ops::KeysUi,
    tunnels: ops::TunnelsUi,
    logs: ops::LogsUi,
    keyboard: crate::keyboard::KeyboardState,
    layout: Option<Box<storage::LiveLayout>>,
    /// История закрытых вкладок (последние 10).
    closed: Vec<ClosedTab>,
    /// Недавние выборы в палитре (глобальный поиск).
    palette_recent: Vec<String>,
    palette_entries: Vec<palette::Entry>,
    /// В кадре был открыт модальный диалог — вернуть фокус терминалу.
    dialog_was_open: bool,
    exit: bool,
    suppress_return: bool,
}
struct Dialog {
    #[allow(dead_code)]
    extra: String,
    targets: Vec<usize>,
    windows: bool,
    kind: Action,
    text: String,
    index: usize,
    first: bool,
    error: String,
    /// Выбранное действие палитры (глобальный поиск).
    palette_selected: Option<Action>,
}
/// The first focused control in destructive prompts is Cancel. The caller
/// keeps its pending item until we have a decision, including backdrop/Esc.
fn confirm(
    ctx: &egui::Context,
    id: impl std::hash::Hash + std::fmt::Debug,
    title: &str,
    detail: &str,
    action: &str,
) -> Option<bool> {
    let id = egui::Id::unique(("confirmation", id));
    let first = ctx.data_mut(|d| d.get_temp::<bool>(id).is_none());
    let mut decision = None;
    let r = egui::Modal::new(id).show(ctx, |ui| {
        ui.set_width((ctx.content_rect().width() - 60.).clamp(200., 420.));
        ui.heading(title);
        ui.label(detail);
        ui.horizontal_wrapped(|ui| {
            if primary(ui, "Cancel  Esc", first) {
                decision = Some(false);
            }
            if ui
                .button(RichText::new(action).color(Color32::LIGHT_RED))
                .clicked()
            {
                decision = Some(true);
            }
        });
    });
    if r.should_close() {
        decision = Some(false);
    }
    ctx.data_mut(|d| {
        if decision.is_some() {
            d.remove::<bool>(id);
        } else {
            d.insert_temp(id, true);
        }
    });
    decision
}
fn fresh_enter(ui: &Ui) -> bool {
    ui.input(|i|i.events.iter().any(|e|matches!(e,egui::Event::Key{key:Key::Enter,pressed:true,repeat:false,modifiers,..} if modifiers.is_none())))
}
fn primary(ui: &mut Ui, label: &str, focus: bool) -> bool {
    let r = ui.add(design::primary_button(ui, label));
    if focus {
        r.request_focus();
    }
    if r.has_focus() {
        ui.painter().rect_stroke(
            r.rect.expand(2.),
            design::RADIUS_CONTROL + 1,
            egui::Stroke::new(1.5, design::Ink::of(ui).primary),
            egui::StrokeKind::Outside,
        );
    }
    r.clicked() || (ui.memory(|m| m.focused().is_none()) && fresh_enter(ui))
}
fn is_page(a: Action) -> bool {
    matches!(
        a,
        Settings
            | Ssh
            | Keys
            | Tunnels
            | Logs
            | Containers
            | Backup
            | Update
            | Sftp
            | Profiles
            | Tasks
            | Daemon
            | Projects
            | Spaces
            | Snippets
    )
}
fn page_title(a: Action, en: bool) -> &'static str {
    if !en {
        return match a {
            Ssh => "SSH-хосты",
            Custom | Snippets => "Сниппеты",
            Blocks => "Блоки команд",
            Keys => "SSH-ключи",
            Tunnels => "Проброс портов",
            Logs => "Журналы и диагностика",
            Profiles => "Профили оболочек",
            Containers => "Контейнеры",
            Backup => "Резервные копии",
            Update => "Обновления",
            _ => COMMANDS.iter().find(|c| c.0 == a).unwrap().1,
        };
    }
    match a {
        Ssh => "Hosts",
        Keys => "Keychain",
        Tunnels => "Port forwarding",
        Logs => "Logs & diagnostics",
        Profiles => "Shell profiles",
        Settings => "Settings",
        Projects => "Projects",
        Spaces => "Workspaces",
        Tasks => "Background tasks",
        Daemon => "Daemon",
        Containers => "Containers",
        Backup => "Backup & restore",
        Update => "Updates",
        Sidebar => "Toggle sidebar",
        Find => "Search output",
        Blocks => "Command Blocks",
        Detach => "Detach and keep sessions running",
        Save => "Save session",
        Scheme => "Terminal themes",
        Broadcast => "Broadcast input",
        Custom | Snippets => "Snippets",
        Isolate => "Isolated container",
        Forget => "Forget saved session",
        New => "New tab",
        Right => "Split right",
        Down => "Split down",
        Next => "Next tab",
        Prev => "Previous tab",
        Focus => "Next pane",
        Rename => "Rename tab",
        Label => "Rename pane",
        Prompt => "Edit prompt",
        Copy => "Copy",
        Paste => "Paste",
        Close => "Close pane",
        CloseTab => "Close tab",
        Palette => "Command palette",
        Duplicate => "Duplicate tab",
        PinTab => "Pin or unpin tab",
        TabColor => "Tab color",
        CloseOthers => "Close other tabs",
        CloseLeft => "Close tabs to the left",
        CloseRight => "Close tabs to the right",
        Reopen => "Reopen tab",
        Sftp => "SFTP",
    }
}
pub struct TerminalApp {
    extras: Extras,
    tabs: Vec<Tab>,
    current: usize,
    serial: usize,
    dialog: Option<Dialog>,
    prompt: String,
    reveal: bool,
    title: String,
}
impl TerminalApp {
    pub fn new(cc: &eframe::CreationContext<'_>, args: Vec<OsString>) -> Result<Self> {
        let init_started = std::time::Instant::now();
        let ctx = &cc.egui_ctx;
        crate::logging::set_renderer(if cc.gl.is_some() {
            "OpenGL (glow)"
        } else {
            "wgpu"
        });
        xterm_core::platform::log_diagnostic("app", "creating terminal workspace");
        #[cfg(target_os = "windows")]
        crate::windows::apply_to_creation_context(cc);
        let boot_prefs = session::read::<session::Preferences>(session::PREFS)
            .ok()
            .flatten()
            .unwrap_or_default();
        configure_style(
            ctx,
            boot_prefs.appearance.theme_mode,
            boot_prefs.appearance.density,
            boot_prefs.appearance.app_theme,
            boot_prefs.appearance.custom_accent,
        );
        crate::logging::system(
            "INFO",
            "startup",
            "app.create",
            "creating terminal workspace",
        );
        let result = crate::prompt::load();
        let prompt = result.as_ref().cloned().unwrap_or_default();
        let (infos, live) = crate::ipc::list().context("query daemon state")?;
        let mut args = args;
        let tasks_only = infos.is_empty() && args.is_empty() && crate::ipc::has_jobs();
        let state = if infos.is_empty() && args.is_empty() && !tasks_only {
            session::read::<session::Session>(session::FILE)
        } else {
            Ok(None)
        };
        let mut extras = Extras::default();
        if let Err(e) = result {
            extras.notice = e.to_string();
        }
        match session::read(session::PREFS) {
            Ok(Some(prefs)) => extras.prefs = prefs,
            Err(e) => extras.notice = e.to_string(),
            _ => {}
        }
        let binding_fixes = extras.prefs.bindings.sanitize();
        if binding_fixes > 0 {
            let prefs = extras.prefs.clone();
            let _ = crate::session::write(crate::session::PREFS, &prefs);
            crate::logging::system(
                "WARN",
                "shortcuts",
                "binding.migrated",
                &format!("sanitized {binding_fixes} invalid/duplicate shortcut entries"),
            );
        }
        if !extras.prefs.commands.is_empty() {
            match crate::snippets::migrate_legacy(&extras.prefs.commands) {
                Ok(n) if n > 0 => {
                    let mut prefs = extras.prefs.clone();
                    prefs.commands.clear();
                    let _ = crate::session::write(crate::session::PREFS, &prefs);
                    extras.prefs = prefs;
                    crate::logging::system(
                        "INFO",
                        "config",
                        "snippets.migrated",
                        &format!("migrated {n} legacy commands"),
                    );
                }
                Ok(_) => {}
                Err(e) => crate::logging::system(
                    "WARN",
                    "config",
                    "snippets.migration_failed",
                    &format!("{e:#}"),
                ),
            }
        }
        chrome::hooks(ctx, &extras.prefs);
        let pane = if !infos.is_empty() || matches!(state, Ok(Some(_))) {
            None
        } else {
            let origin = std::env::current_dir().unwrap_or_else(|_| std::path::PathBuf::from("."));
            match Pane::new(ctx, 1, std::mem::take(&mut args), &prompt) {
                Ok(pane) => Some(pane),
                Err(error) => {
                    // A recoverable shell/process/IPC failure must still open
                    // the GUI with an offline pane and full diagnostic detail.
                    let message = xterm_core::platform::format_error(&error);
                    xterm_core::platform::log_diagnostic("pane.initial", &message);
                    extras.notice = format!("Не удалось открыть оболочку: {message}");
                    Some(Pane::offline(ctx, 1, Profile::Default, origin, message))
                }
            }
        };
        let mut app = Self {
            extras,
            tabs: pane.map(Tab::new).into_iter().collect(),
            current: 0,
            serial: 1,
            dialog: None,
            prompt,
            reveal: false,
            title: String::new(),
        };
        if !infos.is_empty() {
            app.reconnect(ctx, infos, &live)?;
            if !args.is_empty() {
                app.serial += 1;
                let pane = Pane::new(ctx, app.serial, args, &app.prompt)
                    .context("spawn pane for launch arguments")?;
                app.current = app.tabs.len();
                app.tabs.push(Tab::new(pane));
            }
        }
        match state {
            Ok(Some(saved)) => {
                if let Err(e) = app.restore(ctx, saved) {
                    app.extras.notice =
                        format!("Сессия не открыта: {e:#}. Новая локальная вкладка.");
                    let origin =
                        std::env::current_dir().unwrap_or_else(|_| std::path::PathBuf::from("."));
                    let pane = match Pane::new(ctx, 1, vec![], &app.prompt) {
                        Ok(pane) => pane,
                        Err(error) => {
                            let message = xterm_core::platform::format_error(&error);
                            xterm_core::platform::log_diagnostic("pane.fallback", &message);
                            Pane::offline(ctx, 1, Profile::Default, origin, message)
                        }
                    };
                    app.tabs.push(Tab::new(pane));
                }
            }
            Err(e) => app.extras.notice = format!("Сессия не прочитана: {e:#}"),
            _ => {}
        }
        if tasks_only {
            app.execute(Tasks, ctx)?;
        }
        app.extras.alerts = Some(management::alerts(ctx.clone()));
        // Автопроверка обновлений — асинхронно, уведомления в UI.
        {
            let (tx, rx) = std::sync::mpsc::channel();
            app.extras.update_notices = Some(rx);
            updates_ui::schedule_auto_check(tx, app.extras.prefs.updates);
        }
        // Автоматическая резервная копия — в фоне, ошибки только в логе.
        let auto_backup = app.extras.prefs.backup.clone();
        if auto_backup.auto {
            std::thread::Builder::new()
                .name("xterm-autobackup".into())
                .spawn(move || {
                    if let Err(e) =
                        crate::backup::auto_backup(auto_backup.every_days, auto_backup.keep)
                    {
                        crate::logging::system("WARN", "backup", "auto.failed", &format!("{e:#}"));
                    }
                })
                .ok();
        }
        if let Err(error) = app.publish() {
            let message = xterm_core::platform::format_error(&error);
            xterm_core::platform::log_diagnostic("layout.publish", &message);
            app.extras.notice = format!("Не удалось сохранить раскладку: {message}");
        }
        app.extras.startup_ms = init_started.elapsed().as_millis();
        crate::logging::system("INFO", "startup", "workspace.ready", "workspace ready");
        crate::logging::activity(
            &app.extras.prefs.activity,
            "launch",
            "app.start",
            &format!("version {}", xterm_core::VERSION),
        );
        Ok(app)
    }
    fn tab(&mut self) -> &mut Tab {
        &mut self.tabs[self.current]
    }
    /// Снимок вкладки для истории закрытых и дублирования.
    fn snapshot_tab(&self, index: usize) -> ClosedTab {
        self.snapshot_from_tab(&self.tabs[index])
    }
    fn snapshot_from_tab(&self, t: &Tab) -> ClosedTab {
        ClosedTab {
            name: t.name.clone(),
            pinned: t.pinned,
            color: t.color,
            panes: t
                .panes
                .iter()
                .map(|p| ClosedPane {
                    profile: p.profile.clone(),
                    cwd: p.cwd().unwrap_or_else(|_| p.origin.clone()),
                })
                .collect(),
        }
    }
    /// Открыть вкладку из снимка, запуская новые процессы-замены.
    fn reopen(
        &mut self,
        ctx: &egui::Context,
        snapshot: ClosedTab,
        replacement: bool,
    ) -> Result<()> {
        if snapshot.panes.is_empty() {
            return Ok(());
        }
        let mut panes = Vec::new();
        let mut ids = Vec::new();
        let mut tree = Tree::Leaf(0);
        for (i, p) in snapshot.panes.iter().enumerate() {
            self.serial += 1;
            let cwd = if p.cwd.is_dir() {
                p.cwd.clone()
            } else {
                std::env::current_dir()?
            };
            let pane = match Pane::launch(
                ctx,
                self.serial,
                p.profile.clone(),
                cwd.clone(),
                &self.prompt,
                false,
            ) {
                Ok(pane) => pane,
                Err(error) => {
                    let message = xterm_core::platform::format_error(&error);
                    Pane::offline(ctx, self.serial, p.profile.clone(), cwd, message)
                }
            };
            ids.push(self.serial);
            if i == 0 {
                tree = Tree::Leaf(self.serial);
            } else {
                tree.split(ids[i - 1], self.serial, true);
            }
            panes.push(pane);
        }
        self.current = self.tabs.len();
        self.tabs.push(Tab::rebuild(
            snapshot.name,
            0,
            tree,
            panes,
            snapshot.pinned,
            snapshot.color,
        ));
        self.reveal = true;
        if replacement {
            self.extras.notice =
                "Открыта замена закрытой вкладки: прежний сеанс был завершён".into();
        }
        Ok(())
    }
    /// Закрыть диапазон вкладок (0 — другие, 1 — слева, 2 — справа).
    /// Закреплённые вкладки не закрываются.
    fn close_range(&mut self, mode: u8, ctx: &egui::Context) {
        self.stop_live();
        let cur = self.current;
        let to_close: Vec<usize> = (0..self.tabs.len())
            .filter(|&i| {
                i != cur
                    && !self.tabs[i].pinned
                    && match mode {
                        1 => i < cur,
                        2 => i > cur,
                        _ => true,
                    }
            })
            .collect();
        if to_close.is_empty() {
            return;
        }
        for &i in &to_close {
            let snapshot = self.snapshot_tab(i);
            self.extras.closed.push(snapshot);
            for pane in &mut self.tabs[i].panes {
                if let Err(e) = pane.backend.terminate() {
                    self.extras.notice = e.to_string();
                    return;
                }
            }
        }
        for &i in to_close.iter().rev() {
            self.tabs.remove(i);
        }
        let before = to_close.iter().filter(|&&i| i < cur).count();
        self.current = (cur - before).min(self.tabs.len() - 1);
        self.extras.closed.truncate(10);
        self.reveal = true;
        let _ = ctx;
    }
    fn execute(&mut self, a: Action, ctx: &egui::Context) -> Result<()> {
        if a == Profiles {
            self.extras.profiles.cache = None;
        }
        if a == Sftp && self.extras.sftp_manager.connected.is_none() {
            self.extras.sftp_manager.reload_hosts()?;
        }
        if matches!(a, Keys | Tunnels) {
            self.extras.host_options = std::sync::Arc::new(crate::ssh::load()?);
        }
        match a {
            Sidebar => self.extras.prefs.appearance.sidebar ^= true,
            Blocks => self.extras.blocks ^= true,
            Find => {
                let search = &mut self.tab().pane().backend.search;
                search.open ^= true;
                search.focus = search.open;
            }
            Detach => {
                self.extras.manager.quitting = true;
                ctx.send_viewport_cmd(egui::ViewportCommand::Close)
            }
            Ssh => {
                let selected = match self.tab().pane().profile {
                    Profile::Ssh { id, .. } => Some(id),
                    _ => None,
                };
                self.extras.ssh = connections::Manager::load(selected)?;
                self.dialog = Some(Dialog {
                    kind: a,
                    extra: String::new(),
                    text: String::new(),
                    targets: vec![],
                    windows: false,
                    index: 0,
                    first: true,
                    error: String::new(),
                    palette_selected: None,
                });
            }
            Save => {
                session::write(session::FILE, &self.snapshot()?)?;
                self.extras.notice = "Сессия сохранена".into();
            }
            Broadcast if self.extras.live => self.stop_live(),
            New | Right | Down => {
                let id = self.serial + 1;
                let project = self.extras.spaces.project.clone();
                let current = self.tab().pane();
                let pane = if a == New {
                    if let Some((root, env)) = project {
                        Pane::project(ctx, id, Profile::Default, root, &self.prompt, &env)?
                    } else {
                        Pane::new(ctx, id, Vec::new(), &self.prompt)?
                    }
                } else {
                    let profile = current.profile.split_profile();
                    let cwd = current.cwd()?;
                    if let Some((_, env)) = project {
                        Pane::project(ctx, id, profile, cwd, &self.prompt, &env)?
                    } else {
                        Pane::open(ctx, id, profile, cwd, &self.prompt)?
                    }
                };
                self.serial = id;
                if a == New {
                    self.current = self.tabs.len();
                    self.tabs.push(Tab::new(pane));
                } else {
                    let tab = self.tab();
                    let old = tab.pane().id;
                    tab.tree.split(old, id, a == Right);
                    tab.active = tab.panes.len();
                    tab.panes.push(pane);
                }
            }
            Snippets => {
                self.extras.snippets_open = false;
                self.dialog = Some(Dialog {
                    kind: a,
                    extra: String::new(),
                    text: String::new(),
                    targets: vec![],
                    windows: false,
                    index: 0,
                    first: true,
                    error: String::new(),
                    palette_selected: None,
                });
            }
            Custom => {
                self.extras.snippets_open = !self.extras.snippets_open;
                self.dialog = None;
                if self.extras.snippets_open {
                    self.extras.snippets.loaded = false;
                    crate::logging::system(
                        "INFO",
                        "snippets",
                        "panel.open",
                        "snippets panel opened",
                    );
                }
            }
            Next => {
                self.current = (self.current + 1) % self.tabs.len();
                crate::logging::activity(
                    &self.extras.prefs.activity,
                    "navigation",
                    "tab.next",
                    &format!("tab={}", self.current),
                );
            }
            Prev => {
                self.current = (self.current + self.tabs.len() - 1) % self.tabs.len();
                crate::logging::activity(
                    &self.extras.prefs.activity,
                    "navigation",
                    "tab.prev",
                    &format!("tab={}", self.current),
                );
            }
            Focus => {
                let tab = self.tab();
                tab.active = (tab.active + 1) % tab.panes.len();
            }
            Duplicate => {
                let snapshot = self.snapshot_tab(self.current);
                self.reopen(ctx, snapshot, false)?;
            }
            PinTab => {
                let pinned;
                {
                    let tab = self.tab();
                    tab.pinned ^= true;
                    pinned = tab.pinned;
                }
                crate::logging::activity(
                    &self.extras.prefs.activity,
                    "navigation",
                    "tab.pin",
                    &format!("tab={} pinned={pinned}", self.current),
                );
            }
            Reopen => match self.extras.closed.pop() {
                Some(snapshot) => self.reopen(ctx, snapshot, true)?,
                None => self.extras.notice = "Нет закрытых вкладок".into(),
            },
            CloseOthers | CloseLeft | CloseRight => {
                let mode = match a {
                    CloseLeft => 1,
                    CloseRight => 2,
                    _ => 0,
                };
                self.close_range(mode, ctx);
            }
            TabColor => {
                self.dialog = Some(Dialog {
                    kind: a,
                    extra: String::new(),
                    text: String::new(),
                    targets: vec![],
                    windows: false,
                    index: 0,
                    first: true,
                    error: String::new(),
                    palette_selected: None,
                });
            }
            Copy => {
                if let Some(text) = self
                    .tab()
                    .pane()
                    .backend
                    .with_term(|t| t.selection_to_string())
                {
                    ctx.copy_text(text);
                }
            }
            Paste => ctx.send_viewport_cmd(egui::ViewportCommand::RequestPaste),
            _ => {
                if matches!(a, Tasks | Daemon) {
                    let dir = if matches!(
                        self.tab().pane().profile,
                        Profile::Container { .. } | Profile::Ssh { .. }
                    ) {
                        std::env::current_dir()?
                    } else {
                        self.tab()
                            .pane()
                            .cwd()
                            .or_else(|_| std::env::current_dir())?
                    };
                    self.extras.manager.open(dir);
                }
                if a == Containers {
                    // Обновляем статусы движков при каждом открытии.
                    self.extras.containers = containers_ui::Manager::default();
                }
                if a == Projects {
                    let p = self.tab().pane();
                    let root = if p.profile.isolated() {
                        std::env::current_dir()?
                    } else {
                        p.cwd().unwrap_or(std::env::current_dir()?)
                    };
                    self.extras.projects = projects::ProjectsUi::open(root)?;
                }
                if a == Settings {
                    self.extras.capture = None;
                    self.extras.draft = self.extras.prefs.clone();
                }
                let text = match a {
                    Rename => self.tab().name.clone(),
                    Label => self.tab().pane().name.clone(),
                    Prompt => self.prompt.clone(),
                    Isolate => "alpine:latest".into(),
                    _ => String::new(),
                };
                let active = self.tab().pane().id;
                self.dialog = Some(Dialog {
                    extra: String::new(),
                    targets: vec![active],
                    windows: true,
                    kind: a,
                    text,
                    index: 0,
                    first: true,
                    error: String::new(),
                    palette_selected: None,
                });
            }
        }
        self.reveal = true;
        Ok(())
    }
    fn remove_pane_from_tab(tab: &mut Tab, index: usize) {
        let pane = tab.panes.remove(index);
        tab.tree.remove(pane.id);
        tab.last_rev.remove(&pane.id);
        if index < tab.active {
            tab.active -= 1;
        } else if tab.active >= tab.panes.len() {
            tab.active = tab.panes.len().saturating_sub(1);
        }
    }
    fn finish_last_tab(&mut self, ctx: &egui::Context) {
        // The daemon must make the idle check atomically with stopping.
        // Another GUI may have opened a pane since our last close.
        if crate::ipc::request(xterm_core::Request::StopIfIdle).is_err() {
            self.extras.exit = true;
        } else {
            self.extras.manager.quitting = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }
    /// Remove a tab from the active workspace after its panes were stopped.
    fn close_recorded_tab(&mut self, index: usize, ctx: &egui::Context) {
        if self.tabs.len() > 1 {
            let snapshot = self.snapshot_tab(index);
            self.extras.closed.push(snapshot);
            self.extras.closed.truncate(10);
            self.tabs.remove(index);
            if index < self.current {
                self.current -= 1;
            } else {
                self.current = self.current.min(self.tabs.len() - 1);
            }
        } else if !self.extras.spaces.others.is_empty() {
            self.take_space(0);
        } else {
            self.finish_last_tab(ctx);
        }
        self.reveal = true;
    }
    /// Close panes whose shell process ended naturally. Explicit close is
    /// still available for panes that never started (offline errors).
    fn close_exited_panes(&mut self, exited: &[usize], ctx: &egui::Context) {
        for &id in exited {
            let active = self
                .tabs
                .iter()
                .position(|t| t.panes.iter().any(|p| p.id == id));
            if let Some(ti) = active {
                let pi = self.tabs[ti].panes.iter().position(|p| p.id == id).unwrap();
                self.stop_live();
                if let Err(e) = self.tabs[ti].panes[pi].backend.terminate() {
                    self.extras.notice = e.to_string();
                }
                if self.tabs[ti].panes.len() > 1 {
                    Self::remove_pane_from_tab(&mut self.tabs[ti], pi);
                    self.reveal = true;
                } else {
                    self.close_recorded_tab(ti, ctx);
                }
                continue;
            }
            let parked = self
                .extras
                .spaces
                .others
                .iter()
                .enumerate()
                .find_map(|(si, space)| {
                    space.tabs.iter().enumerate().find_map(|(ti, tab)| {
                        tab.panes
                            .iter()
                            .position(|p| p.id == id)
                            .map(|pi| (si, ti, pi))
                    })
                });
            if let Some((si, ti, pi)) = parked {
                if let Err(e) = self.extras.spaces.others[si].tabs[ti].panes[pi]
                    .backend
                    .terminate()
                {
                    self.extras.notice = e.to_string();
                }
                let snapshot = (self.extras.spaces.others[si].tabs[ti].panes.len() == 1)
                    .then(|| self.snapshot_from_tab(&self.extras.spaces.others[si].tabs[ti]));
                let space = &mut self.extras.spaces.others[si];
                if space.tabs[ti].panes.len() > 1 {
                    Self::remove_pane_from_tab(&mut space.tabs[ti], pi);
                } else {
                    if let Some(snapshot) = snapshot {
                        self.extras.closed.push(snapshot);
                        self.extras.closed.truncate(10);
                    }
                    space.tabs.remove(ti);
                }
                if space.tabs.is_empty() {
                    self.extras.spaces.others.remove(si);
                } else if space.current >= space.tabs.len() {
                    space.current = space.tabs.len() - 1;
                }
            }
        }
    }
    fn close(&mut self, whole: bool, ctx: &egui::Context) {
        self.stop_live();
        let tab = self.tab();
        let closing = if whole {
            &mut tab.panes[..]
        } else {
            std::slice::from_mut(tab.pane())
        };
        for pane in closing {
            if let Err(e) = pane.backend.terminate() {
                self.extras.notice = e.to_string();
                return;
            }
        }
        if !whole && tab.panes.len() > 1 {
            let index = tab.active;
            Self::remove_pane_from_tab(tab, index);
        } else {
            let current = self.current;
            self.close_recorded_tab(current, ctx);
        }
        self.reveal = true;
    }
    fn move_tab(&mut self, from: usize, to: usize) {
        if from >= self.tabs.len() || to >= self.tabs.len() || from == to {
            return;
        }
        let tab = self.tabs.remove(from);
        self.tabs.insert(to, tab);
        if from == self.current {
            self.current = to;
        } else if from < self.current && to >= self.current {
            self.current -= 1;
        } else if from > self.current && to <= self.current {
            self.current += 1;
        }
    }
    fn bar(&mut self, ui: &mut Ui, action: &mut Option<Action>) {
        let ink = design::Ink::of(ui);
        ui.horizontal_centered(|ui| {
            ui.spacing_mut().item_spacing.x = 6.;
            chrome::icon_button(ui, Sidebar, action);
            let (rule, _) = ui.allocate_exact_size(egui::vec2(1., 20.), Sense::hover());
            ui.painter().vline(
                rule.center().x,
                rule.y_range(),
                egui::Stroke::new(1., ink.border),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.menu_button(RichText::new("⌄").size(16.), |ui| {
                    if let Ok(library) = crate::profile::ShellLibrary::load() {
                        ui.add(
                            egui::TextEdit::singleline(&mut self.extras.profiles.quick)
                                .hint_text("Find shell"),
                        );
                        for (profile, name) in library.entries() {
                            if !name
                                .to_lowercase()
                                .contains(&self.extras.profiles.quick.to_lowercase())
                            {
                                continue;
                            }
                            ui.horizontal(|ui| {
                                for (a, title) in [(New, name.as_str()), (Right, "→"), (Down, "↓")]
                                {
                                    if ui
                                        .button(title)
                                        .on_hover_text(match a {
                                            Right => "Split right",
                                            Down => "Split down",
                                            _ => "New tab",
                                        })
                                        .clicked()
                                    {
                                        self.extras.profiles.launch = Some((profile.clone(), a));
                                        ui.close();
                                    }
                                }
                                if library.default == profile {
                                    ui.small("Default");
                                }
                            });
                        }
                    }
                    ui.separator();
                    if ui.button("Manage profiles…").clicked() {
                        *action = Some(Profiles);
                        ui.close();
                    }
                });
                for a in [Find, Down, Right, New] {
                    chrome::icon_button(ui, a, action);
                }
                let (rule, _) = ui.allocate_exact_size(egui::vec2(1., 20.), Sense::hover());
                ui.painter().vline(
                    rule.center().x,
                    rule.y_range(),
                    egui::Stroke::new(1., ink.border),
                );
                ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                    let compact = self.extras.prefs.appearance.density == session::Density::Compact;
                    egui::ScrollArea::horizontal()
                        .scroll_source(egui::scroll_area::ScrollSource {
                            drag: egui::scroll_area::DragScroll::Never,
                            ..Default::default()
                        })
                        .show(ui, |ui| {
                            let mut drag_source: Option<usize> = None;
                            let mut rects = Vec::new();
                            for (i, t) in self.tabs.iter().enumerate() {
                                let active = i == self.current;
                                let mut label = String::new();
                                if t.activity && !active {
                                    label.push('•');
                                }
                                if t.pinned {
                                    label.push_str("◆ ");
                                }
                                if t.panes
                                    .iter()
                                    .any(|p| matches!(p.profile, Profile::Ssh { .. }))
                                {
                                    label.push_str("⇄ ");
                                }
                                label.push_str(&t.name);
                                if t.panes.len() > 1 {
                                    label = format!("{label} · {}", t.panes.len());
                                }
                                let text = RichText::new(label)
                                    .font(if active {
                                        design::display(13.5)
                                    } else {
                                        design::body(13.5)
                                    })
                                    .color(if active { ink.text } else { ink.muted });
                                // Stable widget scope keeps an in-flight drag
                                // attached to the same tab after tabs swap positions.
                                let scope = ui.make_persistent_id(("tab", t.panes[0].id));
                                let r = ui
                                    .scope_builder(egui::UiBuilder::new().scope_id(scope), |ui| {
                                        ui.add(
                                            egui::Button::new(text)
                                                .sense(egui::Sense::click_and_drag())
                                                .fill(if active {
                                                    ink.raised
                                                } else {
                                                    Color32::TRANSPARENT
                                                })
                                                .stroke(if active {
                                                    egui::Stroke::new(1., ink.border)
                                                } else {
                                                    egui::Stroke::NONE
                                                })
                                                .corner_radius(design::RADIUS)
                                                .min_size(egui::vec2(
                                                    if compact { 84. } else { 108. },
                                                    30.,
                                                )),
                                        )
                                    })
                                    .inner
                                    .on_hover_text(format!(
                                        "{}    ·    Двойной щелчок для переименования{}",
                                        t.name,
                                        if t.pinned {
                                            "    ·    закреплена"
                                        } else {
                                            ""
                                        }
                                    ));
                                let accent = t
                                    .color
                                    .map(|c| {
                                        Color32::from_rgb((c >> 16) as u8, (c >> 8) as u8, c as u8)
                                    })
                                    .unwrap_or(ink.accent);
                                let fraction = design::tween(ui, r.id.with("active-tab"), active);
                                if active {
                                    // Subtle top-lit glass edge + restrained halo.
                                    ui.painter().rect_filled(
                                        egui::Rect::from_min_size(
                                            r.rect.min + egui::vec2(1., 1.),
                                            egui::vec2(r.rect.width() - 2., r.rect.height() * 0.42),
                                        ),
                                        8,
                                        Color32::from_rgba_unmultiplied(255, 255, 255, 10),
                                    );
                                    let bottom = r.rect.left_bottom();
                                    ui.painter().line_segment(
                                        [
                                            bottom + egui::vec2(7., -1.),
                                            r.rect.right_bottom()
                                                - egui::vec2(
                                                    7. + (1. - fraction) * r.rect.width() * 0.35,
                                                    1.,
                                                ),
                                        ],
                                        egui::Stroke::new(2.5, accent),
                                    );
                                } else if t.color.is_some() {
                                    let bottom = r.rect.left_bottom();
                                    ui.painter().line_segment(
                                        [
                                            bottom + egui::vec2(7., -1.),
                                            r.rect.right_bottom()
                                                - egui::vec2(
                                                    7. + (1. - fraction) * r.rect.width() * 0.35,
                                                    1.,
                                                ),
                                        ],
                                        egui::Stroke::new(2., accent.gamma_multiply(0.45)),
                                    );
                                }
                                if self.reveal && active {
                                    r.scroll_to_me(None);
                                }
                                if r.clicked() || r.secondary_clicked() || r.middle_clicked() {
                                    self.current = i;
                                    if self.dialog.as_ref().is_some_and(|d| is_page(d.kind)) {
                                        self.dialog = None;
                                    }
                                }
                                if r.double_clicked() {
                                    *action = Some(Rename);
                                }
                                if r.middle_clicked() {
                                    *action = Some(CloseTab);
                                }
                                if r.dragged_by(egui::PointerButton::Primary) {
                                    drag_source = Some(i);
                                }
                                rects.push(r.rect);
                                r.context_menu(|ui| {
                                    if ui
                                        .add(
                                            egui::Button::new("Дублировать").shortcut_text(
                                                crate::shortcuts::hint(ui, Duplicate),
                                            ),
                                        )
                                        .clicked()
                                    {
                                        *action = Some(Duplicate);
                                        ui.close();
                                    }
                                    if ui
                                        .button(if t.pinned {
                                            "Открепить"
                                        } else {
                                            "Закрепить"
                                        })
                                        .clicked()
                                    {
                                        *action = Some(PinTab);
                                        ui.close();
                                    }
                                    if ui.button("Цвет…").clicked() {
                                        *action = Some(TabColor);
                                        ui.close();
                                    }
                                    ui.separator();
                                    if ui
                                        .add(
                                            egui::Button::new("Закрыть другие").shortcut_text(
                                                crate::shortcuts::hint(ui, CloseOthers),
                                            ),
                                        )
                                        .clicked()
                                    {
                                        *action = Some(CloseOthers);
                                        ui.close();
                                    }
                                    if ui.button("Закрыть слева").clicked() {
                                        *action = Some(CloseLeft);
                                        ui.close();
                                    }
                                    if ui.button("Закрыть справа").clicked() {
                                        *action = Some(CloseRight);
                                        ui.close();
                                    }
                                    ui.separator();
                                    if ui
                                        .add(
                                            egui::Button::new("Вернуть закрытую")
                                                .shortcut_text(crate::shortcuts::hint(ui, Reopen)),
                                        )
                                        .clicked()
                                    {
                                        *action = Some(Reopen);
                                        ui.close();
                                    }
                                    ui.separator();
                                    workspace::menu(ui, true, action);
                                });
                            }
                            // Drag-and-drop переупорядочивание вкладок.
                            if let Some(src) = drag_source {
                                if let Some(pos) = ui.input(|i| i.pointer.interact_pos()) {
                                    if let Some(j) =
                                        rects.iter().position(|rect| rect.contains(pos))
                                    {
                                        if j != src {
                                            self.move_tab(src, j);
                                            ui.ctx().request_repaint();
                                        }
                                    }
                                }
                            }
                        });
                });
            });
            // Сброс индикатора активности активной вкладки.
            if let Some(t) = self.tabs.get_mut(self.current) {
                t.activity = false;
            }
            self.reveal = false;
        });
        let rect = ui.max_rect();
        ui.painter().hline(
            rect.x_range(),
            rect.bottom() - 0.5,
            egui::Stroke::new(1., ink.border),
        );
    }
    fn dialog(&mut self, ctx: &egui::Context) -> Option<Action> {
        let mut d = self.dialog.take()?;
        if !matches!(d.kind, Close | CloseTab | Rename | Label | Prompt | Palette) {
            self.tool_dialog(ctx, d);
            return None;
        }
        let mut apply = false;
        let modal = egui::Modal::new(egui::Id::unique(("commands", d.kind as u8)));
        let dialog = modal.show(ctx, |ui| {
            self.extras.motion.reveal(ui);
            let ink = design::Ink::of(ui);
            let en = self.extras.prefs.appearance.english;
            let route = design::route(d.kind);
            let rc = route.color_ui(ui);
            ui.set_width(if d.kind == Palette {
                620_f32.min(ctx.content_rect().width() - 44.)
            } else {
                440_f32.min(ctx.content_rect().width() - 44.)
            });
            if d.kind == Palette {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 10.;
                    let (tile, _) = ui.allocate_exact_size(egui::vec2(30., 30.), Sense::hover());
                    ui.painter()
                        .rect_filled(tile, 8, ink.surface.lerp_to_gamma(rc, 0.18));
                    chrome::glyph(ui, Palette, tile.center(), rc);
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 0.;
                        design::kicker_text(ui, &format!("{} / {}", route.code, route.name), rc);
                        ui.label(
                            RichText::new(page_title(d.kind, en))
                                .font(design::display(18.))
                                .color(ink.text),
                        );
                    });
                });
                ui.add_space(6.);
                let edit = ui.add(
                    egui::TextEdit::singleline(&mut d.text)
                        .font(design::body(16.))
                        .desired_width(f32::INFINITY)
                        .hint_text(if en {
                            "Search commands, hosts, tabs and snippets…"
                        } else {
                            "Поиск команд, хостов, вкладок и сниппетов…"
                        })
                        .background_color(ink.field)
                        .margin(egui::Margin::symmetric(12, 10)),
                );
                if d.first {
                    edit.request_focus();
                }
                if edit.changed() {
                    d.index = 0;
                }
                palette::palette_ui(self, ui, &mut d);
                return;
            }
            design::kicker_text(ui, &format!("{} / {}", route.code, route.name), rc);
            ui.label(
                RichText::new(page_title(d.kind, en))
                    .font(design::display(22.))
                    .color(ink.text),
            );
            ui.add_space(4.);
            if matches!(d.kind, Close | CloseTab) {
                let tab = self.tab();
                let target = if d.kind == CloseTab {
                    if en {
                        format!("{} ({} panes)", tab.name, tab.panes.len())
                    } else {
                        format!("{} (панелей {})", tab.name, tab.panes.len())
                    }
                } else {
                    tab.pane().name.clone()
                };
                ui.label(
                    RichText::new(target)
                        .font(design::display(16.))
                        .color(ink.text),
                );
                ui.label(if en {
                    "This ends the session. Unsaved work may be lost."
                } else {
                    "Сеанс будет завершён. Несохранённые данные могут быть потеряны."
                });
            } else {
                if d.kind == Prompt {
                    ui.label("Для новых сеансов Bash и sh. Пустое поле возвращает стандартное приглашение.");
                    ui.label("Нажмите, чтобы добавить поле. Git и путь обновляются в Bash.");
                    ui.horizontal_wrapped(|ui| {
                        for token in [
                            "{ip}", "{branch}", "{commit}", "{dir}", "{cwd}", "{user}", "{host}",
                        ] {
                            if ui
                                .add(egui::Button::new(RichText::new(token).font(design::mono(12.))))
                                .clicked()
                            {
                                d.text.push_str(token);
                                d.text.push(' ');
                            }
                        }
                    });
                    ui.horizontal_wrapped(|ui| {
                        for s in ["❯ ", "{dir} › ", "{user}@{host} {cwd} ❯ ", ""] {
                            if ui
                                .button(if s.is_empty() { "Сброс" } else { s })
                                .clicked()
                            {
                                d.text = s.into();
                            }
                        }
                    });
                }
                let edit = ui.add(
                    egui::TextEdit::singleline(&mut d.text)
                        .desired_width(f32::INFINITY)
                        .hint_text(if en {
                            match d.kind {
                                Palette => "Search commands, hosts and tabs",
                                Prompt => "Shell prompt",
                                _ => "Name",
                            }
                        } else {
                            "Введите текст…"
                        })
                        .background_color(ink.field)
                        .margin(egui::Margin::symmetric(11, 9)),
                );
                if d.first {
                    edit.request_focus();
                }
                if edit.changed() {
                    d.index = 0;
                }
                apply = edit.lost_focus() && fresh_enter(ui);
            }
            if !d.error.is_empty() {
                ui.colored_label(ink.danger, &d.error);
            }
            ui.add_space(4.);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let closing = matches!(d.kind, Close | CloseTab);
                apply |= primary(
                    ui,
                    match (closing, en) {
                        (true, true) => "Close",
                        (false, true) => "Save",
                        (true, false) => "Закрыть",
                        _ => "Сохранить",
                    },
                    closing && d.first,
                );
                if ui
                    .button(if en { "Cancel" } else { "Отмена" })
                    .on_hover_text("Esc")
                    .clicked()
                {
                    ui.close();
                }
            });
        });
        d.first = false;
        if let Some(action) = d.palette_selected.take() {
            return Some(action);
        }
        if dialog.should_close() {
            return None;
        }
        if apply {
            match d.kind {
                Close | CloseTab => self.close(d.kind == CloseTab, ctx),
                Prompt => match crate::prompt::save(&d.text) {
                    Ok(()) => self.prompt = d.text,
                    Err(e) => {
                        d.error = e.to_string();
                        self.dialog = Some(d);
                    }
                },
                _ => {
                    let name = d.text.trim();
                    if name.is_empty()
                        || name.chars().count() > 40
                        || name.chars().any(char::is_control)
                    {
                        d.error = "Имя должно содержать от 1 до 40 символов".into();
                        self.dialog = Some(d);
                    } else if d.kind == Rename {
                        self.tab().name = name.into();
                    } else {
                        self.tab().pane().name = name.into();
                    }
                }
            }
        } else {
            self.dialog = Some(d);
        }
        None
    }
    fn show(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        design::set_glass(&ctx, Some(&self.extras.prefs.appearance));
        let glass_now = design::glass_active(&ctx);
        if glass_now {
            design::paint_glass_backdrop(ui, ui.max_rect(), ui.visuals().dark_mode);
        }
        let frame_started = std::time::Instant::now();
        if self.extras.manager.quitting {
            self.finish_pending_update();
            return;
        }
        let live_source = self.tabs.get(self.current).map(|t| t.panes[t.active].id);
        let live_on = self.extras.live;
        let mut exited = Vec::new();
        for (ti, t) in self.tabs.iter_mut().enumerate() {
            for p in &mut t.panes {
                p.broadcast_source = live_on && Some(p.id) == live_source;
                let appearance = &self.extras.prefs.appearance;
                let base = appearance.font.clamp(8, 32) as f32;
                if p.base_font != base {
                    p.font_size = base;
                    p.base_font = base
                }
                p.line_height = appearance.line_height.clamp(100, 180) as f32 / 100.;
                p.confirm_all = appearance.confirm;
                p.scheme = self.extras.prefs.theme;
                p.handle_terminal_events();
                if let Some(s) = p.backend.poll_child() {
                    p.process_status = Some(s);
                    exited.push(p.id);
                }
                // Фоновая активность: вывод в неактивной вкладке.
                let rev = p
                    .backend
                    .revision
                    .load(std::sync::atomic::Ordering::Acquire);
                let changed = t.last_rev.get(&p.id).is_some_and(|&old| old != rev);
                t.last_rev.insert(p.id, rev);
                if changed && ti != self.current {
                    t.activity = true;
                }
            }
        }
        for s in self.extras.spaces.others.iter_mut() {
            for t in &mut s.tabs {
                for p in &mut t.panes {
                    let appearance = &self.extras.prefs.appearance;
                    let base = appearance.font.clamp(8, 32) as f32;
                    if p.base_font != base {
                        p.font_size = base;
                        p.base_font = base
                    }
                    p.line_height = appearance.line_height.clamp(100, 180) as f32 / 100.;
                    p.confirm_all = appearance.confirm;
                    p.scheme = self.extras.prefs.theme;
                    p.handle_terminal_events();
                    if let Some(st) = p.backend.poll_child() {
                        p.process_status = Some(st);
                        exited.push(p.id);
                    }
                }
            }
        }
        if !exited.is_empty() {
            self.close_exited_panes(&exited, &ctx);
        }
        if let Some(alerts) = &self.extras.alerts {
            for msg in alerts.try_iter() {
                if self.extras.notice.is_empty() {
                    self.extras.notice = msg
                } else if self.extras.notice.len() < 2048 {
                    self.extras.notice.insert_str(0, &format!("{msg}   •   "));
                }
            }
        }
        if let Some(notices) = &self.extras.update_notices {
            for msg in notices.try_iter() {
                if self.extras.notice.is_empty() {
                    self.extras.notice = msg;
                }
            }
        }
        let mut stop = false;
        for pane in self.tabs.iter().flat_map(|t| &t.panes) {
            if self.extras.windows.contains(&pane.id) && pane.monitor(&ctx) {
                stop = true;
            }
            if pane.recipient && pane.process_status.is_some() {
                stop = true;
            }
        }
        if stop {
            self.stop_live();
        }
        if let Err(e) = self.extras.tunnels.refresh(&ctx) {
            self.extras.notice = format!("Port forwarding · {e:#}");
        }
        let a = &self.extras.prefs.appearance;
        let scale = a.ui_scale.clamp(75, 200) as f32
            / 100.
            / if a.follow_dpi {
                1.
            } else {
                ctx.native_pixels_per_point().unwrap_or(1.)
            };
        if (ctx.zoom_factor() - scale).abs() > 0.001 {
            ctx.set_zoom_factor(scale);
        }
        if ctx.input(|i| i.viewport().close_requested()) {
            match a.close_behavior {
                1 => return,
                2 if crate::ipc::request(xterm_core::Request::Stop).is_ok() => {
                    self.extras.manager.quitting = true;
                    return;
                }
                _ => {}
            }
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.extras.exit = true;
        }
        // Ignore auto-repeat until a fresh press or release after a modal.
        if self.extras.suppress_return {
            ctx.input_mut(|i| {
                i.events.retain(|e| {
                    if let egui::Event::Key {
                        key: Key::Enter,
                        pressed,
                        repeat,
                        ..
                    } = e
                    {
                        if !pressed || !repeat {
                            self.extras.suppress_return = false;
                        } else if self.extras.suppress_return {
                            return false;
                        }
                    }
                    true
                })
            });
        }
        let page = self.dialog.as_ref().is_some_and(|d| is_page(d.kind));
        let modal = self.dialog.is_some()
            || self.tab().pane().pending.is_some()
            || self.extras.snippets.has_modal()
            || self.extras.exit;
        let side_focus = self.extras.snippets_open && ctx.memory(|m| m.focused().is_some());
        let shell = !modal
            && !side_focus
            && !self.tab().pane().backend.search.open
            && !egui::Popup::is_any_open(&ctx);
        if shell {
            // Terminal navigation must not move egui focus to sidebar buttons.
            ctx.memory_mut(|m| {
                m.move_focus(egui::FocusDirection::None);
                if let Some(id) = m.focused() {
                    m.surrender_focus(id);
                }
            });
        }
        let enabled = !modal && !egui::Popup::is_any_open(&ctx);
        let keyboard_before = self.extras.keyboard.clone();
        let mut action = None;
        ctx.input(|i| {
            for event in &i.events {
                self.extras.keyboard.observe(event);

                if !enabled || side_focus || action.is_some() {
                    continue;
                }
                let egui::Event::Key {
                    key,
                    physical_key,
                    pressed: true,
                    repeat: false,
                    modifiers,
                    ..
                } = event
                else {
                    continue;
                };
                // Observe every event first so modifier down/up, ModifiersChanged
                // and focus resets stay in chronological order. Modifier-only
                // key events never dispatch an action and legacy modifier-only
                // bindings are sanitized on load.
                let mut candidate = None;
                if !crate::shortcuts::is_modifier_key(*key) {
                    candidate = self.extras.prefs.bindings.lookup(*key, *modifiers);
                }
                if candidate.is_none() {
                    if let Some(physical) = physical_key {
                        if !crate::shortcuts::is_modifier_key(*physical) {
                            candidate = self.extras.prefs.bindings.lookup(*physical, *modifiers);
                        }
                    }
                }
                if let Some(a) = candidate {
                    let key_ok = !crate::shortcuts::is_modifier_key(*key);
                    if self.extras.keyboard.allows_shortcut(*key, *modifiers, !key_ok) {
                        crate::logging::system(
                            "INFO",
                            "shortcuts",
                            "shortcut.dispatch",
                            &format!(
                                "action={a:?} ctrl={} alt={} shift={} repeat=false synced={}",
                                modifiers.ctrl,
                                modifiers.alt,
                                modifiers.shift,
                                self.extras.keyboard.is_synced()
                            ),
                        );
                        action = Some(a);
                    } else {
                        crate::logging::system(
                            "WARN",
                            "shortcuts",
                            "shortcut.blocked",
                            &format!(
                                "action={a:?} event_ctrl={} event_alt={} event_shift={} tracked={:?} synced={}",
                                modifiers.ctrl,
                                modifiers.alt,
                                modifiers.shift,
                                self.extras.keyboard.tracked(),
                                self.extras.keyboard.is_synced()
                            ),
                        );
                    }
                }
            }
        });
        let searching = self.tab().pane().backend.search.open;
        if searching && matches!(action, Some(Paste | Copy)) {
            action = None;
        }
        self.extras.motion.begin(
            ui,
            &self.extras.prefs.appearance,
            self.dialog
                .as_ref()
                .map(|d| d.kind)
                .or_else(|| self.extras.snippets_open.then_some(Custom)),
        );
        self.chrome(ui, &mut action);

        let tab_ink = design::Ink::of(ui);
        let tab_frame = if glass_now {
            egui::Frame::NONE
                .fill(tab_ink.rail)
                .inner_margin(egui::Margin::symmetric(9, 0))
        } else {
            egui::Frame::NONE
                .fill(tab_ink.surface)
                .inner_margin(egui::Margin::symmetric(9, 0))
        };
        egui::Panel::top("tabs")
            .exact_size(46.)
            .frame(tab_frame)
            .show(ui, |ui| self.bar(ui, &mut action));
        let backend = &mut self.tab().pane().backend;
        let finding = backend.search.open;
        if finding {
            let mut state = std::mem::take(&mut backend.search);
            egui::Panel::top("search")
                .exact_size(38.)
                .show(ui, |ui| state.bar(ui, backend, enabled));
            backend.search = state;
        }
        if self.extras.snippets_open && !page {
            let max_w = (ctx.content_rect().width() * 0.55).clamp(300., 580.);
            let panel = egui::Panel::right("snippets_panel")
                .resizable(true)
                .default_size(352.)
                .size_range(280.0..=max_w);
            let rail = design::Ink::of(ui).rail;
            let border = design::Ink::of(ui).border;
            panel
                .frame(
                    egui::Frame::NONE
                        .inner_margin(12)
                        .fill(rail)
                        .stroke(egui::Stroke::new(1., border)),
                )
                .show(ui, |ui| {
                    self.extras.motion.reveal(ui);
                    if let Err(e) = self.snippets_ui(ui) {
                        self.extras.notice = format!("Snippets: {e:#}");
                    }
                });
        }
        let glass_page = page && glass_now;
        egui::CentralPanel::default()
            .frame(
                egui::Frame::NONE
                    .inner_margin(4)
                    .fill(if glass_page || glass_now {
                        Color32::TRANSPARENT
                    } else if page {
                        ui.visuals().panel_fill
                    } else {
                        self.extras.prefs.theme.palette().0
                    }),
            )
            .show(ui, |ui| {
                if page && self.dialog.is_some() {
                    let mut d = self.dialog.take().unwrap();
                    let mut done = false;
                    let compact_page = d.kind == Sftp;
                    egui::Frame::NONE
                        .inner_margin(if compact_page { 6 } else { design::INSET })
                        .show(ui, |ui| {
                            reference::style(ui);
                            self.extras.motion.reveal(ui);
                            let en = self.extras.prefs.appearance.english;
                            let ink = design::Ink::of(ui);
                            if !d.error.is_empty() {
                                ui.colored_label(ink.danger, &d.error);
                            }
                            if compact_page {
                                // SFTP is file-first: no oversized page header
                                // or outer scroll region; the workspace fills
                                // the available height and manages its own panes.
                                match self.tool_contents(ui, &mut d) {
                                    Ok(close) => done |= close,
                                    Err(e) => d.error = format!("{e:#}"),
                                }
                            } else {
                                reference::page_header(ui, d.kind, page_title(d.kind, en), |ui| {
                                    if ui
                                        .add(
                                            egui::Button::new(
                                                RichText::new(if en {
                                                    "← Terminal"
                                                } else {
                                                    "← Терминал"
                                                })
                                                .size(13.),
                                            )
                                            .fill(ink.control)
                                            .stroke(egui::Stroke::new(1., ink.border))
                                            .corner_radius(design::RADIUS_CONTROL)
                                            .min_size(egui::vec2(0., 32.))
                                            .shortcut_text("Esc"),
                                        )
                                        .clicked()
                                    {
                                        done = true;
                                    }
                                });
                                ui.add_space(10.);
                                reference::route_rule(ui, d.kind);
                                ui.add_space(10.);
                                egui::ScrollArea::both()
                                    .id_salt(("workspace", d.kind as u8))
                                    .auto_shrink([false, false])
                                    .show(ui, |ui| {
                                        ui.set_min_width(ui.available_width());
                                        match self.tool_contents(ui, &mut d) {
                                            Ok(close) => done |= close,
                                            Err(e) => d.error = format!("{e:#}"),
                                        }
                                    });
                            }
                        });
                    if d.kind == Settings && self.extras.capture.is_some() {
                        ctx.request_repaint();
                    }
                    done |= !egui::Popup::is_any_open(&ctx)
                        && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Escape));
                    if done || action.is_some() {
                        match d.kind {
                            Tasks | Daemon => self.extras.manager.clear(),
                            Containers => self.extras.containers.clear(),
                            _ => {}
                        }
                    } else {
                        self.dialog = Some(d);
                    }
                } else {
                    self.tab().draw(ui, enabled, &mut action)
                }
            });
        if self.extras.exit {
            let mut detach = false;
            let mut stop = false;
            let r=egui::Modal::new(egui::Id::unique("exit")).show(&ctx,|ui|{
                let ink = design::Ink::of(ui);
                ui.set_width(450_f32.min(ctx.content_rect().width() - 44.));
                design::kicker_text(ui, "S-00 / SESSION", ink.accent);
                ui.label(RichText::new("Exit 0xTerm?").font(design::display(22.)).color(ink.text));
                ui.label("Stopping the daemon ends all sessions, tasks and tunnels. Unsaved work may be lost.");
                ui.add_space(4.);
                ui.horizontal_wrapped(|ui|{
                    if primary(ui,"Cancel  Esc",false){ui.close();}
                    detach=ui.button("Keep running in background").clicked();
                    stop=ui.add(design::danger_button(ui, "Stop all and exit")).clicked();
                });
            });
            if r.should_close() {
                self.extras.exit = false;
            } else if detach || stop {
                if let Err(e) = if stop {
                    crate::ipc::request(xterm_core::Request::Stop).map(|_| ())
                } else {
                    Ok(())
                } {
                    self.extras.notice = e.to_string();
                    self.extras.exit = false;
                } else {
                    self.extras.manager.quitting = true;
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
            }
            action = None;
        } else if page {
            // Page consumes input even on its closing frame.
        } else if self.dialog.is_some() {
            action = self.dialog(&ctx);
        } else if self.tab().pane().pending.is_some() {
            if let Some(text) = self.tab().pane().confirm_paste(&ctx) {
                self.mirror(|p| p.send_paste(&text));
            }
            action = None;
        } else if shell
            && !self.extras.snippets.has_modal()
            && ctx.memory(|m| m.focused().is_none())
            && !searching
            && !finding
            && enabled
            && action.is_none()
            && !egui::Popup::is_any_open(&ctx)
        {
            let before = self.tab().pane().font_size;
            self.tab()
                .pane()
                .handle_input(&ctx, false, &keyboard_before);
            let after = self.tab().pane().font_size;
            if before != after {
                let current = self.current;
                for (i, t) in self.tabs.iter_mut().enumerate() {
                    if i == current || !self.extras.prefs.appearance.tab_zoom {
                        for p in &mut t.panes {
                            p.font_size = after;
                        }
                    }
                }
            }
            let mirror_kb = keyboard_before.clone();
            self.mirror(|p| p.handle_input(&ctx, true, &mirror_kb));
        }
        if let Some((profile, mode)) = self.extras.profiles.launch.take() {
            self.dialog = None;
            if let Err(e) = self.launch_shell(&ctx, profile, mode) {
                self.extras.notice = e.to_string();
            }
        }
        if let Some(a) = action {
            if let Err(e) = self.execute(a, &ctx) {
                self.extras.notice = format!("{e:#}");
            } else if is_page(a) || matches!(a, Next | Prev | CloseTab | Close) {
                // Dispatch happens after layout so the incoming event cannot reach
                // the new focus owner. Skip presenting the obsolete scene. egui
                // takes events only on the first pass and bounds the pass count.
                ctx.request_discard("navigation changed the visible workspace");
            }
            ctx.request_repaint();
        }
        // Клавиатурная доступность: когда модальный диалог (или подтверждение
        // вставки) закрылся, клавиатура возвращается терминалу — ни один
        // виджет не удерживает фокус.
        let dialog_open_now = self.extras.exit
            || self.extras.snippets.has_modal()
            || self.dialog.is_some()
            || self.tab().pane().pending.is_some();
        if self.extras.dialog_was_open && !dialog_open_now {
            self.extras.suppress_return = true;
            if let Some(focused) = ctx.memory(|m| m.focused()) {
                ctx.memory_mut(|m| m.surrender_focus(focused));
            }
        }
        self.extras.dialog_was_open = dialog_open_now;
        if self.extras.manager.quitting {
            self.finish_pending_update();
            return;
        }
        let frame_us = frame_started.elapsed().as_micros() as f32;
        self.extras.frame_ema_us = if self.extras.frame_ema_us <= 0.0 {
            frame_us
        } else {
            self.extras.frame_ema_us * 0.9 + frame_us * 0.1
        };
        if let Err(e) = self.publish() {
            self.extras.notice = format!("Нет связи с демоном: {e}");
        }
        let tab = self.tab();
        let pane = &tab.panes[tab.active];
        let title = if pane.title.is_empty() {
            format!("{} — 0xTerm", tab.name)
        } else {
            format!("{} — {} — 0xTerm", tab.name, pane.title)
        };
        let title = format!("{} · {title}", self.extras.spaces.name);
        if !modal || page {
            self.extras.motion.toast(ui, &mut self.extras.notice);
        }
        if self.title != title {
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(title.clone()));
            self.title = title;
        }
    }
}
impl eframe::App for TerminalApp {
    fn ui(&mut self, ui: &mut Ui, frame: &mut eframe::Frame) {
        #[cfg(windows)]
        {
            let dark = ui.visuals().dark_mode;
            let glass = design::glass_active(ui.ctx());
            if self.extras.native_dark != Some(dark) || self.extras.native_glass != glass {
                crate::windows::sync_theme(frame, dark, glass);
                self.extras.native_dark = Some(dark);
                self.extras.native_glass = glass;
            }
        }
        if let Some(window) = frame.winit_window() {
            window.set_ime_allowed(true);
        }
        self.show(ui);
    }
    fn clear_color(&self, _: &egui::Visuals) -> [f32; 4] {
        self.extras
            .prefs
            .theme
            .palette()
            .0
            .to_normalized_gamma_f32()
    }
}

#[allow(clippy::needless_return)]
pub(super) fn process_rss_kib() -> Option<u64> {
    #[cfg(target_os = "linux")]
    {
        let status = std::fs::read_to_string("/proc/self/status").ok()?;
        let line = status.lines().find(|l| l.starts_with("VmRSS:"))?;
        return line.split_whitespace().nth(1)?.parse().ok();
    }
    #[cfg(windows)]
    {
        use windows_sys::Win32::System::ProcessStatus::{
            GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS,
        };
        use windows_sys::Win32::System::Threading::GetCurrentProcess;
        unsafe {
            let mut counters: PROCESS_MEMORY_COUNTERS = std::mem::zeroed();
            counters.cb = std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32;
            if GetProcessMemoryInfo(GetCurrentProcess(), &mut counters, counters.cb) != 0 {
                return Some((counters.WorkingSetSize / 1024) as u64);
            }
        }
        None
    }
    #[cfg(not(any(target_os = "linux", windows)))]
    {
        None
    }
}

#[allow(clippy::needless_return)]
pub(super) fn process_cpu_ticks() -> Option<u64> {
    #[cfg(target_os = "linux")]
    {
        let stat = std::fs::read_to_string("/proc/self/stat").ok()?;
        let close = stat.rfind(')')?;
        let rest: Vec<&str> = stat[close + 2..].split_whitespace().collect();
        let utime: u64 = rest.get(11)?.parse().ok()?;
        let stime: u64 = rest.get(12)?.parse().ok()?;
        return Some(utime + stime);
    }
    #[cfg(not(target_os = "linux"))]
    {
        None
    }
}

#[allow(clippy::needless_return)]
pub(super) fn pid_rss_kib(pid: u32) -> Option<u64> {
    #[cfg(target_os = "linux")]
    {
        let status = std::fs::read_to_string(format!("/proc/{pid}/status")).ok()?;
        let line = status.lines().find(|l| l.starts_with("VmRSS:"))?;
        return line.split_whitespace().nth(1)?.parse().ok();
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = pid;
        None
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use egui::{Event, Modifiers, RawInput};
    fn frame(ctx: &egui::Context, app: &mut TerminalApp, events: Vec<Event>) {
        let mut output = ctx.run_ui(
            RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(900., 620.),
                )),
                events,
                ..Default::default()
            },
            |ui| app.show(ui),
        );
        output.textures_delta.clear();
    }
    fn key(k: Key) -> Event {
        Event::Key {
            key: k,
            physical_key: Some(k),
            pressed: true,
            repeat: false,
            modifiers: if k == Key::Enter || k == Key::Escape {
                Modifiers::NONE
            } else {
                Modifiers::CTRL | Modifiers::SHIFT
            },
        }
    }
    #[test]
    #[ignore = "manual CPU frame timing in an isolated profile"]
    fn workspace_timing() {
        let ctx = egui::Context::default();
        let p = Pane::new(&ctx, 1, vec!["/bin/cat".into()], "").unwrap();
        let mut app = TerminalApp {
            extras: Default::default(),
            tabs: vec![Tab::new(p)],
            current: 0,
            serial: 1,
            dialog: None,
            prompt: String::new(),
            reveal: false,
            title: String::new(),
        };
        configure_style(
            &ctx,
            app.extras.prefs.appearance.theme_mode,
            app.extras.prefs.appearance.density,
            app.extras.prefs.appearance.app_theme,
            app.extras.prefs.appearance.custom_accent,
        );
        for (page, count) in [
            (None, 0),
            (Some(Ssh), 1000),
            (Some(Settings), 0),
            (Some(Profiles), 0),
        ] {
            if let Some(a) = page {
                app.execute(a, &ctx).unwrap();
            }
            if count > 0 {
                app.extras.ssh.list = (1..=count)
                    .map(|id| crate::ssh::Connection {
                        id,
                        name: format!("Server {id}"),
                        host: "localhost".into(),
                        user: "guest".into(),
                        ..Default::default()
                    })
                    .collect();
            }
            let mut times = vec![];
            for n in 0..105 {
                let t = std::time::Instant::now();
                frame(&ctx, &mut app, vec![]);
                if n >= 5 {
                    times.push(t.elapsed().as_micros());
                }
            }
            times.sort_unstable();
            println!(
                "CPU {page:?} {count} median/p95/p99 us {} {} {}",
                times[49], times[94], times[98]
            );
        }
    }
    #[test]
    fn normal_typing_and_stale_modifiers_never_dispatch_actions() {
        let ctx = egui::Context::default();
        let p = Pane::new(&ctx, 1, vec!["/bin/cat".into()], "").unwrap();
        let mut app = TerminalApp {
            extras: Default::default(),
            tabs: vec![Tab::new(p)],
            current: 0,
            serial: 1,
            dialog: None,
            prompt: String::new(),
            reveal: false,
            title: String::new(),
        };
        // Sync modifier state with an empty OS snapshot, then simulate extended
        // ordinary typing (including Shift for uppercase and a Space/Enter).
        frame(
            &ctx,
            &mut app,
            vec![Event::ModifiersChanged(Modifiers::NONE)],
        );
        for ch in "The quick brown fox 0123456789 \n".chars() {
            let key = match ch {
                ' ' => Key::Space,
                '\n' => Key::Enter,
                c if c.is_ascii_alphanumeric() => {
                    egui::Key::from_name(&c.to_ascii_uppercase().to_string()).unwrap()
                }
                _ => continue,
            };
            let m = if ch.is_ascii_uppercase() {
                Modifiers::SHIFT
            } else {
                Modifiers::NONE
            };
            frame(
                &ctx,
                &mut app,
                vec![
                    Event::ModifiersChanged(m),
                    Event::Key {
                        key,
                        physical_key: Some(key),
                        pressed: true,
                        repeat: false,
                        modifiers: m,
                    },
                    Event::Key {
                        key,
                        physical_key: Some(key),
                        pressed: false,
                        repeat: false,
                        modifiers: m,
                    },
                    Event::Text(ch.to_string()),
                    Event::ModifiersChanged(Modifiers::NONE),
                ],
            );
        }
        assert!(app.dialog.is_none());
        assert_eq!(app.tabs.len(), 1);
        assert!(!app.extras.blocks);
        assert!(app.extras.windows.is_empty());

        // Stale event snapshot claiming Ctrl+Shift while tracker is at NONE
        // would map to New/Palette etc, but must be blocked.
        frame(
            &ctx,
            &mut app,
            vec![
                Event::ModifiersChanged(Modifiers::NONE),
                Event::Key {
                    key: Key::T,
                    physical_key: Some(Key::T),
                    pressed: true,
                    repeat: false,
                    modifiers: Modifiers::CTRL | Modifiers::SHIFT,
                },
            ],
        );
        assert_eq!(app.tabs.len(), 1, "stale Ctrl+Shift+T must not open a tab");
        assert!(app.dialog.is_none());
        assert!(!app.extras.blocks);

        // Modifier-only taps must never activate legacy modifier-only bindings.
        for key in [Key::AltLeft, Key::ControlLeft, Key::ShiftLeft] {
            frame(
                &ctx,
                &mut app,
                vec![
                    Event::ModifiersChanged(Modifiers::ALT | Modifiers::CTRL | Modifiers::SHIFT),
                    Event::Key {
                        key,
                        physical_key: Some(key),
                        pressed: true,
                        repeat: false,
                        modifiers: Modifiers::ALT | Modifiers::CTRL | Modifiers::SHIFT,
                    },
                    Event::ModifiersChanged(Modifiers::NONE),
                    Event::Key {
                        key,
                        physical_key: Some(key),
                        pressed: false,
                        repeat: false,
                        modifiers: Modifiers::NONE,
                    },
                ],
            );
        }
        assert_eq!(app.tabs.len(), 1);
        assert!(app.dialog.is_none());

        // Real Alt+Left / Alt+Right switch tabs with wrapping.
        app.execute(New, &ctx).unwrap();
        assert_eq!(app.current, 1);
        let alt_right = || {
            vec![
                Event::ModifiersChanged(Modifiers::ALT),
                Event::Key {
                    key: Key::AltLeft,
                    physical_key: Some(Key::AltLeft),
                    pressed: true,
                    repeat: false,
                    modifiers: Modifiers::ALT,
                },
                Event::Key {
                    key: Key::ArrowRight,
                    physical_key: Some(Key::ArrowRight),
                    pressed: true,
                    repeat: false,
                    modifiers: Modifiers::ALT,
                },
                Event::Key {
                    key: Key::ArrowRight,
                    physical_key: Some(Key::ArrowRight),
                    pressed: false,
                    repeat: false,
                    modifiers: Modifiers::ALT,
                },
                Event::Key {
                    key: Key::AltLeft,
                    physical_key: Some(Key::AltLeft),
                    pressed: false,
                    repeat: false,
                    modifiers: Modifiers::NONE,
                },
                Event::ModifiersChanged(Modifiers::NONE),
            ]
        };
        frame(&ctx, &mut app, alt_right());
        frame(&ctx, &mut app, vec![]);
        assert_eq!(app.current, 0, "Alt+Right should wrap to first tab");
        frame(&ctx, &mut app, alt_right());
        frame(&ctx, &mut app, vec![]);
        assert_eq!(app.current, 1);
        let alt_left = vec![
            Event::ModifiersChanged(Modifiers::ALT),
            Event::Key {
                key: Key::AltLeft,
                physical_key: Some(Key::AltLeft),
                pressed: true,
                repeat: false,
                modifiers: Modifiers::ALT,
            },
            Event::Key {
                key: Key::ArrowLeft,
                physical_key: Some(Key::ArrowLeft),
                pressed: true,
                repeat: false,
                modifiers: Modifiers::ALT,
            },
            Event::Key {
                key: Key::ArrowLeft,
                physical_key: Some(Key::ArrowLeft),
                pressed: false,
                repeat: false,
                modifiers: Modifiers::ALT,
            },
            Event::Key {
                key: Key::AltLeft,
                physical_key: Some(Key::AltLeft),
                pressed: false,
                repeat: false,
                modifiers: Modifiers::NONE,
            },
            Event::ModifiersChanged(Modifiers::NONE),
        ];
        frame(&ctx, &mut app, alt_left);
        assert_eq!(app.current, 0);
    }
    #[test]
    fn new_management_dialogs_open_and_close_cleanly() {
        let ctx = egui::Context::default();
        let pane = Pane::new(&ctx, 1, vec!["/bin/cat".into()], "").unwrap();
        let mut app = TerminalApp {
            extras: Default::default(),
            tabs: vec![Tab::new(pane)],
            current: 0,
            serial: 1,
            dialog: None,
            prompt: String::new(),
            reveal: false,
            title: String::new(),
        };
        // Новые разделы открываются без ошибок и закрываются по Esc.
        for action in [Containers, Backup, Update, Sftp] {
            app.execute(action, &ctx).unwrap();
            frame(&ctx, &mut app, vec![]);
            let dialog = app.dialog.as_ref().unwrap_or_else(|| {
                // SFTP — панель без диалога-модалки: диалог не обязателен.
                panic!("{action:?}: dialog expected");
            });
            assert!(dialog.error.is_empty(), "{action:?}: {}", dialog.error);
            frame(&ctx, &mut app, vec![key(Key::Escape)]);
            assert!(app.dialog.is_none(), "{action:?} closed by Esc");
        }
    }
    #[test]
    fn palette_searches_and_switches_tabs() {
        let ctx = egui::Context::default();
        let pane = Pane::new(&ctx, 1, vec!["/bin/cat".into()], "").unwrap();
        let mut app = TerminalApp {
            extras: Default::default(),
            tabs: vec![Tab::new(pane)],
            current: 0,
            serial: 1,
            dialog: None,
            prompt: String::new(),
            reveal: false,
            title: String::new(),
        };
        app.execute(New, &ctx).unwrap();
        app.tabs[1].name = "Логи сборки".into();
        app.current = 0;

        // Открыть палитру и найти вкладку по подстроке.
        app.execute(Palette, &ctx).unwrap();
        frame(&ctx, &mut app, vec![]);
        app.dialog.as_mut().unwrap().text = "логи".into();
        frame(&ctx, &mut app, vec![]);
        // Enter выполняет верхний результат — прямое переключение вкладки.
        frame(
            &ctx,
            &mut app,
            vec![Event::Key {
                key: Key::Enter,
                physical_key: Some(Key::Enter),
                pressed: true,
                repeat: false,
                modifiers: Modifiers::NONE,
            }],
        );
        frame(&ctx, &mut app, vec![]);
        assert!(app.dialog.is_none(), "палитра закрылась");
        assert_eq!(app.current, 1, "палитра переключила вкладку");
        assert!(
            app.extras
                .palette_recent
                .iter()
                .any(|id| id.starts_with("tab:")),
            "недавние заполнены"
        );
        let pid = app.tab().pane().backend.pid();
        app.create_space(&ctx, "Second").unwrap();
        let other = app.tab().pane().backend.pid();
        for expected in [pid, other] {
            let entry = palette::collect(&app)
                .into_iter()
                .find(|e| e.kind == palette::Kind::Space(0))
                .unwrap();
            palette::run(&mut app, &ctx, &entry).unwrap();
            assert_eq!(app.extras.spaces.others.len(), 1);
            assert_eq!(app.tab().pane().backend.pid(), expected);
        }
    }
    #[test]
    fn tab_pin_color_reorder_close_ranges_and_reopen() {
        let ctx = egui::Context::default();
        let pane = Pane::new(&ctx, 1, vec!["/bin/cat".into()], "").unwrap();
        let mut app = TerminalApp {
            extras: Default::default(),
            tabs: vec![Tab::new(pane)],
            current: 0,
            serial: 1,
            dialog: None,
            prompt: String::new(),
            reveal: false,
            title: String::new(),
        };
        for _ in 0..3 {
            app.execute(New, &ctx).unwrap();
        }
        assert_eq!(app.tabs.len(), 4);
        app.tabs[2].name = "middle".into();
        app.tabs[2].color = Some(0x61FFB0);
        app.tabs[2].pinned = true;

        // Закрыть другие: закреплённая и текущая остаются.
        app.execute(CloseOthers, &ctx).unwrap();
        assert_eq!(app.tabs.len(), 2);
        assert_eq!(app.tabs[0].name, "middle");
        assert!(app.extras.closed.len() == 2, "closed history");

        // Вернуть закрытую — замена оболочки.
        let before = app.tabs.len();
        app.execute(Reopen, &ctx).unwrap();
        assert_eq!(app.tabs.len(), before + 1);

        // Закрыть справа от текущей (0): закрываются все непринятые справа,
        // закреплённая (индекс 0) остаётся.
        app.current = 0;
        app.execute(CloseRight, &ctx).unwrap();
        assert_eq!(app.tabs.len(), 1, "only pinned remains");
        assert!(app.tabs[0].pinned);

        // Закрыть слева от единственной — ничего не меняется.
        app.execute(CloseLeft, &ctx).unwrap();
        assert_eq!(app.tabs.len(), 1);

        // Дублирование создаёт вкладку с тем же именем.
        let name = app.tab().name.clone();
        app.execute(Duplicate, &ctx).unwrap();
        assert_eq!(app.tabs.len() - 1, app.current);
        assert_eq!(app.tab().name, name);

        // Сериализация pin/цвета в снимке сессии.
        app.tabs[0].pinned = true;
        app.tabs[0].color = Some(0xFFD861);
        let snapshot = app.snapshot().unwrap();
        assert!(snapshot.tabs[0].pinned);
        assert_eq!(snapshot.tabs[0].color, Some(0xFFD861));
        let json = serde_json::to_string(&snapshot).unwrap();
        assert!(json.contains("\"pinned\""));
        // Обратная совместимость: JSON без новых полей читается.
        let bare: crate::session::SavedTab = serde_json::from_str(
            r#"{"name":"x","active":0,"tree":{"Leaf":1},"panes":[{"id":1,"name":"p","cwd":"/","font":15.0,"profile":"Default"}]}"#,
        )
        .expect("legacy SavedTab");
        assert!(!bare.pinned && bare.color.is_none());
    }
    #[test]
    fn snippets_panel_toggles_without_replacing_terminal() {
        let ctx = egui::Context::default();
        let p = Pane::new(&ctx, 1, vec!["/bin/cat".into()], "").unwrap();
        let mut app = TerminalApp {
            extras: Default::default(),
            tabs: vec![Tab::new(p)],
            current: 0,
            serial: 1,
            dialog: None,
            prompt: String::new(),
            reveal: false,
            title: String::new(),
        };
        app.execute(Custom, &ctx).unwrap();
        frame(&ctx, &mut app, vec![]);
        assert!(app.extras.snippets_open);
        assert!(
            app.dialog.is_none(),
            "snippets must be an integrated panel, not a modal dialog"
        );
        assert_eq!(app.tabs.len(), 1);
        frame(&ctx, &mut app, vec![]);
        assert!(app.extras.snippets_open);
        app.execute(Custom, &ctx).unwrap();
        frame(&ctx, &mut app, vec![]);
        assert!(!app.extras.snippets_open);
    }
    #[test]
    fn management_shortcuts_are_modal() {
        let ctx = egui::Context::default();
        let pane = Pane::new(&ctx, 1, vec!["/bin/cat".into()], "").unwrap();
        let mut app = TerminalApp {
            extras: Default::default(),
            tabs: vec![Tab::new(pane)],
            current: 0,
            serial: 1,
            dialog: None,
            prompt: String::new(),
            reveal: false,
            title: String::new(),
        };
        frame(&ctx, &mut app, vec![]);
        frame(&ctx, &mut app, vec![key(Key::F)]);
        frame(&ctx, &mut app, vec![]);
        frame(&ctx, &mut app, vec![Event::Text("find me".into())]);
        assert!(app.tab().pane().backend.search.open);
        frame(&ctx, &mut app, vec![key(Key::Escape)]);
        assert!(!app.tab().pane().backend.search.open);
        frame(&ctx, &mut app, vec![key(Key::M)]);
        frame(&ctx, &mut app, vec![]);
        assert!(app.extras.blocks);
        frame(&ctx, &mut app, vec![key(Key::A)]);
        assert!(!app.extras.prefs.appearance.sidebar);
        app.execute(Settings, &ctx).unwrap();
        frame(&ctx, &mut app, vec![]);
        frame(&ctx, &mut app, vec![key(Key::Escape)]);
        assert!(app.dialog.is_none());
        for (k, a) in [(Key::F2, Spaces), (Key::F3, Tasks), (Key::F4, Daemon)] {
            frame(&ctx, &mut app, vec![key(k)]);
            frame(&ctx, &mut app, vec![]);
            let d = app.dialog.as_ref().unwrap();
            assert_eq!(d.kind, a);
            assert!(d.error.is_empty(), "{}", d.error);
            frame(&ctx, &mut app, vec![key(Key::Escape)]);
            assert!(app.dialog.is_none());
        }
    }
    #[test]
    fn workspace_keyboard_and_context_menu() {
        let ctx = egui::Context::default();
        let p = Pane::new(&ctx, 1, vec!["/bin/cat".into()], "").unwrap();
        let mut app = TerminalApp {
            extras: Default::default(),
            tabs: vec![Tab::new(p)],
            current: 0,
            serial: 1,
            dialog: None,
            prompt: String::new(),
            reveal: false,
            title: String::new(),
        };
        frame(&ctx, &mut app, vec![]);
        assert_eq!(
            workspace::shortcut(Key::J, Modifiers::CTRL | Modifiers::SHIFT),
            Some(Ssh)
        );
        app.dialog = Some(Dialog {
            kind: Ssh,
            extra: String::new(),
            text: String::new(),
            targets: vec![],
            windows: false,
            index: 0,
            first: true,
            error: String::new(),
            palette_selected: None,
        });
        frame(&ctx, &mut app, vec![]);
        frame(&ctx, &mut app, vec![key(Key::Escape)]);
        assert!(app.dialog.is_none());
        frame(&ctx, &mut app, vec![key(Key::T)]);
        assert_eq!(app.tabs.len(), 2);
        assert_eq!(app.current, 1);
        frame(&ctx, &mut app, vec![key(Key::D)]);
        frame(&ctx, &mut app, vec![key(Key::E)]);
        assert_eq!(app.tab().panes.len(), 3);
        frame(&ctx, &mut app, vec![key(Key::P)]);
        frame(&ctx, &mut app, vec![]);
        frame(
            &ctx,
            &mut app,
            vec![Event::Text("переименовать вкладку".into())],
        );
        assert_eq!(app.dialog.as_ref().unwrap().text, "переименовать вкладку");
        frame(&ctx, &mut app, vec![key(Key::Enter)]);
        assert_eq!(app.dialog.as_ref().unwrap().kind, Rename);
        // Model the physical release between two distinct Enter presses.
        let mut up = key(Key::Enter);
        if let Event::Key { pressed, .. } = &mut up {
            *pressed = false;
        }
        frame(&ctx, &mut app, vec![up]);
        app.dialog.as_mut().unwrap().text = "Проект".into();
        frame(&ctx, &mut app, vec![key(Key::Enter)]);
        assert_eq!(app.tab().name, "Проект");
        frame(&ctx, &mut app, vec![]);
        frame(&ctx, &mut app, vec![]);
        let pos = egui::pos2(290., 180.);
        for pressed in [true, false] {
            frame(
                &ctx,
                &mut app,
                vec![
                    Event::PointerMoved(pos),
                    Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Secondary,
                        pressed,
                        modifiers: Modifiers::NONE,
                    },
                ],
            );
        }
        assert_eq!(app.tab().active, 0);
        assert!(egui::Popup::is_any_open(&ctx));
    }
    #[test]
    fn broadcast_delivers_input_only_to_selected_panes() {
        use alacritty_terminal::grid::Dimensions;
        use alacritty_terminal::index::{Column, Line, Point};
        let ctx = egui::Context::default();
        let p1 = Pane::new(&ctx, 1, vec!["/bin/cat".into()], "").unwrap();
        let p2 = Pane::new(&ctx, 2, vec!["/bin/cat".into()], "").unwrap();
        let p3 = Pane::new(&ctx, 3, vec!["/bin/cat".into()], "").unwrap();
        let mut tab = Tab::new(p1);
        tab.panes.push(p2);
        tab.panes.push(p3);
        tab.tree = Tree::Split {
            horizontal: true,
            fraction: 0.5,
            children: Box::new([
                Tree::Leaf(1),
                Tree::Split {
                    horizontal: false,
                    fraction: 0.5,
                    children: Box::new([Tree::Leaf(2), Tree::Leaf(3)]),
                },
            ]),
        };
        let mut app = TerminalApp {
            extras: Default::default(),
            tabs: vec![tab],
            current: 0,
            serial: 3,
            dialog: None,
            prompt: String::new(),
            reveal: false,
            title: String::new(),
        };
        app.extras.live = true;
        app.tabs[0].panes[1].recipient = true;
        app.tabs[0].panes[2].recipient = true;
        let events = vec![egui::Event::Text("broadcast-probe".into())];
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(900., 620.),
                )),
                events,
                ..Default::default()
            },
            |ui| app.show(ui),
        );
        output.textures_delta.clear();
        let read_all = |pane: &mut Pane| -> String {
            pane.backend.with_term(|term| {
                let first = term.topmost_line().max(Line(-1000));
                term.bounds_to_string(
                    Point::new(first, Column(0)),
                    Point::new(term.bottommost_line(), term.last_column()),
                )
            })
        };
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
        loop {
            let texts: Vec<String> = app.tabs[0].panes.iter_mut().map(read_all).collect();
            if texts.iter().all(|t| t.contains("broadcast-probe"))
                || std::time::Instant::now() > deadline
            {
                for (i, t) in texts.iter().enumerate() {
                    assert_eq!(
                        t.matches("broadcast-probe").count(),
                        1,
                        "pane {} received unexpected copy count: {t:?}",
                        i + 1
                    );
                }
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(30));
        }
        assert!(app.extras.live);
        app.stop_live();
        assert!(app.tabs[0].panes.iter().all(|p| !p.recipient));
    }

    #[test]
    fn tab_reordering_preserves_active_selection() {
        let ctx = egui::Context::default();
        let pane = Pane::new(&ctx, 1, vec!["/bin/cat".into()], "").unwrap();
        let mut app = TerminalApp {
            extras: Default::default(),
            tabs: vec![Tab::new(pane)],
            current: 0,
            serial: 1,
            dialog: None,
            prompt: String::new(),
            reveal: false,
            title: String::new(),
        };
        for name in ["A", "B"] {
            app.execute(New, &ctx).unwrap();
            app.tab().name = name.into();
        }
        app.tabs[0].name = "A0".into();
        app.current = 1;
        app.move_tab(0, 2);
        assert_eq!(
            app.tabs.iter().map(|t| t.name.as_str()).collect::<Vec<_>>(),
            ["A", "B", "A0"]
        );
        assert_eq!(app.current, 0);
        assert_eq!(app.tab().name, "A");
        app.move_tab(2, 0);
        assert_eq!(
            app.tabs.iter().map(|t| t.name.as_str()).collect::<Vec<_>>(),
            ["A0", "A", "B"]
        );
        assert_eq!(app.current, 1);
        assert_eq!(app.tab().name, "A");
        app.move_tab(1, 2);
        assert_eq!(
            app.tabs.iter().map(|t| t.name.as_str()).collect::<Vec<_>>(),
            ["A0", "B", "A"]
        );
        assert_eq!(app.current, 2);
        assert_eq!(app.tab().name, "A");
        app.move_tab(5, 0);
        assert_eq!(app.tabs.len(), 3);
    }
    #[test]
    fn next_and_previous_tab_wrap_in_both_directions() {
        let ctx = egui::Context::default();
        let pane = Pane::new(&ctx, 1, vec!["/bin/cat".into()], "").unwrap();
        let mut app = TerminalApp {
            extras: Default::default(),
            tabs: vec![Tab::new(pane)],
            current: 0,
            serial: 1,
            dialog: None,
            prompt: String::new(),
            reveal: false,
            title: String::new(),
        };
        app.execute(New, &ctx).unwrap();
        app.execute(New, &ctx).unwrap();
        assert_eq!(app.current, 2);
        app.execute(Next, &ctx).unwrap();
        assert_eq!(app.current, 0, "next on last tab wraps to first");
        app.execute(Prev, &ctx).unwrap();
        assert_eq!(app.current, 2, "previous on first tab wraps to last");
        app.execute(Prev, &ctx).unwrap();
        assert_eq!(app.current, 1);
        app.execute(Next, &ctx).unwrap();
        assert_eq!(app.current, 2);
    }
    #[test]
    fn exiting_shell_closes_tab_and_split_pane() {
        let ctx = egui::Context::default();
        let keep = Pane::new(&ctx, 1, vec!["/bin/cat".into()], "").unwrap();
        let exiting = Pane::new(
            &ctx,
            2,
            vec!["/bin/sh".into(), "-c".into(), "exit 0".into()],
            "",
        )
        .unwrap();
        let mut app = TerminalApp {
            extras: Default::default(),
            tabs: vec![Tab::new(keep), Tab::new(exiting)],
            current: 1,
            serial: 2,
            dialog: None,
            prompt: String::new(),
            reveal: false,
            title: String::new(),
        };
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while app.tabs.len() > 1 {
            assert!(
                std::time::Instant::now() < deadline,
                "exited shell tab was not closed"
            );
            frame(&ctx, &mut app, vec![]);
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        assert_eq!(app.current, 0);
        assert_eq!(app.tabs[0].panes[0].id, 1);
        assert_eq!(app.extras.closed.len(), 1);
        // A split pane closing leaves its sibling and the tab alive.
        let exiting = Pane::new(
            &ctx,
            3,
            vec!["/bin/sh".into(), "-c".into(), "exit 0".into()],
            "",
        )
        .unwrap();
        app.tabs[0].tree.split(1, 3, true);
        app.tabs[0].panes.push(exiting);
        app.tabs[0].active = 1;
        app.serial = 3;
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while app.tabs[0].panes.len() > 1 {
            assert!(
                std::time::Instant::now() < deadline,
                "exited split pane was not closed"
            );
            frame(&ctx, &mut app, vec![]);
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        assert_eq!(app.tabs.len(), 1);
        assert_eq!(app.tabs[0].panes[0].id, 1);
        assert_eq!(app.tabs[0].active, 0);
        assert_eq!(app.tabs[0].tree, Tree::Leaf(1));
        // Exiting an inactive split pane leaves the active sibling selected.
        let exiting = Pane::new(
            &ctx,
            4,
            vec!["/bin/sh".into(), "-c".into(), "exit 0".into()],
            "",
        )
        .unwrap();
        app.tabs[0].tree.split(1, 4, false);
        app.tabs[0].panes.push(exiting);
        app.tabs[0].active = 0;
        app.serial = 4;
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while app.tabs[0].panes.len() > 1 {
            assert!(
                std::time::Instant::now() < deadline,
                "exited inactive split pane was not closed"
            );
            frame(&ctx, &mut app, vec![]);
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        assert_eq!(app.tabs.len(), 1);
        assert_eq!(app.tabs[0].panes[0].id, 1);
        assert_eq!(app.tabs[0].active, 0);
        assert_eq!(app.tabs[0].tree, Tree::Leaf(1));
        let (infos, _) = crate::ipc::list().unwrap();
        assert_eq!(
            infos.len(),
            1,
            "exited panes were not removed from the daemon: {infos:?}"
        );
    }
    #[test]
    fn dragging_tabs_with_pointer_reorders_across_multiple_positions() {
        let ctx = egui::Context::default();
        let pane = Pane::new(&ctx, 1, vec!["/bin/cat".into()], "").unwrap();
        let mut app = TerminalApp {
            extras: Default::default(),
            tabs: vec![Tab::new(pane)],
            current: 0,
            serial: 1,
            dialog: None,
            prompt: String::new(),
            reveal: false,
            title: String::new(),
        };
        app.tabs[0].name = "A".into();
        app.execute(New, &ctx).unwrap();
        app.tab().name = "B".into();
        app.execute(New, &ctx).unwrap();
        app.tab().name = "C".into();
        assert_eq!(app.current, 2);
        let frame_at = |app: &mut TerminalApp, events: Vec<Event>| {
            let mut output = ctx.run_ui(
                RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(1000., 700.),
                    )),
                    events,
                    ..Default::default()
                },
                |ui| app.show(ui),
            );
            output.textures_delta.clear();
        };
        let pointer_button = |pos: egui::Pos2, pressed: bool| Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        frame_at(&mut app, vec![]);
        let start = egui::pos2(348., 23.);
        frame_at(&mut app, vec![Event::PointerMoved(start)]);
        frame_at(&mut app, vec![pointer_button(start, true)]);
        for x in [380., 420., 460., 500., 540., 580.] {
            frame_at(&mut app, vec![Event::PointerMoved(egui::pos2(x, 23.))]);
        }
        frame_at(&mut app, vec![pointer_button(egui::pos2(580., 23.), false)]);
        assert_eq!(
            app.tabs.iter().map(|t| t.name.as_str()).collect::<Vec<_>>(),
            ["B", "C", "A"]
        );
        assert_eq!(app.current, 1);
        assert_eq!(app.tab().name, "C");
        // Dragging the active tab keeps it active at its new position.
        let start = egui::pos2(462., 23.);
        frame_at(&mut app, vec![Event::PointerMoved(start)]);
        frame_at(&mut app, vec![pointer_button(start, true)]);
        for x in [430., 390., 348.] {
            frame_at(&mut app, vec![Event::PointerMoved(egui::pos2(x, 23.))]);
        }
        frame_at(&mut app, vec![pointer_button(egui::pos2(348., 23.), false)]);
        assert_eq!(
            app.tabs.iter().map(|t| t.name.as_str()).collect::<Vec<_>>(),
            ["C", "B", "A"]
        );
        assert_eq!(app.current, 0);
        assert_eq!(app.tab().name, "C");
        // A plain click still selects without reordering.
        let click = egui::pos2(576., 23.);
        frame_at(&mut app, vec![Event::PointerMoved(click)]);
        frame_at(&mut app, vec![pointer_button(click, true)]);
        frame_at(&mut app, vec![pointer_button(click, false)]);
        assert_eq!(
            app.tabs.iter().map(|t| t.name.as_str()).collect::<Vec<_>>(),
            ["C", "B", "A"]
        );
        assert_eq!(app.current, 2);
        assert_eq!(app.tab().name, "A");
        // Right-click still opens the tab context menu after click-and-drag.
        let secondary = |pos: egui::Pos2, pressed: bool| Event::PointerButton {
            pos,
            button: egui::PointerButton::Secondary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        let menu = egui::pos2(576., 23.);
        frame_at(&mut app, vec![Event::PointerMoved(menu)]);
        frame_at(&mut app, vec![secondary(menu, true)]);
        frame_at(&mut app, vec![secondary(menu, false)]);
        frame_at(&mut app, vec![]);
        assert!(egui::Popup::is_any_open(&ctx));
    }
    #[test]
    fn offline_error_pane_is_not_auto_closed() {
        let ctx = egui::Context::default();
        let pane = Pane::offline(
            &ctx,
            1,
            Profile::Default,
            std::path::PathBuf::from("/tmp"),
            "spawn failed".into(),
        );
        let mut app = TerminalApp {
            extras: Default::default(),
            tabs: vec![Tab::new(pane)],
            current: 0,
            serial: 1,
            dialog: None,
            prompt: String::new(),
            reveal: false,
            title: String::new(),
        };
        for _ in 0..5 {
            frame(&ctx, &mut app, vec![]);
        }
        assert_eq!(app.tabs.len(), 1);
        assert_eq!(app.tabs[0].panes.len(), 1);
        assert!(app.tabs[0].panes[0].process_status.is_some());
    }
    #[test]
    fn exiting_last_tab_switches_space_and_parked_exit_cleans_space() {
        let ctx = egui::Context::default();
        let keep = Pane::new(&ctx, 1, vec!["/bin/cat".into()], "").unwrap();
        let exiting = Pane::new(
            &ctx,
            2,
            vec!["/bin/sh".into(), "-c".into(), "exit 0".into()],
            "",
        )
        .unwrap();
        let mut app = TerminalApp {
            extras: Default::default(),
            tabs: vec![Tab::new(keep)],
            current: 0,
            serial: 1,
            dialog: None,
            prompt: String::new(),
            reveal: false,
            title: String::new(),
        };
        app.park();
        app.tabs = vec![Tab::new(exiting)];
        app.extras.spaces.name = "Second".into();
        app.current = 0;
        app.serial = 2;
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while !app.extras.spaces.others.is_empty() {
            assert!(
                std::time::Instant::now() < deadline,
                "last exiting tab did not switch workspace"
            );
            frame(&ctx, &mut app, vec![]);
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        assert_eq!(app.tabs.len(), 1);
        assert_eq!(app.tabs[0].panes[0].id, 1);
        assert_eq!(app.extras.spaces.name, "Основное");

        // An exited shell in a parked workspace removes only that workspace.
        let active = Pane::new(&ctx, 4, vec!["/bin/cat".into()], "").unwrap();
        let parked_exit = Pane::new(
            &ctx,
            5,
            vec!["/bin/sh".into(), "-c".into(), "exit 0".into()],
            "",
        )
        .unwrap();
        app.tabs = vec![Tab::new(active)];
        app.extras.spaces.others.push(spaces::Space {
            project: None,
            name: "Parked".into(),
            tabs: vec![Tab::new(parked_exit)],
            current: 0,
        });
        app.current = 0;
        app.serial = 5;
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while !app.extras.spaces.others.is_empty() {
            assert!(
                std::time::Instant::now() < deadline,
                "exited parked tab left an empty workspace"
            );
            frame(&ctx, &mut app, vec![]);
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        assert_eq!(app.tabs.len(), 1);
        assert_eq!(app.tabs[0].panes[0].id, 4);
        let (infos, _) = crate::ipc::list().unwrap();
        assert_eq!(
            infos.len(),
            2,
            "parked exited pane was not removed from the daemon: {infos:?}"
        );
    }
}
