//! The terminal's colours: the dark theme's ground in both modes, ANSI tuned to 4.5:1 on it.

use alacritty_terminal::term::color::Colors;
use alacritty_terminal::vte::ansi::{Color, NamedColor, Rgb};
use gpui_kit::{Hsla, rgb, rgba};

use super::HighContrast;

/// Keep in sync with the dark theme's `background` and `foreground` in `themes/theme.json`.
const GROUND: u32 = 0x10_23_3F;
const FOREGROUND: u32 = 0xE8_EE_F7;
/// The dark theme's `muted.foreground`, for dim text in the default colour.
const DIM: u32 = 0xA9_B8_D0;
/// The contrast dark theme's `muted.foreground`, the one colour it changes here.
const DIM_CONTRAST: u32 = 0xC3_CF_E0;
/// The dark theme's `border` at 80%, under the selected cells.
const SELECTION: u32 = 0x2C_4A_7C_CC;

/// Black, red, green, yellow, blue, magenta, cyan, white, then the bright eight.
///
/// The normal six colours are the dark theme's `base.*`.
const ANSI: [u32; 16] = [
    0x16_30_5A, 0xFE_81_76, 0x5C_CB_8A, 0xFA_CC_15, 0x7F_A7_F2, 0xF0_8C_B0, 0x6F_C3_CC, 0xD0_DA_EA,
    0x8A_9B_B8, 0xFF_A5_9C, 0x8B_E0_AE, 0xFD_E6_8A, 0xA7_C3_F7, 0xF6_B3_CB, 0x9B_D9_DF, 0xFF_FF_FF,
];

pub(super) fn ground() -> Hsla {
    rgb(GROUND).into()
}

pub(super) fn foreground() -> Hsla {
    rgb(FOREGROUND).into()
}

pub(super) fn dim(contrast: HighContrast) -> Hsla {
    rgb(dim_hex(contrast)).into()
}

fn dim_hex(contrast: HighContrast) -> u32 {
    if contrast.0 { DIM_CONTRAST } else { DIM }
}

pub(super) fn selection() -> Hsla {
    rgba(SELECTION).into()
}

/// A cell's colour, with the program's own palette changes (OSC 4) taking precedence.
pub(super) fn resolve(color: Color, overrides: &Colors, contrast: HighContrast) -> Hsla {
    let hex = match color {
        Color::Spec(spec) => return from_rgb(spec),
        Color::Indexed(index) => match overrides[usize::from(index)] {
            Some(spec) => return from_rgb(spec),
            None => indexed(index),
        },
        Color::Named(name) => match overrides[name] {
            Some(spec) => return from_rgb(spec),
            None => named(name, contrast),
        },
    };

    rgb(hex).into()
}

fn from_rgb(spec: Rgb) -> Hsla {
    rgb(u32::from(spec.r) << 16 | u32::from(spec.g) << 8 | u32::from(spec.b)).into()
}

fn named(name: NamedColor, contrast: HighContrast) -> u32 {
    match name {
        NamedColor::Foreground | NamedColor::BrightForeground | NamedColor::Cursor => FOREGROUND,
        NamedColor::Background => GROUND,
        NamedColor::DimForeground => dim_hex(contrast),
        dim if dim as usize >= NamedColor::DimBlack as usize => {
            ANSI[dim as usize - NamedColor::DimBlack as usize]
        }
        ansi => ANSI[ansi as usize],
    }
}

