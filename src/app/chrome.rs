use super::*;
use alacritty_terminal::grid::Dimensions;
use egui::{vec2, Align, Align2, Frame, Layout, Panel, ScrollArea, Stroke};
pub(super) const MINT: Color32 = Color32::from_rgb(97, 222, 193);
const ACCENT: Color32 = Color32::from_rgb(156, 180, 255);
const MUTED: Color32 = Color32::from_rgb(147, 157, 184);
const TILE: Color32 = Color32::from_rgb(39, 47, 68);

pub(super) fn hooks(ctx: &egui::Context, p: &Preferences) {
    p.bindings.publish(ctx);
    // Battery Saver сокращает историю ТОЛЬКО новых панелей и только по
    // явной настройке пользователя — существующая история не усекается.
    let scrollback = if p.appearance.performance == crate::session::PerformanceMode::BatterySaver
        && p.appearance.battery_saver_scrollback
    {
        p.appearance.scrollback.min(2000)
    } else {
        p.appearance.scrollback
    };
    ctx.data_mut(|d| d.insert_temp(egui::Id::unique("scrollback"), scrollback));
    ctx.data_mut(|d| d.insert_temp(egui::Id::unique("disable_hooks"), !p.appearance.hooks));
    crate::app::management::set_performance_mode(p.appearance.performance);
}

