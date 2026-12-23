//! Shared tokens, palettes, typography and motion for the 0xTerm interface.
//! Terminal glyph metrics and colour schemes are intentionally independent.
use super::*;
use egui::{vec2, FontFamily, Frame, Stroke};

#[allow(dead_code)]
pub const HOVER: f32 = 0.11;
pub const ENTER: f32 = 0.16;
pub const RADIUS: u8 = 8;
pub const RADIUS_CONTROL: u8 = 7;
pub const RADIUS_PANEL: u8 = 12;
pub const RADIUS_DIALOG: u8 = 14;
pub const GAP: f32 = 8.;
pub const ICON: f32 = 16.;
pub const BODY: f32 = 15.;
pub const BUTTON: f32 = 14.;
pub const META: f32 = 13.;
pub const SMALL: f32 = 12.;
pub const MONO: f32 = 13.;
pub const KICKER: f32 = 11.;
pub const TITLE: f32 = 25.;
pub const SECTION: f32 = 19.;
pub const INSET: i8 = 16;

/// Font family names registered from bundled OFL fonts (see chrome::hooks).
pub const DISPLAY_FAMILY: &str = "0xterm-display";
pub const MONO_FAMILY: &str = "0xterm-mono";

/// Bold display face for headings and list titles. Falls back through the
/// bundled humanist family and egui's own fonts.
pub fn display(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(DISPLAY_FAMILY.into()))
}
/// Monospaced face for kickers, metadata codes and UI technical values.
pub fn mono(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(MONO_FAMILY.into()))
}
pub fn body(size: f32) -> FontId {
    FontId::proportional(size)
}

/// Build the base font definitions from bundled fonts. Interface text uses
/// Carlito (humanist, full Cyrillic coverage); codes use Fira Code.
pub fn base_fonts() -> egui::FontDefinitions {
    let mut defs = egui::FontDefinitions::default();
    defs.font_data.insert(
        "0x-interface".into(),
        egui::FontData::from_static(include_bytes!("../../assets/fonts/Carlito-Regular.ttf"))
            .into(),
    );
    defs.font_data.insert(
        "0x-interface-bold".into(),
        egui::FontData::from_static(include_bytes!("../../assets/fonts/Carlito-Bold.ttf")).into(),
    );
    defs.font_data.insert(
        "0x-wayfinding".into(),
        egui::FontData::from_static(include_bytes!("../../assets/fonts/FiraCode-Regular.ttf"))
            .into(),
    );
    if let Some(list) = defs.families.get_mut(&FontFamily::Proportional) {
        list.insert(0, "0x-interface".into());
    }
    let mut display = vec!["0x-interface-bold".into(), "0x-interface".into()];
    if let Some(list) = defs.families.get(&FontFamily::Proportional) {
        for item in list {
            if !display.contains(item) {
                display.push(item.clone());
            }
        }
    }
    defs.families
        .insert(FontFamily::Name(DISPLAY_FAMILY.into()), display);
    let mut mono = vec!["0x-wayfinding".into()];
    if let Some(list) = defs.families.get(&FontFamily::Monospace) {
        for item in list {
            if !mono.contains(item) {
                mono.push(item.clone());
            }
        }
    }
    defs.families
        .insert(FontFamily::Name(MONO_FAMILY.into()), mono);
    defs
}

/// Register bundled base fonts once per context (idempotent). Used by the
/// shell before applying styles so tests and early frames resolve families.
pub fn ensure_fonts(ctx: &egui::Context) {
    let done = egui::Id::unique("0xterm-base-fonts");
    let registered = ctx.data(|d| d.get_temp::<bool>(done).unwrap_or(false));
    if !registered {
        ctx.set_fonts(base_fonts());
        ctx.data_mut(|d| d.insert_temp(done, true));
    }
}

