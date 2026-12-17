mod chrome;
mod connections;
mod management;
mod ops;
mod projects;
mod spaces;
mod storage;
mod tools;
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

const DEFAULT_FONT_SIZE: f32 = 15.;
pub(super) fn configure_style(
    context: &egui::Context,
    mode: session::ThemeMode,
    density: session::Density,
) {
    use egui::ThemePreference;
    context.set_theme(match mode {
        session::ThemeMode::Dark => ThemePreference::Dark,
        session::ThemeMode::Light => ThemePreference::Light,
        session::ThemeMode::System => ThemePreference::System,
    });
    for (theme, dark) in [(Theme::Dark, true), (Theme::Light, false)] {
        let mut style = (*context.style_of(theme)).clone();
        if dark {
            style.visuals.panel_fill = Color32::from_rgb(24, 27, 36);
            style.visuals.window_fill = Color32::from_rgb(28, 32, 44);
            style.visuals.selection.bg_fill = Color32::from_rgb(54, 73, 118);
            style.visuals.widgets.inactive.bg_fill = Color32::from_rgb(40, 46, 62);
            style.visuals.widgets.inactive.weak_bg_fill = Color32::from_rgb(40, 46, 62);
            style.visuals.widgets.noninteractive.bg_stroke.color = Color32::from_rgb(44, 49, 65);
            style.visuals.widgets.noninteractive.fg_stroke.color = colors::FOREGROUND;
            style.visuals.extreme_bg_color = colors::BACKGROUND;
            style.visuals.hyperlink_color = Color32::from_rgb(129, 161, 193);
        } else {
            style.visuals.panel_fill = Color32::from_rgb(240, 243, 248);
            style.visuals.window_fill = Color32::from_rgb(250, 251, 253);
            style.visuals.selection.bg_fill = Color32::from_rgb(180, 205, 240);
            style.visuals.widgets.inactive.bg_fill = Color32::from_rgb(225, 230, 238);
            style.visuals.widgets.inactive.weak_bg_fill = Color32::from_rgb(225, 230, 238);
            style.visuals.widgets.noninteractive.fg_stroke.color = Color32::from_rgb(35, 42, 55);
            style.visuals.extreme_bg_color = Color32::from_rgb(255, 255, 255);
            style.visuals.hyperlink_color = Color32::from_rgb(36, 92, 170);
        }
        let compact = density == session::Density::Compact;
        style.spacing.button_padding =
            egui::vec2(if compact { 6. } else { 8. }, if compact { 2. } else { 4. });
        style.spacing.item_spacing =
            egui::vec2(if compact { 5. } else { 8. }, if compact { 3. } else { 4. });
        style.spacing.window_margin = egui::Margin::same(if compact { 10 } else { 16 });
        style
            .text_styles
            .insert(TextStyle::Monospace, FontId::monospace(DEFAULT_FONT_SIZE));
        context.set_style_of(theme, style);
    }
}
struct Tab {
    name: String,
    panes: Vec<Pane>,
    active: usize,
    tree: Tree,
}
impl Tab {
    fn new(p: Pane) -> Self {
        Self {
            name: p.name.clone(),
            tree: Tree::Leaf(p.id),
            panes: vec![p],
            active: 0,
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
            let tint = if active { chrome::MINT } else { Color32::GRAY };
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
                        ui.colored_label(Color32::LIGHT_RED, "LIVE");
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
                        ui.colored_label(Color32::LIGHT_GREEN, "BOX");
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
                        ui.colored_label(Color32::LIGHT_RED, status);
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

#[derive(Default)]
struct Extras {
    projects: projects::ProjectsUi,
    capture: Option<Action>,
    shortcut_search: String,
    shortcut_import: String,
    alerts: Option<std::sync::mpsc::Receiver<String>>,
    blocks: bool,
    draft: Preferences,
    spaces: spaces::Collection,
    manager: management::Manager,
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
        let ctx = &cc.egui_ctx;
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
        if let Err(error) = app.publish() {
            let message = xterm_core::platform::format_error(&error);
            xterm_core::platform::log_diagnostic("layout.publish", &message);
            app.extras.notice = format!("Не удалось сохранить раскладку: {message}");
        }
        crate::logging::system("INFO", "startup", "workspace.ready", "workspace ready");
        crate::logging::activity(
            &app.extras.prefs.activity,
            "launch",
            "app.start",
            &format!("version {}", env!("CARGO_PKG_VERSION")),
        );
        Ok(app)
    }
    fn tab(&mut self) -> &mut Tab {
        &mut self.tabs[self.current]
    }
    fn execute(&mut self, a: Action, ctx: &egui::Context) -> Result<()> {
        match a {
            Sidebar => self.extras.prefs.appearance.sidebar ^= true,
            Blocks => self.extras.blocks ^= true,
            Find => {
                let search = &mut self.tab().pane().backend.search;
                search.open ^= true;
                search.focus = search.open;
            }
            Detach => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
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
                });
            }
        }
        self.reveal = true;
        Ok(())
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
            let pane = tab.panes.remove(tab.active);
            tab.tree.remove(pane.id);
            tab.active = tab.active.min(tab.panes.len() - 1);
        } else if self.tabs.len() > 1 {
            self.tabs.remove(self.current);
            self.current = self.current.min(self.tabs.len() - 1);
        } else if !self.extras.spaces.others.is_empty() {
            self.take_space(0);
        } else {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        self.reveal = true;
    }
    fn bar(&mut self, ui: &mut Ui, action: &mut Option<Action>) {
        ui.horizontal_centered(|ui| {
            chrome::icon_button(ui, Sidebar, action);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                for a in [Find, Down, Right, New] {
                    chrome::icon_button(ui, a, action);
                }
                ui.separator();
                ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                    egui::ScrollArea::horizontal().show(ui, |ui| {
                        for (i, t) in self.tabs.iter().enumerate() {
                            let active = i == self.current;
                            let label = if t.panes.len() > 1 {
                                format!("{}   ·   {}", t.name, t.panes.len())
                            } else {
                                t.name.clone()
                            };
                            let r = ui
                                .add(
                                    egui::Button::new(RichText::new(label).size(14.))
                                        .selected(active)
                                        .frame(active)
                                        .min_size(egui::vec2(102., 30.)),
                                )
                                .on_hover_text(format!(
                                    "{}    ·    Двойной щелчок для переименования",
                                    t.name
                                ));
                            if active {
                                let bottom = r.rect.left_bottom();
                                ui.painter().line_segment(
                                    [
                                        bottom + egui::vec2(6., 0.),
                                        r.rect.right_bottom() - egui::vec2(6., 0.),
                                    ],
                                    egui::Stroke::new(2., chrome::MINT),
                                );
                            }
                            if self.reveal && i == self.current {
                                r.scroll_to_me(None);
                            }
                            if r.clicked() || r.secondary_clicked() || r.middle_clicked() {
                                self.current = i;
                            }
                            if r.double_clicked() {
                                *action = Some(Rename);
                            }
                            if r.middle_clicked() {
                                *action = Some(CloseTab);
                            }
                            r.context_menu(|ui| workspace::menu(ui, true, action));
                        }
                    });
                });
            });
            self.reveal = false;
        });
    }
    fn dialog(&mut self, ctx: &egui::Context) -> Option<Action> {
        let mut d = self.dialog.take()?;
        if d.kind == Settings {
            return self.settings(ctx, d);
        }
        if matches!(
            d.kind,
            Spaces
                | Projects
                | Tasks
                | Daemon
                | Profiles
                | Isolate
                | Broadcast
                | Scheme
                | Custom
                | Forget
                | Ssh
        ) {
            self.tool_dialog(ctx, d);
            return None;
        }
        let mut selected = None;
        let mut apply = false;
        let modal = egui::Modal::new(egui::Id::unique(("commands", d.kind as u8)));
        let dialog = modal.show(ctx, |ui| {
            ui.set_width(410.);
            ui.heading(COMMANDS.iter().find(|c| c.0 == d.kind).unwrap().1);
            if matches!(d.kind, Close | CloseTab) {
                let tab = self.tab();
                let target = if d.kind == CloseTab {
                    format!("{} (панелей {})", tab.name, tab.panes.len())
                } else {
                    tab.pane().name.clone()
                };
                ui.strong(target);
                ui.label("Сеанс будет завершён. Несохранённые данные могут быть потеряны.");
            } else {
                if d.kind == Prompt {
                    ui.label("Для новых сеансов Bash и sh. Пустое поле возвращает стандартное приглашение.");
                    ui.label("Нажмите, чтобы добавить поле. Git и путь обновляются в Bash.");
                    ui.horizontal_wrapped(|ui|{
                        for token in ["{ip}","{branch}","{commit}","{dir}","{cwd}","{user}","{host}"]{
                            if ui.button(token).clicked(){d.text.push_str(token);d.text.push(' ');}
                        }
                    });
                    ui.horizontal(|ui| {
                        for s in ["❯ ", "{dir} › ", "{user}@{host} {cwd} ❯ ", ""] {
                            if ui.button(if s.is_empty() { "Сброс" } else { s }).clicked() {
                                d.text = s.into();
                            }
                        }
                    });
                }
                let edit = ui.add(egui::TextEdit::singleline(&mut d.text).desired_width(f32::INFINITY).hint_text("Введите текст…"));
                if d.first {
                    edit.request_focus();
                }
                if edit.changed() {
                    d.index = 0;
                }
                if d.kind == Palette {
                    let q = d.text.trim().to_lowercase();
                    let items: Vec<_> = COMMANDS
                        .iter()
                        .filter(|(a, title, _, _)| *a != Palette && format!("{title} {}",self.extras.prefs.bindings.label(*a)).to_lowercase().contains(&q))
                        .collect();
                    if items.is_empty() {
                        ui.label("Нет совпадений");
                        return;
                    }
                    let n = items.len();
                    if ui.input(|i| i.key_pressed(Key::ArrowUp)) {
                        d.index = (d.index + n - 1) % n;
                    }
                    if ui.input(|i| i.key_pressed(Key::ArrowDown)) {
                        d.index = (d.index + 1) % n;
                    }
                    if ui.input(|i| i.key_pressed(Key::Enter)) {
                        selected = Some(items[d.index].0);
                    }
                    egui::ScrollArea::vertical().max_height(330.).show(ui, |ui| {
                        for (i, &&(a, title, _, _)) in items.iter().enumerate() {
                            let r = ui.add_sized([ui.available_width(), 24.], egui::Button::new(title).shortcut_text(self.extras.prefs.bindings.label(a)).selected(i == d.index));
                            if i == d.index && ui.input(|i| i.key_pressed(Key::ArrowDown) || i.key_pressed(Key::ArrowUp)) {
                                r.scroll_to_me(None);
                            }
                            if r.clicked() {
                                selected = Some(a);
                            }
                        }
                    });
                    return;
                }
                apply = ui.input(|i| i.key_pressed(Key::Enter));
            }
            if !d.error.is_empty() {
                ui.colored_label(Color32::LIGHT_RED, &d.error);
            }
            ui.horizontal(|ui| {
                if ui.button("Отмена (Esc)").clicked() {
                    ui.close();
                }
                apply |= ui.button(if matches!(d.kind, Close | CloseTab) { "Закрыть" } else { "Сохранить" }).clicked();
            });
        });
        d.first = false;
        if dialog.should_close() {
            return None;
        }
        if selected.is_some() {
            return selected;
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
        if self.extras.manager.quitting {
            return;
        }
        for t in self.tabs.iter_mut().chain(
            self.extras
                .spaces
                .others
                .iter_mut()
                .flat_map(|s| &mut s.tabs),
        ) {
            for p in &mut t.panes {
                let appearance = &self.extras.prefs.appearance;
                let base = appearance.font.clamp(8, 32) as f32;
                if p.base_font != base {
                    p.font_size = base;
                    p.base_font = base
                }
                p.confirm_all = appearance.confirm;
                p.scheme = self.extras.prefs.theme;
                p.handle_terminal_events();
                if let Some(s) = p.backend.poll_child() {
                    p.process_status = Some(s);
                }
            }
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
        let modal = self.dialog.is_some() || self.tab().pane().pending.is_some();
        let enabled = !modal && !egui::Popup::is_any_open(&ctx);
        let keyboard_before = self.extras.keyboard.clone();
        let mut action = None;
        ctx.input(|i| {
            for event in &i.events {
                self.extras.keyboard.observe(event);

                if !enabled || action.is_some() {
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
                                "action={a:?} key={} ctrl={} alt={} shift={} repeat=false synced={}",
                                key.name(),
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
                                "action={a:?} key={} event_ctrl={} event_alt={} event_shift={} tracked={:?} synced={}",
                                key.name(),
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
        self.chrome(ui, &mut action);

        egui::Panel::top("tabs")
            .exact_size(42.)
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
        if self.extras.snippets_open {
            let max_w = (ctx.content_rect().width() * 0.55).clamp(280., 560.);
            let panel = egui::Panel::right("snippets_panel")
                .resizable(true)
                .default_size(330.)
                .size_range(260.0..=max_w);
            panel.show(ui, |ui| {
                if let Err(e) = self.snippets_ui(ui) {
                    self.extras.notice = format!("Snippets: {e:#}");
                }
            });
        }
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.inner_margin(4))
            .show(ui, |ui| {
                ui.painter()
                    .rect_filled(ui.max_rect(), 0., self.extras.prefs.theme.palette().0);
                self.tab().draw(ui, enabled, &mut action)
            });
        if self.dialog.is_some() {
            action = self.dialog(&ctx);
        } else if self.tab().pane().pending.is_some() {
            if let Some(text) = self.tab().pane().confirm_paste(&ctx) {
                self.mirror(|p| p.send_paste(&text));
            }
            action = None;
        } else if !searching
            && !finding
            && enabled
            && action.is_none()
            && !egui::Popup::is_any_open(&ctx)
        {
            self.tab()
                .pane()
                .handle_input(&ctx, false, &keyboard_before);
            let mirror_kb = keyboard_before.clone();
            self.mirror(|p| p.handle_input(&ctx, true, &mirror_kb));
        }
        if let Some(a) = action {
            if let Err(e) = self.execute(a, &ctx) {
                self.extras.notice = format!("{e:#}");
            }
            ctx.request_repaint();
        }
        if self.extras.manager.quitting {
            return;
        }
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
        if self.title != title {
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(title.clone()));
            self.title = title;
        }
    }
}
impl eframe::App for TerminalApp {
    fn ui(&mut self, ui: &mut Ui, frame: &mut eframe::Frame) {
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
        frame(&ctx, &mut app, vec![]);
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
}
