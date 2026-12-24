use super::*;
use alacritty_terminal::grid::Dimensions;
use egui::{vec2, Align, Align2, Color32, Frame, Layout, Panel, RichText, ScrollArea, Stroke};

/// Brand accents kept as named constants for components outside chrome.
/// Restrained electric blue is the single brand accent; teal stays semantic.
pub(super) const SIGNAL: Color32 = Color32::from_rgb(84, 139, 255);

const FONTS: &[(&str, &str)] = &[
    ("Consolas", r"C:\Windows\Fonts\consola.ttf"),
    ("Cascadia Mono", r"C:\Windows\Fonts\CascadiaMono.ttf"),
    ("Courier New", r"C:\Windows\Fonts\cour.ttf"),
    (
        "DejaVu Sans Mono",
        "/usr/share/fonts/truetype/dejavu/DejaVuSansMono.ttf",
    ),
    (
        "DejaVu Sans Mono",
        "/usr/share/fonts/dejavu/DejaVuSansMono.ttf",
    ),
    (
        "Liberation Mono",
        "/usr/share/fonts/truetype/liberation2/LiberationMono-Regular.ttf",
    ),
    (
        "Liberation Mono",
        "/usr/share/fonts/liberation-fonts/LiberationMono-Regular.ttf",
    ),
];
/// Discover installed TrueType/OpenType fonts once. Used for separate UI and
/// terminal font selection on Windows and Linux without hardcoding one host.
pub(super) fn system_fonts() -> &'static Vec<(String, String)> {
    use std::sync::OnceLock;
    static CACHE: OnceLock<Vec<(String, String)>> = OnceLock::new();
    CACHE.get_or_init(|| {
        let mut dirs: Vec<std::path::PathBuf> = Vec::new();
        #[cfg(windows)]
        {
            if let Ok(windir) = std::env::var("WINDIR") {
                dirs.push(std::path::PathBuf::from(windir).join("Fonts"));
            }
            if let Ok(local) = std::env::var("LOCALAPPDATA") {
                dirs.push(
                    std::path::PathBuf::from(local)
                        .join("Microsoft")
                        .join("Windows")
                        .join("Fonts"),
                );
            }
        }
        #[cfg(not(windows))]
        {
            for d in [
                "/usr/share/fonts",
                "/usr/local/share/fonts",
                "/run/host/fonts",
            ] {
                dirs.push(std::path::PathBuf::from(d));
            }
            if let Ok(home) = std::env::var("HOME") {
                dirs.push(std::path::PathBuf::from(&home).join(".local/share/fonts"));
                dirs.push(std::path::PathBuf::from(&home).join(".fonts"));
            }
        }
        let mut found = Vec::new();
        let mut seen = std::collections::BTreeSet::new();
        fn walk(
            dir: &std::path::Path,
            depth: u8,
            found: &mut Vec<(String, String)>,
            seen: &mut std::collections::BTreeSet<String>,
        ) {
            if depth == 0 {
                return;
            }
            let Ok(read) = std::fs::read_dir(dir) else {
                return;
            };
            for entry in read.flatten() {
                let path = entry.path();
                let Ok(meta) = entry.metadata() else {
                    continue;
                };
                if meta.is_dir() {
                    walk(&path, depth - 1, found, seen);
                    continue;
                }
                if !meta.is_file() || meta.len() > 24 * 1024 * 1024 {
                    continue;
                }
                let ext = path
                    .extension()
                    .and_then(|e| e.to_str())
                    .map(|e| e.to_ascii_lowercase());
                if !matches!(ext.as_deref(), Some("ttf") | Some("otf")) {
                    continue;
                }
                let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
                    continue;
                };
                let lower = stem.to_ascii_lowercase();
                if lower.contains("italic") || lower.contains("oblique") {
                    continue;
                }
                let name = stem.replace(['_', '-'], " ");
                if seen.insert(name.to_ascii_lowercase()) {
                    found.push((name, path.to_string_lossy().into_owned()));
                }
            }
        }
        for dir in &dirs {
            walk(dir, 4, &mut found, &mut seen);
        }
        found.sort_by_key(|a| a.0.to_lowercase());
        found
    })
}

pub(super) fn terminal_font_list() -> Vec<(String, String)> {
    let mut list: Vec<(String, String)> = Vec::new();
    list.push(("Fira Code (bundled default)".into(), String::new()));
    for (name, path) in FONTS {
        if std::path::Path::new(path).is_file() {
            list.push(((*name).to_string(), (*path).to_string()));
        }
    }
    for (name, path) in system_fonts() {
        let l = name.to_ascii_lowercase();
        let monospace_like = l.contains("mono")
            || l.contains("code")
            || l.contains("consol")
            || l.contains("cascadia")
            || l.contains("courier")
            || l.contains("hack")
            || l.contains("plex")
            || l.contains("iosevka")
            || l.contains("term");
        if monospace_like && !list.iter().any(|(n, _)| n.eq_ignore_ascii_case(name)) {
            list.push((name.clone(), path.clone()));
        }
    }
    list
}

pub(super) fn hooks(ctx: &egui::Context, p: &Preferences) {
    p.bindings.publish(ctx);
    let mut defs = design::base_fonts();
    // Separate UI font: bundled Carlito by default, or any discovered system font.
    if !p.appearance.ui_font.trim().is_empty() {
        let wanted = p.appearance.ui_font.trim();
        let path = system_fonts()
            .iter()
            .find(|(n, _)| n.eq_ignore_ascii_case(wanted))
            .map(|(_, p)| p.clone())
            .or_else(|| {
                FONTS
                    .iter()
                    .find(|(n, _)| n.eq_ignore_ascii_case(wanted))
                    .map(|(_, p)| (*p).to_string())
            });
        if let Some(path) = path {
            if let Ok(bytes) = std::fs::read(&path) {
                defs.font_data.insert(
                    "0x-ui-custom".into(),
                    egui::FontData::from_owned(bytes).into(),
                );
                if let Some(list) = defs.families.get_mut(&egui::FontFamily::Proportional) {
                    list.insert(0, "0x-ui-custom".into());
                }
                if let Some(list) = defs
                    .families
                    .get_mut(&egui::FontFamily::Name(design::DISPLAY_FAMILY.into()))
                {
                    list.insert(0, "0x-ui-custom".into());
                }
            }
        }
    }
    let mut family = egui::FontFamily::Monospace;
    let chosen = p.appearance.font_family.trim();
    if !chosen.is_empty() {
        let path = terminal_font_list()
            .into_iter()
            .find(|(n, _)| n.eq_ignore_ascii_case(chosen))
            .map(|(_, p)| p)
            .filter(|p| !p.is_empty());
        if let Some(path) = path {
            if let Ok(bytes) = std::fs::read(&path) {
                let name = chosen.to_string();
                let mut fonts = defs.families[&family].clone();
                fonts.insert(0, "0x-term-custom".to_string());
                family = egui::FontFamily::Name(name.clone().into());
                defs.font_data.insert(
                    "0x-term-custom".into(),
                    egui::FontData::from_owned(bytes).into(),
                );
                defs.families.insert(family.clone(), fonts);
            }
        }
    }
    ctx.data_mut(|d| d.insert_temp(egui::Id::unique("terminal-family"), family));
    ctx.set_fonts(defs);
    ctx.data_mut(|d| d.insert_temp(egui::Id::unique("0xterm-base-fonts"), true));
    // Battery Saver reduces history ONLY for new panes and only by explicit
    // setting — existing history is never truncated.
    let scrollback = if p.appearance.performance == crate::session::PerformanceMode::BatterySaver
        && p.appearance.battery_saver_scrollback
    {
        p.appearance.scrollback.min(2000)
    } else {
        p.appearance.scrollback
    };
    ctx.data_mut(|d| d.insert_temp(egui::Id::unique("scrollback"), scrollback));
    ctx.data_mut(|d| d.insert_temp(egui::Id::unique("disable_hooks"), !p.appearance.hooks));
    ctx.data_mut(|d| {
        d.insert_temp(
            egui::Id::unique("semantic-hints"),
            p.appearance.semantic_hints,
        )
    });
    crate::app::management::set_performance_mode(p.appearance.performance);
}

