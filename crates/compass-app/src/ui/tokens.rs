//! Every colour, radius, shadow, size and duration of the Collapse look, named by role.

use std::time::Duration;

use compass_core::settings::WindowSize;
use gpui_kit::component::ActiveTheme as _;
use gpui_kit::{App, BoxShadow, Hsla, Pixels, Rems, Size, hsla, point, px, rems, size};

use super::theme;

/// `0xRRGGBBAA` as an [`Hsla`], at compile time.
#[expect(
    clippy::float_cmp,
    reason = "max is one of the three channels, so equality is exact"
)]
const fn rgba(hex: u32) -> Hsla {
    let red = ((hex >> 24) & 0xFF) as u8 as f32 / 255.;
    let green = ((hex >> 16) & 0xFF) as u8 as f32 / 255.;
    let blue = ((hex >> 8) & 0xFF) as u8 as f32 / 255.;
    let alpha = (hex & 0xFF) as u8 as f32 / 255.;
    let max = red.max(green).max(blue);
    let min = red.min(green).min(blue);
    let lightness = f32::midpoint(max, min);
    if max == min {
        return hsla(0., 0., lightness, alpha);
    }

    let delta = max - min;
    let saturation = if lightness > 0.5 {
        delta / (2. - max - min)
    } else {
        delta / (max + min)
    };
    let hue = if max == red {
        (green - blue) / delta + if green < blue { 6. } else { 0. }
    } else if max == green {
        (blue - red) / delta + 2.
    } else {
        (red - green) / delta + 4.
    };

    hsla(hue / 6., saturation, lightness, alpha)
}

/// The "acrylic off" fills, text and state colours of one mode.
#[derive(Debug)]
pub(crate) struct Palette {
    /// Under the art, and everywhere the art hasn't loaded.
    pub(crate) window: Hsla,
    pub(crate) text: Hsla,
    pub(crate) text_secondary: Hsla,
    pub(crate) text_tertiary: Hsla,
    pub(crate) text_disabled: Hsla,
    /// Text and icons on an accent fill.
    pub(crate) on_accent: Hsla,
    pub(crate) on_accent_hover: Hsla,
    pub(crate) on_accent_pressed: Hsla,
    pub(crate) on_accent_disabled: Hsla,
    pub(crate) accent_disabled: Hsla,
    /// The news card on Home.
    pub(crate) card: Hsla,
    pub(crate) social_rail: Hsla,
    pub(crate) social_pressed: Hsla,
    /// Quick Settings, Playtime and the other bottom pills, over a `control` button.
    pub(crate) pill: Hsla,
    /// The game and region selector.
    pub(crate) combo: Hsla,
    pub(crate) combo_hover: Hsla,
    pub(crate) combo_pressed: Hsla,
    pub(crate) combo_disabled: Hsla,
    pub(crate) control: Hsla,
    pub(crate) control_hover: Hsla,
    pub(crate) control_pressed: Hsla,
    pub(crate) control_disabled: Hsla,
    pub(crate) settings_card: Hsla,
    /// The logo and other small glass buttons.
    pub(crate) glass_button: Hsla,
    pub(crate) glass_button_hover: Hsla,
    pub(crate) glass_button_pressed: Hsla,
    pub(crate) glass_button_disabled: Hsla,
    /// The notifications bell, with `toggle_active` while its sheet is open.
    pub(crate) toggle: Hsla,
    pub(crate) toggle_hover: Hsla,
    pub(crate) toggle_pressed: Hsla,
    pub(crate) toggle_active: Hsla,
    /// The nav rail's hover strip and its open pane.
    pub(crate) nav_pane: Hsla,
    /// The open pane's left edge, fading out over its first 15%.
    pub(crate) nav_pane_shade: Hsla,
    pub(crate) nav_hover: Hsla,
    pub(crate) nav_pressed: Hsla,
    pub(crate) nav_selected: Hsla,
    pub(crate) nav_selected_hover: Hsla,
    pub(crate) nav_selected_pressed: Hsla,
    pub(crate) nav_disabled: Hsla,
    /// The picked row of a combo's menu.
    pub(crate) choice_selected: Hsla,
    /// Under a notification's close: the nav fills vanish on a light card.
    pub(crate) subtle_hover: Hsla,
    pub(crate) subtle_pressed: Hsla,
    pub(crate) notification_panel: Hsla,
    /// The notification drawer's dim, from its left edge to 60% across.
    pub(crate) sheet_dim_start: Hsla,
    pub(crate) sheet_dim_end: Hsla,
    pub(crate) info_bar: Hsla,
    pub(crate) carousel: Hsla,
    pub(crate) carousel_pips: Hsla,
    pub(crate) dialog: Hsla,
    /// The minimize and close pill.
    pub(crate) caption: Hsla,
    pub(crate) caption_hover: Hsla,
    pub(crate) caption_pressed: Hsla,
    pub(crate) close_hover: Hsla,
    pub(crate) close_pressed: Hsla,
    /// The close glyph over the red hover and pressed fills.
    pub(crate) close_glyph: Hsla,
    /// What covers the zoomed art on every page but Home.
    pub(crate) smoke: Hsla,
    /// Blended into the band's glass fills over the smoke, which would hide them in dark mode.
    pub(crate) smoke_lift: Hsla,
    pub(crate) stroke: Hsla,
    pub(crate) stroke_strong: Hsla,
    pub(crate) critical: Hsla,
    /// Behind an Error info bar.
    pub(crate) critical_background: Hsla,
    /// `WinUI`'s caution colour, on a Warning info bar's glyph.
    pub(crate) caution: Hsla,
    pub(crate) caution_background: Hsla,
    /// Green status text, as on the `ffmpeg` row.
    pub(crate) success: Hsla,
    /// A text box's fill while it has focus.
    pub(crate) text_box_focused: Hsla,
}

