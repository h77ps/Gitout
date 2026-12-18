//! Terminal colours: the 16 ANSI colours per theme, the 256-colour table and 24-bit colours.

use alacritty_terminal::term::color::Colors;
use alacritty_terminal::vte::ansi::{Color, NamedColor, Rgb};
use egui::Color32;

/// Colours of a terminal in one theme.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Palette {
    /// Black, red, green, yellow, blue, magenta, cyan, white, then their bright versions.
    pub ansi: [Color32; 16],
    pub fg: Color32,
    pub bg: Color32,
    pub cursor: Color32,
    pub selection: Color32,
}

const fn rgb(v: u32) -> Color32 {
    Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)
}

pub const DARK: Palette = Palette {
    ansi: [
        rgb(0x1E1F22),
        rgb(0xE5484D),
        rgb(0x46A758),
        rgb(0xD5A021),
        rgb(0x3E8EF7),
        rgb(0xB36BE0),
        rgb(0x2FB5B5),
        rgb(0xC9CDD4),
        rgb(0x6B7079),
        rgb(0xFF6B6F),
        rgb(0x6CCB7C),
        rgb(0xF2C14E),
        rgb(0x6AAAFF),
        rgb(0xCF8EF5),
        rgb(0x5AD7D7),
        rgb(0xF3F4F6),
    ],
    fg: rgb(0xD7DAE0),
    bg: rgb(0x16171A),
    cursor: rgb(0xE6E8EC),
    selection: rgb(0x2F4A73),
};

pub const LIGHT: Palette = Palette {
    ansi: [
        rgb(0x24272D),
        rgb(0xC4262B),
        rgb(0x1F7A33),
        rgb(0x8A6100),
        rgb(0x1D5FD1),
        rgb(0x8A3FB8),
        rgb(0x13777A),
        rgb(0xB8BDC5),
        rgb(0x6B7079),
        rgb(0xE5484D),
        rgb(0x2E9445),
        rgb(0xA87A00),
        rgb(0x3E7FF0),
        rgb(0xA35CD1),
        rgb(0x1C9396),
        rgb(0x8E949E),
    ],
    fg: rgb(0x24272D),
    bg: rgb(0xFBFBFC),
    cursor: rgb(0x24272D),
    selection: rgb(0xC6DBFB),
};

pub fn palette(dark: bool) -> Palette {
    if dark { DARK } else { LIGHT }
}

/// Entry `i` of the 256-colour table: the 16 ANSI colours, a 6×6×6 cube, then 24 greys.
pub fn indexed(i: u8, p: &Palette) -> Color32 {
    const LEVELS: [u8; 6] = [0, 95, 135, 175, 215, 255];
    match i {
        0..=15 => p.ansi[i as usize],
        16..=231 => {
            let i = i - 16;
            Color32::from_rgb(LEVELS[(i / 36) as usize], LEVELS[(i / 6 % 6) as usize], LEVELS[(i % 6) as usize])
        }
        _ => {
            let v = 8 + 10 * (i - 232);
            Color32::from_rgb(v, v, v)
        }
    }
}

fn from_rgb(c: Rgb) -> Color32 {
    Color32::from_rgb(c.r, c.g, c.b)
}

/// The colour a cell's `Color` stands for. `overrides` are colours a program changed (OSC 4/10/11).
pub fn resolve(c: Color, overrides: &Colors, p: &Palette) -> Color32 {
    match c {
        Color::Spec(v) => from_rgb(v),
        Color::Indexed(i) => overrides[i as usize].map(from_rgb).unwrap_or_else(|| indexed(i, p)),
        Color::Named(n) => {
            if let Some(v) = overrides[n] {
                return from_rgb(v);
            }
            match n {
                NamedColor::Foreground | NamedColor::BrightForeground => p.fg,
                NamedColor::Background => p.bg,
                NamedColor::Cursor => p.cursor,
                NamedColor::DimForeground => p.fg.gamma_multiply(0.66),
                n if (n as usize) < 16 => p.ansi[n as usize],
                // the dim colours follow the cursor colour in the enum: DimBlack..DimWhite
                n => {
                    let normal = n as usize - NamedColor::DimBlack as usize;
                    dim(p.ansi[normal.min(7)], p.bg)
                }
            }
        }
    }
}

/// A colour two thirds of the way from the background to `c`.
pub fn dim(c: Color32, bg: Color32) -> Color32 {
    let mix = |a: u8, b: u8| ((a as u16 * 2 + b as u16) / 3) as u8;
    Color32::from_rgb(mix(c.r(), bg.r()), mix(c.g(), bg.g()), mix(c.b(), bg.b()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn table_has_ansi_cube_and_greys() {
        assert_eq!(indexed(1, &DARK), DARK.ansi[1]);
        assert_eq!(indexed(16, &DARK), Color32::from_rgb(0, 0, 0));
        assert_eq!(indexed(196, &DARK), Color32::from_rgb(255, 0, 0));
        assert_eq!(indexed(231, &DARK), Color32::from_rgb(255, 255, 255));
        assert_eq!(indexed(232, &DARK), Color32::from_rgb(8, 8, 8));
        assert_eq!(indexed(255, &DARK), Color32::from_rgb(238, 238, 238));
    }

    #[test]
    fn resolves_named_indexed_true_colour_and_overrides() {
        let mut o = Colors::default();
        assert_eq!(resolve(Color::Named(NamedColor::Foreground), &o, &LIGHT), LIGHT.fg);
        assert_eq!(resolve(Color::Named(NamedColor::Background), &o, &DARK), DARK.bg);
        assert_eq!(resolve(Color::Named(NamedColor::BrightRed), &o, &DARK), DARK.ansi[9]);
        assert_eq!(resolve(Color::Named(NamedColor::DimGreen), &o, &DARK), dim(DARK.ansi[2], DARK.bg));
        assert_eq!(resolve(Color::Indexed(21), &o, &DARK), Color32::from_rgb(0, 0, 255));
        assert_eq!(resolve(Color::Spec(Rgb { r: 1, g: 2, b: 3 }), &o, &DARK), Color32::from_rgb(1, 2, 3));
        o[1] = Some(Rgb { r: 9, g: 9, b: 9 });
        assert_eq!(resolve(Color::Named(NamedColor::Red), &o, &DARK), Color32::from_rgb(9, 9, 9));
        assert_eq!(resolve(Color::Indexed(1), &o, &DARK), Color32::from_rgb(9, 9, 9));
    }

    #[test]
    fn default_text_is_readable() {
        for p in [DARK, LIGHT] {
            assert!(crate::theme::contrast(p.fg, p.bg) >= 7.0);
            for c in &p.ansi[1..7] {
                assert!(crate::theme::contrast(*c, p.bg) >= 3.0, "{c:?}");
            }
        }
    }
}
