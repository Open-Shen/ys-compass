//! The terminal's colours: a token card as its ground, ANSI tuned to 4.5:1 on it in each theme.

use alacritty_terminal::term::color::Colors;
use alacritty_terminal::vte::ansi::{Color, NamedColor, Rgb};
use gpui_kit::component::ThemeMode;
use gpui_kit::{Hsla, rgb};

use crate::ui::tokens;

/// Black, red, green, yellow, blue, magenta, cyan, white, then the bright eight.
const ANSI_DARK: [u32; 16] = [
    0x16_30_5A, 0xFE_81_76, 0x5C_CB_8A, 0xFA_CC_15, 0x7F_A7_F2, 0xF0_8C_B0, 0x6F_C3_CC, 0xD0_DA_EA,
    0x8A_9B_B8, 0xFF_A5_9C, 0x8B_E0_AE, 0xFD_E6_8A, 0xA7_C3_F7, 0xF6_B3_CB, 0x9B_D9_DF, 0xFF_FF_FF,
];
/// The same eight and eight darkened for a light ground, with white turned grey so it still reads.
const ANSI_LIGHT: [u32; 16] = [
    0x1F_23_28, 0xC4_2B_1C, 0x0F_7B_0F, 0x8A_5A_00, 0x0F_5F_C2, 0xA8_32_9B, 0x0F_74_88, 0x5E_66_70,
    0x57_60_6A, 0xA4_26_1A, 0x0B_6A_0B, 0x7A_4E_00, 0x0A_4F_A8, 0x8E_2A_84, 0x0B_64_73, 0x3B_42_49,
];
const SELECTION_OPACITY: f32 = 0.25;

/// The console's colours in one look: dark or light, plain or high contrast.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Palette {
    pub(super) ground: Hsla,
    pub(super) foreground: Hsla,
    pub(super) dim: Hsla,
    pub(super) selection: Hsla,
    ansi: &'static [u32; 16],
}

impl Palette {
    /// The look `tokens` draws: its card over the smoke and window, its text on that.
    pub(super) fn new(tokens: &tokens::Palette, mode: ThemeMode) -> Self {
        let ground = tokens.window.blend(tokens.smoke).blend(tokens.card);

        Self {
            ground,
            foreground: ground.blend(tokens.text),
            dim: ground.blend(tokens.text_secondary),
            selection: tokens.text.opacity(SELECTION_OPACITY),
            ansi: match mode {
                ThemeMode::Dark => &ANSI_DARK,
                ThemeMode::Light => &ANSI_LIGHT,
            },
        }
    }

    /// A cell's colour, with the program's own palette changes (OSC 4) taking precedence.
    pub(super) fn resolve(&self, color: Color, overrides: &Colors) -> Hsla {
        match color {
            Color::Spec(spec) => from_rgb(spec),
            Color::Indexed(index) => {
                overrides[usize::from(index)].map_or_else(|| self.indexed(index), from_rgb)
            }
            Color::Named(name) => overrides[name].map_or_else(|| self.named(name), from_rgb),
        }
    }

    fn named(&self, name: NamedColor) -> Hsla {
        match name {
            NamedColor::Foreground | NamedColor::BrightForeground | NamedColor::Cursor => {
                self.foreground
            }
            NamedColor::Background => self.ground,
            NamedColor::DimForeground => self.dim,
            dim if dim as usize >= NamedColor::DimBlack as usize => {
                rgb(self.ansi[dim as usize - NamedColor::DimBlack as usize]).into()
            }
            ansi => rgb(self.ansi[ansi as usize]).into(),
        }
    }

    fn indexed(&self, index: u8) -> Hsla {
        rgb(xterm(self.ansi, index)).into()
    }
}

fn from_rgb(spec: Rgb) -> Hsla {
    rgb(u32::from(spec.r) << 16 | u32::from(spec.g) << 8 | u32::from(spec.b)).into()
}