#[derive(Clone, Copy)]
pub struct Ink {
    pub canvas: Color32,
    pub rail: Color32,
    pub surface: Color32,
    pub raised: Color32,
    pub card: Color32,
    pub border: Color32,
    pub border_strong: Color32,
    pub text: Color32,
    pub muted: Color32,
    pub subtle: Color32,
    pub accent: Color32,
    pub primary: Color32,
    pub primary_border: Color32,
    pub on_primary: Color32,
    pub link: Color32,
    pub selected: Color32,
    pub hover: Color32,
    pub control: Color32,
    pub field: Color32,
    pub danger: Color32,
    pub warn: Color32,
    pub live: Color32,
}
impl Ink {
    pub fn new(dark: bool) -> Self {
        let c = Color32::from_rgb;
        if dark {
            // Junction · Midnight Glass: deep midnight blue, graphite and
            // restrained electric-blue accents. Teal remains semantic (live),
            // amber warns, red is reserved for errors/destructive actions.
            Self {
                canvas: c(16, 20, 29),
                rail: c(12, 17, 25),
                surface: c(23, 30, 42),
                raised: c(32, 42, 57),
                card: c(20, 27, 38),
                border: c(48, 61, 80),
                border_strong: c(76, 96, 124),
                text: c(229, 234, 243),
                muted: c(155, 170, 192),
                subtle: c(112, 128, 150),
                accent: c(120, 185, 245),
                primary: c(84, 139, 255),
                primary_border: c(132, 172, 255),
                on_primary: c(7, 14, 28),
                link: c(120, 185, 245),
                selected: c(31, 57, 94),
                hover: c(29, 40, 56),
                control: c(32, 42, 57),
                field: c(12, 17, 26),
                danger: c(255, 107, 107),
                warn: c(242, 184, 75),
                live: c(62, 214, 181),
            }
        } else {
            Self {
                canvas: c(238, 242, 248),
                rail: c(228, 234, 243),
                surface: c(255, 255, 255),
                raised: c(255, 255, 255),
                card: c(244, 247, 252),
                border: c(203, 213, 227),
                border_strong: c(148, 164, 185),
                text: c(23, 34, 52),
                muted: c(91, 107, 130),
                subtle: c(122, 138, 160),
                accent: c(47, 111, 228),
                primary: c(37, 99, 235),
                primary_border: c(29, 79, 191),
                on_primary: c(255, 255, 255),
                link: c(29, 95, 208),
                selected: c(214, 228, 255),
                hover: c(228, 236, 247),
                control: c(232, 238, 247),
                field: c(255, 255, 255),
                danger: c(201, 65, 65),
                warn: c(138, 90, 0),
                live: c(14, 143, 122),
            }
        }
    }
    pub fn of(ui: &Ui) -> Self {
        let ctx = ui.ctx();
        let theme = active_theme(ctx);
        let ink = Self::for_theme(theme, ui.visuals().dark_mode);
        let ink = with_accent(ink, active_accent(ctx));
        with_glass(ink, glass(ctx))
    }
}

