//! Shared layout and UI primitives for every 0xTerm workspace.
//! Styling and layout stay separate from screen logic: screens compose these
//! primitives, primitives read tokens from `design`.
use super::*;
use egui::{vec2, Frame, Stroke};

/// Re-assert the global design scale after a modal or nested container changed
/// the local style. Preserves the user's compact density choice.
pub fn style(ui: &mut Ui) {
    let dark = ui.visuals().dark_mode;
    let compact = ui.spacing().interact_size.y <= 29.;
    let mut s = ui.style().as_ref().clone();
    let theme = ui.ctx().data(|d| {
        d.get_temp::<session::AppTheme>(egui::Id::unique("0xterm-app-theme"))
            .unwrap_or_default()
    });
    let accent = ui.ctx().data(|d| {
        d.get_temp::<Option<u32>>(egui::Id::unique("0xterm-custom-accent"))
            .unwrap_or(None)
    });
    design::style_for(&mut s, dark, compact, theme, accent);
    // Apply dynamic material tokens (Liquid Glass translucency/highlights) to
    // windows, menus and dialogs as well as custom-painted panels.
    let glass = design::glass_active(ui.ctx());
    if glass {
        let ink = design::Ink::of(ui);
        s.visuals.window_fill = ink.raised;
        s.visuals.window_stroke = egui::Stroke::new(1., ink.border_strong);
        s.visuals.panel_fill = Color32::TRANSPARENT;
        s.visuals.window_corner_radius = 16.into();
        s.visuals.menu_corner_radius = 12.into();
        s.visuals.window_shadow = egui::epaint::Shadow {
            offset: [0, 8],
            blur: 28,
            spread: 0,
            color: if dark {
                Color32::from_rgba_unmultiplied(0, 0, 0, 140)
            } else {
                Color32::from_rgba_unmultiplied(30, 50, 80, 40)
            },
        };
    }
    ui.set_style(s);
    design::ensure_fonts(ui.ctx());
}

pub fn blue(ui: &Ui) -> Color32 {
    design::Ink::of(ui).link
}
/// Primary action: solid signal teal with a readable on-primary label.
pub fn primary_ui(ui: &Ui, label: &str) -> egui::Button<'static> {
    design::primary_button(ui, label)
}

/// Raised inspector/card (`raised = true`) or page-attached list panel.
pub fn panel(ui: &Ui, raised: bool) -> Frame {
    design::panel_frame(ui, raised)
}

/// Station header: route tile, station code/line kicker and page title.
pub fn page_header(ui: &mut Ui, kind: Action, title: &str, right: impl FnOnce(&mut Ui)) {
    let ink = design::Ink::of(ui);
    let dark = ui.visuals().dark_mode;
    let route = design::route(kind);
    let color = route.color(dark);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 12.;
        // The page action (← Terminal / Esc) lives on the far left so the
        // primary exit control sits at the screen edge on every workspace.
        right(ui);
        let (rect, _) = ui.allocate_exact_size(vec2(40., 40.), Sense::hover());
        let tint = if dark {
            ink.surface.lerp_to_gamma(color, 0.20)
        } else {
            ink.surface.lerp_to_gamma(color, 0.14)
        };
        let painter = ui.painter();
        painter.rect_filled(rect, 11, tint);
        painter.rect_stroke(
            rect,
            11,
            Stroke::new(1.25, color.gamma_multiply(if dark { 0.9 } else { 0.75 })),
            egui::StrokeKind::Inside,
        );
        chrome::glyph(ui, kind, rect.center(), color);
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 1.;
            design::kicker_text(ui, &format!("{} / {}", route.code, route.name), color);
            ui.label(
                RichText::new(title)
                    .font(design::display(design::TITLE))
                    .color(ink.text),
            );
        });
    });
}

/// Transit-style rule under the station header: quiet border with a short
/// route-colour segment starting at the left edge.
pub fn route_rule(ui: &mut Ui, kind: Action) {
    let ink = design::Ink::of(ui);
    let color = design::route(kind).color_ui(ui);
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 2.), Sense::hover());
    ui.painter().rect_filled(
        egui::Rect::from_min_max(
            egui::pos2(rect.min.x, rect.center().y - 0.5),
            egui::pos2(rect.max.x, rect.center().y + 0.5),
        ),
        0,
        ink.border,
    );
    ui.painter()
        .rect_filled(egui::Rect::from_min_size(rect.min, vec2(64., 2.)), 1, color);
}

