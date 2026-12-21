use crate::profile::Profile;
use std::sync::mpsc::Receiver;
use std::{ffi::OsString, path::PathBuf};

use crate::workspace::{self, Action};
use alacritty_terminal::event::Event;
use alacritty_terminal::term::TermMode;
use anyhow::{Context, Result};
use egui::{vec2, Sense, Ui};

use crate::colors;
use crate::input::{key_action, text_payload, KeyAction};
use crate::render::{draw_terminal_cached, RenderCache, TerminalView};
use crate::terminal::{TerminalBackend, TerminalSize};

const INITIAL_COLUMNS: usize = 80;
const INITIAL_ROWS: usize = 24;
const DEFAULT_FONT_SIZE: f32 = 15.0;
const MIN_FONT_SIZE: f32 = 8.0;
const MAX_FONT_SIZE: f32 = 32.0;

pub struct Pane {
    pub id: usize,
    pub name: String,
    pub title: String,
    pub ssh_info: String,
    pub backend: TerminalBackend,
    events: Receiver<Event>,
    terminal_size: TerminalSize,
    pub base_font: f32,
    pub confirm_all: bool,
    pub font_size: f32,
    pub profile: Profile,
    pub origin: PathBuf,
    pub launcher: u32,
    pub scheme: colors::Scheme,
    pub line_height: f32,
    pub recipient: bool,
    /// Active pane is the live-broadcast source: pastes must always confirm.
    pub broadcast_source: bool,
    mouse: crate::mouse::Mouse,
    pub pending: Option<String>,
    /// Фокус кнопки «Вставить» уже передан в текущем подтверждении.
    paste_focus_done: bool,
    pub process_status: Option<String>,
    pub io_error: Option<String>,
    render_cache: std::cell::RefCell<RenderCache>,
}

impl Pane {
    pub fn new(
        context: &egui::Context,
        id: usize,
        command_args: Vec<OsString>,
        prompt: &str,
    ) -> Result<Self> {
        if command_args.is_empty() {
            let default = crate::profile::ShellLibrary::load()?.default;
            if !matches!(
                default,
                Profile::Default | Profile::Ssh { .. } | Profile::Container { .. }
            ) {
                return Self::open(context, id, default, std::env::current_dir()?, prompt);
            }
        }
        let prompt = if command_args.is_empty() { prompt } else { "" };
        let cwd = std::env::current_dir().context("resolve current directory for pane")?;
        Self::spawn(
            context,
            id,
            command_args,
            prompt,
            Profile::Default,
            cwd,
            &Default::default(),
        )
    }

    pub fn open(
        ctx: &egui::Context,
        id: usize,
        profile: Profile,
        cwd: PathBuf,
        prompt: &str,
    ) -> Result<Self> {
        Self::launch(ctx, id, profile, cwd, prompt, false)
    }

    pub fn launch(
        ctx: &egui::Context,
        id: usize,
        profile: Profile,
        cwd: PathBuf,
        prompt: &str,
        restoring: bool,
    ) -> Result<Self> {
        let (args, summary) = profile.launch(id, &cwd, restoring)?;
        let mut pane = Self::spawn(ctx, id, args, prompt, profile, cwd, &Default::default())?;
        pane.ssh_info = summary;
        Ok(pane)
    }
    pub fn project(
        ctx: &egui::Context,
        id: usize,
        profile: Profile,
        cwd: PathBuf,
        prompt: &str,
        env: &crate::project::Env,
    ) -> Result<Self> {
        if profile.isolated() || matches!(profile, Profile::Ssh { .. }) {
            return Self::open(ctx, id, profile, cwd, prompt);
        }
        let (args, summary) = profile.launch(id, &cwd, false)?;
        let mut pane = Self::spawn(ctx, id, args, prompt, profile, cwd, env)?;
        pane.ssh_info = summary;
        Ok(pane)
    }