impl Ink {
    /// Theme-aware palette. Junction uses the reviewed dark/light pair;
    /// the named application themes have a fixed polarity and derived ladder.
    pub fn for_theme(theme: session::AppTheme, dark: bool) -> Self {
        use session::AppTheme as T;
        if theme == T::Junction {
            return Self::new(dark);
        }
        let c = Color32::from_rgb;
        let dark_theme = theme.dark();
        struct Seed {
            canvas: Color32,
            surface: Color32,
            text: Color32,
            muted: Color32,
            primary: Color32,
            on_primary: Color32,
            accent: Color32,
            danger: Color32,
            warn: Color32,
        }
        let s = match theme {
            T::Junction => unreachable!(),
            T::SoftMidnight => Seed {
                canvas: c(16, 20, 31),
                surface: c(24, 30, 46),
                text: c(232, 236, 248),
                muted: c(154, 164, 191),
                primary: c(139, 157, 255),
                on_primary: c(11, 16, 32),
                accent: c(255, 184, 107),
                danger: c(255, 122, 133),
                warn: c(241, 196, 15),
            },
            T::Graphite => Seed {
                canvas: c(20, 20, 20),
                surface: c(32, 32, 32),
                text: c(237, 237, 237),
                muted: c(160, 160, 160),
                primary: c(110, 168, 254),
                on_primary: c(8, 21, 43),
                accent: c(240, 163, 94),
                danger: c(255, 107, 107),
                warn: c(229, 181, 103),
            },
            T::Nord => Seed {
                canvas: c(36, 41, 51),
                surface: c(46, 52, 64),
                text: c(236, 239, 244),
                muted: c(163, 171, 184),
                primary: c(136, 192, 208),
                on_primary: c(20, 33, 42),
                accent: c(208, 135, 112),
                danger: c(191, 97, 106),
                warn: c(235, 203, 139),
            },
            T::Catppuccin => Seed {
                canvas: c(24, 24, 37),
                surface: c(30, 30, 46),
                text: c(205, 214, 244),
                muted: c(166, 173, 200),
                primary: c(137, 180, 250),
                on_primary: c(17, 17, 27),
                accent: c(245, 169, 127),
                danger: c(243, 139, 168),
                warn: c(249, 226, 175),
            },
            T::TokyoNight => Seed {
                canvas: c(21, 22, 30),
                surface: c(26, 27, 38),
                text: c(192, 202, 245),
                muted: c(154, 165, 206),
                primary: c(122, 162, 247),
                on_primary: c(11, 14, 24),
                accent: c(255, 158, 100),
                danger: c(247, 118, 142),
                warn: c(224, 175, 104),
            },
            T::Dracula => Seed {
                canvas: c(25, 26, 33),
                surface: c(40, 42, 54),
                text: c(248, 248, 242),
                muted: c(158, 167, 184),
                primary: c(189, 147, 249),
                on_primary: c(27, 16, 41),
                accent: c(255, 121, 198),
                danger: c(255, 85, 85),
                warn: c(241, 250, 140),
            },
            T::Gruvbox => Seed {
                canvas: c(29, 32, 33),
                surface: c(40, 40, 40),
                text: c(235, 219, 178),
                muted: c(168, 153, 132),
                primary: c(131, 165, 152),
                on_primary: c(18, 32, 28),
                accent: c(254, 128, 25),
                danger: c(251, 73, 52),
                warn: c(250, 189, 47),
            },
            T::OneDark => Seed {
                canvas: c(30, 33, 39),
                surface: c(40, 44, 52),
                text: c(171, 178, 191),
                muted: c(130, 137, 151),
                primary: c(97, 175, 239),
                on_primary: c(13, 26, 38),
                accent: c(229, 192, 123),
                danger: c(224, 108, 117),
                warn: c(229, 192, 123),
            },
            T::SolarizedLight => Seed {
                canvas: c(238, 232, 213),
                surface: c(253, 246, 227),
                text: c(7, 54, 66),
                muted: c(88, 110, 117),
                primary: c(38, 139, 210),
                on_primary: c(255, 255, 255),
                accent: c(203, 75, 22),
                danger: c(220, 50, 47),
                warn: c(181, 137, 0),
            },
            T::HighContrast => Seed {
                canvas: c(0, 0, 0),
                surface: c(11, 11, 11),
                text: c(255, 255, 255),
                muted: c(208, 208, 208),
                primary: c(0, 229, 255),
                on_primary: c(0, 34, 38),
                accent: c(255, 212, 0),
                danger: c(255, 64, 64),
                warn: c(255, 212, 0),
            },
        };
        let mix = |a: Color32, b: Color32, t: f32| a.lerp_to_gamma(b, t);
        let black = c(0, 0, 0);
        let white = c(255, 255, 255);
        if dark_theme {
            Self {
                canvas: s.canvas,
                rail: mix(s.canvas, black, 0.40),
                surface: s.surface,
                raised: mix(s.surface, s.text, 0.06),
                card: mix(s.surface, s.canvas, 0.26),
                border: mix(s.canvas, s.text, 0.16),
                border_strong: mix(s.canvas, s.text, 0.30),
                text: s.text,
                muted: s.muted,
                subtle: mix(s.muted, s.canvas, 0.36),
                accent: s.accent,
                primary: s.primary,
                primary_border: mix(s.primary, white, 0.30),
                on_primary: s.on_primary,
                link: mix(s.primary, white, 0.22),
                selected: mix(s.primary, s.canvas, 0.76),
                hover: mix(s.surface, s.text, 0.08),
                control: mix(s.surface, s.text, 0.11),
                field: mix(s.canvas, black, 0.35),
                danger: s.danger,
                warn: s.warn,
                live: s.primary,
            }
        } else {
            Self {
                canvas: s.canvas,
                rail: mix(s.canvas, s.text, 0.07),
                surface: s.surface,
                raised: mix(s.surface, white, 0.55),
                card: mix(s.surface, s.canvas, 0.45),
                border: mix(s.canvas, s.text, 0.18),
                border_strong: mix(s.canvas, s.text, 0.35),
                text: s.text,
                muted: s.muted,
                subtle: mix(s.muted, s.canvas, 0.28),
                accent: s.accent,
                primary: s.primary,
                primary_border: mix(s.primary, black, 0.22),
                on_primary: s.on_primary,
                link: mix(s.primary, black, 0.18),
                selected: mix(s.primary, s.canvas, 0.80),
                hover: mix(s.canvas, s.text, 0.06),
                control: mix(s.canvas, s.text, 0.09),
                field: mix(s.surface, white, 0.55),
                danger: s.danger,
                warn: s.warn,
                live: s.primary,
            }
        }
    }
}

fn theme_key() -> egui::Id {
    egui::Id::unique("0xterm-app-theme")
}
fn accent_key() -> egui::Id {
    egui::Id::unique("0xterm-custom-accent")
}