pub(crate) const DARK: Palette = Palette {
    window: rgba(0x2424_24FF),
    text: rgba(0xFFFF_FFFF),
    text_secondary: rgba(0xFFFF_FFC5),
    text_tertiary: rgba(0xFFFF_FF87),
    text_disabled: rgba(0xFFFF_FF5D),
    on_accent: rgba(0x1111_11FF),
    on_accent_hover: rgba(0x0000_00EE),
    on_accent_pressed: rgba(0x0000_00CC),
    on_accent_disabled: rgba(0xFFFF_FFA6),
    accent_disabled: rgba(0x2222_2277),
    card: rgba(0x3030_30EE),
    social_rail: rgba(0x2222_22E1),
    social_pressed: rgba(0x0000_0077),
    pill: rgba(0x2222_22EE),
    combo: rgba(0x2222_2288),
    combo_hover: rgba(0x2222_22BB),
    combo_pressed: rgba(0x2222_22DD),
    combo_disabled: rgba(0x2222_22DD),
    control: rgba(0xFFFF_FF0F),
    control_hover: rgba(0xFFFF_FF15),
    control_pressed: rgba(0xFFFF_FF08),
    control_disabled: rgba(0xFFFF_FF0B),
    settings_card: rgba(0xFFFF_FF0D),
    glass_button: rgba(0x2222_2288),
    glass_button_hover: rgba(0x2222_22BB),
    glass_button_pressed: rgba(0x2222_22DD),
    glass_button_disabled: rgba(0x2222_22DD),
    toggle: rgba(0x2222_22AA),
    toggle_hover: rgba(0x2222_22DD),
    toggle_pressed: rgba(0x2222_22DD),
    toggle_active: rgba(0x2222_22DD),
    nav_pane: rgba(0x2222_22AA),
    nav_pane_shade: rgba(0x0000_0040),
    nav_hover: rgba(0x0000_0022),
    nav_pressed: rgba(0x0000_0011),
    nav_selected: rgba(0x0000_0044),
    nav_selected_hover: rgba(0x0000_0055),
    nav_selected_pressed: rgba(0x0000_0033),
    nav_disabled: rgba(0x0000_000A),
    choice_selected: rgba(0xFFFF_FF0F),
    subtle_hover: rgba(0xFFFF_FF0F),
    subtle_pressed: rgba(0xFFFF_FF0A),
    notification_panel: rgba(0x2222_22DD),
    sheet_dim_start: rgba(0x0000_007F),
    sheet_dim_end: rgba(0x0000_00FF),
    info_bar: rgba(0x3333_33FF),
    carousel: rgba(0x1111_11FF),
    carousel_pips: rgba(0x3333_33EE),
    dialog: rgba(0x2222_22FF),
    caption: rgba(0x2222_22C0),
    caption_hover: rgba(0x0000_0060),
    caption_pressed: rgba(0x2222_2222),
    close_hover: rgba(0xE000_00FF),
    close_pressed: rgba(0xB000_00A0),
    close_glyph: rgba(0xFFFF_FFFF),
    smoke: rgba(0x2222_22EE),
    smoke_lift: rgba(0xFFFF_FF30),
    stroke: rgba(0xFFFF_FF18),
    stroke_strong: rgba(0xFFFF_FF8B),
    critical: rgba(0xFF99_A4FF),
    critical_background: rgba(0x4427_26FF),
    caution: rgba(0xFCE1_00FF),
    caution_background: rgba(0x4335_19FF),
    success: rgba(0x6CCB_5FFF),
    text_box_focused: rgba(0x1E1E_1EB3),
};

