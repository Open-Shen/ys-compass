//! YS Compass's own controls in Collapse's look, on GPUI and Kit's focus and overlays.

mod combo_box;
mod dialog_shell;
mod glass_card;
mod icon;
mod info_bar;
mod menu_flyout;
mod nav;
mod pill_button;
mod pips;
mod progress_bar;
mod radio_group;
mod selector;
mod setting;
mod side_sheet;
mod tabs;
mod text_box;
mod toggle_switch;
mod tooltip;

use gpui_kit::component::ThemeStyled as _;
use gpui_kit::prelude::*;
use gpui_kit::{
    App, Div, ElementId, FocusHandle, Hsla, MouseButton, Role, SharedString, Stateful, Window, div,
};

pub(crate) use self::combo_box::ComboBox;
pub(crate) use self::dialog_shell::{DialogTheme, dialog_shell};
pub(crate) use self::glass_card::glass_card;
pub(crate) use self::icon::{AppAssets, Glyph};
pub(crate) use self::info_bar::{InfoBar, Severity};
pub(crate) use self::menu_flyout::{MenuTrigger, action_item, blocked_item, choice_menu};
pub(crate) use self::nav::{NavHeader, NavItem, NavRail};
pub(crate) use self::pill_button::{PillButton, glass_pill};
pub(crate) use self::pips::PipsPager;
pub(crate) use self::progress_bar::ProgressBar;
pub(crate) use self::radio_group::RadioGroup;
pub(crate) use self::selector::{Segment, SelectorPill};
pub(crate) use self::setting::{heading, labelled, section};
pub(crate) use self::side_sheet::side_sheet;
pub(crate) use self::tabs::UnderlineTabs;
pub(crate) use self::text_box::{TextBox, commit_focused};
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

    /// Every fill with `lift` blended in, keeping each one's alpha.
    pub(crate) fn lifted(self, lift: Hsla) -> Self {
        Self {
            rest: self.rest.blend(lift),
            hover: self.hover.blend(lift),
            pressed: self.pressed.blend(lift),
            disabled: self.disabled.blend(lift),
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
            .on_mouse_down(MouseButton::Left, |_, window, cx| {
                window.prevent_default();
                text_box::commit_focused(window, cx);
            })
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