/// Publish the active application theme/custom accent in context data so
/// every primitive reads the same tokens without threading parameters.
pub fn set_theme(ctx: &egui::Context, theme: session::AppTheme, custom_accent: Option<u32>) {
    ctx.data_mut(|d| {
        d.insert_temp(theme_key(), theme);
        d.insert_temp(accent_key(), custom_accent);
    });
}
fn active_theme(ctx: &egui::Context) -> session::AppTheme {
    ctx.data(|d| d.get_temp(theme_key()).unwrap_or_default())
}
fn active_accent(ctx: &egui::Context) -> Option<u32> {
    ctx.data(|d| d.get_temp(accent_key()).unwrap_or(None))
}
fn with_accent(mut p: Ink, accent: Option<u32>) -> Ink {
    let Some(v) = accent else { return p };
    let accent = Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8);
    let dark_mode = matches!(
        p.canvas.r() as u16 + p.canvas.g() as u16 + p.canvas.b() as u16,
        0..=380
    );
    let on = if accent.r() as u16 + accent.g() as u16 + accent.b() as u16 > 430 {
        Color32::from_rgb(4, 24, 24)
    } else {
        Color32::WHITE
    };
    p.primary = accent;
    p.primary_border = if dark_mode {
        accent.lerp_to_gamma(Color32::WHITE, 0.3)
    } else {
        accent.lerp_to_gamma(Color32::BLACK, 0.22)
    };
    p.on_primary = on;
    p.link = if dark_mode {
        accent.lerp_to_gamma(Color32::WHITE, 0.22)
    } else {
        accent.lerp_to_gamma(Color32::BLACK, 0.18)
    };
    p
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Glass {
    pub active: bool,
    pub intensity: f32,
    pub opacity: f32,
    pub blur: f32,
}
impl Default for Glass {
    fn default() -> Self {
        Self {
            active: false,
            intensity: 0.6,
            opacity: 0.84,
            blur: 0.5,
        }
    }
}
fn glass_key() -> egui::Id {
    egui::Id::unique("0xterm-glass-v1")
}
/// Publish the effective Liquid Glass parameters for this frame. Glass is
/// automatically disabled by the compatibility fallback and in battery-saver /
/// compatibility performance modes.
pub fn set_glass(ctx: &egui::Context, a: Option<&session::Appearance>) {
    let glass = match a {
        Some(a) => {
            let enabled = a.appearance_mode == session::AppearanceMode::LiquidGlass
                && !a.glass_fallback
                && !matches!(
                    a.performance,
                    session::PerformanceMode::BatterySaver
                        | session::PerformanceMode::Compatibility
                )
                && !xterm_core::platform::is_remote_session();
            Glass {
                active: enabled,
                intensity: a.glass_intensity.min(100) as f32 / 100.,
                opacity: (a.surface_opacity.clamp(60, 100) as f32) / 100.,
                blur: a.blur_intensity.min(100) as f32 / 100.,
            }
        }
        None => Glass::default(),
    };
    ctx.data_mut(|d| d.insert_temp(glass_key(), glass));
}
pub fn glass(ctx: &egui::Context) -> Glass {
    ctx.data(|d| d.get_temp(glass_key()).unwrap_or_default())
}
pub fn glass_active(ctx: &egui::Context) -> bool {
    glass(ctx).active
}
fn with_glass(mut p: Ink, g: Glass) -> Ink {
    if !g.active {
        return p;
    }
    let dark = (p.canvas.r() as u16 + p.canvas.g() as u16 + p.canvas.b() as u16) <= 380;
    let k = ((0.35 + 0.65 * g.intensity) * (0.85 + 0.15 * g.blur)).clamp(0.0, 1.0);
    let a = |color: Color32, base: f32| -> Color32 {
        let alpha = ((base * g.opacity).clamp(0.58, 1.0) * 255.) as u8;
        Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), alpha)
    };
    if dark {
        // Layered midnight glass: cool navy tint on translucent surfaces,
        // brighter cool rims and restrained internal lift.
        let glass_tint = Color32::from_rgb(58, 92, 148);
        p.rail = a(p.rail.lerp_to_gamma(glass_tint, 0.20 * k), 0.80);
        p.surface = a(p.surface.lerp_to_gamma(glass_tint, 0.32 * k), 0.72);
        p.raised = a(p.raised.lerp_to_gamma(glass_tint, 0.36 * k), 0.66);
        p.card = a(p.card.lerp_to_gamma(glass_tint, 0.26 * k), 0.68);
        p.control = a(p.control.lerp_to_gamma(glass_tint, 0.28 * k), 0.62);
        p.field = a(p.field.lerp_to_gamma(glass_tint, 0.16 * k), 0.74);
        p.border = p
            .border
            .lerp_to_gamma(Color32::from_rgb(152, 196, 255), 0.45 * k);
        p.border_strong = p
            .border_strong
            .lerp_to_gamma(Color32::from_rgb(205, 228, 255), 0.48 * k);
        p.hover = a(p.hover.lerp_to_gamma(glass_tint, 0.28 * k), 0.60);
        p.selected = a(
            p.selected
                .lerp_to_gamma(Color32::from_rgb(66, 124, 220), 0.30 * k),
            0.74,
        );
    } else {
        let glass_tint = Color32::from_rgb(214, 230, 252);
        p.rail = a(p.rail.lerp_to_gamma(glass_tint, 0.36 * k), 0.82);
        p.surface = a(p.surface.lerp_to_gamma(glass_tint, 0.30 * k), 0.74);
        p.raised = a(p.raised.lerp_to_gamma(glass_tint, 0.28 * k), 0.68);
        p.card = a(p.card.lerp_to_gamma(glass_tint, 0.32 * k), 0.70);
        p.control = a(p.control.lerp_to_gamma(glass_tint, 0.28 * k), 0.66);
        p.field = a(p.field.lerp_to_gamma(glass_tint, 0.18 * k), 0.78);
        p.border = p
            .border
            .lerp_to_gamma(Color32::from_rgb(255, 255, 255), 0.50 * k);
        p.border_strong = p
            .border_strong
            .lerp_to_gamma(Color32::from_rgb(255, 255, 255), 0.40 * k);
        p.hover = a(p.hover.lerp_to_gamma(glass_tint, 0.32 * k), 0.62);
        p.selected = a(
            p.selected
                .lerp_to_gamma(Color32::from_rgb(170, 204, 255), 0.24 * k),
            0.74,
        );
    }
    p
}