pub(crate) const LIGHT: Palette = Palette {
    window: rgba(0xECEC_ECFF),
    text: rgba(0x0000_00E4),
    text_secondary: rgba(0x0000_009E),
    text_tertiary: rgba(0x0000_0072),
    text_disabled: rgba(0x0000_005C),
    on_accent: rgba(0xFFFF_FFFF),
    on_accent_hover: rgba(0xFFFF_FFDD),
    on_accent_pressed: rgba(0xFFFF_FFCC),
    on_accent_disabled: rgba(0x0000_0088),
    accent_disabled: rgba(0xFFFF_FF88),
    card: rgba(0xFFFF_FFCC),
    social_rail: rgba(0xEEEE_EECC),
    social_pressed: rgba(0xFFFF_FF77),
    pill: rgba(0xFFFF_FFAA),
    combo: rgba(0xFFFF_FFE0),
    combo_hover: rgba(0xFFFF_FFD0),
    combo_pressed: rgba(0xFFFF_FFC0),
    combo_disabled: rgba(0xFFFF_FFFF),
    control: rgba(0xFFFF_FFB3),
    control_hover: rgba(0xF9F9_F980),
    control_pressed: rgba(0xF9F9_F94D),
    control_disabled: rgba(0xF9F9_F94D),
    settings_card: rgba(0xFFFF_FFB3),
    glass_button: rgba(0xEEEE_EED0),
    glass_button_hover: rgba(0xEEEE_EEFF),
    glass_button_pressed: rgba(0xFFFF_FFFF),
    glass_button_disabled: rgba(0xEEEE_EE88),
    toggle: rgba(0xFFFF_FFA0),
    toggle_hover: rgba(0xFFFF_FFB0),
    toggle_pressed: rgba(0xFFFF_FFD0),
    toggle_active: rgba(0xFFFF_FFFF),
    nav_pane: rgba(0xEEEE_EED0),
    nav_pane_shade: rgba(0xFFFF_FF44),
    nav_hover: rgba(0xFFFF_FF66),
    nav_pressed: rgba(0xFFFF_FF44),
    nav_selected: rgba(0xFFFF_FF88),
    nav_selected_hover: rgba(0xFFFF_FF55),
    nav_selected_pressed: rgba(0xFFFF_FF44),
    nav_disabled: rgba(0xFFFF_FF22),
    choice_selected: rgba(0x0000_0009),
    subtle_hover: rgba(0x0000_000F),
    subtle_pressed: rgba(0x0000_000A),
    notification_panel: rgba(0xFFFF_FFE0),
    sheet_dim_start: rgba(0xFFFF_FF7F),
    sheet_dim_end: rgba(0xFFFF_FFFF),
    info_bar: rgba(0xFFFF_FFCC),
    carousel: rgba(0xEEEE_EEFF),
    carousel_pips: rgba(0xFFFF_FFDD),
    dialog: rgba(0xEAEA_EAFF),
    caption: rgba(0xFFFF_FF88),
    caption_hover: rgba(0xFFFF_FFA0),
    caption_pressed: rgba(0xFFFF_FF40),
    close_hover: rgba(0xFF00_00FF),
    close_pressed: rgba(0xFF22_2290),
    close_glyph: rgba(0xFFFF_FFFF),
    smoke: rgba(0xEEEE_EEE0),
    smoke_lift: rgba(0x0000_0000),
    stroke: rgba(0x0000_000F),
    stroke_strong: rgba(0x0000_0072),
    critical: rgba(0xC42B_1CFF),
    critical_background: rgba(0xFDE7_E9FF),
    caution: rgba(0x9D5D_00FF),
    caution_background: rgba(0xFFF4_CEFF),
    success: rgba(0x0F7B_0FFF),
    text_box_focused: rgba(0xFFFF_FFFF),
};