/// xterm's 256 colours: the 16 above, a 6x6x6 cube, then a 24-step grey ramp.
fn indexed(index: u8) -> u32 {
    let level = |step: u8| {
        if step == 0 {
            0
        } else {
            55 + 40 * u32::from(step)
        }
    };
    match index {
        0..16 => ANSI[usize::from(index)],
        16..232 => {
            let cube = index - 16;
            level(cube / 36) << 16 | level(cube / 6 % 6) << 8 | level(cube % 6)
        }
        232.. => {
            let grey = 8 + 10 * u32::from(index - 232);
            grey << 16 | grey << 8 | grey
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn luminance(hex: u32) -> f64 {
        let channel = |shift: u32| {
            let value = f64::from((hex >> shift) & 0xFF) / 255.0;
            if value <= 0.039_28 {
                value / 12.92
            } else {
                ((value + 0.055) / 1.055).powf(2.4)
            }
        };

        0.2126 * channel(16) + 0.7152 * channel(8) + 0.0722 * channel(0)
    }

    fn contrast(a: u32, b: u32) -> f64 {
        let (light, dark) = (
            luminance(a).max(luminance(b)),
            luminance(a).min(luminance(b)),
        );
        (light + 0.05) / (dark + 0.05)
    }

    #[test]
    fn every_ansi_colour_but_black_holds_4_5_to_1_on_the_ground() {
        for (index, colour) in ANSI.iter().enumerate().skip(1) {
            let ratio = contrast(*colour, GROUND);
            assert!(ratio >= 4.5, "ANSI {index} ({colour:06X}) is {ratio:.2}:1");
        }

        assert!(contrast(DIM, GROUND) >= 4.5, "dim text");
    }

    #[test]
    fn the_palette_matches_the_dark_theme() {
        let themes: serde_json::Value =
            serde_json::from_str(include_str!("../../../../themes/theme.json")).unwrap();
        let dark = themes["themes"]
            .as_array()
            .unwrap()
            .iter()
            .find(|theme| theme["mode"] == "dark")
            .unwrap();
        let colour = |key: &str| {
            let hex = dark["colors"][key].as_str().unwrap();
            u32::from_str_radix(hex.trim_start_matches('#'), 16).unwrap()
        };

        assert_eq!(colour("background"), GROUND, "ground");
        assert_eq!(colour("foreground"), FOREGROUND, "foreground");
        assert_eq!(colour("muted.foreground"), DIM, "dim");
        assert_eq!(colour("base.red"), ANSI[1], "red");
        assert_eq!(colour("base.green"), ANSI[2], "green");
        assert_eq!(colour("base.yellow"), ANSI[3], "yellow");
        assert_eq!(colour("base.blue"), ANSI[4], "blue");
        assert_eq!(colour("base.magenta"), ANSI[5], "magenta");
        assert_eq!(colour("base.cyan"), ANSI[6], "cyan");
        assert_eq!(colour("border") << 8 | 0xCC, SELECTION, "selection");
    }

    #[test]
    fn the_high_contrast_dim_matches_the_contrast_dark_theme() {
        let themes: serde_json::Value =
            serde_json::from_str(include_str!("../../../../themes/theme-contrast.json")).unwrap();
        let dark = themes["themes"]
            .as_array()
            .unwrap()
            .iter()
            .find(|theme| theme["mode"] == "dark")
            .unwrap();
        let hex = dark["colors"]["muted.foreground"].as_str().unwrap();

        assert_eq!(
            u32::from_str_radix(hex.trim_start_matches('#'), 16).unwrap(),
            DIM_CONTRAST
        );
        assert_eq!(
            dim_hex(HighContrast(true)),
            DIM_CONTRAST,
            "chosen when high contrast is on"
        );
    }

    #[test]
    fn indexed_colours_follow_the_xterm_cube_and_grey_ramp() {
        assert_eq!(indexed(9), ANSI[9], "the first 16 are the ANSI table");
        assert_eq!(indexed(16), 0x00_00_00, "cube origin");
        assert_eq!(indexed(196), 0xFF_00_00, "pure red");
        assert_eq!(indexed(231), 0xFF_FF_FF, "cube corner");
        assert_eq!(indexed(232), 0x08_08_08, "darkest grey");
        assert_eq!(indexed(255), 0xEE_EE_EE, "lightest grey");
    }

    #[test]
    fn dim_named_colours_fall_back_to_their_normal_colour() {
        assert_eq!(
            named(NamedColor::DimRed, HighContrast(false)),
            ANSI[1],
            "dim red"
        );
        assert_eq!(
            named(NamedColor::BrightCyan, HighContrast(false)),
            ANSI[14],
            "bright cyan"
        );
        assert_eq!(
            named(NamedColor::DimForeground, HighContrast(false)),
            DIM,
            "dim foreground"
        );
        assert_eq!(
            named(NamedColor::DimForeground, HighContrast(true)),
            DIM_CONTRAST,
            "high contrast"
        );
    }
}