    pub fn cwd(&self) -> Result<PathBuf> {
        self.profile
            .cwd(self.launcher, self.id, self.backend.pid(), &self.origin)
    }
    fn spawn(
        context: &egui::Context,
        id: usize,
        command_args: Vec<OsString>,
        prompt: &str,
        profile: Profile,
        origin: PathBuf,
        env: &crate::project::Env,
    ) -> Result<Self> {
        let mut env = env.clone();
        let mut origin = origin;
        if let Profile::Saved(id) = profile {
            let s = crate::profile::ShellLibrary::get(id)?;
            env.extend(s.env()?);
            if !s.cwd.is_empty() {
                origin = s.cwd.into();
            }
        }
        let terminal_size = TerminalSize::new(INITIAL_COLUMNS, INITIAL_ROWS);
        let host = if profile.isolated() {
            std::env::current_dir()?
        } else {
            origin.clone()
        };
        if let Profile::Ssh { id, .. } = profile {
            env.extend(crate::ssh::askpass_env(&crate::ssh::find(id)?));
        }
        let (backend, events) =
            TerminalBackend::new(terminal_size, context, command_args, prompt, &host, &env)?;

        Ok(Self::build(
            id,
            profile,
            origin,
            terminal_size,
            backend,
            events,
        ))
    }

    pub fn attach(
        ctx: &egui::Context,
        id: usize,
        profile: Profile,
        origin: PathBuf,
        info: &xterm_core::Info,
    ) -> Result<Self> {
        let (backend, events) = TerminalBackend::attach(ctx, info.id)?;
        Ok(Self::build(id, profile, origin, info.size, backend, events))
    }

    pub fn offline(
        ctx: &egui::Context,
        id: usize,
        profile: Profile,
        origin: PathBuf,
        error: String,
    ) -> Self {
        let size = TerminalSize::new(INITIAL_COLUMNS, INITIAL_ROWS);
        let (backend, events) = TerminalBackend::disconnected(size, ctx);
        let mut pane = Self::build(id, profile, origin, size, backend, events);
        pane.process_status = Some(error);
        pane
    }

    fn build(
        id: usize,
        profile: Profile,
        origin: PathBuf,
        terminal_size: TerminalSize,
        backend: TerminalBackend,
        events: Receiver<Event>,
    ) -> Self {
        let program = std::path::Path::new(backend.command_label())
            .file_name()
            .unwrap_or_default()
            .to_string_lossy();
        Self {
            id,
            profile,
            origin,
            launcher: std::process::id(),
            scheme: Default::default(),
            recipient: false,
            broadcast_source: false,
            name: format!("{program} {id}"),
            title: String::new(),
            ssh_info: String::new(),
            backend,
            events,
            terminal_size,
            base_font: 0.,
            confirm_all: false,
            font_size: DEFAULT_FONT_SIZE,
            mouse: Default::default(),
            pending: None,
            paste_focus_done: false,
            line_height: 1.,
            process_status: None,
            io_error: None,
            render_cache: std::cell::RefCell::new(RenderCache::new()),
        }
    }

    pub fn monitor(&self, ctx: &egui::Context) -> bool {
        let id = egui::ViewportId::from_hash_of(("monitor", self.id));
        let builder = egui::ViewportBuilder::default()
            .with_title(format!("LIVE · {} · Только просмотр", self.name))
            .with_inner_size([780., 500.]);
        ctx.show_viewport_immediate(id, builder, |ui, _| {
            let size = self.terminal_size;
            let fit = (ui.available_width() / size.columns as f32 / 0.64)
                .min(ui.available_height() / size.screen_lines as f32 / 1.3);
            let font_size = fit.clamp(5., self.font_size);
            let font = crate::render::terminal_font(ui.ctx(), font_size);
            let (cell_width, row_height) =
                ui.fonts_mut(|f| (f.glyph_width(&font, 'M'), f.row_height(&font)));
            ui.painter()
                .rect_filled(ui.max_rect(), 0., self.scheme.palette().0);
            draw_terminal_cached(
                ui,
                &self.backend,
                &TerminalView {
                    columns: size.columns,
                    rows: size.screen_lines,
                    cell_width,
                    row_height,
                    font_size,
                    origin: ui.max_rect().min,
                },
                self.scheme,
                &mut self.render_cache.borrow_mut(),
            );
            ui.input(|i| i.viewport().close_requested())
        })
    }

    pub fn handle_terminal_events(&mut self) {
        loop {
            let event = match self.events.try_recv() {
                Ok(event) => event,
                Err(_) => break,
            };

            match event {
                Event::Title(title) => self.title = title,
                Event::ResetTitle => self.title.clear(),
                _ => {}
            }
        }
    }

