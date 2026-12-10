//! YS Compass's own controls in Collapse's look, on GPUI and Kit's focus and overlays.

#[expect(dead_code, reason = "the restyled page bodies use it")]
mod dialog_shell;
#[expect(dead_code, reason = "the restyled page bodies use it")]
mod glass_card;
mod icon;
#[expect(dead_code, reason = "the restyled page bodies use it")]
mod info_bar;
mod menu_flyout;
mod nav;
mod pill_button;
#[expect(dead_code, reason = "the restyled page bodies use it")]
mod progress_bar;
mod selector;
#[expect(dead_code, reason = "the restyled page bodies use it")]
mod settings_row;
mod side_sheet;
#[expect(dead_code, reason = "the restyled page bodies use it")]
mod tabs;
#[expect(dead_code, reason = "the restyled page bodies use it")]
mod toggle_switch;
mod tooltip;

use gpui_kit::component::ThemeStyled as _;
use gpui_kit::prelude::*;
use gpui_kit::{
    App, Div, ElementId, FocusHandle, Hsla, MouseButton, Role, SharedString, Stateful, Window, div,
};

#[expect(unused_imports, reason = "the restyled page bodies use it")]
pub(crate) use self::dialog_shell::dialog_shell;
#[expect(unused_imports, reason = "the restyled page bodies use it")]
pub(crate) use self::glass_card::glass_card;
pub(crate) use self::icon::{AppAssets, Glyph};
#[expect(unused_imports, reason = "the restyled page bodies use it")]
pub(crate) use self::info_bar::InfoBar;
pub(crate) use self::menu_flyout::{MenuTrigger, choice_menu};
pub(crate) use self::nav::{NavHeader, NavItem, NavRail};
pub(crate) use self::pill_button::PillButton;
#[expect(unused_imports, reason = "the restyled page bodies use it")]
pub(crate) use self::progress_bar::ProgressBar;
pub(crate) use self::selector::SelectorPill;
#[expect(unused_imports, reason = "the restyled page bodies use it")]
pub(crate) use self::settings_row::SettingsRow;
pub(crate) use self::side_sheet::side_sheet;
#[expect(unused_imports, reason = "the restyled page bodies use it")]
pub(crate) use self::tabs::UnderlineTabs;
#[expect(unused_imports, reason = "the restyled page bodies use it")]
pub(crate) use self::toggle_switch::ToggleSwitch;
pub(crate) use self::tooltip::tooltip;
use super::tokens::Palette;

/// What a control fills with at rest, under the pointer, while pressed and when disabled.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Fills {
    pub(crate) rest: Hsla,
    pub(crate) hover: Hsla,
    pub(crate) pressed: Hsla,
    pub(crate) disabled: Hsla,
}

impl Fills {
    /// The same fill in every state.
    pub(crate) fn solid(fill: Hsla) -> Self {
        Self {
            rest: fill,
            hover: fill,
            pressed: fill,
            disabled: fill,
        }
    }

    /// Primary text, dimmed while pressed and greyed when disabled.
    pub(crate) fn text(palette: &Palette) -> Self {
        Self {
            rest: palette.text,
            hover: palette.text,
            pressed: palette.text_secondary,
            disabled: palette.text_disabled,
        }
    }
}

/// A focusable control.
///
/// After `build`, add the click handler and end with `a11y_disabled`.
pub(crate) struct Press {
    pub(crate) role: Role,
    pub(crate) label: SharedString,
    pub(crate) fills: Fills,
    pub(crate) text: Fills,
    pub(crate) disabled: bool,
    /// The caller's own handle, when it needs to focus the control or keep focus across states.
    pub(crate) focus: Option<FocusHandle>,
}

impl Press {
    pub(crate) fn build(
        self,
        id: impl Into<ElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> Stateful<Div> {
        let Self { role, label, fills, text, disabled, focus } = self;
        let id = id.into();
        let focus = focus
            .unwrap_or_else(|| {
                window
                    .use_keyed_state(id.clone(), cx, |_, cx| cx.focus_handle())
                    .read(cx)
                    .clone()
            })
            .tab_stop(!disabled);
        let ring = focus.is_focused(window) && window.last_input_was_keyboard();

        div()
            .id(id)
            .role(role)
            .aria_label(label)
            .track_focus(&focus)
            .flex()
            .flex_shrink_0()
            .items_center()
            // A press must neither focus the control nor start a window drag, even disabled.
            .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
            .map(|el| {
                if disabled {
                    el.bg(fills.disabled).text_color(text.disabled)
                } else {
                    el.bg(fills.rest)
                        .text_color(text.rest)
                        .hover(|style| style.bg(fills.hover).text_color(text.hover))
                        .active(|style| style.bg(fills.pressed).text_color(text.pressed))
                }
            })
            .when(ring, |el| el.focus_ring_style(window, cx))
    }
}