/// xterm's 256 colours: the 16 of `ansi`, a 6x6x6 cube, then a 24-step grey ramp.
fn xterm(ansi: &[u32; 16], index: u8) -> u32 {
    let level = |step: u8| {
        if step == 0 {
            0
        } else {
            55 + 40 * u32::from(step)
        }
    };
    match index {
        0..16 => ansi[usize::from(index)],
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
    use gpui_kit::Rgba;

    use super::*;

    const LOOKS: [(&str, &tokens::Palette, ThemeMode); 4] = [
        ("dark", &tokens::DARK, ThemeMode::Dark),
        ("light", &tokens::LIGHT, ThemeMode::Light),
        ("contrast dark", &tokens::CONTRAST_DARK, ThemeMode::Dark),
        ("contrast light", &tokens::CONTRAST_LIGHT, ThemeMode::Light),
    ];

    fn luminance(color: Hsla) -> f32 {
        let Rgba { r, g, b, .. } = Rgba::from(color);
        let channel = |value: f32| {
            if value <= 0.039_28 {
                value / 12.92
            } else {
                ((value + 0.055) / 1.055).powf(2.4)
            }
        };

        0.2126 * channel(r) + 0.7152 * channel(g) + 0.0722 * channel(b)
    }

    fn contrast(a: Hsla, b: Hsla) -> f32 {
        let (light, dark) = (
            luminance(a).max(luminance(b)),
            luminance(a).min(luminance(b)),
        );
        (light + 0.05) / (dark + 0.05)
    }

    #[test]
    fn every_ansi_colour_but_dark_black_holds_4_5_to_1_on_each_ground() {
        for (look, tokens, mode) in LOOKS {
            let palette = Palette::new(tokens, mode);
            let skip = usize::from(mode == ThemeMode::Dark);
            for (index, hex) in palette.ansi.iter().enumerate().skip(skip) {
                let ratio = contrast(rgb(*hex).into(), palette.ground);
                assert!(
                    ratio >= 4.5,
                    "{look}: ANSI {index} ({hex:06X}) is {ratio:.2}:1"
                );
            }
        }
    }

    #[test]
    fn plain_and_dim_text_hold_4_5_to_1_on_each_ground() {
        for (look, tokens, mode) in LOOKS {
            let palette = Palette::new(tokens, mode);

            assert!(
                contrast(palette.foreground, palette.ground) >= 4.5,
                "{look} text"
            );
            assert!(contrast(palette.dim, palette.ground) >= 4.5, "{look} dim");
        }
    }

    #[test]
    fn the_ground_is_the_token_card_and_opaque() {
        let dark = Palette::new(&tokens::DARK, ThemeMode::Dark);
        let contrast_light = Palette::new(&tokens::CONTRAST_LIGHT, ThemeMode::Light);

        assert!((dark.ground.a - 1.).abs() < f32::EPSILON, "opaque");
        assert!(
            contrast(dark.ground, tokens::DARK.card.opacity(1.)) < 1.05,
            "near the card"
        );
        assert_eq!(
            contrast_light.ground,
            tokens::CONTRAST_LIGHT.card,
            "opaque card"
        );
        assert_eq!(
            contrast_light.foreground,
            tokens::CONTRAST_LIGHT.text,
            "full-strength text"
        );
    }

    #[test]
    fn indexed_colours_follow_the_xterm_cube_and_grey_ramp() {
        assert_eq!(
            xterm(&ANSI_DARK, 9),
            ANSI_DARK[9],
            "the first 16 are the ANSI table"
        );
        assert_eq!(
            xterm(&ANSI_LIGHT, 9),
            ANSI_LIGHT[9],
            "the light table in light mode"
        );
        assert_eq!(xterm(&ANSI_DARK, 16), 0x00_00_00, "cube origin");
        assert_eq!(xterm(&ANSI_DARK, 196), 0xFF_00_00, "pure red");
        assert_eq!(xterm(&ANSI_DARK, 231), 0xFF_FF_FF, "cube corner");
        assert_eq!(xterm(&ANSI_DARK, 232), 0x08_08_08, "darkest grey");
        assert_eq!(xterm(&ANSI_DARK, 255), 0xEE_EE_EE, "lightest grey");
    }

    #[test]
    fn dim_named_colours_fall_back_to_their_normal_colour() {
        let palette = Palette::new(&tokens::DARK, ThemeMode::Dark);
        let ansi = |index: usize| -> Hsla { rgb(ANSI_DARK[index]).into() };

        assert_eq!(palette.named(NamedColor::DimRed), ansi(1), "dim red");
        assert_eq!(
            palette.named(NamedColor::BrightCyan),
            ansi(14),
            "bright cyan"
        );
        assert_eq!(
            palette.named(NamedColor::DimForeground),
            palette.dim,
            "dim foreground"
        );
    }
}
