//! Fluent's toggle switch: an outlined track when off, an accent one when on, and a sliding knob.

use std::rc::Rc;
use std::sync::Arc;

use gpui_kit::base::{A11yDisabledExt as _, Transition, transition};
use gpui_kit::component::h_flex;
use gpui_kit::prelude::*;
use gpui_kit::{App, ElementId, Role, SharedString, Text, Toggled, Window, div, transparent_black};

use super::{Fills, Press};
use crate::ui::tokens;

type OnToggle = Rc<dyn Fn(bool, &mut Window, &mut App)>;

#[derive(IntoElement)]
pub(crate) struct ToggleSwitch {
    id: ElementId,
    label: SharedString,
    on: bool,
    state_text: Option<SharedString>,
    disabled: bool,
    on_toggle: OnToggle,
}

impl ToggleSwitch {
    /// `on_toggle` gets the new state.
    pub(crate) fn new(
        id: impl Into<ElementId>,
        label: impl Into<SharedString>,
        on_toggle: impl Fn(bool, &mut Window, &mut App) + 'static,
    ) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            on: false,
            state_text: None,
            disabled: false,
            on_toggle: Rc::new(on_toggle),
        }
    }

    pub(crate) fn on(mut self) -> Self {
        self.on = true;
        self
    }

    /// The "Enabled" or "Disabled" text Collapse prints beside the track.
    pub(crate) fn state_text(mut self, text: impl Into<SharedString>) -> Self {
        self.state_text = Some(text.into());
        self
    }

    #[expect(dead_code, reason = "no switch is disabled yet")]
    pub(crate) fn disabled(mut self) -> Self {
        self.disabled = true;
        self
    }
}

impl RenderOnce for ToggleSwitch {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let palette = tokens::palette(cx);
        let accent = tokens::accent(cx);
        let (on, disabled) = (self.on, self.disabled);
        let clear = transparent_black();
        let track = if on {
            Fills {
                rest: accent,
                hover: accent.opacity(0.9),
                pressed: accent.opacity(0.8),
                disabled: palette.accent_disabled,
            }
        } else {
            Fills {
                rest: clear,
                hover: palette.control_hover,
                pressed: palette.control_pressed,
                disabled: clear,
            }
        };
        let knob_colour = match (on, disabled) {
            (_, true) => palette.text_disabled,
            (true, false) => palette.on_accent,
            (false, false) => palette.text_secondary,
        };
        let travel = tokens::SWITCH.width - tokens::SWITCH.height;
        let slide = transition(
            ElementId::NamedChild(Arc::new(self.id.clone()), "knob".into()),
            if on { 1_f32 } else { 0. },
            Transition::new(tokens::FADE).ease(tokens::fast_out_slow_in),
            window,
            cx,
        );
        let group = SharedString::from(format!("switch-{:?}", self.id));
        let on_toggle = self.on_toggle;

        h_flex()
            .gap(tokens::CONTROL_PAD_X)
            .child(
                Press {
                    role: Role::Switch,
                    label: self.label,
                    fills: track,
                    text: Fills::text(palette),
                    disabled,
                    focus: None,
                }
                .build(self.id, window, cx)
                .group(group.clone())
                .aria_toggled(if on { Toggled::True } else { Toggled::False })
                .relative()
                .w(tokens::SWITCH.width)
                .h(tokens::SWITCH.height)
                .rounded(tokens::pill(tokens::SWITCH.height))
                .when(!on, |el| el.border_1().border_color(palette.stroke_strong))
                // A square cell the knob centres in, so it grows evenly on hover.
                .child(
                    div()
                        .absolute()
                        .top_0()
                        .left(travel * slide)
                        .size(tokens::SWITCH.height)
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(
                            div()
                                .size(tokens::SWITCH_KNOB)
                                .rounded(tokens::pill(tokens::SWITCH_KNOB_HOVER))
                                .bg(knob_colour)
                                .when(!disabled, |el| {
                                    el.group_hover(group, |style| {
                                        style.size(tokens::SWITCH_KNOB_HOVER)
                                    })
                                }),
                        ),
                )
                .when(!disabled, |el| {
                    el.on_click(move |_, window, cx| on_toggle(!on, window, cx))
                })
                .a11y_disabled(disabled),
            )
            .when_some(self.state_text, |el, text| {
                el.child(
                    div()
                        .text_size(tokens::TEXT_BODY)
                        .text_color(if disabled {
                            palette.text_disabled
                        } else {
                            palette.text
                        })
                        .child(Text::new_inaccessible(text)),
                )
            })
    }
}