pub fn section(ui: &mut Ui, title: &str) {
    let ink = design::Ink::of(ui);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.;
        let (bar, _) = ui.allocate_exact_size(vec2(3., 15.), Sense::hover());
        ui.painter().rect_filled(bar, 1.5, ink.accent);
        ui.label(
            RichText::new(title)
                .font(design::display(design::SECTION))
                .color(ink.text),
        );
    });
}
pub fn caption(ui: &mut Ui, text: &str) {
    ui.label(
        RichText::new(text)
            .size(design::SMALL)
            .color(design::Ink::of(ui).subtle),
    );
}
pub fn property(ui: &mut Ui, label: &str, value: &str, mono: bool) {
    let p = design::Ink::of(ui);
    let mut job = egui::text::LayoutJob::simple_singleline(
        label.to_uppercase(),
        design::mono(design::KICKER),
        p.subtle,
    );
    if let Some(s) = job.sections.first_mut() {
        s.format.extra_letter_spacing = 0.8;
    }
    ui.add(egui::Label::new(job).selectable(false));
    let width = ui.available_width().max(80.);
    let font = if mono {
        design::mono(design::MONO)
    } else {
        design::body(design::BODY)
    };
    let mut job = egui::text::LayoutJob::simple(value.to_owned(), font, p.text, width);
    job.wrap = egui::text::TextWrapping::wrap_at_width(width);
    ui.add(egui::Label::new(job).selectable(true));
}
pub fn field(ui: &mut Ui, label: &str, value: &mut String, secret: bool) {
    let p = design::Ink::of(ui);
    caption(ui, label);
    ui.add(
        egui::TextEdit::singleline(value)
            .password(secret)
            .desired_width(ui.available_width())
            .background_color(p.field)
            .margin(egui::Margin::symmetric(10, 8)),
    );
}
/// Two-column workspace that stacks when the available width falls below the
/// threshold. `ratio` is the share reserved for the left column.
pub fn pair(ui: &mut Ui, ratio: f32, mut content: impl FnMut(&mut Ui, bool)) {
    let width = ui.available_width();
    let gap = 16.;
    let split = width >= if ratio < 0.45 { 660. } else { 720. };
    let left = ((width - gap) * ratio).round();
    let mut draw = |ui: &mut Ui| {
        ui.spacing_mut().item_spacing.x = gap;
        for right in [false, true] {
            let w = if !split {
                width
            } else if right {
                width - left - gap
            } else {
                left
            };
            ui.vertical(|ui| {
                ui.set_width(w);
                ui.spacing_mut().item_spacing.x = 10.;
                content(ui, right);
            });
        }
    };
    if split {
        ui.horizontal_top(draw);
    } else {
        ui.scope(|ui| draw(ui));
    }
}

/// Segmented tab control: one bordered track, selected segment lifted with a
/// primary keyline. Replaces pill-shaped toggles.
pub fn tabs<T: PartialEq + Clone>(ui: &mut Ui, current: &mut T, options: &[(T, &str)]) -> bool {
    let p = design::Ink::of(ui);
    let mut changed = false;
    Frame::NONE
        .fill(p.control)
        .stroke(Stroke::new(1., p.border))
        .corner_radius(design::RADIUS_CONTROL)
        .inner_margin(egui::Margin::same(3))
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing = vec2(2., 0.);
            ui.horizontal(|ui| {
                for (value, label) in options {
                    let active = *current == *value;
                    let text = RichText::new(*label).size(design::META).color(if active {
                        p.text
                    } else {
                        p.muted
                    });
                    let b = egui::Button::new(text)
                        .fill(if active {
                            p.surface
                        } else {
                            Color32::TRANSPARENT
                        })
                        .stroke(if active {
                            Stroke::new(1., p.border_strong)
                        } else {
                            Stroke::NONE
                        })
                        .corner_radius(design::RADIUS_CONTROL - 2)
                        .min_size(vec2(0., 28.));
                    let r = ui.add(b);
                    if active {
                        ui.painter().rect_filled(
                            egui::Rect::from_min_size(
                                egui::pos2(r.rect.left() + 8., r.rect.bottom() - 2.5),
                                vec2(r.rect.width() - 16., 2.),
                            ),
                            1.,
                            p.primary,
                        );
                    }
                    if r.clicked() && !active {
                        *current = value.clone();
                        changed = true;
                    }
                }
            });
        });
    changed
}

