//! Fonts, the Kit theme sets, and applying the launcher's look settings to them.

use std::borrow::Cow;

use compass_core::settings::{Appearance, Launcher};
use gpui_kit::base::{ReduceMotionPreference, set_reduce_motion_preference};
use gpui_kit::component::{Theme, ThemeMode, ThemeRegistry};
use gpui_kit::{App, FontFallbacks, SharedString, Window};

use crate::i18n::Locale;

const THEME_SET: &str = include_str!("../../../../themes/theme.json");
const CONTRAST_SET: &str = include_str!("../../../../themes/theme-contrast.json");
const LIGHT: &str = "YS Compass Light";
const DARK: &str = "YS Compass Dark";
const CONTRAST_LIGHT: &str = "YS Compass Contrast Light";
const CONTRAST_DARK: &str = "YS Compass Contrast Dark";
const SYSTEM_UI_FONT: &str = ".SystemUIFont";
/// The page title face. Kit's theme has no slot for a display font.
pub(crate) const DISPLAY_FONT: &str = "Space Grotesk";

/// Platform faces for scripts DM Sans lacks, so a Chinese name still draws in English.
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
                "../../../../assets/fonts/dm-sans/DMSans-Regular.ttf"
            )),
            Cow::Borrowed(include_bytes!(
                "../../../../assets/fonts/dm-sans/DMSans-Medium.ttf"
            )),
            Cow::Borrowed(include_bytes!(
                "../../../../assets/fonts/dm-sans/DMSans-SemiBold.ttf"
            )),
            Cow::Borrowed(include_bytes!(
                "../../../../assets/fonts/dm-sans/DMSans-Bold.ttf"
            )),
            Cow::Borrowed(include_bytes!(
                "../../../../assets/fonts/space-grotesk/SpaceGrotesk-Regular.ttf"
            )),
            Cow::Borrowed(include_bytes!(
                "../../../../assets/fonts/space-grotesk/SpaceGrotesk-Medium.ttf"
            )),
            Cow::Borrowed(include_bytes!(
                "../../../../assets/fonts/space-grotesk/SpaceGrotesk-Bold.ttf"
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
    Theme::update(cx, |theme| {
        theme.light_theme = light;
        theme.dark_theme = dark;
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

/// Swaps in the system face for scripts DM Sans lacks.
fn apply_ui_font(launcher: &Launcher, cx: &mut App) {
    let locale = Locale::from_code(&launcher.language).unwrap_or_default();
    if !locale.needs_system_font() {
        return;
    }

    Theme::update(cx, |theme| {
        theme.font_family = SharedString::from(SYSTEM_UI_FONT);
    });
}