/// High contrast: opaque fills, full-strength text and solid strokes.
pub(crate) const CONTRAST_DARK: Palette = Palette {
    card: rgba(0x0000_00FF),
    social_rail: rgba(0x0000_00FF),
    pill: rgba(0x0000_00FF),
    combo: rgba(0x0000_00FF),
    control: rgba(0x0000_00FF),
    settings_card: rgba(0x0000_00FF),
    glass_button: rgba(0x0000_00FF),
    toggle: rgba(0x0000_00FF),
    nav_pane: rgba(0x0000_00FF),
    notification_panel: rgba(0x0000_00FF),
    info_bar: rgba(0x0000_00FF),
    carousel: rgba(0x0000_00FF),
    carousel_pips: rgba(0x0000_00FF),
    dialog: rgba(0x0000_00FF),
    caption: rgba(0x0000_00FF),
    smoke: rgba(0x0000_00FF),
    smoke_lift: rgba(0x0000_0000),
    window: rgba(0x0000_00FF),
    combo_disabled: rgba(0x0000_00FF),
    control_disabled: rgba(0x0000_00FF),
    glass_button_disabled: rgba(0x0000_00FF),
    nav_disabled: rgba(0x0000_00FF),
    accent_disabled: rgba(0x0000_00FF),
    combo_hover: rgba(0x3D3D_3DFF),
    control_hover: rgba(0x3D3D_3DFF),
    glass_button_hover: rgba(0x3D3D_3DFF),
    toggle_hover: rgba(0x3D3D_3DFF),
    toggle_active: rgba(0x3D3D_3DFF),
    nav_hover: rgba(0x3D3D_3DFF),
    nav_selected: rgba(0x3D3D_3DFF),
    caption_hover: rgba(0x3D3D_3DFF),
    subtle_hover: rgba(0x3D3D_3DFF),
    toggle_pressed: rgba(0x5C5C_5CFF),
    combo_pressed: rgba(0x5C5C_5CFF),
    control_pressed: rgba(0x5C5C_5CFF),
    glass_button_pressed: rgba(0x5C5C_5CFF),
    nav_pressed: rgba(0x5C5C_5CFF),
    nav_selected_hover: rgba(0x5C5C_5CFF),
    nav_selected_pressed: rgba(0x5C5C_5CFF),
    caption_pressed: rgba(0x5C5C_5CFF),
    subtle_pressed: rgba(0x5C5C_5CFF),
    text: rgba(0xFFFF_FFFF),
    text_secondary: rgba(0xFFFF_FFFF),
    text_tertiary: rgba(0xFFFF_FFFF),
    text_disabled: rgba(0xBFBF_BFFF),
    close_hover: rgba(0xE000_00FF),
    close_pressed: rgba(0xB000_00FF),
    stroke: rgba(0xFFFF_FFFF),
    stroke_strong: rgba(0xFFFF_FFFF),
    text_box_focused: rgba(0x0000_00FF),
    ..DARK
};

pub(crate) const CONTRAST_LIGHT: Palette = Palette {
    card: rgba(0xFFFF_FFFF),
    social_rail: rgba(0xFFFF_FFFF),
    pill: rgba(0xFFFF_FFFF),
    combo: rgba(0xFFFF_FFFF),
    control: rgba(0xFFFF_FFFF),
    settings_card: rgba(0xFFFF_FFFF),
    glass_button: rgba(0xFFFF_FFFF),
    toggle: rgba(0xFFFF_FFFF),
    nav_pane: rgba(0xFFFF_FFFF),
    notification_panel: rgba(0xFFFF_FFFF),
    info_bar: rgba(0xFFFF_FFFF),
    carousel: rgba(0xFFFF_FFFF),
    carousel_pips: rgba(0xFFFF_FFFF),
    dialog: rgba(0xFFFF_FFFF),
    caption: rgba(0xFFFF_FFFF),
    smoke: rgba(0xFFFF_FFFF),
    smoke_lift: rgba(0x0000_0000),
    window: rgba(0xFFFF_FFFF),
    combo_disabled: rgba(0xFFFF_FFFF),
    control_disabled: rgba(0xFFFF_FFFF),
    glass_button_disabled: rgba(0xFFFF_FFFF),
    nav_disabled: rgba(0xFFFF_FFFF),
    accent_disabled: rgba(0xFFFF_FFFF),
    combo_hover: rgba(0xD6D6_D6FF),
    control_hover: rgba(0xD6D6_D6FF),
    glass_button_hover: rgba(0xD6D6_D6FF),
    toggle_hover: rgba(0xD6D6_D6FF),
    toggle_active: rgba(0xD6D6_D6FF),
    nav_hover: rgba(0xD6D6_D6FF),
    nav_selected: rgba(0xD6D6_D6FF),
    caption_hover: rgba(0xD6D6_D6FF),
    subtle_hover: rgba(0xD6D6_D6FF),
    toggle_pressed: rgba(0xB8B8_B8FF),
    combo_pressed: rgba(0xB8B8_B8FF),
    control_pressed: rgba(0xB8B8_B8FF),
    glass_button_pressed: rgba(0xB8B8_B8FF),
    nav_pressed: rgba(0xB8B8_B8FF),
    nav_selected_hover: rgba(0xB8B8_B8FF),
    nav_selected_pressed: rgba(0xB8B8_B8FF),
    caption_pressed: rgba(0xB8B8_B8FF),
    subtle_pressed: rgba(0xB8B8_B8FF),
    text: rgba(0x0000_00FF),
    text_secondary: rgba(0x0000_00FF),
    text_tertiary: rgba(0x0000_00FF),
    text_disabled: rgba(0x5959_59FF),
    close_hover: rgba(0xFF00_00FF),
    close_pressed: rgba(0xC000_00FF),
    stroke: rgba(0x0000_00FF),
    stroke_strong: rgba(0x0000_00FF),
    ..LIGHT
};