/// Paint the calm glass backdrop: a single smooth GPU mesh gradient (no
/// decorative blobs or geometric shapes). Cheap: four vertices, two triangles.
pub fn paint_glass_backdrop(ui: &Ui, rect: egui::Rect, dark: bool) {
    let g = glass(ui.ctx());
    if !g.active || rect.width() < 1. || rect.height() < 1. {
        return;
    }
    let k = ((0.35 + 0.65 * g.intensity) * (0.85 + 0.15 * g.blur)).clamp(0.0, 1.0);
    let (tl, tr, bl, br) = if dark {
        (
            Color32::from_rgb(24, 35, 56),
            Color32::from_rgb(15, 23, 39),
            Color32::from_rgb(10, 15, 26),
            Color32::from_rgb(8, 12, 20),
        )
    } else {
        (
            Color32::from_rgb(244, 248, 255),
            Color32::from_rgb(235, 242, 252),
            Color32::from_rgb(226, 234, 246),
            Color32::from_rgb(220, 229, 242),
        )
    };
    let mix = |c: Color32, base: Color32| c.lerp_to_gamma(base, 0.55 - 0.25 * k);
    let (tl, tr, bl, br) = if dark {
        (
            mix(tl, Color32::from_rgb(17, 23, 35)),
            mix(tr, Color32::from_rgb(12, 17, 27)),
            mix(bl, Color32::from_rgb(9, 13, 21)),
            mix(br, Color32::from_rgb(7, 10, 17)),
        )
    } else {
        (
            mix(tl, Color32::from_rgb(240, 244, 251)),
            mix(tr, Color32::from_rgb(232, 238, 249)),
            mix(bl, Color32::from_rgb(226, 233, 245)),
            mix(br, Color32::from_rgb(221, 230, 243)),
        )
    };
    let mut mesh = egui::Mesh::default();
    let uv = egui::epaint::WHITE_UV;
    let base = mesh.vertices.len() as u32;
    for (pos, color) in [
        (rect.left_top(), tl),
        (rect.right_top(), tr),
        (rect.left_bottom(), bl),
        (rect.right_bottom(), br),
    ] {
        mesh.vertices.push(egui::epaint::Vertex { pos, uv, color });
    }
    mesh.indices
        .extend_from_slice(&[base, base + 1, base + 2, base + 2, base + 1, base + 3]);
    ui.painter().add(egui::Shape::mesh(mesh));
    if !dark {
        // Subtle cool satin sheen at the top edge.
        let mut sheen = egui::Mesh::default();
        let base = sheen.vertices.len() as u32;
        let top = Color32::from_rgba_unmultiplied(255, 255, 255, (60. * k) as u8);
        let mid = Color32::from_rgba_unmultiplied(255, 255, 255, 0);
        let y1 = rect.top() + rect.height() * 0.18;
        for (pos, color) in [
            (rect.left_top(), top),
            (rect.right_top(), top),
            (egui::pos2(rect.left(), y1), mid),
            (egui::pos2(rect.right(), y1), mid),
        ] {
            sheen.vertices.push(egui::epaint::Vertex { pos, uv, color });
        }
        sheen
            .indices
            .extend_from_slice(&[base, base + 1, base + 2, base + 2, base + 1, base + 3]);
        ui.painter().add(egui::Shape::mesh(sheen));
    }
}

/// Functional wayfinding identity for a workspace: station code, line name
/// and a colour that stays legible in both themes.
#[derive(Clone, Copy)]
pub struct Route {
    pub code: &'static str,
    pub name: &'static str,
    pub dark: Color32,
    pub light: Color32,
}
impl Route {
    pub fn color(&self, dark: bool) -> Color32 {
        if dark {
            self.dark
        } else {
            self.light
        }
    }
    pub fn color_ui(&self, ui: &Ui) -> Color32 {
        self.color(ui.visuals().dark_mode)
    }
}
pub fn route(a: Action) -> Route {
    let c = Color32::from_rgb;
    let (code, name, dark, light) = match a {
        Ssh => ("C-01", "HOSTS", c(96, 152, 255), c(37, 99, 235)),
        Keys => ("C-02", "KEYS", c(245, 186, 91), c(143, 88, 8)),
        Tunnels => ("C-03", "ROUTES", c(123, 211, 137), c(47, 125, 58)),
        Sftp => ("C-04", "FILES", c(91, 184, 255), c(17, 108, 158)),
        Custom | Snippets => ("T-01", "SNIPPETS", c(245, 138, 184), c(176, 58, 106)),
        Containers => ("T-02", "CONTAINERS", c(179, 155, 255), c(98, 66, 196)),
        Backup => ("T-03", "BACKUPS", c(57, 217, 197), c(11, 117, 108)),
        Profiles => ("T-04", "SHELLS", c(111, 214, 232), c(12, 111, 134)),
        Logs => ("T-05", "LOGS", c(143, 170, 220), c(63, 95, 153)),
        Tasks => ("T-06", "TASKS", c(142, 167, 255), c(63, 85, 184)),
        Daemon => ("T-07", "DAEMON", c(167, 182, 199), c(66, 87, 108)),
        Blocks => ("T-08", "BLOCKS", c(77, 201, 182), c(14, 114, 103)),
        Projects => ("W-01", "PROJECTS", c(112, 196, 255), c(28, 118, 190)),
        Spaces => ("W-02", "WORKSPACES", c(90, 200, 216), c(14, 114, 128)),
        Settings => ("S-01", "SETTINGS", c(169, 184, 200), c(76, 92, 107)),
        Update => ("S-02", "UPDATES", c(154, 217, 139), c(61, 122, 49)),
        Palette => ("P-00", "COMMAND", c(120, 185, 245), c(37, 99, 235)),
        Find => ("F-01", "SEARCH", c(91, 184, 255), c(17, 108, 158)),
        Broadcast => ("T-09", "BROADCAST", c(112, 196, 255), c(28, 118, 190)),
        Save => ("W-03", "SESSION", c(154, 217, 139), c(61, 122, 49)),
        _ => ("0x", "TERMINAL", c(84, 139, 255), c(37, 99, 235)),
    };
    Route {
        code,
        name,
        dark,
        light,
    }
}

