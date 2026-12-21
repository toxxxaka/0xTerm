use alacritty_terminal::term::color::Colors;
use alacritty_terminal::vte::ansi::{Color, NamedColor, Rgb};
use egui::Color32;

pub const BACKGROUND: Color32 = Color32::from_rgb(17, 19, 26);
pub const FOREGROUND: Color32 = Color32::from_rgb(216, 222, 233);
pub const BRIGHT_FOREGROUND: Color32 = Color32::from_rgb(236, 239, 244);
pub const CURSOR: Color32 = Color32::from_rgb(255, 204, 102);

use xterm_core::palette::{indexed_rgb, ANSI_COLORS};
/// Resolve an ANSI color to the palette used by the renderer.
pub fn resolve(color: Color, overrides: &Colors) -> Color32 {
    match color {
        Color::Spec(rgb) => from_rgb(rgb),
        Color::Indexed(index) => from_rgb(indexed_rgb(index)),
        Color::Named(name) => from_rgb(named_rgb(name, overrides)),
    }
}

fn named_rgb(name: NamedColor, overrides: &Colors) -> Rgb {
    if let Some(rgb) = overrides[name] {
        return rgb;
    }

    match name {
        NamedColor::Black => ANSI_COLORS[0],
        NamedColor::Red => ANSI_COLORS[1],
        NamedColor::Green => ANSI_COLORS[2],
        NamedColor::Yellow => ANSI_COLORS[3],
        NamedColor::Blue => ANSI_COLORS[4],
        NamedColor::Magenta => ANSI_COLORS[5],
        NamedColor::Cyan => ANSI_COLORS[6],
        NamedColor::White => ANSI_COLORS[7],
        NamedColor::BrightBlack => ANSI_COLORS[8],
        NamedColor::BrightRed => ANSI_COLORS[9],
        NamedColor::BrightGreen => ANSI_COLORS[10],
        NamedColor::BrightYellow => ANSI_COLORS[11],
        NamedColor::BrightBlue => ANSI_COLORS[12],
        NamedColor::BrightMagenta => ANSI_COLORS[13],
        NamedColor::BrightCyan => ANSI_COLORS[14],
        NamedColor::BrightWhite => ANSI_COLORS[15],
        NamedColor::Foreground => rgb(FOREGROUND),
        NamedColor::BrightForeground => rgb(BRIGHT_FOREGROUND),
        NamedColor::Background => rgb(BACKGROUND),
        NamedColor::Cursor => rgb(CURSOR),
        NamedColor::DimBlack => dim(ANSI_COLORS[0]),
        NamedColor::DimRed => dim(ANSI_COLORS[1]),
        NamedColor::DimGreen => dim(ANSI_COLORS[2]),
        NamedColor::DimYellow => dim(ANSI_COLORS[3]),
        NamedColor::DimBlue => dim(ANSI_COLORS[4]),
        NamedColor::DimMagenta => dim(ANSI_COLORS[5]),
        NamedColor::DimCyan => dim(ANSI_COLORS[6]),
        NamedColor::DimWhite => dim(ANSI_COLORS[7]),
        NamedColor::DimForeground => dim(rgb(FOREGROUND)),
    }
}

fn dim(color: Rgb) -> Rgb {
    Rgb {
        r: (color.r as f32 * 0.7) as u8,
        g: (color.g as f32 * 0.7) as u8,
        b: (color.b as f32 * 0.7) as u8,
    }
}

fn rgb(color: Color32) -> Rgb {
    Rgb {
        r: color.r(),
        g: color.g(),
        b: color.b(),
    }
}

fn from_rgb(color: Rgb) -> Color32 {
    Color32::from_rgb(color.r, color.g, color.b)
}

/// Blend a foreground color towards the background for SGR dim text.
pub fn blend_towards(foreground: Color32, background: Color32, amount: f32) -> Color32 {
    let amount = amount.clamp(0.0, 1.0);
    let mix = |foreground: u8, background: u8| {
        (f32::from(foreground) * (1.0 - amount) + f32::from(background) * amount).round() as u8
    };

    Color32::from_rgb(
        mix(foreground.r(), background.r()),
        mix(foreground.g(), background.g()),
        mix(foreground.b(), background.b()),
    )
}