pub(crate) fn palette(cx: &App) -> &'static Palette {
    match (cx.theme().is_dark(), theme::high_contrast(cx)) {
        (true, false) => &DARK,
        (false, false) => &LIGHT,
        (true, true) => &CONTRAST_DARK,
        (false, true) => &CONTRAST_LIGHT,
    }
}

/// The art's accent once it has loaded, else the fallback.
///
/// Kit's `primary` carries it.
pub(crate) fn accent(cx: &App) -> Hsla {
    cx.theme().primary
}

/// Corner radii. A one-line control is a pill: [`pill`] of its height.
pub(crate) const RADIUS_CARD: Pixels = px(20.);
/// The social rail and the carousel.
pub(crate) const RADIUS_PANEL: Pixels = px(16.);
/// Settings combos and dialog buttons.
pub(crate) const RADIUS_FIELD: Pixels = px(14.);
pub(crate) const RADIUS_TILE: Pixels = px(12.);
pub(crate) const RADIUS_OVERLAY: Pixels = px(8.);
pub(crate) const RADIUS_CONTROL: Pixels = px(4.);
/// The version badge on the logo.
pub(crate) const RADIUS_BADGE: Pixels = px(3.);

pub(crate) fn pill(height: Pixels) -> Pixels {
    height / 2.
}

/// Text sizes in rems of a 16 px root, so Kit's font size setting scales them.
pub(crate) const TEXT_VERSION: Rems = rems(0.5);
pub(crate) const TEXT_MICRO: Rems = rems(0.5625);
pub(crate) const TEXT_BADGE: Rems = rems(0.625);
pub(crate) const TEXT_CHIP: Rems = rems(0.6875);
pub(crate) const TEXT_CAPTION: Rems = rems(0.75);
pub(crate) const TEXT_BODY: Rems = rems(0.875);
pub(crate) const TEXT_DIALOG_TITLE: Rems = rems(1.);
pub(crate) const TEXT_BODY_LARGE: Rems = rems(1.125);
pub(crate) const TEXT_SUBTITLE: Rems = rems(1.25);
pub(crate) const TEXT_TITLE_LARGE: Rems = rems(2.5);

/// Window sizes: Normal by default, Small for App Settings to offer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum WindowProfile {
    Normal,
    Small,
}

impl From<WindowSize> for WindowProfile {
    fn from(size: WindowSize) -> Self {
        match size {
            WindowSize::Normal => Self::Normal,
            WindowSize::Small => Self::Small,
        }
    }
}

/// Home's side panel and Start button at one profile, as Collapse's `WindowSizeProp` has them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct SidePanel {
    pub(crate) width: Pixels,
    /// The banners are 690x320, so 332 wide is 154 high; Collapse floors Normal at 158.
    pub(crate) carousel: Pixels,
    pub(crate) news: Pixels,
    /// Between the panel and the button bar.
    pub(crate) gap: Pixels,
}

impl WindowProfile {
    pub(crate) fn size(self) -> Size<Pixels> {
        match self {
            Self::Normal => size(px(1280.), px(720.)),
            Self::Small => size(px(1024.), px(576.)),
        }
    }