pub(super) fn glyph(ui: &Ui, a: Action, center: egui::Pos2, color: Color32) {
    let p = ui.painter();
    // Snap the icon origin to the device-pixel grid so 1px strokes and
    // right-angle corners stay crisp at 100/125/150/200% scaling.
    let ppp = ui.ctx().pixels_per_point().max(0.1);
    let snap = |v: f32| ((v * ppp).floor() + 0.5) / ppp;
    let center = egui::pos2(snap(center.x), snap(center.y));
    let at = |x: i8, y: i8| center + vec2(x as f32, y as f32);
    let st = Stroke::new(1.68, color);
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
        Logs => {
            rect(-6, -8, 6, 8);
            for y in [-4, 0, 4] {
                line(-3, y, 3, y);
            }
        }
        Update => {
            ring(0, 0, 7.);
            line(0, 4, 0, -4);
            line(0, -4, -3, -1);
            line(0, -4, 3, -1);
        }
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
        Custom | Snippets => {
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
        Keys => {
            ring(-4, -3, 4.);
            line(-1, 0, 6, 7);
            line(3, 4, 6, 1);
            line(5, 6, 8, 3);
        }
        Tunnels => {
            line(-8, -4, 7, -4);
            line(7, -4, 4, -7);
            line(7, -4, 4, -1);
            line(8, 4, -7, 4);
            line(-7, 4, -4, 1);
            line(-7, 4, -4, 7);
        }
        Sftp => {
            rect(-8, -5, 8, 6);
            line(0, -5, 0, 6);
            line(-5, -1, -3, -1);
            line(3, -1, 5, -1);
        }
        Backup => {
            rect(-7, -6, 7, 7);
            line(-7, -2, 7, -2);
            line(-2, 1, 2, 1);
        }
        Isolate | Containers => {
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

fn embedded_texture(
    ctx: &egui::Context,
    key: &str,
    bytes: &'static [u8],
) -> Option<egui::TextureHandle> {
    let id = egui::Id::unique(format!("0xterm-embedded-{key}"));
    if let Some(tex) = ctx.data(|d| d.get_temp::<egui::TextureHandle>(id)) {
        return Some(tex);
    }
    let decoded = image::load_from_memory(bytes).ok()?.to_rgba8();
    let image = egui::ColorImage::from_rgba_unmultiplied(
        [decoded.width() as usize, decoded.height() as usize],
        decoded.as_raw(),
    );
    let texture = ctx.load_texture(key, image, egui::TextureOptions::LINEAR);
    ctx.data_mut(|d| d.insert_temp(id, texture.clone()));
    Some(texture)
}

/// Official application logo (LEFT character head from original.png). Used for
/// executable/window/desktop icons and for Updates / About surfaces.
pub(super) fn brand_mark(ui: &Ui, rect: egui::Rect, _radius: u8) {
    if let Some(tex) = embedded_texture(
        ui.ctx(),
        "0xterm-icon-head",
        include_bytes!("../../assets/icons/0xterm-256.png"),
    ) {
        let p = ui.painter();
        p.image(
            tex.id(),
            rect,
            egui::Rect::from_min_max(egui::pos2(0., 0.), egui::pos2(1., 1.)),
            Color32::WHITE,
        );
    } else {
        // Simple fallback only if decoding were ever to fail.
        let ink = design::Ink::of(ui);
        ui.painter().rect_filled(rect, 10, ink.raised);
        ui.painter().circle_stroke(
            rect.center(),
            rect.width() * 0.28,
            Stroke::new(2., ink.primary),
        );
    }
}

/// Internal application mascot (RIGHT full character from original.png) for
/// the upper-left branding area. Loaded from embedded PNG bytes so it works
/// from any working directory. A restrained midnight glass plate + blue rim
/// keeps the supplied silhouette clearly visible on dark surfaces.
pub(super) fn mascot_mark(ui: &Ui, rect: egui::Rect, radius: u8) {
    let ink = design::Ink::of(ui);
    let dark = ui.visuals().dark_mode;
    let p = ui.painter();
    let blue = Color32::from_rgb(104, 160, 255);
    let base = if dark {
        Color32::from_rgb(22, 33, 54)
    } else {
        Color32::from_rgb(224, 234, 250)
    };
    // Soft drop shape + top-lit plate (no oversized glow).
    p.rect_filled(
        rect.translate(vec2(0., 1.5)),
        radius,
        Color32::from_rgba_unmultiplied(0, 0, 0, if dark { 80 } else { 24 }),
    );
    p.rect_filled(rect, radius, base.lerp_to_gamma(ink.raised, 0.35));
    let top = egui::Rect::from_min_size(
        rect.min + vec2(1., 1.),
        vec2(rect.width() - 2., rect.height() * 0.48),
    );
    p.rect_filled(
        top,
        radius.saturating_sub(1),
        Color32::from_rgba_unmultiplied(255, 255, 255, if dark { 16 } else { 70 }),
    );
    p.rect_stroke(
        rect,
        radius,
        Stroke::new(1.0, ink.border_strong.lerp_to_gamma(blue, 0.45)),
        egui::StrokeKind::Inside,
    );
    p.circle_filled(
        rect.center(),
        rect.width().min(rect.height()) * 0.42,
        blue.gamma_multiply(if dark { 0.13 } else { 0.07 }),
    );
    let target_px = rect.width() * ui.ctx().pixels_per_point();
    let (tex_key, tex_bytes): (&str, &'static [u8]) = if target_px <= 144. {
        (
            "0xterm-mascot-128",
            include_bytes!("../../assets/branding/mascot-128.png"),
        )
    } else {
        (
            "0xterm-mascot-512",
            include_bytes!("../../assets/branding/mascot.png"),
        )
    };
    if let Some(tex) = embedded_texture(ui.ctx(), tex_key, tex_bytes) {
        let s = rect.width().min(rect.height());
        let img_rect =
            egui::Rect::from_center_size(rect.center() + vec2(0., 0.5), vec2(s * 0.94, s * 0.94));
        p.image(
            tex.id(),
            img_rect,
            egui::Rect::from_min_max(egui::pos2(0., 0.), egui::pos2(1., 1.)),
            Color32::WHITE,
        );
    }
}

/// Coherent `0xTerm` wordmark: ASCII digit zero + lowercase x + capital T,
/// one display face, identical baseline, no trailing ornament. `0x` is tinted
/// with the active theme's primary accent and `Term` uses primary text.
pub(super) fn app_wordmark(ui: &mut Ui, ink: design::Ink) {
    let mut job = egui::text::LayoutJob::default();
    let format = |color: Color32| egui::TextFormat {
        font_id: design::display(21.),
        color,
        extra_letter_spacing: 0.1,
        ..Default::default()
    };
    job.append(
        "0x",
        0.0,
        format(
            ink.primary
                .lerp_to_gamma(Color32::from_rgb(132, 188, 255), 0.35),
        ),
    );
    job.append("Term", 0.0, format(ink.text));
    let galley = ui.painter().fonts_mut(|f| f.layout_job(job));
    let w = galley.size().x;
    let (rect, response) = ui.allocate_exact_size(vec2(w, 34.), Sense::hover());
    let pos = egui::pos2(rect.left(), rect.center().y - galley.size().y / 2.);
    ui.painter().galley(pos, galley, ink.text);
    response.on_hover_text("0xTerm");
}

fn button(ui: &mut Ui, a: Action, label: &str, active: bool, action: &mut Option<Action>) {
    let compact = label.is_empty();
    let ink = design::Ink::of(ui);
    let route = design::route(a).color_ui(ui);
    let (row_rect, response) = ui.allocate_exact_size(
        vec2(
            if compact {
                ui.available_width().min(40.)
            } else {
                ui.available_width()
            },
            if compact { 34. } else { 29. },
        ),
        Sense::click(),
    );
    // Collapsed rail: full-width hit/swallow row with the visual pill and
    // icon centered on the rail's exact horizontal centerline.
    let r = if compact {
        egui::Rect::from_center_size(row_rect.center(), vec2(34., 34.))
    } else {
        row_rect
    };
    let hover = design::tween(ui, response.id.with("hover"), response.hovered());
    let selected = design::tween(ui, response.id.with("active"), active);
    let mix = |x: Color32, y: Color32, t: f32| x.lerp_to_gamma(y, t);
    let pill_r = 10;
    if selected > 0.02 && active {
        // Restrained luminous halo behind the selected glass pill.
        ui.painter().rect_filled(
            r.expand(2.5),
            pill_r + 2,
            ink.primary.gamma_multiply(0.09 * selected),
        );
    }
    if hover > 0. || selected > 0. {
        let fill = mix(
            mix(ink.rail, ink.hover, hover * 0.85),
            ink.selected,
            selected,
        );
        ui.painter().rect_filled(r, pill_r, fill);
        if selected > 0.02 {
            // Top-lit glass gradient: a lighter upper half and a thin sheen.
            let top = egui::Rect::from_min_size(
                r.min + vec2(1., 1.),
                vec2(r.width() - 2., r.height() * 0.44),
            );
            ui.painter().rect_filled(
                top,
                pill_r.saturating_sub(1),
                Color32::from_rgba_unmultiplied(255, 255, 255, (16. * selected) as u8),
            );
            ui.painter().rect_stroke(
                r,
                pill_r,
                Stroke::new(
                    1.,
                    ink.primary
                        .lerp_to_gamma(Color32::WHITE, 0.28)
                        .gamma_multiply(0.62 * selected),
                ),
                egui::StrokeKind::Inside,
            );
        }
    }
    if response.has_focus() {
        ui.painter().rect_stroke(
            r,
            pill_r,
            Stroke::new(1.5, ink.primary),
            egui::StrokeKind::Inside,
        );
    }
    let icon_color = mix(
        mix(
            ink.muted.lerp_to_gamma(ink.text, 0.20),
            route,
            if active { 1. } else { 0.50 * hover },
        ),
        ink.primary.lerp_to_gamma(Color32::WHITE, 0.42),
        selected,
    );
    glyph(
        ui,
        a,
        if compact {
            row_rect.center()
        } else {
            r.left_center() + vec2(22., 0.)
        },
        icon_color,
    );
    if !compact {
        ui.painter_at(r).text(
            r.left_center() + vec2(42., 0.),
            Align2::LEFT_CENTER,
            label,
            if active {
                design::display(14.5)
            } else {
                design::body(14.5)
            },
            mix(
                ink.muted.lerp_to_gamma(ink.text, 0.45),
                ink.text,
                hover.max(selected),
            ),
        );
    }
    if response.clicked() {
        *action = Some(a);
    }
    if response.hovered() {
        let key = crate::shortcuts::hint(ui, a);
        let title = if compact {
            page_title(
                a,
                ui.ctx().data(|d| {
                    d.get_temp::<bool>(egui::Id::unique("ui-en"))
                        .unwrap_or(false)
                }),
            )
        } else {
            label
        };
        response.on_hover_text(format!("{title}   {key}"));
    }
}

pub(super) fn icon_button(ui: &mut Ui, a: Action, action: &mut Option<Action>) {
    button(ui, a, "", false, action)
}

fn nav_section(ui: &mut Ui, name: &str) {
    ui.add_space(4.);
    let ink = design::Ink::of(ui);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.;
        design::kicker_text(ui, name, ink.subtle);
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.), Sense::hover());
        ui.painter().hline(
            rect.left()..=rect.right(),
            rect.center().y,
            Stroke::new(1., ink.border),
        );
    });
    ui.add_space(0.);
}

/// Centered short divider used between collapsed-rail icon groups.
fn compact_divider(ui: &mut Ui, ink: design::Ink) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 9.), Sense::hover());
    let cx = rect.center().x;
    ui.painter().hline(
        (cx - 12.)..=(cx + 12.),
        rect.center().y,
        Stroke::new(1., ink.border.gamma_multiply(0.75)),
    );
}

fn palette_trigger(ui: &mut Ui, compact: bool, en: bool, action: &mut Option<Action>) {
    let ink = design::Ink::of(ui);
    if compact {
        let (row, response) =
            ui.allocate_exact_size(vec2(ui.available_width().min(40.), 32.), Sense::click());
        let r = egui::Rect::from_center_size(row.center(), vec2(32., 30.));
        let hover = design::tween(ui, response.id.with("hover"), response.hovered());
        if hover > 0. {
            ui.painter()
                .rect_filled(r, 9, ink.control.lerp_to_gamma(ink.hover, hover));
            ui.painter().rect_stroke(
                r,
                9,
                Stroke::new(1., ink.border.lerp_to_gamma(ink.border_strong, hover)),
                egui::StrokeKind::Inside,
            );
        }
        glyph(
            ui,
            Find,
            row.center(),
            ink.muted.lerp_to_gamma(ink.accent, 0.85 * hover),
        );
        if response.clicked() {
            *action = Some(Palette);
        }
        response.on_hover_text(if en {
            "Command palette"
        } else {
            "Палитра команд"
        });
        return;
    }
    let (r, response) = ui.allocate_exact_size(vec2(ui.available_width(), 34.), Sense::click());
    let hover = design::tween(ui, response.id.with("hover"), response.hovered());
    let fill = if response.hovered() {
        ink.control.lerp_to_gamma(ink.hover, hover * 0.7)
    } else {
        ink.control
    };
    let stroke = if response.hovered() {
        ink.border.lerp_to_gamma(ink.border_strong, hover)
    } else {
        ink.border
    };
    let p = ui.painter();
    p.rect_filled(r, 10, fill);
    let sheen = egui::Rect::from_min_size(
        r.min + vec2(1., 1.),
        vec2(r.width() - 2., r.height() * 0.46),
    );
    p.rect_filled(sheen, 9, Color32::from_rgba_unmultiplied(255, 255, 255, 9));
    p.rect_stroke(r, 10, Stroke::new(1., stroke), egui::StrokeKind::Inside);
    glyph(ui, Find, r.left_center() + vec2(17., 0.), ink.muted);
    let mut label = egui::text::LayoutJob::simple_singleline(
        if en {
            "Command palette".to_owned()
        } else {
            "Палитра команд".to_owned()
        },
        design::body(13.),
        ink.muted,
    );
    label.wrap = egui::text::TextWrapping::truncate_at_width(r.width() - 44.);
    let galley = ui.painter().fonts_mut(|f| f.layout_job(label));
    p.galley(
        egui::pos2(r.left() + 32., r.center().y - galley.size().y / 2.),
        galley,
        ink.muted,
    );
    if response.clicked() {
        *action = Some(Palette);
    }
    let hint = crate::shortcuts::hint(ui, Palette);
    response.on_hover_text(if en {
        format!("Search commands, hosts, tabs and snippets   {hint}")
    } else {
        format!("Поиск команд, хостов, вкладок и сниппетов   {hint}")
    });
}

#[derive(Clone, Copy)]
enum SettingsSection {
    Appearance = 0,
    Interface = 3,
    Terminal = 1,
    System = 4,
    Shortcuts = 2,
    Diagnostics = 5,
}