/// Small monospaced wayfinding kicker, e.g. `C-01 / HOSTS`.
pub fn kicker_text(ui: &mut Ui, text: &str, color: Color32) {
    let mut job =
        egui::text::LayoutJob::simple_singleline(text.to_uppercase(), mono(KICKER), color);
    if let Some(section) = job.sections.first_mut() {
        section.format.extra_letter_spacing = 0.9;
    }
    ui.add(egui::Label::new(job).selectable(false));
}

#[allow(dead_code)]
pub fn style(s: &mut egui::Style, dark: bool, compact: bool) {
    style_for(s, dark, compact, session::AppTheme::Junction, None);
}
pub fn style_for(
    s: &mut egui::Style,
    dark: bool,
    compact: bool,
    theme: session::AppTheme,
    custom_accent: Option<u32>,
) {
    let p = with_accent(Ink::for_theme(theme, dark), custom_accent);
    let v = &mut s.visuals;
    v.panel_fill = p.canvas;
    v.window_fill = p.raised;
    v.window_stroke = Stroke::new(1., p.border_strong);
    v.window_corner_radius = RADIUS_DIALOG.into();
    v.menu_corner_radius = (RADIUS + 2).into();
    v.window_shadow = egui::epaint::Shadow {
        offset: [0, 6],
        blur: 24,
        spread: 0,
        color: if dark {
            Color32::from_rgba_unmultiplied(0, 0, 0, 120)
        } else {
            Color32::from_rgba_unmultiplied(30, 50, 80, 34)
        },
    };
    v.faint_bg_color = p.surface;
    v.extreme_bg_color = p.field;
    v.hyperlink_color = p.link;
    v.selection.bg_fill = p.selected;
    v.selection.stroke = Stroke::new(1.4, p.link);
    v.error_fg_color = p.danger;
    v.warn_fg_color = p.warn;
    v.weak_text_color = Some(p.muted);
    let w = &mut v.widgets;
    for (state, fill, fg, line) in [
        (&mut w.noninteractive, p.canvas, p.text, p.border),
        (&mut w.inactive, p.control, p.text, p.border),
        (&mut w.hovered, p.hover, p.text, p.border_strong),
        (&mut w.active, p.selected, p.text, p.link),
        (&mut w.open, p.selected, p.text, p.link),
    ] {
        state.bg_fill = fill;
        state.weak_bg_fill = fill;
        state.fg_stroke = Stroke::new(1.25, fg);
        state.bg_stroke = Stroke::new(if line == p.link { 1.4 } else { 1. }, line);
        state.corner_radius = RADIUS_CONTROL.into();
        state.expansion = 0.;
    }
    w.inactive.fg_stroke = Stroke::new(1.35, p.text);
    w.hovered.fg_stroke = Stroke::new(1.35, p.text);
    w.active.fg_stroke = Stroke::new(1.35, p.text);
    s.spacing.button_padding = if compact { vec2(9., 4.) } else { vec2(13., 7.) };
    s.spacing.item_spacing = if compact { vec2(7., 5.) } else { vec2(10., 7.) };
    s.spacing.interact_size = vec2(0., if compact { 28. } else { 34. });
    s.spacing.window_margin = egui::Margin::same(if compact { 12 } else { 18 });
    s.spacing.icon_width = ICON;
    s.spacing.scroll = egui::style::ScrollStyle::floating();
    s.spacing.scroll.bar_width = 8.;
    s.spacing.scroll.floating_width = 5.;
    s.spacing.scroll.floating_allocated_width = 8.;
    s.spacing.scroll.dormant_handle_opacity = 0.45;
    s.spacing.scroll.active_handle_opacity = 0.7;
    s.spacing.scroll.interact_handle_opacity = 0.95;
    s.spacing.scroll.dormant_background_opacity = 0.;
    s.spacing.scroll.active_background_opacity = 0.0;
    s.spacing.scroll.interact_background_opacity = 0.18;
    s.spacing.scroll.foreground_color = false;
    s.animation_time = ENTER;
    for (kind, size) in [
        (TextStyle::Small, SMALL),
        (TextStyle::Body, BODY),
        (TextStyle::Button, BUTTON),
    ] {
        s.text_styles.insert(kind, FontId::proportional(size));
    }
    s.text_styles.insert(
        TextStyle::Heading,
        display(if compact { TITLE - 2. } else { TITLE }),
    );
    s.text_styles.insert(TextStyle::Monospace, mono(MONO));
}

