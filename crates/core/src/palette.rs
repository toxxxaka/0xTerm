use alacritty_terminal::vte::ansi::Rgb;
pub const ANSI_COLORS: [Rgb; 16] = [
    Rgb {
        r: 59,
        g: 66,
        b: 82,
    },
    Rgb {
        r: 191,
        g: 97,
        b: 106,
    },
    Rgb {
        r: 163,
        g: 190,
        b: 140,
    },
    Rgb {
        r: 235,
        g: 203,
        b: 139,
    },
    Rgb {
        r: 129,
        g: 161,
        b: 193,
    },
    Rgb {
        r: 180,
        g: 142,
        b: 173,
    },
    Rgb {
        r: 136,
        g: 192,
        b: 208,
    },
    Rgb {
        r: 229,
        g: 233,
        b: 240,
    },
    Rgb {
        r: 95,
        g: 103,
        b: 122,
    },
    Rgb {
        r: 215,
        g: 126,
        b: 137,
    },
    Rgb {
        r: 184,
        g: 208,
        b: 168,
    },
    Rgb {
        r: 247,
        g: 220,
        b: 164,
    },
    Rgb {
        r: 151,
        g: 178,
        b: 204,
    },
    Rgb {
        r: 202,
        g: 171,
        b: 195,
    },
    Rgb {
        r: 165,
        g: 210,
        b: 222,
    },
    Rgb {
        r: 255,
        g: 255,
        b: 255,
    },
];

/// RGB value for a 256-color palette index.
pub fn indexed_rgb(index: u8) -> Rgb {
    match index {
        0..=15 => ANSI_COLORS[index as usize],
        16..=231 => {
            let offset = index - 16;
            let red = offset / 36;
            let green = (offset % 36) / 6;
            let blue = offset % 6;

            Rgb {
                r: cube_level(red),
                g: cube_level(green),
                b: cube_level(blue),
            }
        }
        232..=255 => {
            let level = 8 + (index - 232) * 10;
            Rgb {
                r: level,
                g: level,
                b: level,
            }
        }
    }
}

fn cube_level(level: u8) -> u8 {
    match level {
        0 => 0,
        1 => 95,
        2 => 135,
        3 => 175,
        4 => 215,
        _ => 255,
    }
}