fn gallery_card_shell(
    ui: &mut Ui,
    width: f32,
    height: f32,
    active: bool,
    hovered: bool,
    fill: Color32,
    ink: design::Ink,
) -> (egui::Rect, egui::Response) {
    let (rect, response) = ui.allocate_exact_size(vec2(width, height), Sense::click());
    let p = ui.painter();
    if active {
        p.rect_filled(rect.expand(2.), 14, ink.primary.gamma_multiply(0.14));
    }
    p.rect_filled(rect, 12, fill);
    p.rect_stroke(
        rect,
        12,
        Stroke::new(
            if active { 2. } else { 1. },
            if active {
                ink.primary
            } else if hovered {
                ink.border_strong
            } else {
                ink.border
            },
        ),
        egui::StrokeKind::Inside,
    );
    (rect, response)
}

fn selected_check(p: &egui::Painter, rect: egui::Rect, active: bool, ink: design::Ink) {
    if !active {
        return;
    }
    let c = rect.right_top() + vec2(-14., 14.);
    p.circle_filled(c, 7., ink.primary);
    p.circle_filled(c, 2.6, Color32::WHITE);
}

fn theme_gallery_card(
    ui: &mut Ui,
    theme: session::AppTheme,
    active: bool,
    en: bool,
    width: f32,
) -> bool {
    let ink = design::Ink::of(ui);
    let p2 = design::Ink::for_theme(theme, theme.dark());
    let height = 166.;
    let (rect, response) = gallery_card_shell(ui, width, height, active, false, p2.card, ink);
    let hovered = response.hovered();
    let p = ui.painter();
    if hovered && !active {
        p.rect_stroke(
            rect,
            12,
            Stroke::new(1., ink.border_strong),
            egui::StrokeKind::Inside,
        );
    }
    // top light sheen
    p.rect_filled(
        egui::Rect::from_min_size(rect.min + vec2(1., 1.), vec2(width - 2., 24.)),
        11,
        Color32::from_rgba_unmultiplied(255, 255, 255, if theme.dark() { 10 } else { 70 }),
    );
    // Miniature application window representing the actual theme tokens.
    let mini = egui::Rect::from_min_size(rect.min + vec2(10., 10.), vec2(width - 20., 96.));
    p.rect_filled(mini, 7, p2.canvas);
    p.rect_stroke(
        mini,
        7,
        Stroke::new(1., p2.border),
        egui::StrokeKind::Inside,
    );
    let bar = egui::Rect::from_min_size(mini.min, vec2(mini.width(), 15.));
    p.rect_filled(bar, 7, p2.rail);
    for (i, c) in [p2.live, p2.warn, p2.danger].iter().enumerate() {
        p.circle_filled(
            egui::pos2(bar.left() + 9. + i as f32 * 6.5, bar.center().y),
            2.0,
            *c,
        );
    }
    p.rect_filled(
        egui::Rect::from_center_size(bar.center(), vec2(38., 4.)),
        2,
        p2.muted.gamma_multiply(0.55),
    );
    let side = egui::Rect::from_min_size(mini.min + vec2(0., 15.), vec2(36., mini.height() - 15.));
    p.rect_filled(side, 0, p2.rail);
    p.rect_filled(
        egui::Rect::from_min_size(side.min + vec2(5., 8.), vec2(26., 9.)),
        3,
        p2.selected,
    );
    p.rect_filled(
        egui::Rect::from_min_size(side.min + vec2(6., 10.5), vec2(3., 4.)),
        1,
        p2.primary,
    );
    for i in 0..3 {
        p.rect_filled(
            egui::Rect::from_min_size(
                side.min + vec2(7., 25. + i as f32 * 10.),
                vec2(22. - i as f32 * 4., 3.),
            ),
            1.5,
            p2.muted.gamma_multiply(0.55),
        );
    }
    let content = egui::Rect::from_min_size(
        mini.min + vec2(42., 22.),
        vec2(mini.width() - 50., mini.height() - 28.),
    );
    p.rect_filled(content, 4, p2.surface);
    p.rect_stroke(
        content,
        4,
        Stroke::new(1., p2.border),
        egui::StrokeKind::Inside,
    );
    // Code-like token rows using actual theme colours.
    let rows: &[(f32, f32, Color32)] = &[
        (7., 34., p2.primary),
        (7., 22., p2.muted),
        (21., 40., p2.accent),
        (13., 30., p2.live),
        (7., 46., p2.text.gamma_multiply(0.78)),
        (15., 26., p2.warn),
        (7., 34., p2.muted),
    ];
    for (i, (x, w, c)) in rows.iter().enumerate() {
        if i >= 6 {
            break;
        }
        p.rect_filled(
            egui::Rect::from_min_size(content.min + vec2(*x, 6. + i as f32 * 9.), vec2(*w, 4.)),
            2,
            *c,
        );
    }
    p.rect_filled(
        egui::Rect::from_min_size(content.max - vec2(32., 16.), vec2(25., 8.)),
        3,
        p2.primary,
    );
    // Name + badge + swatches
    p.text(
        rect.min + vec2(12., 113.),
        Align2::LEFT_TOP,
        theme.label(),
        design::display(13.),
        p2.text,
    );
    p.text(
        rect.right_top() + vec2(-12., 115.),
        Align2::RIGHT_TOP,
        if theme.dark() {
            if en {
                "Dark"
            } else {
                "Тёмная"
            }
        } else if en {
            "Light"
        } else {
            "Светлая"
        },
        design::mono(9.),
        p2.muted,
    );
    for (i, c) in [
        p2.canvas, p2.raised, p2.primary, p2.accent, p2.live, p2.text,
    ]
    .iter()
    .enumerate()
    {
        let x = rect.left() + 12. + i as f32 * 19.;
        p.rect_filled(
            egui::Rect::from_min_size(egui::pos2(x, rect.top() + 139.), vec2(15., 11.)),
            3,
            *c,
        );
    }
    selected_check(p, rect, active, ink);
    response.clicked()
}

fn palette_gallery_card(
    ui: &mut Ui,
    scheme: colors::Scheme,
    active: bool,
    _en: bool,
    width: f32,
) -> bool {
    let ink = design::Ink::of(ui);
    let height = 166.;
    let (rect, response) = gallery_card_shell(ui, width, height, active, false, ink.card, ink);
    let hovered = response.hovered();
    let p = ui.painter();
    if hovered && !active {
        p.rect_stroke(
            rect,
            12,
            Stroke::new(1., ink.border_strong),
            egui::StrokeKind::Inside,
        );
    }
    let (bg, fg) = scheme.palette();
    let ansi = scheme.ansi();
    let a = |i: usize| -> Color32 {
        ansi.map(|x| Color32::from_rgb(x[i].r, x[i].g, x[i].b))
            .unwrap_or(fg.gamma_multiply(0.7))
    };
    let mini = egui::Rect::from_min_size(rect.min + vec2(10., 10.), vec2(width - 20., 100.));
    p.rect_filled(mini, 7, bg);
    p.rect_stroke(
        mini,
        7,
        Stroke::new(1., fg.gamma_multiply(0.18)),
        egui::StrokeKind::Inside,
    );
    let mono = design::mono(8.2);
    let x0 = mini.left() + 8.;
    let line_h = 14.5;
    let y0 = mini.top() + 12.;
    p.text(
        egui::pos2(x0, y0),
        Align2::LEFT_TOP,
        "user@0xTerm:~$",
        mono.clone(),
        a(2),
    );
    p.text(
        egui::pos2(x0 + 70., y0),
        Align2::LEFT_TOP,
        "cargo test",
        mono.clone(),
        fg,
    );
    p.rect_filled(
        egui::Rect::from_min_size(egui::pos2(x0 + 116., y0 + 1.), vec2(5., 9.)),
        1,
        fg,
    );
    p.text(
        egui::pos2(x0, y0 + line_h),
        Align2::LEFT_TOP,
        "running 115 tests",
        mono.clone(),
        fg.gamma_multiply(0.78),
    );
    p.text(
        egui::pos2(x0 + 82., y0 + line_h),
        Align2::LEFT_TOP,
        "ok",
        mono.clone(),
        a(2),
    );
    p.text(
        egui::pos2(x0, y0 + line_h * 2.),
        Align2::LEFT_TOP,
        "error[E0308]:",
        mono.clone(),
        a(1),
    );
    p.text(
        egui::pos2(x0, y0 + line_h * 3.),
        Align2::LEFT_TOP,
        "ssh ops@10.0.0.8",
        mono.clone(),
        a(4),
    );
    p.text(
        egui::pos2(x0, y0 + line_h * 4.),
        Align2::LEFT_TOP,
        "/srv/app",
        mono.clone(),
        a(6),
    );
    p.text(
        egui::pos2(x0 + 48., y0 + line_h * 4.),
        Align2::LEFT_TOP,
        "git:(main)",
        mono,
        a(3),
    );
    // ANSI swatches (8 primary + 8 bright)
    for i in 0..8 {
        let x = rect.left() + 12. + i as f32 * 21.;
        p.rect_filled(
            egui::Rect::from_min_size(egui::pos2(x, rect.top() + 135.), vec2(15., 9.)),
            3,
            a(i),
        );
        p.rect_filled(
            egui::Rect::from_min_size(egui::pos2(x, rect.top() + 146.), vec2(15., 7.)),
            3,
            a(i + 8),
        );
    }
    p.text(
        rect.min + vec2(12., 114.),
        Align2::LEFT_TOP,
        scheme.label(),
        design::display(13.),
        ink.text,
    );
    p.text(
        rect.right_top() + vec2(-12., 116.),
        Align2::RIGHT_TOP,
        "16 ANSI",
        design::mono(9.),
        ink.subtle,
    );
    selected_check(p, rect, active, ink);
    response.clicked()
}

fn settings_card(ui: &mut Ui, add: impl FnOnce(&mut Ui)) {
    let ink = design::Ink::of(ui);
    design::card_frame(ui, ink.card, ink.border, 14).show(ui, |ui| {
        ui.set_width(ui.available_width());
        add(ui);
    });
}

fn pref_row(ui: &mut Ui, title: &str, hint: &str, control: impl FnOnce(&mut Ui)) {
    let ink = design::Ink::of(ui);
    ui.horizontal(|ui| {
        ui.vertical(|ui| {
            ui.set_width((ui.available_width() - 290.).max(170.));
            ui.label(RichText::new(title).size(design::BODY).color(ink.text));
            if !hint.is_empty() {
                ui.label(RichText::new(hint).size(design::SMALL).color(ink.muted));
            }
        });
        ui.with_layout(Layout::right_to_left(Align::Center), control);
    });
}

fn settings_nav(ui: &mut Ui, label: &str, active: bool) -> bool {
    let ink = design::Ink::of(ui);
    let (r, response) = ui.allocate_exact_size(vec2(ui.available_width(), 38.), Sense::click());
    let hover = design::tween(ui, response.id.with("hover"), response.hovered());
    let sel = design::tween(ui, response.id.with("active"), active);
    let fill = ink
        .surface
        .lerp_to_gamma(ink.hover, hover * 0.9)
        .lerp_to_gamma(ink.selected, sel);
    if active || response.hovered() {
        if active {
            ui.painter()
                .rect_filled(r.expand(2.), 12, ink.primary.gamma_multiply(0.08 * sel));
        }
        ui.painter().rect_filled(r, 10, fill);
    }
    if active {
        ui.painter().rect_filled(
            egui::Rect::from_min_size(
                r.min + vec2(1., 1.),
                vec2(r.width() - 2., r.height() * 0.42),
            ),
            9,
            Color32::from_rgba_unmultiplied(255, 255, 255, 12),
        );
        ui.painter().rect_stroke(
            r,
            10,
            Stroke::new(
                1.,
                ink.primary
                    .lerp_to_gamma(Color32::WHITE, 0.28)
                    .gamma_multiply(0.6),
            ),
            egui::StrokeKind::Inside,
        );
    }
    if response.has_focus() {
        ui.painter().rect_stroke(
            r,
            design::RADIUS,
            Stroke::new(1.5, ink.primary),
            egui::StrokeKind::Inside,
        );
    }
    ui.painter_at(r).text(
        r.left_center() + vec2(14., 0.),
        Align2::LEFT_CENTER,
        label,
        if active {
            design::display(14.5)
        } else {
            design::body(14.5)
        },
        ink.text.lerp_to_gamma(ink.muted, 1. - sel.max(hover * 0.7)),
    );
    response.clicked()
}