    pub fn handle_input(
        &mut self,
        context: &egui::Context,
        mirror: bool,
        initial_keyboard: &crate::keyboard::KeyboardState,
    ) {
        let events = context.input(|input| input.events.clone());
        let fallback_modifiers = context.input(|input| input.modifiers);
        let mut keyboard = initial_keyboard.clone();

        for event in events {
            if self.pending.is_some() {
                break;
            }
            keyboard.observe(&event);
            match event {
                egui::Event::Text(text) => {
                    let mods = if keyboard.is_synced() {
                        keyboard.tracked()
                    } else {
                        fallback_modifiers
                    };
                    if mods.ctrl && !mods.alt {
                        continue;
                    }

                    let mut payload = text_payload(&text);
                    if mods.alt && !mods.ctrl {
                        payload.insert(0, 0x1b);
                    }
                    self.write_bytes(&payload);
                }
                egui::Event::Key {
                    key,
                    pressed: true,
                    modifiers,
                    ..
                } => {
                    let mode = self.backend.mode();
                    let action = key_action(key, keyboard.effective(modifiers), mode);
                    if mirror && !matches!(action, KeyAction::Bytes(_)) {
                        continue;
                    }
                    match action {
                        KeyAction::Bytes(bytes) => self.write_bytes(&bytes),
                        KeyAction::Scroll(lines) => self.backend.scroll(lines),
                        KeyAction::FontZoom(delta) => {
                            self.font_size =
                                (self.font_size + delta as f32).clamp(MIN_FONT_SIZE, MAX_FONT_SIZE);
                        }
                        KeyAction::FontReset => self.font_size = self.base_font,
                        KeyAction::None => {}
                    }
                }
                egui::Event::Paste(_) if mirror => break,
                egui::Event::Paste(text) if !mirror => self.paste(&text),
                egui::Event::Ime(egui::ImeEvent::Commit(text)) => {
                    self.write_bytes(&text_payload(&text))
                }
                egui::Event::Copy => self.write_bytes(&[0x03]),
                egui::Event::Cut => self.write_bytes(&[0x18]),
                _ => {}
            }
        }
    }

    fn write_bytes(&mut self, bytes: &[u8]) {
        if self.process_status.is_some() || bytes.is_empty() {
            return;
        }

        self.backend.scroll_to_bottom();
        if let Err(error) = self.backend.write(bytes) {
            self.io_error = Some(format!("PTY write error: {error}"));
        } else {
            self.io_error = None;
        }
    }

    pub fn paste(&mut self, text: &str) {
        let clean = crate::input::clean_paste(text);
        if clean.is_empty() {
            return;
        }
        if self.confirm_all
            || self.recipient
            || self.broadcast_source
            || clean.contains(['\n', '\t'])
            || clean != text
            || clean.len() > 4096
        {
            self.paste_focus_done = false;
            self.pending = Some(clean);
            self.mouse = Default::default();
        } else {
            self.send_paste(&clean);
        }
    }

    pub fn confirm_paste(&mut self, ctx: &egui::Context) -> Option<String> {
        let text = self.pending.as_ref()?;
        let dialog = egui::Modal::new(egui::Id::unique("paste")).show(ctx, |ui| {
            ui.set_width(390.);
            ui.heading("Подтвердить вставку");
            if self.recipient || self.broadcast_source {
                ui.colored_label(
                    egui::Color32::LIGHT_RED,
                    if self.recipient {
                        "LIVE · Текст получат все отмеченные панели."
                    } else {
                        "LIVE · Вставка будет отправлена во все выбранные панели."
                    },
                );
            }
            ui.label(
                "Переносы строк могут запустить команды. Табуляция может вызвать автодополнение.",
            );
            ui.label(format!(
                "{} байт. Символы ↵ и → обозначают перенос и табуляцию.",
                text.len()
            ));
            egui::ScrollArea::both().max_height(160.).show(ui, |ui| {
                let mut preview = text
                    .chars()
                    .take(2000)
                    .collect::<String>()
                    .replace('\n', "↵\n")
                    .replace('\t', "→   ");
                if text.chars().nth(2000).is_some() {
                    preview.push_str("\n… (показано начало)");
                }
                ui.monospace(preview);
            });
            ui.horizontal(|ui| {
                if ui.button("Отмена (Esc)").clicked() {
                    ui.close();
                }
                let paste = ui.button("Вставить");
                // Клавиатурная доступность: Enter подтверждает диалог,
                // поэтому основная кнопка получает фокус при открытии.
                if !self.paste_focus_done {
                    paste.request_focus();
                    self.paste_focus_done = true;
                }
                paste.clicked()
            })
            .inner
        });
        if dialog.should_close() {
            self.pending = None;
        } else if dialog.inner {
            let text = self.pending.take().unwrap();
            self.send_paste(&text);
            return Some(text);
        }
        None
    }