fn glyph(ui: &Ui, a: Action, center: egui::Pos2, color: Color32) {
    let p = ui.painter();
    let at = |x: i8, y: i8| center + vec2(x as f32, y as f32);
    let st = Stroke::new(1.55, color);
    let line = |x, y, u, v| {
        p.line_segment([at(x, y), at(u, v)], st);
    };
    let rect = |x, y, u, v| {
        p.rect_stroke(
            egui::Rect::from_two_pos(at(x, y), at(u, v)),
            2,
            st,
            egui::StrokeKind::Middle,
        );
    };
    let ring = |x, y, r| {
        p.circle_stroke(at(x, y), r, st);
    };
    match a {
        Find => {
            ring(-2, -2, 5.);
            line(2, 2, 7, 7)
        }
        New => {
            line(-6, 0, 6, 0);
            line(0, -6, 0, 6)
        }
        Right | Down | Sidebar => {
            rect(-8, -6, 8, 6);
            match a {
                Down => line(-8, 0, 8, 0),
                Right => line(0, -6, 0, 6),
                _ => line(-3, -6, -3, 6),
            }
        }
        Blocks | Daemon => {
            rect(-7, -7, 7, -1);
            rect(-7, 1, 7, 7);
            if a == Daemon {
                line(-4, -4, -2, -4);
                line(-4, 4, -2, 4)
            }
        }
        Tasks => {
            ring(0, 0, 7.);
            line(0, -4, 0, 0);
            line(0, 0, 4, 2)
        }
        Ssh => {
            ring(0, 0, 7.);
            line(-7, 0, 7, 0);
            line(0, -7, -3, 0);
            line(-3, 0, 0, 7);
            line(0, -7, 3, 0);
            line(3, 0, 0, 7)
        }
        Settings => {
            line(-7, -4, -4, -4);
            ring(-2, -4, 2.);
            line(0, -4, 7, -4);
            line(-7, 4, 0, 4);
            ring(2, 4, 2.);
            line(4, 4, 7, 4)
        }
        Save => {
            line(0, -7, 0, 3);
            line(-4, -1, 0, 3);
            line(4, -1, 0, 3);
            line(-6, 7, 6, 7)
        }
        Broadcast => {
            ring(0, 0, 2.);
            ring(0, 0, 6.)
        }
        Custom => {
            line(-3, -5, -7, 0);
            line(-7, 0, -3, 5);
            line(3, -5, 7, 0);
            line(7, 0, 3, 5);
            line(1, -6, -1, 6)
        }
        Projects => {
            rect(-8, -5, 8, 6);
            line(-6, -7, -1, -7);
            line(-1, -7, 1, -5);
            line(-8, -1, 8, -1)
        }
        Spaces => {
            for x in [-7, 1] {
                for y in [-7, 1] {
                    rect(x, y, x + 6, y + 6)
                }
            }
        }
        Isolate => {
            for x in [-7, 7] {
                line(0, -8, x, -4);
                line(x, -4, 0, 0);
                line(x, -4, x, 4);
                line(x, 4, 0, 8)
            }
            line(0, 0, 0, 8)
        }
        _ => {
            line(-6, -5, -1, 0);
            line(-1, 0, -6, 5);
            line(0, 5, 6, 5);
            if a == Profiles {
                rect(-9, -8, 9, 8)
            }
        }
    }
}
fn button(ui: &mut Ui, a: Action, label: &str, active: bool, action: &mut Option<Action>) {
    let compact = label.is_empty();
    let (r, response) = ui.allocate_exact_size(
        vec2(
            if compact { 27. } else { ui.available_width() },
            if compact { 28. } else { 32. },
        ),
        Sense::click(),
    );
    if active || response.hovered() {
        ui.painter().rect_filled(r, 6, TILE);
    }
    let color = if active {
        ACCENT
    } else if response.hovered() {
        Color32::WHITE
    } else {
        colors::FOREGROUND
    };
    glyph(
        ui,
        a,
        if compact {
            r.center()
        } else {
            r.left_center() + vec2(16., 0.)
        },
        if active { ACCENT } else { MUTED },
    );
    if !compact {
        ui.painter_at(r).text(
            r.left_center() + vec2(34., 0.),
            Align2::LEFT_CENTER,
            label,
            FontId::proportional(14.),
            color,
        );
    }
    let key = crate::shortcuts::hint(ui, a);
    let (_, title, _, _) = COMMANDS.iter().find(|c| c.0 == a).unwrap();
    if response.on_hover_text(format!("{title}   {key}")).clicked() {
        *action = Some(a)
    }
}
pub(super) fn icon_button(ui: &mut Ui, a: Action, action: &mut Option<Action>) {
    button(ui, a, "", false, action)
}
fn section(ui: &mut Ui, name: &str) {
    ui.add_space(12.);
    ui.label(
        RichText::new(format!("  {name}"))
            .size(10.)
            .strong()
            .color(MUTED),
    );
    ui.add_space(3.);
}
impl TerminalApp {
    pub(super) fn chrome(&mut self, ui: &mut Ui, action: &mut Option<Action>) {
        let wide = ui.available_width() >= if self.extras.blocks { 910. } else { 670. };
        if self.extras.prefs.appearance.sidebar && !wide {
            Panel::left("compact")
                .exact_size(43.)
                .resizable(false)
                .show(ui, |ui| {
                    ScrollArea::vertical().show(ui, |ui| {
                        for a in [
                            Palette, Projects, Spaces, Find, Blocks, Tasks, Ssh, Custom, Keys,
                            Tunnels, Logs, Isolate, Profiles, Broadcast, Save, Daemon, Settings,
                        ] {
                            icon_button(ui, a, action)
                        }
                    });
                });
        }
        if self.extras.prefs.appearance.sidebar && wide {
            Panel::left("navigation")
                .exact_size(202.)
                .resizable(false)
                .frame(
                    Frame::NONE
                        .fill(Color32::from_rgb(21, 24, 33))
                        .inner_margin(10),
                )
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 2.;
                    ui.horizontal(|ui| {
                        ui.set_height(38.);
                        let (r, _) = ui.allocate_exact_size(vec2(29., 27.), Sense::hover());
                        ui.painter().rect_filled(r, 7, MINT);
                        glyph(ui, Palette, r.center(), colors::BACKGROUND);
                        ui.label(RichText::new("0xTerm").size(21.).strong());
                    });
                    ui.add_space(7.);
                    ui.with_layout(Layout::bottom_up(Align::Min), |ui| {
                        button(ui, Settings, "Настройки", false, action);
                        ui.separator();
                        ui.with_layout(Layout::top_down(Align::Min), |ui| {
                            ScrollArea::vertical()
                                .auto_shrink([false, false])
                                .show(ui, |ui| {
                                    button(ui, Palette, "Палитра команд", false, action);
                                    button(ui, Projects, "Проекты", false, action);
                                    section(ui, "ПРОСТРАНСТВА");
                                    let groups = self.space_groups();
                                    for (i, g) in groups.iter().enumerate() {
                                        let mut click = None;
                                        button(ui, Spaces, &g.name, i == 0, &mut click);
                                        if click.is_some() {
                                            if i == 0 {
                                                *action = Some(Spaces)
                                            } else {
                                                self.switch_space(i - 1);
                                            }
                                        }
                                    }
                                    button(ui, Spaces, "Управление…", false, action);
                                    section(ui, "ИНСТРУМЕНТЫ");
                                    for (a, text) in [
                                        (Ssh, "SSH Hosts"),
                                        (Custom, "Snippets"),
                                        (Keys, "SSH Keys"),
                                        (Tunnels, "Port Forwarding"),
                                        (Find, "Поиск по выводу"),
                                        (Blocks, "Command Blocks"),
                                        (Tasks, "Background Tasks"),
                                        (Logs, "Logs & Diagnostics"),
                                        (Isolate, "Containers"),
                                        (Profiles, "Shells"),
                                        (Broadcast, "Broadcast"),
                                    ] {
                                        let active = match a {
                                            Find => self.tab().pane().backend.search.open,
                                            Blocks => self.extras.blocks,
                                            Broadcast => self.extras.live,
                                            _ => false,
                                        };
                                        button(ui, a, text, active, action);
                                    }
                                    section(ui, "СЕССИЯ");
                                    button(ui, Save, "Сохранить", false, action);
                                    button(ui, Daemon, "Демон", false, action);
                                });
                        });
                    });
                });
        }
        if self.extras.prefs.appearance.status || self.extras.live || !self.extras.notice.is_empty()
        {
            Panel::bottom("status").exact_size(29.).show(ui, |ui| {
                ui.horizontal_centered(|ui| {
                    if self.extras.live
                        && ui
                            .button(RichText::new("● Стоп трансляции").color(Color32::LIGHT_RED))
                            .clicked()
                    {
                        self.stop_live()
                    }
                    if !self.extras.notice.is_empty() {
                        if ui.small_button("×").clicked() {
                            self.extras.notice.clear()
                        }
                        ui.add(egui::Label::new(&self.extras.notice).truncate())
                            .on_hover_text(&self.extras.notice);
                        return;
                    }
                    let p = self.tab().pane();
                    let size = p.backend.with_term(|t| {
                        format!(
                            "{} × {}   ·   {} px",
                            t.columns(),
                            t.screen_lines(),
                            p.font_size
                        )
                    });
                    if p.process_status.is_none() {
                        ui.colored_label(MINT, "●");
                    }
                    ui.label(RichText::new(size).size(12.).color(MUTED));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui
                            .link(format!(
                                "Палитра   {}",
                                self.extras.prefs.bindings.label(Palette)
                            ))
                            .clicked()
                        {
                            *action = Some(Palette)
                        }
                        ui.separator();
                        if ui.link(&self.extras.spaces.name).clicked() {
                            *action = Some(Spaces)
                        }
                    });
                })
            });
        }
        if self.extras.blocks {
            self.blocks_panel(ui, action)
        }
    }
    fn blocks_panel(&mut self, ui: &mut Ui, action: &mut Option<Action>) {
        let max = ui.available_width() * 0.49;
        Panel::right("blocks")
            .resizable(true)
            .default_size(314.)
            .size_range(190.0..=max)
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Command Blocks").size(16.).strong());
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui.button("×").clicked() {
                            *action = Some(Blocks)
                        }
                    });
                });
                let p = self.tab().pane();
                let history = p.backend.blocks.clone();
                let items = history.lock().unwrap().items.clone();
                ui.horizontal(|ui| {
                    if ui
                        .small_button("Очистить")
                        .on_hover_text("Скрыть историю в этом окне до переподключения")
                        .clicked()
                    {
                        history.lock().unwrap().items.clear();
                    }
                    ui.add(egui::Label::new(format!("{} · {}", p.name, items.len())).truncate());
                });
                ui.separator();
                if items.is_empty() {
                    ui.add_space(16.);
                    ui.strong("Здесь появятся команды");
                    ui.label("Запустите команду в новой вкладке Bash, Zsh, Fish или PowerShell.");
                    if ui.button("Открыть оболочки").clicked() {
                        *action = Some(Profiles)
                    }
                }
                ScrollArea::vertical()
                    .id_salt(("blocks", p.id))
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        for (i, b) in items.iter().enumerate() {
                            Frame::NONE
                                .fill(colors::BACKGROUND)
                                .corner_radius(7)
                                .inner_margin(10)
                                .show(ui, |ui| {
                                    ui.set_width(ui.available_width());
                                    let (color, status) = match b.exit {
                                        Some(0) => (MINT, "✓  0".into()),
                                        Some(n) => (Color32::LIGHT_RED, format!("×  {n}")),
                                        None if !b.done && p.process_status.is_none() => {
                                            (ACCENT, "В работе".into())
                                        }
                                        _ => (MUTED, "Завершено".into()),
                                    };
                                    ui.horizontal(|ui| {
                                        ui.colored_label(color, status);
                                        if let Some(t) = b.elapsed {
                                            ui.small(format!("{t:.2} с"));
                                        }
                                    });
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(&b.command)
                                                .monospace()
                                                .color(colors::BRIGHT_FOREGROUND),
                                        )
                                        .wrap()
                                        .selectable(true),
                                    );
                                    if !b.output.is_empty() {
                                        egui::CollapsingHeader::new("Вывод")
                                            .id_salt((p.id, items.len() - i, &b.command))
                                            .default_open(i == 0)
                                            .show(ui, |ui| {
                                                ui.add(
                                                    egui::Label::new(
                                                        RichText::new(b.output.trim_end())
                                                            .monospace()
                                                            .size(12.),
                                                    )
                                                    .wrap()
                                                    .selectable(true),
                                                );
                                                if b.truncated {
                                                    ui.small("Вывод сокращён");
                                                }
                                            });
                                    }
                                    ui.horizontal_wrapped(|ui| {
                                        if ui
                                            .small_button("Копировать")
                                            .on_hover_text("Копировать команду")
                                            .clicked()
                                        {
                                            ui.ctx().copy_text(b.command.clone())
                                        }
                                        if !b.output.is_empty()
                                            && ui
                                                .small_button("Вывод")
                                                .on_hover_text("Копировать вывод")
                                                .clicked()
                                        {
                                            ui.ctx().copy_text(b.output.clone())
                                        }
                                        if ui.small_button("Вставить…").clicked() {
                                            p.pending = Some(crate::input::clean_paste(&b.command))
                                        }
                                    });
                                });
                            ui.add_space(5.);
                        }
                    });
            });
    }

    pub(super) fn settings(&mut self, ctx: &egui::Context, mut d: Dialog) -> Option<Action> {
        use colors::Scheme::*;
        let mut save = false;
        let mut close = false;
        let mut next = None;
        let pref = &mut self.extras.draft;
        let dialog=egui::Modal::new(egui::Id::unique("settings")).show(ctx,|ui|{
            ui.set_width((ctx.content_rect().width()-60.).min(556.));
            ui.heading("Центр настроек");
            ui.add_space(6.);
            ui.horizontal_wrapped(|ui|{
                for (i,name) in ["Оформление","Терминал","Сочетания клавиш"].iter().enumerate(){
                    ui.selectable_value(&mut d.index,i,*name);
                }
            });
            ui.separator();
            ScrollArea::vertical().max_height((ctx.content_rect().height()-185.).clamp(90.,360.)).show(ui,|ui|{
                ui.set_min_height(244.);
                let a=&mut pref.appearance;
                match d.index{
                    0=>{
                        section(ui,"ЦВЕТА ТЕРМИНАЛА");
                        ui.horizontal_wrapped(|ui|{
                            for (s,name) in [(Midnight,"Midnight"),(Forest,"Forest"),(Ocean,"Ocean"),(Amber,"Amber")]{
                                let (bg,fg)=s.palette();
                                let stroke=Stroke::new(1.,if s==pref.theme{ACCENT}else{TILE});
                                if ui.add(egui::Button::new(RichText::new(name).color(fg)).fill(bg).stroke(stroke).min_size(vec2(90.,32.))).clicked(){pref.theme=s}
                            }
                        });
                        ui.add_space(8.);
                        let (bg,fg)=pref.theme.palette();
                        Frame::NONE.fill(bg).inner_margin(12).corner_radius(6).show(ui,|ui|{
                            ui.set_width(ui.available_width());
                            ui.label(RichText::new("~/xTerm  ❯ cargo test").font(FontId::monospace(a.font.clamp(8,32) as f32)).color(fg));
                        });
                        ui.add(egui::Slider::new(&mut a.font,8..=32).text("Размер шрифта"));
                        ui.checkbox(&mut a.sidebar,"Боковая панель");
                        ui.checkbox(&mut a.status,"Строка состояния");
                        ui.horizontal_wrapped(|ui| {
                            ui.label("UI theme");
                            ui.selectable_value(&mut a.theme_mode, session::ThemeMode::Dark, "Dark");
                            ui.selectable_value(&mut a.theme_mode, session::ThemeMode::System, "System");
                            ui.selectable_value(&mut a.theme_mode, session::ThemeMode::Light, "Light");
                            ui.label("Density");
                            ui.selectable_value(&mut a.density, session::Density::Comfortable, "Comfortable");
                            ui.selectable_value(&mut a.density, session::Density::Compact, "Compact");
                        });
                        ui.horizontal_wrapped(|ui| {
                            ui.label("Performance");
                            egui::ComboBox::from_id_salt("perf-mode").selected_text(format!("{:?}", a.performance)).show_ui(ui, |ui| {
                                for m in [session::PerformanceMode::Automatic, session::PerformanceMode::Maximum, session::PerformanceMode::Balanced, session::PerformanceMode::BatterySaver, session::PerformanceMode::Compatibility] {
                                    ui.selectable_value(&mut a.performance, m, format!("{m:?}"));
                                }
                            });
                        });
                        ui.small("Automatic adapts alert polling to battery/Remote Desktop; Compatibility prefers wgpu; Battery Saver slows background polling to reduce wakeups.");
                        if a.performance == session::PerformanceMode::BatterySaver {
                            ui.checkbox(&mut a.battery_saver_scrollback, "Battery Saver: limit history of NEW panes to 2000 lines (existing history is never truncated)");
                        }
                    }
                    1=>{
                        section(ui,"ВВОД И ИСТОРИЯ");
                        ui.add(egui::Slider::new(&mut a.scrollback,100..=10000).logarithmic(true).text("Строк истории в новых панелях"));
                        ui.checkbox(&mut a.confirm,"Подтверждать каждую вставку");
                        ui.checkbox(&mut a.hooks,"Маркеры Command Blocks для Bash, Zsh, Fish и PowerShell");
                        ui.checkbox(&mut a.snippet_confirm,"Confirm snippet Run when multiline");
                        ui.small("Команды и вывод видны в истории панели. При переподключении блоки собираются заново из буфера демона.");
                        section(ui,"ОТКРЫТЬ ПОСЛЕ СОХРАНЕНИЯ");
                        for (a,label) in [(Prompt,"Настроить приглашение"),(Profiles,"Профили оболочек"),(Custom,"Сниппеты")]{
                            if ui.link(label).clicked(){next=Some(a);save=true}
                        }
                    }
                    _=>pref.bindings.editor(ui, &mut self.extras.capture, &mut d.error, &mut self.extras.shortcut_search, &mut self.extras.shortcut_import),
                }
            });
            ui.separator();
            if !d.error.is_empty(){ui.colored_label(Color32::LIGHT_RED,&d.error);}
            ui.with_layout(Layout::right_to_left(Align::Center),|ui|{
                save|=ui.button("Сохранить").clicked();
                close=ui.button("Отмена").clicked();
                if ui.button("По умолчанию").clicked(){if d.index==2{pref.bindings=Default::default();self.extras.capture=None;d.error.clear();}else{pref.appearance=Default::default();pref.theme=Default::default();}}
            });
        });
        let should_close = dialog.should_close();
        if save || close || should_close {
            self.extras.capture = None;
        }
        if save {
            match self.save_prefs(self.extras.draft.clone()) {
                Ok(()) => {
                    hooks(ctx, &self.extras.prefs);
                    super::configure_style(
                        ctx,
                        self.extras.prefs.appearance.theme_mode,
                        self.extras.prefs.appearance.density,
                    );
                    return next;
                }
                Err(e) => d.error = e.to_string(),
            }
        }
        if !close && !should_close {
            self.dialog = Some(d)
        }
        None
    }
}