    /// The profile a window of `viewport` is drawn at: Small whenever Normal doesn't fit.
    pub(crate) fn drawn(viewport: Size<Pixels>) -> Self {
        let normal = Self::Normal.size();
        if viewport.width >= normal.width && viewport.height >= normal.height {
            Self::Normal
        } else {
            Self::Small
        }
    }

    pub(crate) const fn side_panel(self) -> SidePanel {
        match self {
            Self::Normal => SidePanel {
                width: px(340.),
                carousel: px(158.),
                news: px(100.),
                gap: px(20.),
            },
            Self::Small => SidePanel {
                width: px(280.),
                carousel: px(130.),
                news: px(80.),
                gap: px(12.),
            },
        }
    }
}

/// The shell's fixed geometry, in window pixels.
pub(crate) const TOP_BAND: Pixels = px(48.);
pub(crate) const NAV_RAIL: Pixels = px(48.);
pub(crate) const NAV_PANE_OPEN: Pixels = px(300.);
pub(crate) const NAV_ITEM_HEIGHT: Pixels = px(36.);
pub(crate) const NAV_ITEM_INSET: Pixels = px(4.);
pub(crate) const NAV_ITEM_GAP: Pixels = px(2.);
pub(crate) const NAV_ICON_BOX: Pixels = px(40.);
pub(crate) const NAV_INDICATOR: Size<Pixels> = size(px(3.), px(16.));
/// `WinUI`'s info badge on a rail item: top right while collapsed, at the row's end while open.
pub(crate) const NAV_DOT: Pixels = px(6.);
pub(crate) const NAV_DOT_INSET: Pixels = px(2.);
pub(crate) const ICON: Pixels = px(16.);
pub(crate) const ICON_SMALL: Pixels = px(12.);
pub(crate) const ICON_LARGE: Pixels = px(18.);
pub(crate) const CAPTION_BUTTON: Size<Pixels> = size(px(40.), px(32.));
pub(crate) const CAPTION_GLYPH: Pixels = px(10.);
pub(crate) const BAND_INSET: Pixels = px(8.);
pub(crate) const LOGO_HEIGHT: Pixels = px(33.);
pub(crate) const LOGO_LEFT: Pixels = px(58.);
pub(crate) const VERSION_PAD_X: Pixels = px(3.);
pub(crate) const SELECTOR_HEIGHT: Pixels = px(32.);
pub(crate) const GAME_COMBO_MIN: Pixels = px(167.);
pub(crate) const REGION_COMBO_MIN: Pixels = px(148.);
pub(crate) const BELL: Pixels = px(32.);
pub(crate) const BELL_GAP: Pixels = px(18.);
pub(crate) const BADGE_OFFSET: Pixels = px(-4.);
pub(crate) const BADGE: Pixels = px(16.);
pub(crate) const SHEET_WIDTH: Pixels = px(608.);
/// WCAG's minimum target, so don't go smaller. `WinUI`'s 38px swamps the drawer's rows.
pub(crate) const NOTIFICATION_CLOSE: Pixels = px(24.);
/// The drawer's dim is its gradient at this opacity.
pub(crate) const SHEET_DIM: f32 = 0.3;
pub(crate) const PAGE_MARGIN_X: Pixels = px(32.);
pub(crate) const PAGE_MARGIN_TOP: Pixels = px(40.);
/// App Settings' right-hand column.
pub(crate) const ABOUT_COLUMN: Pixels = px(360.);
pub(crate) const SECTION_GAP: Pixels = px(16.);
pub(crate) const LABEL_GAP: Pixels = px(10.);
/// Between the words of one status line, like the `ffmpeg` install status.
pub(crate) const STATUS_GAP: Pixels = px(4.);
pub(crate) const COMBO_MIN_WIDTH: Pixels = px(256.);
pub(crate) const COMBO_MENU_MAX: Pixels = px(400.);
/// Kit's popup menu item: its height and side padding, which a full-width row reaches over.
pub(crate) const MENU_ITEM_HEIGHT: Rems = rems(1.625);
pub(crate) const MENU_ITEM_INSET: Rems = rems(0.5);
/// The inset plus Kit's gap after an item's icon slot, empty in a choice menu.
pub(crate) const MENU_ROW_REACH: Rems = rems(0.75);
pub(crate) const RADIO: Pixels = px(20.);
pub(crate) const RADIO_DOT: Pixels = px(10.);
pub(crate) const RADIO_COLUMN_GAP: Pixels = px(32.);
pub(crate) const ICON_RADIO: Pixels = px(22.);
/// Start, Quick Settings and the other bottom pills.
pub(crate) const BUTTON_HEIGHT: Pixels = px(41.);
pub(crate) const BUTTON_PAD_X: Pixels = px(16.);
pub(crate) const BUTTON_GAP: Pixels = px(8.);
pub(crate) const CONTROL_HEIGHT: Pixels = px(32.);
pub(crate) const CONTROL_PAD_X: Pixels = px(12.);
/// A text box's bottom stroke, thicker while it has focus.
pub(crate) const TEXT_BOX_EDGE: Pixels = px(1.);
pub(crate) const TEXT_BOX_FOCUS_EDGE: Pixels = px(2.);
pub(crate) const SWITCH: Size<Pixels> = size(px(40.), px(20.));
pub(crate) const SWITCH_KNOB: Pixels = px(12.);
pub(crate) const SWITCH_KNOB_HOVER: Pixels = px(14.);
pub(crate) const TAB_UNDERLINE: Size<Pixels> = size(px(16.), px(3.));
pub(crate) const PROGRESS_TRACK: Pixels = px(1.);
pub(crate) const PROGRESS_BAR: Pixels = px(3.);
pub(crate) const DIALOG_MIN: Pixels = px(320.);
pub(crate) const DIALOG_MAX: Pixels = px(640.);
pub(crate) const DIALOG_PAD_X: Pixels = px(24.);
pub(crate) const DIALOG_TITLE_PAD_Y: Pixels = px(12.);
pub(crate) const DIALOG_PAD_Y: Pixels = px(20.);
pub(crate) const DIALOG_GLYPH: Pixels = px(20.);
pub(crate) const CARD_PAD: Pixels = px(16.);
pub(crate) const INFO_BAR_MAX: Pixels = px(870.);
/// The gap above an info bar's message once it wraps under the title.
pub(crate) const INFO_BAR_STACK_GAP: Pixels = px(4.);
/// Game Repair's bottom band: the status line, the progress columns and the buttons.
pub(crate) const REPAIR_BAND: Pixels = px(124.);
pub(crate) const REPAIR_STEP_COLUMN: Pixels = px(230.);
pub(crate) const REPAIR_TITLE_ROW: Pixels = px(80.);
pub(crate) const REPAIR_ROW: Pixels = px(40.);
/// The Server page: the console's inset from its rounded edge, and the settings' boxes.
pub(crate) const TERMINAL_PAD: Pixels = px(12.);
pub(crate) const PORT_BOX_WIDTH: Pixels = px(128.);
/// The "isn't installed" and "running" overlays' static ring.
pub(crate) const OVERLAY_RING: Pixels = px(48.);
pub(crate) const OVERLAY_RING_MARGIN: Pixels = px(32.);
pub(crate) const OVERLAY_RING_STROKE: Pixels = px(4.);
/// How far the art grows on each side when a page leaves Home.
pub(crate) const ART_ZOOM: Pixels = px(64.);
/// How far the accent pill rises under the pointer.
pub(crate) const ACCENT_LIFT: Pixels = px(4.);