impl TerminalApp {
    pub(super) fn chrome(&mut self, ui: &mut Ui, action: &mut Option<Action>) {
        let en = self.extras.prefs.appearance.english;
        ui.ctx()
            .data_mut(|d| d.insert_temp(egui::Id::unique("ui-en"), en));
        let ink = design::Ink::of(ui);
        let wide = ui.available_width() >= if self.extras.blocks { 960. } else { 720. };
        if self.extras.prefs.appearance.sidebar {
            let mut expanded = wide && !self.extras.prefs.appearance.compact_rail;
            let glass = design::glass_active(ui.ctx());
            // Horizontal margin 8 leaves a 44 px content rail inside the
            // 60 px collapsed panel, with room outside the icon pill for a
            // 3 px overlay scrollbar that never shifts the icons.
            let surface = if glass {
                Frame::NONE
                    .fill(ink.rail)
                    .stroke(Stroke::new(1., ink.border.gamma_multiply(0.55)))
                    .inner_margin(egui::Margin::symmetric(8, 10))
            } else {
                Frame::NONE
                    .fill(ink.rail)
                    .inner_margin(egui::Margin::symmetric(8, 10))
            };
            let rail = Panel::left("compact")
                .exact_size(60.)
                .resizable(false)
                .frame(surface);
            let full = Panel::left("navigation")
                .default_size(232.)
                .size_range(214.0..=300.)
                .resizable(true)
                .frame(surface);
            let mut toggle = false;
            Panel::show_switched(ui, &mut expanded, rail, full, |ui, open| {
                ui.spacing_mut().item_spacing.y = 1.;
                // Floating overlay scrollbar: zero width allocation, hidden
                // unless the nav actually overflows, and shown only while the
                // rail is hovered/scrolled. Nothing can shift the icon axis.
                ui.style_mut().spacing.scroll = egui::style::ScrollStyle::floating();
                ui.style_mut().spacing.scroll.floating_allocated_width = 0.0;
                ui.style_mut().spacing.scroll.floating_width = 3.0;
                ui.style_mut().spacing.scroll.bar_width = 6.0;
                ui.style_mut().spacing.scroll.dormant_handle_opacity = 0.0;
                ui.style_mut().spacing.scroll.active_handle_opacity = 0.55;
                ui.style_mut().spacing.scroll.interact_handle_opacity = 0.9;
                ui.style_mut().spacing.scroll.dormant_background_opacity = 0.0;
                ui.style_mut().spacing.scroll.active_background_opacity = 0.0;
                ui.style_mut().spacing.scroll.interact_background_opacity = 0.0;
                let nav_width = ui.available_width().max(120.);
                ui.horizontal(|ui| {
                    ui.set_height(42.);
                    if open {
                        ui.set_width(nav_width);
                    }
                    ui.spacing_mut().item_spacing.x = 9.;
                    let (slot, logo) = if open {
                        ui.allocate_exact_size(vec2(40., 40.), Sense::click())
                    } else {
                        ui.allocate_exact_size(vec2(ui.available_width(), 42.), Sense::click())
                    };
                    let tile = if open {
                        slot
                    } else {
                        egui::Rect::from_center_size(slot.center(), vec2(38., 38.))
                    };
                    mascot_mark(ui, tile, if open { 12 } else { 13 });
                    if open {
                        app_wordmark(ui, ink);
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.label(
                                RichText::new(format!("v{}", xterm_core::VERSION))
                                    .font(design::mono(10.))
                                    .color(ink.subtle),
                            );
                        });
                    }
                    if logo
                        .on_hover_text(if en {
                            "0xTerm · toggle sidebar"
                        } else {
                            "0xTerm · боковая панель"
                        })
                        .clicked()
                    {
                        toggle = true;
                    }
                });
                ui.add_space(8.);
                ui.allocate_ui_with_layout(
                    vec2(nav_width, 34.),
                    Layout::left_to_right(Align::Center),
                    |ui| {
                        ui.set_width(nav_width);
                        palette_trigger(ui, !open, en, action);
                    },
                );
                ui.add_space(2.);
                let current = self.dialog.as_ref().map(|d| d.kind);
                let label = |a| if open { page_title(a, en) } else { "" };
                ui.with_layout(Layout::bottom_up(Align::Min), |ui| {
                    button(
                        ui,
                        Settings,
                        label(Settings),
                        current == Some(Settings),
                        action,
                    );
                    ui.add_space(4.);
                    let (rule, _) =
                        ui.allocate_exact_size(vec2(ui.available_width(), 1.), Sense::hover());
                    ui.painter().hline(
                        rule.left()..=rule.right(),
                        rule.center().y,
                        Stroke::new(1., ink.border),
                    );
                    ui.add_space(2.);
                    ui.with_layout(Layout::top_down(Align::Min), |ui| {
                        ScrollArea::vertical()
                            .id_salt("sidebar-nav")
                            .scroll_bar_visibility(
                                egui::scroll_area::ScrollBarVisibility::VisibleWhenNeeded,
                            )
                            .max_width(nav_width)
                            .auto_shrink([false, false])
                            .show(ui, |ui| {
                                ui.set_width(nav_width);
                                if open {
                                    nav_section(
                                        ui,
                                        if en {
                                            "WORKSPACES"
                                        } else {
                                            "ПРОСТРАНСТВА"
                                        },
                                    );
                                } else {
                                    compact_divider(ui, ink);
                                }
                                button(
                                    ui,
                                    Projects,
                                    label(Projects),
                                    current == Some(Projects),
                                    action,
                                );
                                for (i, g) in self.space_groups().iter().enumerate() {
                                    let mut click = None;
                                    let group_label = if !open {
                                        ""
                                    } else if en && g.name == "Основное" {
                                        "Main"
                                    } else {
                                        g.name.as_str()
                                    };
                                    button(
                                        ui,
                                        Spaces,
                                        group_label,
                                        i == 0 && current.is_none(),
                                        &mut click,
                                    );
                                    if click.is_some() {
                                        if i == 0 {
                                            *action = Some(Spaces)
                                        } else {
                                            self.switch_space(i - 1);
                                        }
                                    }
                                }
                                button(
                                    ui,
                                    Spaces,
                                    if !open {
                                        ""
                                    } else if en {
                                        "Manage…"
                                    } else {
                                        "Управление…"
                                    },
                                    current == Some(Spaces),
                                    action,
                                );
                                for (name, items) in [
                                    (
                                        if en {
                                            "CONNECTIONS"
                                        } else {
                                            "ПОДКЛЮЧЕНИЯ"
                                        },
                                        &[Ssh, Snippets, Keys, Tunnels, Sftp][..],
                                    ),
                                    (
                                        if en {
                                            "TOOLS"
                                        } else {
                                            "ИНСТРУМЕНТЫ"
                                        },
                                        &[
                                            Find, Blocks, Tasks, Logs, Containers, Backup,
                                            Profiles, Broadcast,
                                        ][..],
                                    ),
                                    (
                                        if en { "SESSION" } else { "СЕССИЯ" },
                                        &[Save, Daemon, Update][..],
                                    ),
                                ] {
                                    if open {
                                        nav_section(ui, name);
                                    } else {
                                        compact_divider(ui, ink);
                                    }
                                    for &a in items {
                                        let active = match a {
                                            Find => self.tab().pane().backend.search.open,
                                            Custom => {
                                                self.extras.snippets_open && current.is_none()
                                            }
                                            Snippets => current == Some(Snippets),
                                            Blocks => self.extras.blocks,
                                            Broadcast => self.extras.live,
                                            _ => current == Some(a),
                                        };
                                        button(ui, a, label(a), active, action);
                                    }
                                }
                                ui.add_space(4.);
                            });
                    });
                });
            });
            if wide {
                self.extras.prefs.appearance.compact_rail =
                    if toggle { expanded } else { !expanded };
            } else if toggle {
                self.extras.prefs.appearance.sidebar = false;
            }
        }
        if self.extras.prefs.appearance.status || self.extras.live {
            let frame = Frame::NONE
                .fill(ink.rail)
                .stroke(Stroke::new(1., ink.border))
                .inner_margin(egui::Margin::symmetric(10, 0));
            Panel::bottom("status")
                .exact_size(32.)
                .frame(frame)
                .show(ui, |ui| {
                    ui.horizontal_centered(|ui| {
                        if self.extras.live {
                            let targets = self
                                .tabs
                                .iter()
                                .flat_map(|t| &t.panes)
                                .filter(|p| p.recipient)
                                .count();
                            let live_label = if en {
                                format!("● LIVE → {targets}  ·  Stop broadcast")
                            } else {
                                format!("● LIVE → {targets}  ·  Стоп трансляции")
                            };
                            if ui
                                .add(
                                    egui::Button::new(
                                        RichText::new(live_label).color(ink.on_primary),
                                    )
                                    .fill(ink.danger)
                                    .stroke(Stroke::new(1., ink.danger)),
                                )
                                .clicked()
                            {
                                self.stop_live()
                            }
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
                        let (dot, _) = ui.allocate_exact_size(vec2(8., 8.), Sense::hover());
                        ui.painter().circle_filled(
                            dot.center(),
                            if p.process_status.is_none() { 3.5 } else { 2.5 },
                            if p.process_status.is_none() {
                                ink.live
                            } else {
                                ink.subtle
                            },
                        );
                        ui.label(
                            RichText::new(size)
                                .font(design::mono(11.5))
                                .color(ink.muted),
                        );
                        if let Profile::Ssh { mode, .. } = p.profile {
                            ui.label(
                                RichText::new(if mode == crate::ssh::Mode::Tunnel {
                                    "TUN"
                                } else {
                                    "SSH"
                                })
                                .font(design::mono(10.5))
                                .color(ink.accent),
                            );
                        }
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            let mut palette = false;
                            if ui
                                .add(
                                    egui::Button::new(
                                        RichText::new(format!(
                                            "{}   {}",
                                            if en { "Palette" } else { "Палитра" },
                                            self.extras.prefs.bindings.label(Palette)
                                        ))
                                        .font(design::mono(11.))
                                        .color(ink.muted),
                                    )
                                    .frame(false),
                                )
                                .clicked()
                            {
                                palette = true;
                            }
                            if palette {
                                *action = Some(Palette);
                            }
                            ui.separator();
                            let space_name = if en && self.extras.spaces.name == "Основное"
                            {
                                "Main"
                            } else {
                                &self.extras.spaces.name
                            };
                            let mut spaces = false;
                            if ui
                                .add(
                                    egui::Button::new(
                                        RichText::new(format!("◈  {space_name}"))
                                            .font(design::mono(11.5))
                                            .color(ink.link),
                                    )
                                    .frame(false),
                                )
                                .clicked()
                            {
                                spaces = true;
                            }
                            if spaces {
                                *action = Some(Spaces);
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
        let en = self.extras.prefs.appearance.english;
        let ink = design::Ink::of(ui);
        let max = ui.available_width() * 0.49;
        let frame = Frame::NONE
            .fill(ink.rail)
            .stroke(Stroke::new(1., ink.border))
            .inner_margin(12);
        Panel::right("blocks")
            .resizable(true)
            .default_size(336.)
            .size_range(210.0..=max)
            .frame(frame)
            .show(ui, |ui| {
                let route = design::route(Blocks);
                let rc = route.color_ui(ui);
                ui.horizontal(|ui| {
                    let (tile, _) = ui.allocate_exact_size(vec2(30., 30.), Sense::hover());
                    ui.painter().rect_filled(
                        tile,
                        8,
                        ink.surface.lerp_to_gamma(rc, 0.18),
                    );
                    glyph(ui, Blocks, tile.center(), rc);
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 0.;
                        design::kicker_text(ui, "T-08 / BLOCKS", ink.subtle);
                        ui.label(
                            RichText::new(if en { "Command Blocks" } else { "Блоки команд" })
                                .font(design::display(16.))
                                .color(ink.text),
                        );
                    });
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui
                            .add(egui::Button::new("×").frame(false))
                            .on_hover_text(if en { "Close panel" } else { "Закрыть панель" })
                            .clicked()
                        {
                            *action = Some(Blocks)
                        }
                    });
                });
                let p = self.tab().pane();
                let history = p.backend.blocks.clone();
                let items = history.lock().unwrap().items.clone();
                ui.add_space(6.);
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(format!("{}  ·  {}", p.name, items.len()))
                            .font(design::mono(11.5))
                            .color(ink.muted),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if !items.is_empty()
                            && ui
                                .add(
                                    egui::Button::new(
                                        RichText::new(if en { "Clear" } else { "Очистить" })
                                            .size(design::SMALL)
                                            .color(ink.muted),
                                    )
                                    .frame(false),
                                )
                                .on_hover_text(if en {
                                    "Hide history in this window until reconnect"
                                } else {
                                    "Скрыть историю в этом окне до переподключения"
                                })
                                .clicked()
                        {
                            history.lock().unwrap().items.clear();
                        }
                    });
                });
                ui.add_space(4.);
                if items.is_empty() {
                    Frame::NONE
                        .fill(ink.surface)
                        .stroke(Stroke::new(1., ink.border))
                        .corner_radius(design::RADIUS_PANEL)
                        .inner_margin(14)
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.label(
                                RichText::new(if en {
                                    "Commands appear here"
                                } else {
                                    "Здесь появятся команды"
                                })
                                .font(design::display(15.))
                                .color(ink.text),
                            );
                            ui.label(
                                RichText::new(if en {
                                    "Run a command in a new Bash, Zsh, Fish or PowerShell tab."
                                } else {
                                    "Запустите команду в новой вкладке Bash, Zsh, Fish или PowerShell."
                                })
                                .size(design::SMALL)
                                .color(ink.muted),
                            );
                            ui.add_space(4.);
                            if ui
                                .add(
                                    egui::Button::new(
                                        RichText::new(if en {
                                            "Open shell profiles"
                                        } else {
                                            "Открыть оболочки"
                                        })
                                        .size(design::META),
                                    ),
                                )
                                .clicked()
                            {
                                *action = Some(Profiles)
                            }
                        });
                }
                ScrollArea::vertical()
                    .id_salt(("blocks", p.id))
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        for (i, b) in items.iter().enumerate() {
                            Frame::NONE
                                .fill(ink.surface)
                                .stroke(Stroke::new(1., ink.border))
                                .corner_radius(design::RADIUS)
                                .inner_margin(11)
                                .show(ui, |ui| {
                                    ui.set_width(ui.available_width());
                                    let (color, status) = match b.exit {
                                        Some(0) => (ink.live, "✓  0".into()),
                                        Some(n) => (ink.danger, format!("×  {n}")),
                                        None if !b.done && p.process_status.is_none() => {
                                            (rc, if en { "Running" } else { "В работе" }.into())
                                        }
                                        _ => (
                                            ink.muted,
                                            if en { "Finished" } else { "Завершено" }.into(),
                                        ),
                                    };
                                    ui.horizontal(|ui| {
                                        design::kicker_text(ui, &status, color);
                                        if let Some(t) = b.elapsed {
                                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                                ui.label(
                                                    RichText::new(format!("{t:.2}s"))
                                                        .font(design::mono(10.5))
                                                        .color(ink.subtle),
                                                );
                                            });
                                        }
                                    });
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(&b.command)
                                                .font(design::mono(12.5))
                                                .color(ink.text),
                                        )
                                        .wrap()
                                        .selectable(true),
                                    );
                                    if !b.output.is_empty() {
                                        egui::CollapsingHeader::new(if en {
                                            "Output"
                                        } else {
                                            "Вывод"
                                        })
                                        .id_salt((p.id, items.len() - i, &b.command))
                                        .default_open(i == 0)
                                        .show(ui, |ui| {
                                            ui.add(
                                                egui::Label::new(
                                                    RichText::new(b.output.trim_end())
                                                        .font(design::mono(11.5))
                                                        .color(ink.muted),
                                                )
                                                .wrap()
                                                .selectable(true),
                                            );
                                            if b.truncated {
                                                ui.label(
                                                    RichText::new(if en {
                                                        "Output truncated"
                                                    } else {
                                                        "Вывод сокращён"
                                                    })
                                                    .size(design::SMALL)
                                                    .color(ink.warn),
                                                );
                                            }
                                        });
                                    }
                                    ui.horizontal_wrapped(|ui| {
                                        ui.spacing_mut().item_spacing.x = 4.;
                                        if ui
                                            .add(
                                                egui::Button::new(
                                                    RichText::new(if en {
                                                        "Copy"
                                                    } else {
                                                        "Копировать"
                                                    })
                                                    .size(design::SMALL)
                                                    .color(ink.muted),
                                                )
                                                .frame(false),
                                            )
                                            .on_hover_text(if en {
                                                "Copy command"
                                            } else {
                                                "Копировать команду"
                                            })
                                            .clicked()
                                        {
                                            ui.ctx().copy_text(b.command.clone())
                                        }
                                        if !b.output.is_empty()
                                            && ui
                                                .add(
                                                    egui::Button::new(
                                                        RichText::new(if en {
                                                            "Output"
                                                        } else {
                                                            "Вывод"
                                                        })
                                                        .size(design::SMALL)
                                                        .color(ink.muted),
                                                    )
                                                    .frame(false),
                                                )
                                                .on_hover_text(if en {
                                                    "Copy output"
                                                } else {
                                                    "Копировать вывод"
                                                })
                                                .clicked()
                                        {
                                            ui.ctx().copy_text(b.output.clone())
                                        }
                                        if ui
                                            .add(
                                                egui::Button::new(
                                                    RichText::new(if en {
                                                        "Insert…"
                                                    } else {
                                                        "Вставить…"
                                                    })
                                                    .size(design::SMALL)
                                                    .color(ink.link),
                                                )
                                                .frame(false),
                                            )
                                            .clicked()
                                        {
                                            p.pending = Some(crate::input::clean_paste(&b.command))
                                        }
                                    });
                                });
                            ui.add_space(6.);
                        }
                    });
            });
    }

    pub(super) fn settings(&mut self, ui: &mut Ui, d: &mut Dialog) -> Result<bool> {
        let ctx = &ui.ctx().clone();
        let mut save = false;
        let mut close = false;
        let mut next = None;
        let saved_prefs = self.extras.prefs.clone();
        let pref = &mut self.extras.draft;
        let en = pref.appearance.english;
        let ink = design::Ink::of(ui);
        let sections = [
            (
                SettingsSection::Appearance,
                if en { "Appearance" } else { "Оформление" },
                "font size color palette theme line height zoom шрифт размер цвет тема масштаб",
            ),
            (
                SettingsSection::Interface,
                if en { "Interface" } else { "Интерфейс" },
                "reduce motion animations dpi scale density sidebar language theme dark light язык боковая панель движение масштаб",
            ),
            (
                SettingsSection::Terminal,
                if en { "Terminal" } else { "Терминал" },
                "scrollback history input paste snippets shell ввод история вставка",
            ),
            (
                SettingsSection::System,
                if en { "System" } else { "Система" },
                "performance power battery closing session exit daemon производительность батарея закрытие сеансы",
            ),
            (
                SettingsSection::Shortcuts,
                if en { "Shortcuts" } else { "Клавиши" },
                "keyboard bindings hotkeys сочетания клавиатура",
            ),
            (
                SettingsSection::Diagnostics,
                if en { "Diagnostics" } else { "Диагностика" },
                "performance memory cpu frame renderer startup diagnostics производительность память диагностика",
            ),
        ];
        ui.horizontal(|ui| {
            design::kicker_text(
                ui,
                if en {
                    "PREFERENCES / LOCAL PROFILE"
                } else {
                    "НАСТРОЙКИ / ЛОКАЛЬНЫЙ ПРОФИЛЬ"
                },
                ink.subtle,
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.add(
                    egui::TextEdit::singleline(&mut d.text)
                        .hint_text(if en {
                            "Find a setting…"
                        } else {
                            "Найти настройку…"
                        })
                        .desired_width(230.)
                        .background_color(ink.field)
                        .margin(egui::Margin::symmetric(10, 7)),
                );
            });
        });
        ui.add_space(8.);
        let query = d.text.trim().to_lowercase();
        let visible: Vec<_> = sections
            .iter()
            .filter(|(_, title, keywords)| {
                query.is_empty()
                    || title.to_lowercase().contains(&query)
                    || keywords.contains(&query)
            })
            .collect();
        let current_visible = visible.iter().any(|(s, _, _)| *s as usize == d.index);
        if !current_visible {
            d.index = visible.first().map(|(s, _, _)| *s as usize).unwrap_or(99);
        }
        let height = (ui.ctx().content_rect().height() - 296.).clamp(240., 620.);
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 14.;
            let nav_frame = Frame::NONE
                .fill(ink.surface)
                .stroke(Stroke::new(1., ink.border))
                .corner_radius(design::RADIUS_PANEL)
                .inner_margin(8);
            nav_frame.show(ui, |ui| {
                ui.set_width(184.);
                ui.set_min_height(height - 16.);
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 2.;
                    for (section, title, _) in &visible {
                        if settings_nav(ui, title, *section as usize == d.index) {
                            d.index = *section as usize;
                        }
                    }
                    ui.with_layout(Layout::bottom_up(Align::Min), |ui| {
                        ui.label(
                            RichText::new(format!("0xTerm · v{}", xterm_core::VERSION))
                                .font(design::mono(10.))
                                .color(ink.subtle),
                        );
                        ui.label(
                            RichText::new(if en {
                                "Changes apply when saved."
                            } else {
                                "Изменения применяются после сохранения."
                            })
                            .size(design::SMALL)
                            .color(ink.muted),
                        );
                    });
                });
            });
            ui.vertical(|ui| {
                ui.set_width((ui.available_width()).max(240.));
                ScrollArea::vertical()
                    .id_salt(("preferences", d.index))
                    .max_height(height)
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        let a = &mut pref.appearance;
                        match d.index {
                            0 => {
                                ui.label(
                                    RichText::new(if en { "Application themes" } else { "Темы приложения" })
                                        .font(design::display(design::SECTION))
                                        .color(ink.text),
                                );
                                ui.label(
                                    RichText::new(if en {
                                        "Chrome colours are independent from the terminal palette. Click a theme to preview it live."
                                    } else {
                                        "Цвета интерфейса независимы от палитры терминала. Нажмите тему для живого предпросмотра."
                                    })
                                    .size(design::SMALL)
                                    .color(ink.muted),
                                );
                                ui.add_space(10.);
                                settings_card(ui, |ui| {
                                    ui.horizontal_wrapped(|ui| {
                                        ui.spacing_mut().item_spacing = vec2(8., 8.);
                                        reference::section(ui, if en { "Appearance material" } else { "Материал интерфейса" });
                                        for mode in [session::AppearanceMode::Solid, session::AppearanceMode::LiquidGlass] {
                                            let active = a.appearance_mode == mode;
                                            let label = if mode == session::AppearanceMode::Solid {
                                                if en { "Solid" } else { "Обычный" }
                                            } else {
                                                mode.label()
                                            };
                                            let text = RichText::new(label).size(design::META).color(if active { ink.text } else { ink.muted });
                                            if ui.add(egui::Button::new(text)
                                                .fill(if active { ink.selected } else { ink.control })
                                                .stroke(Stroke::new(1., if active { ink.primary } else { ink.border }))
                                                .corner_radius(design::RADIUS_CONTROL)
                                                .min_size(vec2(0., 30.))).clicked()
                                            {
                                                a.appearance_mode = mode;
                                            }
                                        }
                                    });
                                    let glass_mode = a.appearance_mode == session::AppearanceMode::LiquidGlass;
                                    ui.add_space(4.);
                                    ui.add_enabled_ui(glass_mode, |ui| {
                                        ui.horizontal_wrapped(|ui| {
                                            ui.spacing_mut().item_spacing = vec2(10., 6.);
                                            ui.label(RichText::new(if en { "Intensity" } else { "Интенсивность" }).size(design::SMALL).color(ink.muted));
                                            ui.add_sized([130., 18.], egui::Slider::new(&mut a.glass_intensity, 0..=100).show_value(false));
                                            ui.label(RichText::new(format!("{}%", a.glass_intensity)).font(design::mono(10.)).color(ink.muted));
                                            ui.add_space(6.);
                                            ui.label(RichText::new(if en { "Opacity" } else { "Непрозрачность" }).size(design::SMALL).color(ink.muted));
                                            ui.add_sized([130., 18.], egui::Slider::new(&mut a.surface_opacity, 60..=100).show_value(false));
                                            ui.label(RichText::new(format!("{}%", a.surface_opacity)).font(design::mono(10.)).color(ink.muted));
                                            ui.add_space(6.);
                                            ui.label(RichText::new(if en { "Softness" } else { "Мягкость" }).size(design::SMALL).color(ink.muted));
                                            ui.add_sized([120., 18.], egui::Slider::new(&mut a.blur_intensity, 0..=100).show_value(false));
                                            ui.label(RichText::new(format!("{}%", a.blur_intensity)).font(design::mono(10.)).color(ink.muted));
                                            ui.checkbox(
                                                &mut a.glass_fallback,
                                                if en { "Opaque fallback" } else { "Непрозрачный резерв" },
                                            );
                                        });
                                    });
                                    if glass_mode && (a.glass_fallback || matches!(a.performance, session::PerformanceMode::BatterySaver | session::PerformanceMode::Compatibility)) {
                                        ui.label(
                                            RichText::new(if en {
                                                "Fallback active: Liquid Glass is rendered as opaque layered surfaces."
                                            } else {
                                                "Резервный режим активен: Liquid Glass отображается непрозрачными слоями."
                                            })
                                            .size(design::SMALL)
                                            .color(ink.warn),
                                        );
                                    }
                                    ui.label(
                                        RichText::new(if en {
                                            "Solid keeps calm flat Junction surfaces. Liquid Glass adds layered translucent panels, soft shadows, edge highlights and a smooth midnight backdrop; terminal cells stay opaque. True backdrop blur is a Windows 11 DWM Acrylic hint only; on Linux Softness tunes the painted material."
                                        } else {
                                            "Обычный режим — спокойные плоские поверхности Junction. Liquid Glass добавляет слоистые полупрозрачные панели, мягкие тени, световые грани и плавный ночной фон; терминал остаётся непрозрачным. Настоящее размытие фона — только подсказка Windows 11 DWM Acrylic; в Linux «Мягкость» настраивает нарисованный материал."
                                        })
                                        .size(design::SMALL)
                                        .color(ink.subtle),
                                    );
                                });
                                // Apply glass live while the draft is being edited.
                                design::set_glass(ui.ctx(), Some(a));
                                ui.add_space(10.);
                                let mut theme_changed = false;
                                let gallery_w = ui.available_width();
                                let card_w = if gallery_w >= 820. {
                                    198.
                                } else if gallery_w >= 600. {
                                    182.
                                } else {
                                    (gallery_w - 4.).clamp(150., 240.)
                                };
                                ui.horizontal_wrapped(|ui| {
                                    ui.spacing_mut().item_spacing = vec2(10., 10.);
                                    for theme in session::AppTheme::ALL {
                                        if theme_gallery_card(ui, *theme, a.app_theme == *theme, en, card_w) {
                                            a.app_theme = *theme;
                                            theme_changed = true;
                                        }
                                    }
                                });
                                ui.add_space(8.);
                                ui.horizontal(|ui| {
                                    let mut has_accent = a.custom_accent.is_some();
                                    if ui
                                        .checkbox(
                                            &mut has_accent,
                                            if en {
                                                "Custom primary accent"
                                            } else {
                                                "Свой основной акцент"
                                            },
                                        )
                                        .changed()
                                    {
                                        a.custom_accent = if has_accent {
                                            Some(0x2AD4C0)
                                        } else {
                                            None
                                        };
                                        theme_changed = true;
                                    }
                                    if let Some(v) = a.custom_accent.as_mut() {
                                        let mut rgb = [
                                            (*v >> 16) as u8,
                                            (*v >> 8) as u8,
                                            *v as u8,
                                        ];
                                        if ui.color_edit_button_srgb(&mut rgb).changed() {
                                            *v = ((rgb[0] as u32) << 16)
                                                | ((rgb[1] as u32) << 8)
                                                | rgb[2] as u32;
                                            theme_changed = true;
                                        }
                                    }
                                    if theme_changed {
                                        super::configure_style(
                                            ui.ctx(),
                                            a.theme_mode,
                                            a.density,
                                            a.app_theme,
                                            a.custom_accent,
                                        );
                                    }
                                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                        if ui
                                            .button(if en { "Export / import…" } else { "Экспорт / импорт…" })
                                            .clicked()
                                        {
                                            d.extra = if d.extra.is_empty() {
                                                "xterm-theme.json".into()
                                            } else {
                                                d.extra.clone()
                                            };
                                        }
                                    });
                                });
                                if !d.extra.is_empty() {
                                    ui.horizontal(|ui| {
                                        ui.add(
                                            egui::TextEdit::singleline(&mut d.extra)
                                                .desired_width(220.)
                                                .hint_text("xterm-theme.json"),
                                        );
                                        if ui.button(if en { "Export theme" } else { "Экспорт темы" }).clicked() {
                                            let bundle = serde_json::json!({
                                                "appearance": &*a,
                                                "terminal_theme": pref.theme,
                                            });
                                            match serde_json::to_vec_pretty(&bundle) {
                                                Ok(bytes) => {
                                                    match session::atomic(
                                                        std::path::Path::new(d.extra.trim()),
                                                        &bytes,
                                                    ) {
                                                        Ok(()) => d.error.clear(),
                                                        Err(e) => d.error = e.to_string(),
                                                    }
                                                }
                                                Err(e) => d.error = e.to_string(),
                                            }
                                        }
                                        if ui.button(if en { "Import theme" } else { "Импорт темы" }).clicked() {
                                            match std::fs::read_to_string(d.extra.trim())
                                                .map_err(anyhow::Error::from)
                                                .and_then(|t| {
                                                    serde_json::from_str::<serde_json::Value>(&t)
                                                        .map_err(anyhow::Error::from)
                                                }) {
                                                Ok(value) => {
                                                    let appearance = serde_json::from_value::<session::Appearance>(
                                                        value["appearance"].clone(),
                                                    );
                                                    match appearance {
                                                        Ok(imported) => {
                                                            *a = imported;
                                                            if let Ok(theme) = serde_json::from_value::<colors::Scheme>(
                                                                value["terminal_theme"].clone(),
                                                            ) {
                                                                pref.theme = theme;
                                                            }
                                                            theme_changed = true;
                                                            super::configure_style(
                                                                ui.ctx(),
                                                                a.theme_mode,
                                                                a.density,
                                                                a.app_theme,
                                                                a.custom_accent,
                                                            );
                                                            d.error.clear();
                                                        }
                                                        Err(e) => d.error = format!("Import failed: {e}"),
                                                    }
                                                }
                                                Err(e) => d.error = format!("Import failed: {e}"),
                                            }
                                        }
                                    });
                                }
                                ui.add_space(12.);
                                ui.label(
                                    RichText::new(if en { "Terminal palette" } else { "Палитра терминала" })
                                        .font(design::display(design::SECTION))
                                        .color(ink.text),
                                );
                                ui.label(
                                    RichText::new(if en {
                                        "16 ANSI colours, background and foreground apply to terminal panes only."
                                    } else {
                                        "16 цветов ANSI, фон и текст применяются только к терминалу."
                                    })
                                    .size(design::SMALL)
                                    .color(ink.muted),
                                );
                                ui.add_space(8.);
                                let gallery_w = ui.available_width();
                                let card_w = if gallery_w >= 820. {
                                    198.
                                } else if gallery_w >= 600. {
                                    182.
                                } else {
                                    (gallery_w - 4.).clamp(150., 240.)
                                };
                                ui.horizontal_wrapped(|ui| {
                                    ui.spacing_mut().item_spacing = vec2(10., 10.);
                                    for scheme in colors::Scheme::ALL {
                                        if palette_gallery_card(ui, *scheme, pref.theme == *scheme, en, card_w) {
                                            pref.theme = *scheme;
                                        }
                                    }
                                });
                                ui.add_space(10.);
                                settings_card(ui, |ui| {
                                    let (bg, fg) = pref.theme.palette();
                                    let term_family = ui
                                        .ctx()
                                        .data(|d| {
                                            d.get_temp::<egui::FontFamily>(egui::Id::unique("terminal-family"))
                                                .unwrap_or(egui::FontFamily::Monospace)
                                        });
                                    let term_size = a.font.clamp(8, 32) as f32;
                                    let term_font = egui::FontId::new(term_size, term_family);
                                    let ansi = pref.theme.ansi();
                                    let prompt_color = ansi
                                        .map(|x| Color32::from_rgb(x[2].r, x[2].g, x[2].b))
                                        .unwrap_or(fg.gamma_multiply(0.8));
                                    let path_color = ansi
                                        .map(|x| Color32::from_rgb(x[4].r, x[4].g, x[4].b))
                                        .unwrap_or(fg.gamma_multiply(0.8));
                                    Frame::NONE
                                        .fill(bg)
                                        .corner_radius(10)
                                        .inner_margin(egui::Margin::symmetric(14, 12))
                                        .show(ui, |ui| {
                                            ui.set_width(ui.available_width());
                                            ui.horizontal_wrapped(|ui| {
                                                ui.spacing_mut().item_spacing.x = 0.;
                                                ui.label(RichText::new("ops@0xTerm").font(term_font.clone()).color(prompt_color));
                                                ui.label(RichText::new(":").font(term_font.clone()).color(fg));
                                                ui.label(RichText::new("~").font(term_font.clone()).color(path_color));
                                                ui.label(RichText::new("$ ssh admin@10.0.0.8 /srv/app").font(term_font.clone()).color(fg));
                                            });
                                            ui.label(
                                                RichText::new(format!(
                                                    "{} {}  ·  {}",
                                                    pref.theme.label(),
                                                    if en { "terminal palette preview" } else { "предпросмотр палитры" },
                                                    if en { "ANSI colours untouched" } else { "ANSI-цвета не изменяются" }
                                                ))
                                                .font(term_font.clone())
                                                .color(fg.gamma_multiply(0.7)),
                                            );
                                        });
                                    ui.add_space(10.);
                                    ui.horizontal_wrapped(|ui| {
                                        let before_ui = a.ui_font.clone();
                                        let before_term = a.font_family.clone();
                                        ui.vertical(|ui| {
                                            ui.label(RichText::new(if en { "UI font" } else { "Шрифт интерфейса" }).size(design::META).color(ink.muted));
                                            egui::ComboBox::from_id_salt("ui-font")
                                                .width(220.)
                                                .selected_text(if a.ui_font.is_empty() {
                                                    if en { "Bundled Carlito" } else { "Встроенный Carlito" }.into()
                                                } else {
                                                    a.ui_font.clone()
                                                })
                                                .show_ui(ui, |ui| {
                                                    ui.selectable_value(&mut a.ui_font, String::new(), if en { "Bundled Carlito" } else { "Встроенный Carlito" });
                                                    for (name, _) in system_fonts() {
                                                        ui.selectable_value(&mut a.ui_font, name.clone(), name);
                                                    }
                                                });
                                        });
                                        ui.vertical(|ui| {
                                            ui.label(RichText::new(if en { "Terminal font" } else { "Шрифт терминала" }).size(design::META).color(ink.muted));
                                            let current = a.font_family.clone();
                                            let selected_text = terminal_font_list()
                                                .into_iter()
                                                .find(|(n, _)| n.eq_ignore_ascii_case(if current.is_empty() { "Fira Code (bundled default)" } else { &current }))
                                                .map(|(n, _)| n)
                                                .unwrap_or_else(|| if current.is_empty() { "Fira Code (bundled default)".into() } else { current.clone() });
                                            egui::ComboBox::from_id_salt("terminal-font")
                                                .width(230.)
                                                .selected_text(selected_text)
                                                .show_ui(ui, |ui| {
                                                    for (name, _) in terminal_font_list() {
                                                        let value = if name.contains("bundled default") { String::new() } else { name.clone() };
                                                        ui.selectable_value(&mut a.font_family, value, name);
                                                    }
                                                });
                                        });
                                        if a.ui_font != before_ui || a.font_family != before_term {
                                            // Live preview with the draft font selection;
                                            // persisted only when Save is pressed.
                                            let mut preview_prefs = saved_prefs.clone();
                                            preview_prefs.appearance.ui_font = a.ui_font.clone();
                                            preview_prefs.appearance.font_family = a.font_family.clone();
                                            hooks(ui.ctx(), &preview_prefs);
                                            ui.ctx().request_repaint();
                                        }
                                    });
                                    ui.add_space(8.);
                                    ui.label(RichText::new(if en { "UI font preview" } else { "Предпросмотр шрифта интерфейса" }).size(design::META).color(ink.muted));
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(
                                                "0xTerm — The quick brown fox jumps over the lazy dog. Съешь ещё этих мягких французских булок, да выпей чаю. 0123456789",
                                            )
                                            .font(design::body(14.))
                                            .color(ink.text),
                                        )
                                        .wrap(),
                                    );
                                    ui.add_space(8.);
                                    pref_row(
                                        ui,
                                        if en { "Font size" } else { "Размер шрифта" },
                                        if en { "8–32 px for terminal panes." } else { "8–32 px для панелей терминала." },
                                        |ui| {
                                            ui.add(egui::Slider::new(&mut a.font, 8..=32).show_value(true));
                                        },
                                    );
                                    ui.add_space(8.);
                                    pref_row(
                                        ui,
                                        if en { "Line height" } else { "Высота строки" },
                                        "100–180 %",
                                        |ui| {
                                            ui.add(egui::Slider::new(&mut a.line_height, 100..=180).suffix("%").show_value(true));
                                        },
                                    );
                                    ui.add_space(8.);
                                    ui.checkbox(&mut a.tab_zoom, if en { "Independent zoom per tab" } else { "Масштаб терминала отдельно для каждой вкладки" });
                                });
                                ui.add_space(8.);
                                ui.label(
                                    RichText::new(if en {
                                        "Fonts are detected from the operating system and previewed live here; the choice is persisted when Save is pressed. Unicode fallback keeps Cyrillic and box-drawing glyphs available."
                                    } else {
                                        "Шрифты определяются из системы и предпросматриваются сразу; выбор сохраняется кнопкой «Сохранить». Резервные глифы сохраняют кириллицу и рамки."
                                    })
                                    .size(design::SMALL)
                                    .color(ink.subtle),
                                );
                            }
                            3 => {
                                ui.label(
                                    RichText::new(if en { "Interface" } else { "Интерфейс" })
                                        .font(design::display(design::SECTION))
                                        .color(ink.text),
                                );
                                ui.label(
                                    RichText::new(if en {
                                        "Language, theme, density and motion of the application shell."
                                    } else {
                                        "Язык, тема, плотность и движение оболочки приложения."
                                    })
                                    .size(design::SMALL)
                                    .color(ink.muted),
                                );
                                ui.add_space(8.);
                                settings_card(ui, |ui| {
                                    pref_row(
                                        ui,
                                        if en { "Language" } else { "Язык" },
                                        if en {
                                            "Interface labels and page titles."
                                        } else {
                                            "Подписи интерфейса и заголовки страниц."
                                        },
                                        |ui| {
                                            ui.selectable_value(&mut a.english, false, "Русский");
                                            ui.selectable_value(&mut a.english, true, "English");
                                        },
                                    );
                                    ui.separator();
                                    pref_row(
                                        ui,
                                        if en { "UI theme" } else { "Тема интерфейса" },
                                        if en {
                                            "Calm midnight dark or cool slate light."
                                        } else {
                                            "Спокойная тёмная ночь или холодный светлый графит."
                                        },
                                        |ui| {
                                            ui.selectable_value(&mut a.theme_mode, session::ThemeMode::Dark, if en{"Dark"}else{"Тёмная"});
                                            ui.selectable_value(&mut a.theme_mode, session::ThemeMode::System, if en{"System"}else{"Системная"});
                                            ui.selectable_value(&mut a.theme_mode, session::ThemeMode::Light, if en{"Light"}else{"Светлая"});
                                        },
                                    );
                                    ui.separator();
                                    pref_row(
                                        ui,
                                        if en { "Density" } else { "Плотность" },
                                        if en { "Row height and control padding." } else { "Высота строк и отступы элементов." },
                                        |ui| {
                                            ui.selectable_value(&mut a.density, session::Density::Comfortable, if en{"Comfortable"}else{"Обычная"});
                                            ui.selectable_value(&mut a.density, session::Density::Compact, if en{"Compact"}else{"Компактная"});
                                        },
                                    );
                                    ui.separator();
                                    pref_row(
                                        ui,
                                        if en { "Interface scale" } else { "Масштаб интерфейса" },
                                        if en { "75–200 %; terminal font size stays independent." } else { "75–200 %; размер шрифта терминала независим." },
                                        |ui| {
                                            ui.add(egui::Slider::new(&mut a.ui_scale, 75..=200).suffix("%"));
                                            if ui.button(if en { "Reset" } else { "Сброс" }).clicked() {
                                                a.ui_scale = 100;
                                            }
                                        },
                                    );
                                    ui.separator();
                                    ui.checkbox(&mut a.follow_dpi, if en { "Follow system DPI" } else { "Учитывать системный DPI" });
                                });
                                ui.add_space(10.);
                                settings_card(ui, |ui| {
                                    pref_row(
                                        ui,
                                        if en { "Sidebar" } else { "Боковая панель" },
                                        if en { "Navigation rail on the left." } else { "Навигационная панель слева." },
                                        |ui| { ui.checkbox(&mut a.sidebar, ""); },
                                    );
                                    ui.separator();
                                    pref_row(
                                        ui,
                                        if en { "Status bar" } else { "Строка состояния" },
                                        if en { "Terminal grid size, workspace and palette shortcut." } else { "Размер сетки, пространство и палитра." },
                                        |ui| { ui.checkbox(&mut a.status, ""); },
                                    );
                                    ui.separator();
                                    pref_row(
                                        ui,
                                        if en { "Motion" } else { "Движение" },
                                        if en { "Respect reduced-motion setting and battery mode." } else { "Учитывать настройку уменьшения движения и режим батареи." },
                                        |ui| { ui.checkbox(&mut a.reduce_motion, if en { "Reduce motion" } else { "Уменьшить движение" }); },
                                    );
                                    ui.separator();
                                    pref_row(
                                        ui,
                                        if en { "Animation intensity" } else { "Интенсивность анимации" },
                                        if en { "0 % disables transitions; 100 % uses the default 120–160 ms." } else { "0 % отключает переходы; 100 % — стандартные 120–160 мс." },
                                        |ui| {
                                            if ui
                                                .add(egui::Slider::new(&mut a.animation_intensity, 0..=100).suffix("%"))
                                                .changed()
                                            {
                                                super::configure_style(
                                                    ui.ctx(),
                                                    a.theme_mode,
                                                    a.density,
                                                    a.app_theme,
                                                    a.custom_accent,
                                                );
                                            }
                                        },
                                    );
                                });
                            }
                            1 => {
                                ui.label(
                                    RichText::new(if en { "Terminal" } else { "Терминал" })
                                        .font(design::display(design::SECTION))
                                        .color(ink.text),
                                );
                                ui.label(
                                    RichText::new(if en {
                                        "History, paste safety and Command Blocks markers."
                                    } else {
                                        "История, безопасность вставки и маркеры Command Blocks."
                                    })
                                    .size(design::SMALL)
                                    .color(ink.muted),
                                );
                                ui.add_space(8.);
                                settings_card(ui, |ui| {
                                    reference::section(ui, if en { "Input and history" } else { "Ввод и история" });
                                    ui.add_space(8.);
                                    pref_row(
                                        ui,
                                        if en { "History lines for new panes" } else { "Строк истории в новых панелях" },
                                        if en { "100–10 000; existing history is never truncated." } else { "100–10 000; существующая история не усекается." },
                                        |ui| {
                                            ui.add(egui::Slider::new(&mut a.scrollback, 100..=10000).logarithmic(true));
                                        },
                                    );
                                    ui.separator();
                                    ui.checkbox(&mut a.confirm, if en { "Confirm all pastes" } else { "Подтверждать каждую вставку" });
                                    ui.checkbox(&mut a.hooks, if en { "Command Blocks for Bash, Zsh, Fish and PowerShell" } else { "Маркеры Command Blocks для Bash, Zsh, Fish и PowerShell" });
                                    ui.checkbox(&mut a.semantic_hints, if en { "Optional semantic hints (IP addresses, URLs, paths using default colour only)" } else { "Семантические подсказки (IP-адреса, URL, пути только для стандартного цвета)" });
                                    ui.label(
                                        RichText::new(if en {
                                            "Hints never change terminal bytes and never override ANSI/truecolor output from applications such as Vim, tmux or htop."
                                        } else {
                                            "Подсказки не изменяют байты терминала и никогда не переопределяют ANSI/truecolor вывод приложений вроде Vim, tmux и htop."
                                        })
                                        .size(design::SMALL)
                                        .color(ink.subtle),
                                    );
                                    ui.label(
                                        RichText::new(if en {
                                            "Snippet Run always asks for confirmation. After reconnecting, Command Blocks are rebuilt from daemon history."
                                        } else {
                                            "Запуск сниппета всегда требует подтверждения. При переподключении блоки собираются заново из буфера демона."
                                        })
                                        .size(design::SMALL)
                                        .color(ink.muted),
                                    );
                                });
                                ui.add_space(10.);
                                settings_card(ui, |ui| {
                                    reference::section(ui, if en { "Open after saving" } else { "Открыть после сохранения" });
                                    ui.add_space(6.);
                                    ui.horizontal_wrapped(|ui| {
                                        for (a, label) in [
                                            (Prompt, if en{"Prompt"}else{"Настроить приглашение"}),
                                            (Profiles, if en{"Shell profiles"}else{"Профили оболочек"}),
                                            (Custom, if en{"Snippets"}else{"Сниппеты"}),
                                        ] {
                                            if ui.button(label).clicked() {
                                                next = Some(a);
                                                save = true;
                                            }
                                        }
                                    });
                                });
                            }
                            4 => {
                                ui.label(
                                    RichText::new(if en { "System" } else { "Система" })
                                        .font(design::display(design::SECTION))
                                        .color(ink.text),
                                );
                                ui.label(
                                    RichText::new(if en {
                                        "Session lifetime on window close and background power behaviour."
                                    } else {
                                        "Завершение сеанса при закрытии и энергопотребление."
                                    })
                                    .size(design::SMALL)
                                    .color(ink.muted),
                                );
                                ui.add_space(8.);
                                settings_card(ui, |ui| {
                                    reference::section(ui, if en { "Session lifetime" } else { "Завершение сеанса" });
                                    ui.add_space(8.);
                                    pref_row(
                                        ui,
                                        if en { "When closing" } else { "При закрытии" },
                                        if en { "Choose how the window close button behaves." } else { "Поведение при закрытии окна." },
                                        |ui| {
                                            ui.selectable_value(&mut a.close_behavior, 0, if en{"Ask"}else{"Спросить"});
                                            ui.selectable_value(&mut a.close_behavior, 1, if en{"Detach"}else{"Оставить в фоне"});
                                            ui.selectable_value(&mut a.close_behavior, 2, if en{"Stop all sessions"}else{"Остановить все сеансы"});
                                        },
                                    );
                                });
                                ui.add_space(10.);
                                settings_card(ui, |ui| {
                                    reference::section(ui, if en { "Power and responsiveness" } else { "Энергопотребление" });
                                    ui.add_space(8.);
                                    pref_row(
                                        ui,
                                        if en { "Performance" } else { "Производительность" },
                                        if en {
                                            "Battery Saver reduces background polling. Automatic adapts to battery and Remote Desktop."
                                        } else {
                                            "Экономия энергии снижает частоту фоновых запросов. Автоматический режим учитывает батарею и удалённый рабочий стол."
                                        },
                                        |ui| {
                                            egui::ComboBox::from_id_salt("perf-mode")
                                                .selected_text(format!("{:?}", a.performance))
                                                .show_ui(ui, |ui| {
                                                    for m in [
                                                        session::PerformanceMode::Automatic,
                                                        session::PerformanceMode::Maximum,
                                                        session::PerformanceMode::Balanced,
                                                        session::PerformanceMode::BatterySaver,
                                                        session::PerformanceMode::Compatibility,
                                                    ] {
                                                        ui.selectable_value(&mut a.performance, m, format!("{m:?}"));
                                                    }
                                                });
                                        },
                                    );
                                    if a.performance == session::PerformanceMode::BatterySaver {
                                        ui.separator();
                                        ui.checkbox(&mut a.battery_saver_scrollback, if en {
                                            "Battery Saver: limit history of NEW panes to 2000 lines (existing history is never truncated)"
                                        } else {
                                            "Экономия энергии: ограничить историю НОВЫХ панелей 2000 строками (существующая история не усекается)"
                                        });
                                    }
                                });
                            }
                            2 => {
                                ui.label(
                                    RichText::new(if en { "Shortcuts" } else { "Клавиши" })
                                        .font(design::display(design::SECTION))
                                        .color(ink.text),
                                );
                                ui.label(
                                    RichText::new(if en {
                                        "Keyboard bindings for navigation and terminal actions."
                                    } else {
                                        "Сочетания клавиш для навигации и действий терминала."
                                    })
                                    .size(design::SMALL)
                                    .color(ink.muted),
                                );
                                ui.add_space(8.);
                                settings_card(ui, |ui| {
                                    pref.bindings.editor(
                                        ui,
                                        &mut self.extras.capture,
                                        &mut d.error,
                                        &mut self.extras.shortcut_search,
                                        &mut self.extras.shortcut_import,
                                    );
                                });
                            }
                            5 => {
                                use super::{pid_rss_kib, process_cpu_ticks, process_rss_kib};
                                ui.label(
                                    RichText::new(if en { "Performance diagnostics" } else { "Диагностика производительности" })
                                        .font(design::display(design::SECTION))
                                        .color(ink.text),
                                );
                                ui.label(
                                    RichText::new(if en {
                                        "Lightweight local metrics. Values refresh only while this page is open; the daemon dashboard is cached for two seconds."
                                    } else {
                                        "Локальные метрики обновляются только при открытой странице; сводка демона кэшируется на две секунды."
                                    })
                                    .size(design::SMALL)
                                    .color(ink.muted),
                                );
                                ui.add_space(8.);
                                let rss = process_rss_kib();
                                let cpu_now = process_cpu_ticks();
                                let (cpu_tick_now, cpu_pct) = match (self.extras.diag_cpu, cpu_now) {
                                    (Some((at, prev)), Some(cur)) if cur >= prev && at.elapsed().as_secs_f32() > 0.2 => {
                                        let pct = (cur - prev) as f32 / 100.0 / at.elapsed().as_secs_f32() * 100.0;
                                        (Some((std::time::Instant::now(), cur)), Some(pct))
                                    }
                                    (Some(prev), _) => (Some(prev), None),
                                    (None, Some(cur)) => (Some((std::time::Instant::now(), cur)), None),
                                    (None, None) => (None, None),
                                };
                                self.extras.diag_cpu = cpu_tick_now;
                                if cpu_pct.is_none() && cpu_now.is_some() {
                                    ui.ctx().request_repaint_after(std::time::Duration::from_millis(300));
                                }
                                let fresh = self.extras.diag.as_ref().is_none_or(|(at, _)| at.elapsed().as_secs() >= 2);
                                if fresh {
                                    let snap = match crate::ipc::dashboard() {
                                        Ok(d) => super::DiagSnapshot {
                                            daemon_rss_kib: pid_rss_kib(d.pid),
                                            daemon_pid: Some(d.pid),
                                            daemon_uptime: d.uptime,
                                            daemon_tasks: d.tasks.len(),
                                            daemon_panels: d.panels.len(),
                                        },
                                        Err(_) => super::DiagSnapshot::default(),
                                    };
                                    self.extras.diag = Some((std::time::Instant::now(), snap));
                                }
                                let snap = self.extras.diag.as_ref().map(|(_, s)| s.clone()).unwrap_or_default();
                                let active_panes: usize = self.tabs.iter().map(|t| t.panes.len()).sum();
                                let background = self.extras.tunnels.running_count();
                                let rows = [
                                    (if en { "Rendering backend" } else { "Графический backend" }, crate::logging::renderer().to_owned()),
                                    (if en { "UI startup (workspace ready)" } else { "Запуск интерфейса" }, format!("{} ms", self.extras.startup_ms)),
                                    (if en { "Frame time (EMA)" } else { "Время кадра (EMA)" }, if self.extras.frame_ema_us > 0. { format!("{:.1} ms", self.extras.frame_ema_us / 1000.) } else { "—".into() }),
                                    (if en { "Application memory (RSS)" } else { "Память приложения (RSS)" }, rss.map(|v| format!("{:.1} MiB", v as f64 / 1024.)).unwrap_or_else(|| "n/a".into())),
                                    (if en { "Application CPU" } else { "CPU приложения" }, cpu_pct.map(|v| format!("{v:.1} %")).unwrap_or_else(|| "sampling…".into())),
                                    (if en { "Daemon PID / uptime" } else { "PID демона / время работы" }, snap.daemon_pid.map(|p| format!("{p} · {}s", snap.daemon_uptime)).unwrap_or_else(|| "offline".into())),
                                    (if en { "Daemon memory (RSS)" } else { "Память демона (RSS)" }, snap.daemon_rss_kib.map(|v| format!("{:.1} MiB", v as f64 / 1024.)).unwrap_or_else(|| "n/a".into())),
                                    (if en { "Open terminal panes" } else { "Открытые панели" }, format!("{} / {} ({} / {})", active_panes, self.tabs.len(), snap.daemon_panels, snap.daemon_tasks)),
                                    (if en { "Background tunnels" } else { "Активные туннели" }, background.to_string()),
                                ];
                                settings_card(ui, |ui| {
                                    for (label, value) in rows {
                                        ui.horizontal(|ui| {
                                            ui.label(RichText::new(label).size(design::META).color(ink.muted));
                                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                                ui.label(RichText::new(value).font(design::mono(11.5)).color(ink.text));
                                            });
                                        });
                                        ui.separator();
                                    }
                                });
                                ui.add_space(6.);
                                if ui.button(if en { "Refresh metrics" } else { "Обновить метрики" }).clicked() {
                                    self.extras.diag = None;
                                    self.extras.diag_cpu = None;
                                    ui.ctx().request_repaint();
                                }
                            }
                            _ => {
                                design::empty(
                                    ui,
                                    if en {
                                        "No matching settings"
                                    } else {
                                        "Ничего не найдено"
                                    },
                                    if en {
                                        "Search for a category or option such as font, motion or battery."
                                    } else {
                                        "Попробуйте другое название или категорию."
                                    },
                                );
                            }
                        }
                    });
            });
        });
        ui.add_space(6.);
        ui.horizontal(|ui| {
            if ui
                .button(if en {
                    "Defaults"
                } else {
                    "По умолчанию"
                })
                .clicked()
            {
                if d.index == 2 {
                    pref.bindings = Default::default();
                    self.extras.capture = None;
                    d.error.clear();
                } else {
                    pref.appearance = Default::default();
                    pref.theme = Default::default();
                }
            }
            if !d.error.is_empty() {
                ui.colored_label(ink.danger, &d.error);
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                save |= primary(
                    ui,
                    if en {
                        "Save  ↵"
                    } else {
                        "Сохранить  ↵"
                    },
                    false,
                ) && self.extras.capture.is_none();
                close = ui.button(if en { "Cancel" } else { "Отмена" }).clicked();
            });
        });
        if save || close {
            self.extras.capture = None;
        }
        if close && !save {
            hooks(ctx, &self.extras.prefs);
            super::configure_style(
                ctx,
                self.extras.prefs.appearance.theme_mode,
                self.extras.prefs.appearance.density,
                self.extras.prefs.appearance.app_theme,
                self.extras.prefs.appearance.custom_accent,
            );
        }
        if save {
            match self.save_prefs(self.extras.draft.clone()) {
                Ok(()) => {
                    hooks(ctx, &self.extras.prefs);
                    super::configure_style(
                        ctx,
                        self.extras.prefs.appearance.theme_mode,
                        self.extras.prefs.appearance.density,
                        self.extras.prefs.appearance.app_theme,
                        self.extras.prefs.appearance.custom_accent,
                    );
                    if let Some(a) = next {
                        self.execute(a, ctx)?;
                    }
                    return Ok(true);
                }
                Err(e) => d.error = e.to_string(),
            }
        }
        Ok(close)
    }
}