/// A quiet list row: title, secondary line, selection tint and focus ring.
pub fn row(ui: &mut Ui, selected: bool, name: &str, detail: &str) -> egui::Response {
    let p = design::Ink::of(ui);
    let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), 58.), Sense::click());
    let fill = if selected {
        p.selected
    } else if r.hovered() {
        p.hover
    } else {
        Color32::TRANSPARENT
    };
    let painter = ui.painter();
    painter.rect_filled(rect, design::RADIUS_CONTROL, fill);
    if selected {
        let bar = egui::Rect::from_min_size(rect.min + vec2(0., 9.), vec2(3., rect.height() - 18.));
        painter.rect_filled(bar, 2, p.primary);
    }
    if r.has_focus() {
        painter.rect_stroke(
            rect,
            design::RADIUS_CONTROL,
            Stroke::new(2., p.link),
            egui::StrokeKind::Inside,
        );
    }
    let mut name_job =
        egui::text::LayoutJob::simple_singleline(name.to_owned(), design::display(15.5), p.text);
    name_job.wrap = egui::text::TextWrapping::truncate_at_width(rect.width() - 24.);
    let galley = ui.painter().fonts_mut(|f| f.layout_job(name_job));
    painter.galley(rect.min + vec2(12., 9.), galley, p.text);
    let mut detail_job =
        egui::text::LayoutJob::simple_singleline(detail.to_owned(), design::mono(12.), p.muted);
    detail_job.wrap = egui::text::TextWrapping::truncate_at_width(rect.width() - 24.);
    let galley = ui.painter().fonts_mut(|f| f.layout_job(detail_job));
    painter.galley(rect.min + vec2(12., 31.), galley, p.muted);
    r.widget_info(|| {
        egui::WidgetInfo::selected(egui::Role::ListBoxOption, ui.is_enabled(), selected, name)
    });
    r.on_hover_text(format!("{name}\n{detail}"))
}

/// Small status dot with a label in a semantic tone.
pub fn status(ui: &mut Ui, label: &str, color: Color32) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 7.;
        let (rect, _) = ui.allocate_exact_size(vec2(9., 9.), Sense::hover());
        ui.painter().circle_filled(rect.center(), 4., color);
        ui.painter().circle_stroke(
            rect.center(),
            4.5,
            Stroke::new(1., color.gamma_multiply(0.35)),
        );
        ui.label(RichText::new(label).size(design::META).color(color));
    });
}

/// Small metric tile for dashboard-style management views.
pub fn metric(ui: &mut Ui, label: &str, value: &str, color: Color32) {
    let p = design::Ink::of(ui);
    Frame::NONE
        .fill(p.card)
        .stroke(Stroke::new(1., p.border))
        .corner_radius(design::RADIUS_PANEL)
        .inner_margin(12)
        .show(ui, |ui| {
            ui.set_min_width(130.);
            design::kicker_text(ui, label, color);
            ui.label(
                RichText::new(value)
                    .font(design::display(19.))
                    .color(p.text),
            );
        });
}

/// Constrain long forms to a readable measure while the surrounding panel
/// still spans its full column.
pub fn form(ui: &mut Ui, max: f32, add: impl FnOnce(&mut Ui)) {
    let width = ui.available_width().min(max).max(120.);
    ui.allocate_ui_with_layout(
        vec2(width, 0.),
        egui::Layout::top_down(egui::Align::Min),
        |ui| {
            ui.set_width(width);
            add(ui);
        },
    );
}

/// Standard action bar: primary action first, secondary beside it, and an
/// optional right-aligned quiet note. Keeps action hierarchy identical.
pub fn actions(ui: &mut Ui, content: impl FnOnce(&mut Ui)) {
    ui.add_space(4.);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(8., 8.);
        content(ui);
    });
}