#[derive(Default, Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum Scheme {
    #[default]
    Midnight,
    Forest,
    Ocean,
    Amber,
    Gruvbox,
    Nord,
    Dracula,
    TokyoNight,
    SolarizedDark,
    SolarizedLight,
    Monokai,
    OneDark,
    CatppuccinMocha,
    CatppuccinLatte,
    HighContrast,
}
impl Scheme {
    pub const ALL: &'static [Scheme] = &[
        Self::Midnight,
        Self::Forest,
        Self::Ocean,
        Self::Amber,
        Self::Gruvbox,
        Self::Nord,
        Self::Dracula,
        Self::TokyoNight,
        Self::SolarizedDark,
        Self::SolarizedLight,
        Self::Monokai,
        Self::OneDark,
        Self::CatppuccinMocha,
        Self::CatppuccinLatte,
        Self::HighContrast,
    ];
    pub fn label(self) -> &'static str {
        match self {
            Self::Midnight => "Midnight",
            Self::Forest => "Forest",
            Self::Ocean => "Ocean",
            Self::Amber => "Amber",
            Self::Gruvbox => "Gruvbox",
            Self::Nord => "Nord",
            Self::Dracula => "Dracula",
            Self::TokyoNight => "Tokyo Night",
            Self::SolarizedDark => "Solarized Dark",
            Self::SolarizedLight => "Solarized Light",
            Self::Monokai => "Monokai",
            Self::OneDark => "One Dark",
            Self::CatppuccinMocha => "Catppuccin Mocha",
            Self::CatppuccinLatte => "Catppuccin Latte",
            Self::HighContrast => "High Contrast",
        }
    }
    pub fn palette(self) -> (Color32, Color32) {
        match self {
            Self::Midnight => (BACKGROUND, FOREGROUND),
            Self::Forest => (
                Color32::from_rgb(10, 30, 25),
                Color32::from_rgb(167, 240, 191),
            ),
            Self::Ocean => (
                Color32::from_rgb(10, 28, 52),
                Color32::from_rgb(173, 220, 255),
            ),
            Self::Amber => (
                Color32::from_rgb(32, 21, 13),
                Color32::from_rgb(255, 199, 112),
            ),
            Self::Gruvbox => (
                Color32::from_rgb(40, 40, 40),
                Color32::from_rgb(235, 219, 178),
            ),
            Self::Nord => (
                Color32::from_rgb(46, 52, 64),
                Color32::from_rgb(216, 222, 233),
            ),
            Self::Dracula => (
                Color32::from_rgb(40, 42, 54),
                Color32::from_rgb(248, 248, 242),
            ),
            Self::TokyoNight => (
                Color32::from_rgb(26, 27, 38),
                Color32::from_rgb(192, 202, 245),
            ),
            Self::SolarizedDark => (
                Color32::from_rgb(0, 43, 54),
                Color32::from_rgb(131, 148, 150),
            ),
            Self::SolarizedLight => (
                Color32::from_rgb(253, 246, 227),
                Color32::from_rgb(101, 123, 131),
            ),
            Self::Monokai => (
                Color32::from_rgb(39, 40, 34),
                Color32::from_rgb(248, 248, 242),
            ),
            Self::OneDark => (
                Color32::from_rgb(40, 44, 52),
                Color32::from_rgb(171, 178, 191),
            ),
            Self::CatppuccinMocha => (
                Color32::from_rgb(30, 30, 46),
                Color32::from_rgb(205, 214, 244),
            ),
            Self::CatppuccinLatte => (
                Color32::from_rgb(239, 241, 245),
                Color32::from_rgb(76, 79, 105),
            ),
            Self::HighContrast => (Color32::from_rgb(0, 0, 0), Color32::from_rgb(255, 255, 255)),
        }
    }
    /// Sixteen ANSI colors for recognized palettes; None keeps the classic set.
    pub fn ansi(self) -> Option<[Rgb; 16]> {
        let rgb = |r, g, b| Rgb { r, g, b };
        Some(match self {
            Self::Midnight | Self::Forest | Self::Ocean | Self::Amber => return None,
            Self::Gruvbox => [
                rgb(40, 40, 40),
                rgb(204, 36, 29),
                rgb(152, 151, 26),
                rgb(215, 153, 33),
                rgb(69, 133, 136),
                rgb(177, 98, 134),
                rgb(104, 157, 106),
                rgb(168, 153, 132),
                rgb(146, 131, 116),
                rgb(251, 73, 52),
                rgb(184, 187, 38),
                rgb(250, 189, 47),
                rgb(131, 165, 152),
                rgb(211, 134, 155),
                rgb(142, 192, 124),
                rgb(251, 241, 199),
            ],
            Self::Nord => [
                rgb(59, 66, 82),
                rgb(191, 97, 106),
                rgb(163, 190, 140),
                rgb(235, 203, 139),
                rgb(129, 161, 179),
                rgb(180, 142, 173),
                rgb(136, 192, 208),
                rgb(229, 233, 240),
                rgb(76, 86, 106),
                rgb(191, 97, 106),
                rgb(163, 190, 140),
                rgb(235, 203, 139),
                rgb(129, 161, 179),
                rgb(180, 142, 173),
                rgb(143, 188, 187),
                rgb(236, 239, 244),
            ],
            Self::Dracula => [
                rgb(33, 34, 44),
                rgb(255, 85, 85),
                rgb(80, 250, 123),
                rgb(241, 250, 140),
                rgb(189, 147, 249),
                rgb(255, 121, 198),
                rgb(139, 233, 253),
                rgb(248, 248, 242),
                rgb(98, 114, 164),
                rgb(255, 110, 110),
                rgb(105, 255, 148),
                rgb(255, 255, 165),
                rgb(214, 172, 255),
                rgb(255, 146, 223),
                rgb(164, 255, 255),
                rgb(255, 255, 255),
            ],
            Self::TokyoNight => [
                rgb(21, 22, 30),
                rgb(247, 118, 142),
                rgb(158, 206, 106),
                rgb(224, 175, 104),
                rgb(122, 162, 247),
                rgb(187, 154, 247),
                rgb(125, 207, 255),
                rgb(169, 177, 214),
                rgb(65, 72, 104),
                rgb(255, 137, 158),
                rgb(185, 227, 137),
                rgb(255, 203, 133),
                rgb(137, 180, 255),
                rgb(203, 177, 255),
                rgb(149, 226, 255),
                rgb(192, 202, 245),
            ],
            Self::SolarizedDark => [
                rgb(7, 54, 66),
                rgb(220, 50, 47),
                rgb(133, 153, 0),
                rgb(181, 137, 0),
                rgb(38, 139, 210),
                rgb(211, 54, 130),
                rgb(42, 161, 152),
                rgb(238, 232, 213),
                rgb(0, 43, 54),
                rgb(203, 75, 22),
                rgb(147, 161, 161),
                rgb(101, 123, 131),
                rgb(131, 148, 150),
                rgb(108, 113, 196),
                rgb(147, 161, 161),
                rgb(253, 246, 227),
            ],
            Self::SolarizedLight => [
                rgb(7, 54, 66),
                rgb(220, 50, 47),
                rgb(133, 153, 0),
                rgb(181, 137, 0),
                rgb(38, 139, 210),
                rgb(211, 54, 130),
                rgb(42, 161, 152),
                rgb(238, 232, 213),
                rgb(0, 43, 54),
                rgb(203, 75, 22),
                rgb(147, 161, 161),
                rgb(101, 123, 131),
                rgb(131, 148, 150),
                rgb(108, 113, 196),
                rgb(147, 161, 161),
                rgb(253, 246, 227),
            ],
            Self::Monokai => [
                rgb(39, 40, 34),
                rgb(249, 38, 114),
                rgb(166, 226, 46),
                rgb(244, 213, 74),
                rgb(102, 217, 239),
                rgb(174, 129, 255),
                rgb(102, 217, 239),
                rgb(248, 248, 242),
                rgb(117, 113, 94),
                rgb(249, 38, 114),
                rgb(166, 226, 46),
                rgb(244, 213, 74),
                rgb(102, 217, 239),
                rgb(174, 129, 255),
                rgb(102, 217, 239),
                rgb(248, 248, 242),
            ],
            Self::OneDark => [
                rgb(40, 44, 52),
                rgb(224, 108, 117),
                rgb(152, 195, 121),
                rgb(229, 192, 123),
                rgb(97, 175, 239),
                rgb(198, 120, 221),
                rgb(86, 182, 194),
                rgb(171, 178, 191),
                rgb(92, 99, 112),
                rgb(224, 108, 117),
                rgb(152, 195, 121),
                rgb(229, 192, 123),
                rgb(97, 175, 239),
                rgb(198, 120, 221),
                rgb(86, 182, 194),
                rgb(255, 255, 255),
            ],
            Self::CatppuccinMocha => [
                rgb(69, 71, 90),
                rgb(243, 139, 168),
                rgb(166, 227, 161),
                rgb(249, 226, 175),
                rgb(137, 180, 250),
                rgb(203, 166, 247),
                rgb(148, 226, 213),
                rgb(186, 194, 222),
                rgb(88, 91, 112),
                rgb(243, 139, 168),
                rgb(166, 227, 161),
                rgb(249, 226, 175),
                rgb(137, 180, 250),
                rgb(203, 166, 247),
                rgb(148, 226, 213),
                rgb(198, 208, 245),
            ],
            Self::CatppuccinLatte => [
                rgb(188, 192, 204),
                rgb(210, 15, 57),
                rgb(64, 160, 43),
                rgb(223, 142, 29),
                rgb(30, 102, 245),
                rgb(234, 118, 203),
                rgb(23, 146, 153),
                rgb(172, 176, 190),
                rgb(159, 165, 180),
                rgb(210, 15, 57),
                rgb(64, 160, 43),
                rgb(223, 142, 29),
                rgb(30, 102, 245),
                rgb(234, 118, 203),
                rgb(23, 146, 153),
                rgb(108, 111, 133),
            ],
            Self::HighContrast => [
                rgb(0, 0, 0),
                rgb(255, 60, 60),
                rgb(0, 255, 120),
                rgb(255, 220, 0),
                rgb(80, 160, 255),
                rgb(255, 100, 255),
                rgb(0, 255, 255),
                rgb(255, 255, 255),
                rgb(128, 128, 128),
                rgb(255, 100, 100),
                rgb(100, 255, 160),
                rgb(255, 240, 120),
                rgb(150, 200, 255),
                rgb(255, 160, 255),
                rgb(150, 255, 255),
                rgb(255, 255, 255),
            ],
        })
    }
    #[allow(dead_code)]
    pub fn cursor_color(self) -> Color32 {
        match self {
            Self::Nord => Color32::from_rgb(136, 192, 208),
            Self::Dracula => Color32::from_rgb(255, 121, 198),
            Self::TokyoNight => Color32::from_rgb(122, 162, 247),
            Self::CatppuccinMocha => Color32::from_rgb(245, 224, 220),
            Self::CatppuccinLatte => Color32::from_rgb(114, 135, 253),
            Self::HighContrast => Color32::from_rgb(255, 255, 0),
            Self::SolarizedDark | Self::SolarizedLight => Color32::from_rgb(181, 137, 0),
            _ => CURSOR,
        }
    }
    pub fn resolve(self, c: Color, overrides: &Colors) -> Color32 {
        match c {
            Color::Named(n) if overrides[n].is_none() && n == NamedColor::Background => {
                self.palette().0
            }
            Color::Named(n) if overrides[n].is_none() && n == NamedColor::Foreground => {
                self.palette().1
            }
            Color::Named(n) if overrides[n].is_none() => {
                if let (Some(ansi), Some(idx)) = (self.ansi(), ansi_index(n)) {
                    let c = ansi[idx];
                    Color32::from_rgb(c.r, c.g, c.b)
                } else {
                    resolve(c, overrides)
                }
            }
            _ => resolve(c, overrides),
        }
    }
}
fn ansi_index(n: NamedColor) -> Option<usize> {
    Some(match n {
        NamedColor::Black => 0,
        NamedColor::Red => 1,
        NamedColor::Green => 2,
        NamedColor::Yellow => 3,
        NamedColor::Blue => 4,
        NamedColor::Magenta => 5,
        NamedColor::Cyan => 6,
        NamedColor::White => 7,
        NamedColor::BrightBlack => 8,
        NamedColor::BrightRed => 9,
        NamedColor::BrightGreen => 10,
        NamedColor::BrightYellow => 11,
        NamedColor::BrightBlue => 12,
        NamedColor::BrightMagenta => 13,
        NamedColor::BrightCyan => 14,
        NamedColor::BrightWhite => 15,
        _ => return None,
    })
}