/// Home's geometry: the side panel, its carousel and news, the social rail, the pagers.
pub(crate) const HOME_MARGIN_TOP: Pixels = px(8.);
pub(crate) const CAROUSEL_INSET: Pixels = px(4.);
pub(crate) const NEWS_INSET: Pixels = px(12.);
pub(crate) const NEWS_ROW_GAP: Pixels = px(4.);
pub(crate) const PIP_MINI: Pixels = px(15.);
pub(crate) const PIP_MEDIUM: Pixels = px(22.);
pub(crate) const PIP_DOT: Pixels = px(4.);
pub(crate) const PIP_DOT_SELECTED: Pixels = px(6.);
pub(crate) const PAGER_HOVER: Size<Pixels> = size(px(250.), px(50.));
pub(crate) const PAGER_TOP: Pixels = px(18.);
pub(crate) const PAGER_PAD: Size<Pixels> = size(px(10.), px(8.));
pub(crate) const SOCIAL_TILE: Pixels = px(48.);
pub(crate) const SOCIAL_ICON: Pixels = px(32.);
/// The icon at 1.15x, lifted, under the pointer.
pub(crate) const SOCIAL_ICON_HOVER: Pixels = px(36.8);
pub(crate) const SOCIAL_LIFT: Pixels = px(2.);
/// A server's glyph sits inside its icon box, like the margin in the API's own icons.
pub(crate) const SOCIAL_GLYPH_INSET: Pixels = px(4.);
pub(crate) const SOCIAL_PAD: Pixels = px(4.);
/// The rail overhangs the page margin to sit this far from the window's edge.
pub(crate) const SOCIAL_EDGE: Pixels = px(8.);
pub(crate) const SOCIAL_BOTTOM: Pixels = px(16.);
/// From the band to the social rail's top.
pub(crate) const SOCIAL_TOP: Pixels = px(28.);
pub(crate) const RADIUS_QR: Pixels = px(5.);
pub(crate) const QR: Pixels = px(128.);
pub(crate) const FLYOUT_WIDTH: Pixels = px(240.);
pub(crate) const QUICK_SETTINGS_WIDTH: Pixels = px(280.);
/// Quick Settings' height cap, its padding included.
pub(crate) const QUICK_SETTINGS_MAX_HEIGHT: Pixels = px(474.);
/// From a popover's trigger to its surface.
pub(crate) const POPOVER_GAP: Pixels = px(4.);
/// Kit's popover ring, drawn outside the surface.
pub(crate) const POPOVER_RING: Pixels = px(1.);
pub(crate) const PRELOAD_TOP: Pixels = px(16.);
pub(crate) const PRELOAD_RIGHT: Pixels = px(48.);
/// The "Loading Background Image" toast, in from the window's top left corner.
pub(crate) const LOADING_TOAST_INSET: Pixels = px(60.);
pub(crate) const LOADING_TOAST_PAD: Size<Pixels> = size(px(12.), px(8.));
pub(crate) const LOADING_RING: Pixels = px(20.);