pub fn panel_shadow(ui: &Ui) -> egui::epaint::Shadow {
    let dark = ui.visuals().dark_mode;
    if glass_active(ui.ctx()) {
        egui::epaint::Shadow {
            offset: [0, 5],
            blur: 18,
            spread: 0,
            color: if dark {
                Color32::from_rgba_unmultiplied(0, 0, 0, 120)
            } else {
                Color32::from_rgba_unmultiplied(30, 50, 80, 36)
            },
        }
    } else {
        egui::epaint::Shadow::NONE
    }
}
pub fn card_frame(ui: &Ui, fill: Color32, border: Color32, radius: u8) -> Frame {
    let glass = glass_active(ui.ctx());
    Frame::NONE
        .fill(fill)
        .stroke(Stroke::new(1., border))
        .inner_margin(if glass { 16 } else { 14 })
        .corner_radius(if glass { radius.max(14) } else { radius })
        .shadow(panel_shadow(ui))
}
pub fn card(ui: &Ui) -> Frame {
    let p = Ink::of(ui);
    card_frame(ui, p.card, p.border, RADIUS_PANEL)
}
/// Raised panel used for primary content surfaces.
pub fn panel_frame(ui: &Ui, raised: bool) -> Frame {
    let p = Ink::of(ui);
    card_frame(
        ui,
        if raised { p.raised } else { p.surface },
        p.border,
        RADIUS_PANEL,
    )
}
pub fn primary_button(ui: &Ui, label: &str) -> egui::Button<'static> {
    let p = Ink::of(ui);
    egui::Button::new(RichText::new(label.to_owned()).strong().color(p.on_primary))
        .fill(p.primary)
        .stroke(Stroke::new(1., p.primary_border))
        .corner_radius(RADIUS_CONTROL)
        .min_size(vec2(0., 34.))
}
pub fn danger_button(ui: &Ui, label: &str) -> egui::Button<'static> {
    let p = Ink::of(ui);
    egui::Button::new(RichText::new(label.to_owned()).color(p.danger))
        .fill(p.control)
        .stroke(Stroke::new(1., p.danger))
        .corner_radius(RADIUS_CONTROL)
        .min_size(vec2(0., 34.))
}
pub fn badge(ui: &mut Ui, label: &str, active: bool) {
    let p = Ink::of(ui);
    Frame::NONE
        .fill(if active { p.selected } else { p.control })
        .corner_radius(RADIUS_CONTROL)
        .inner_margin(egui::Margin::symmetric(8, 3))
        .show(ui, |ui| {
            ui.label(
                RichText::new(label)
                    .size(META)
                    .color(if active { p.link } else { p.muted }),
            );
        });
}
pub fn empty(ui: &mut Ui, title: &str, hint: &str) {
    card(ui).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.add_space(GAP);
        ui.label(RichText::new(title).font(display(17.)));
        ui.weak(hint);
        ui.add_space(GAP);
    });
}
pub fn ease(t: f32) -> f32 {
    1. - (1. - t).powi(3)
}
pub fn motion(a: &session::Appearance, focused: bool, system: bool) -> bool {
    focused
        && system
        && !a.reduce_motion
        && !matches!(
            a.performance,
            session::PerformanceMode::BatterySaver | session::PerformanceMode::Compatibility
        )
}
pub fn tween(ui: &Ui, id: egui::Id, on: bool) -> f32 {
    let duration = ui.style().animation_time;
    if duration == 0. {
        return f32::from(on);
    }
    ui.ctx()
        .animate_bool_with_time_and_easing(id, on, duration * 0.7, ease)
}
#[derive(Default)]
pub struct Motion {
    last: Option<Action>,
    since: f64,
    toast: String,
    expires: f64,
    pub system: Option<(std::time::Instant, bool)>,
}
impl Motion {
    pub fn begin(&mut self, ui: &mut Ui, a: &session::Appearance, page: Option<Action>) {
        let now = ui.input(|i| i.time);
        if self.last != page {
            self.last = page;
            self.since = now;
        }
        let focused = ui.input(|i| i.focused && i.viewport().minimized != Some(true));
        let system =
            if let Some((_, value)) = self.system.filter(|(at, _)| at.elapsed().as_secs() < 3) {
                value
            } else {
                #[cfg(windows)]
                let value = crate::windows::animations_enabled();
                #[cfg(not(windows))]
                let value = std::env::var_os("REDUCE_MOTION").is_none();
                let adaptive = a.performance == session::PerformanceMode::Automatic;
                let value = value
                    && !(adaptive
                        && (xterm_core::platform::is_remote_session()
                            || xterm_core::platform::on_battery() == Some(true)));
                self.system = Some((std::time::Instant::now(), value));
                value
            };
        let duration = if motion(a, focused, system) {
            ENTER * (a.animation_intensity.min(100) as f32 / 100.)
        } else {
            0.
        };
        if ui.ctx().global_style().animation_time != duration {
            ui.ctx().global_style_mut(|s| s.animation_time = duration);
        }
        if ui.style().animation_time != duration {
            ui.style_mut().animation_time = duration;
        }
    }
    pub fn reveal(&self, ui: &mut Ui) {
        if ui.style().animation_time == 0. {
            return;
        }
        let t = ((ui.input(|i| i.time) - self.since) as f32 / ENTER).clamp(0., 1.);
        if t < 1. {
            ui.multiply_opacity(0.78 + 0.22 * ease(t));
            ui.ctx().request_repaint();
        }
    }
    pub fn toast(&mut self, ui: &Ui, message: &mut String) {
        if message.is_empty() {
            self.toast.clear();
            return;
        }
        let now = ui.input(|i| i.time);
        if self.toast != *message {
            self.toast.clone_from(message);
            self.expires = now + 6.;
        }
        if now >= self.expires {
            message.clear();
            self.toast.clear();
            return;
        }
        let left = (self.expires - now) as f32;
        let fade = ui.style().animation_time;
        let opacity = if fade > 0. && left <= fade {
            ui.ctx().request_repaint();
            ease(left / fade)
        } else {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_secs_f32(left - fade));
            1.
        };
        let width = (ui.ctx().content_rect().width() - 48.).clamp(120., 460.);
        egui::Area::new(egui::Id::unique("notice-toast"))
            .anchor(egui::Align2::RIGHT_BOTTOM, vec2(-16., -42.))
            .order(egui::Order::Foreground)
            .movable(false)
            .show(ui.ctx(), |ui| {
                ui.multiply_opacity(opacity);
                let p = Ink::of(ui);
                Frame::NONE
                    .fill(p.raised)
                    .stroke(Stroke::new(1., p.border_strong))
                    .corner_radius(RADIUS_PANEL)
                    .inner_margin(egui::Margin::symmetric(14, 10))
                    .show(ui, |ui| {
                        ui.set_max_width(width);
                        ui.horizontal(|ui| {
                            let (dot, _) =
                                ui.allocate_exact_size(vec2(8., 8.), egui::Sense::hover());
                            ui.painter().circle_filled(dot.center(), 4., p.accent);
                            if ui.small_button("×").clicked() {
                                message.clear();
                            }
                            ui.add(egui::Label::new(message.as_str()).truncate())
                                .on_hover_text(message.as_str());
                        });
                    });
            });
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn motion_preferences() {
        let mut a = session::Appearance::default();
        assert!(motion(&a, true, true));
        assert!(!motion(&a, false, true));
        assert!(!motion(&a, true, false));
        a.reduce_motion = true;
        assert!(!motion(&a, true, true));
        a.reduce_motion = false;
        for mode in [
            session::PerformanceMode::BatterySaver,
            session::PerformanceMode::Compatibility,
        ] {
            a.performance = mode;
            assert!(!motion(&a, true, true));
        }
        assert_eq!((ease(0.), ease(1.)), (0., 1.));
    }
    #[test]
    fn routes_are_distinct_and_palette_is_separated() {
        let dark = Ink::new(true);
        let light = Ink::new(false);
        assert_ne!(dark.surface, dark.canvas);
        assert_ne!(dark.raised, dark.surface);
        assert_ne!(light.surface, light.canvas);
        assert_ne!(light.primary, light.accent);
        let hosts = route(Ssh).color(true);
        let backup = route(Backup).color(true);
        assert_ne!(hosts, backup);
        assert_eq!(route(Ssh).code, "C-01");
    }

    #[test]
    fn header_labels_derive_from_single_version_source() {
        let source = include_str!("chrome.rs");
        assert!(source.contains("xterm_core::VERSION"));
        assert!(!source.contains("v1.0."));
        assert!(!source.contains("0xTerm · 1.0."));
        // Junction dark primary is restrained electric blue (not red/orange).
        let p = Ink::new(true);
        assert!(p.primary.b() > 220 && p.primary.r() < 120);
        assert!(p.danger.r() > 220 && p.danger.g() < 160, "errors stay red");
        assert_ne!(p.live, p.primary, "live semantic stays teal");
        assert_eq!(route(Ssh).code, "C-01");
    }
}
