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
}
impl Scheme {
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
            _ => resolve(c, overrides),
        }
    }
}