/// Motion durations.
pub(crate) const NAV_STRIP: Duration = Duration::from_millis(150);
pub(crate) const FADE: Duration = Duration::from_millis(200);
pub(crate) const SMOKE: Duration = Duration::from_millis(300);
pub(crate) const ART_ZOOM_TIME: Duration = Duration::from_millis(500);
pub(crate) const BRUSH_FADE: Duration = Duration::from_millis(83);
pub(crate) const LIFT_TIME: Duration = Duration::from_millis(250);
/// A new background fades in over `ART_FADE`; the old one waits `ART_FADE_DELAY`, then fades out.
pub(crate) const ART_FADE: Duration = Duration::from_millis(250);
pub(crate) const ART_FADE_DELAY: Duration = Duration::from_millis(125);

/// cubic-bezier(0.19, 1, 0.22, 1), sampled as the exponential it approximates.
pub(crate) fn expo_out(progress: f32) -> f32 {
    if progress >= 1. {
        1.
    } else {
        1. - 2_f32.powf(-10. * progress)
    }
}

/// Fluent's fast-out-slow-in, cubic-bezier(0, 0, 0, 1).
pub(crate) fn fast_out_slow_in(progress: f32) -> f32 {
    1. - (1. - progress).powi(4)
}

const SHADOW_INK: f32 = 0.;

fn drop(y: f32, blur: f32, alpha: f32) -> BoxShadow {
    BoxShadow {
        color: hsla(0., 0., SHADOW_INK, alpha),
        offset: point(px(0.), px(y)),
        blur_radius: px(blur),
        spread_radius: px(0.),
        inset: false,
    }
}

/// `ThemeShadow` at Translation Z 8, 12, 16 and 32, as Fluent's elevation recipes draw them.
pub(crate) fn shadow_z8() -> Vec<BoxShadow> {
    vec![drop(4., 8., 0.14), drop(0., 2., 0.12)]
}

pub(crate) fn shadow_z12() -> Vec<BoxShadow> {
    vec![drop(6., 12., 0.14), drop(0., 2., 0.12)]
}

pub(crate) fn shadow_z16() -> Vec<BoxShadow> {
    vec![drop(8., 16., 0.14), drop(0., 2., 0.12)]
}

pub(crate) fn shadow_z32() -> Vec<BoxShadow> {
    vec![drop(14., 28., 0.24), drop(0., 2., 0.12)]
}

/// The soft halo behind each rail glyph, so it reads over bright art.
pub(crate) fn glyph_halo(cx: &App) -> Vec<BoxShadow> {
    let (color, blur) = if cx.theme().is_dark() {
        (hsla(0., 0., 0., 0.3), 15.)
    } else {
        (hsla(0., 0., 1., 0.5), 20.)
    };

    vec![BoxShadow {
        color,
        offset: point(px(0.), px(0.)),
        blur_radius: px(blur),
        spread_radius: px(0.),
        inset: false,
    }]
}