    /// Insert a snippet command into the terminal; when `execute` is true a
    /// carriage return is sent after the (optionally bracketed) payload.
    pub fn snippet_input(&mut self, text: &str, execute: bool) -> anyhow::Result<()> {
        anyhow::ensure!(self.process_status.is_none(), "Terminal process exited");
        if text.is_empty() {
            return Ok(());
        }
        let bracketed = self.backend.mode().contains(TermMode::BRACKETED_PASTE);
        anyhow::ensure!(
            !text.contains("\x1b[201~") && !text.contains("\u{9b}201~") && !text.contains('\0'),
            "Unsafe terminal control sequence"
        );
        anyhow::ensure!(
            bracketed
                || !text.chars().any(char::is_control)
                || (execute
                    && text
                        .chars()
                        .all(|c| !c.is_control() || matches!(c, '\n' | '\r' | '\t'))),
            "This shell does not support safe bracketed paste. Use Copy."
        );
        let mut payload = if bracketed {
            format!("\x1b[200~{text}\x1b[201~").into_bytes()
        } else {
            text.as_bytes().to_vec()
        };
        if execute {
            payload.push(b'\r');
        }
        self.backend.scroll_to_bottom();
        self.backend.write(&payload)?;
        Ok(())
    }
    pub fn send_paste(&mut self, text: &str) {
        let bracketed = self.backend.mode().contains(TermMode::BRACKETED_PASTE);
        self.backend.scroll_to_bottom();
        if let Err(error) = self.backend.paste(text, bracketed) {
            self.io_error = Some(format!("PTY paste error: {error}"));
        } else {
            self.io_error = None;
        }
    }

    pub fn draw_terminal_panel(
        &mut self,
        ui: &mut Ui,
        active: bool,
        enabled: bool,
        action: &mut Option<Action>,
    ) {
        let font_id = crate::render::terminal_font(ui.ctx(), self.font_size);
        let (cell_width, row_height) =
            ui.fonts_mut(|fonts| (fonts.glyph_width(&font_id, 'M'), fonts.row_height(&font_id)));

        let row_height = row_height * self.line_height;
        let available = ui.available_size();
        let columns = ((available.x / cell_width).floor() as usize).clamp(2, 500);
        let rows = ((available.y / row_height).floor() as usize).clamp(1, 300);
        let terminal_size = TerminalSize::new(columns, rows);

        if terminal_size != self.terminal_size {
            if let Err(error) = self.backend.resize(terminal_size) {
                self.io_error = Some(format!("PTY resize error: {error}"));
            }
            self.terminal_size = terminal_size;
        }

        let target_size = vec2(columns as f32 * cell_width, rows as f32 * row_height);
        let (terminal_rect, response) =
            ui.allocate_exact_size(target_size, Sense::click_and_drag());
        if response.clicked() || response.drag_started() {
            // Clicking the terminal returns keyboard ownership to the shell;
            // a previously focused egui button must not react to Space/Enter.
            let focused = ui.ctx().memory(|m| m.focused());
            if let Some(id) = focused {
                ui.ctx().memory_mut(|m| m.surrender_focus(id));
            }
        }
        let local = !self.backend.mode().intersects(TermMode::MOUSE_MODE)
            || ui.input(|i| i.modifiers.shift);
        if local || response.context_menu_opened() {
            response.context_menu(|ui| workspace::menu(ui, false, action));
        }

        let view = TerminalView {
            columns,
            rows,
            cell_width,
            row_height,
            font_size: self.font_size,
            origin: terminal_rect.min,
        };
        if enabled && active && self.pending.is_none() {
            if let Err(error) = self.mouse.handle(&response, &view, &mut self.backend) {
                self.io_error = Some(error.to_string());
            }
        }
        draw_terminal_cached(
            ui,
            &self.backend,
            &view,
            self.scheme,
            &mut self.render_cache.borrow_mut(),
        );
    }
}
