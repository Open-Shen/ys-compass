//! Fonts, the Kit theme sets, and applying the launcher's look settings to them.

use std::borrow::Cow;
use std::rc::Rc;

use compass_core::settings::{Appearance, Launcher};
use gpui_kit::base::{ReduceMotionPreference, set_reduce_motion_preference};
use gpui_kit::component::{ActiveTheme as _, Theme, ThemeConfig, ThemeMode, ThemeRegistry};
use gpui_kit::{App, FontFallbacks, SharedString, Window};

use super::accent::{self, Mode, Rgb};
use super::tokens;
use crate::i18n::Locale;

const THEME_SET: &str = include_str!("../../../../themes/theme.json");
const CONTRAST_SET: &str = include_str!("../../../../themes/theme-contrast.json");
const LIGHT: &str = "YS Compass Light";
const DARK: &str = "YS Compass Dark";
const CONTRAST_LIGHT: &str = "YS Compass Contrast Light";
const CONTRAST_DARK: &str = "YS Compass Contrast Dark";
const SYSTEM_UI_FONT: &str = ".SystemUIFont";
/// Windows 11's own UI face, which Selawik stands in for everywhere else.
#[cfg(windows)]
const SEGOE_UI_VARIABLE: [&str; 2] = ["Segoe UI Variable Text", "Segoe UI Variable"];

/// Platform faces for scripts Selawik lacks, so a Chinese name still draws in English.
const FALLBACK_FACES: [&str; 14] = [
    "Segoe UI",
    "Microsoft YaHei UI",
    "Microsoft JhengHei UI",
    "Yu Gothic UI",
    "Malgun Gothic",
    "Leelawadee UI",
    "Noto Sans",
    "Noto Sans CJK SC",
    "Noto Sans CJK TC",
    "Noto Sans CJK JP",
    "Noto Sans CJK KR",
    "Noto Sans Thai",
    "DejaVu Sans",
    "Droid Sans Fallback",
];

/// Registers the bundled faces.
///
/// Call it before the theme, which names them.
pub(crate) fn install_fonts(cx: &mut App) {
    cx.text_system()
        .add_fonts(vec![
            Cow::Borrowed(include_bytes!(
                "../../../../assets/fonts/selawik/selawk.ttf"
            )),
            Cow::Borrowed(include_bytes!(
                "../../../../assets/fonts/selawik/selawksb.ttf"
            )),
            Cow::Borrowed(include_bytes!(
                "../../../../assets/fonts/selawik/selawkb.ttf"
            )),
            Cow::Borrowed(include_bytes!(
                "../../../../assets/fonts/space-mono/SpaceMono-Regular.ttf"
            )),
            Cow::Borrowed(include_bytes!(
                "../../../../assets/fonts/space-mono/SpaceMono-Bold.ttf"
            )),
        ])
        .expect("bundled fonts load");
}

pub(crate) fn install_themes(cx: &mut App) {
    let registry = ThemeRegistry::global_mut(cx);
    for set in [THEME_SET, CONTRAST_SET] {
        registry
            .load_themes_from_str(set)
            .expect("theme files are valid Kit ThemeSets");
    }
}

/// Is one of the high contrast themes showing?
pub(crate) fn high_contrast(cx: &App) -> bool {
    let name = cx.theme().theme_name();
    name == CONTRAST_LIGHT || name == CONTRAST_DARK
}

pub(crate) fn font_fallbacks() -> FontFallbacks {
    FontFallbacks::from_fonts(FALLBACK_FACES.map(str::to_owned).to_vec())
}

/// Points Kit's theme at the launcher's choices: contrast, mode, UI face and reduced motion.
pub(crate) fn apply(launcher: &Launcher, window: &mut Window, cx: &mut App) {
    let (light, dark) = if launcher.high_contrast {
        (CONTRAST_LIGHT, CONTRAST_DARK)
    } else {
        (LIGHT, DARK)
    };

    let registry = ThemeRegistry::global(cx);
    let light = registry
        .themes()
        .get(light)
        .cloned()
        .expect("light theme is registered");
    let dark = registry
        .themes()
        .get(dark)
        .cloned()
        .expect("dark theme is registered");
    let (light, dark) = if launcher.high_contrast {
        (light, dark)
    } else {
        (
            with_art_accent(light, Mode::Light, cx),
            with_art_accent(dark, Mode::Dark, cx),
        )
    };

    Theme::update(cx, |theme| {
        theme.light_theme = light;
        theme.dark_theme = dark;
        theme.sheet.margin_top = tokens::TOP_BAND;
    });

    match launcher.appearance {
        Appearance::System => Theme::sync_system_appearance(Some(window), cx),
        Appearance::Light => Theme::change(ThemeMode::Light, Some(window), cx),
        Appearance::Dark => Theme::change(ThemeMode::Dark, Some(window), cx),
    }

    // After the mode change, which puts the theme's own face back.
    apply_ui_font(launcher, cx);

    let motion = if launcher.reduced_motion {
        ReduceMotionPreference::Reduce
    } else {
        ReduceMotionPreference::System
    };

    set_reduce_motion_preference(motion, cx);
}

/// Points the accent roles at the art's colour, once there is one.
fn with_art_accent(config: Rc<ThemeConfig>, mode: Mode, cx: &App) -> Rc<ThemeConfig> {
    let Some(colour) = accent::art_colour(cx) else {
        return config;
    };

    let Rgb(red, green, blue) = accent::accent(colour, mode);
    let hex = |alpha: &str| {
        Some(SharedString::from(format!(
            "#{red:02X}{green:02X}{blue:02X}{alpha}"
        )))
    };
    let pressed = match mode {
        Mode::Dark => "BF",
        Mode::Light => "CC",
    };

    let mut config = (*config).clone();
    let colors = &mut config.colors;
    colors.primary = hex("");
    colors.primary_hover = hex("E6");
    colors.primary_active = hex(pressed);
    colors.link = hex("");
    colors.link_hover = hex("E6");
    colors.link_active = hex(pressed);
    colors.progress_bar = hex("");
    colors.slider_bar = hex("");
    colors.list_active_border = hex("");
    colors.drag_border = hex("");
    colors.selection = hex("4D");

    Rc::new(config)
}

/// Swaps in the system face for scripts Selawik lacks, and Segoe UI Variable where Windows has it.
fn apply_ui_font(launcher: &Launcher, cx: &mut App) {
    let locale = Locale::from_code(&launcher.language).unwrap_or_default();
    let face = if locale.needs_system_font() {
        Some(SYSTEM_UI_FONT)
    } else {
        segoe_ui_variable(cx)
    };
    let Some(face) = face else {
        return;
    };

    Theme::update(cx, |theme| {
        theme.font_family = SharedString::from(face);
    });
}

#[cfg(windows)]
fn segoe_ui_variable(cx: &App) -> Option<&'static str> {
    let installed = cx.text_system().all_font_names();
    SEGOE_UI_VARIABLE
        .into_iter()
        .find(|face| installed.iter().any(|name| name == face))
}

#[cfg(not(windows))]
fn segoe_ui_variable(_: &App) -> Option<&'static str> {
    None
}
