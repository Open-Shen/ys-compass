//! Fluent's text box: a control-filled field whose bottom edge turns accent while it has focus.

use gpui_kit::component::input::{Input, InputState};
use gpui_kit::prelude::*;
use gpui_kit::{App, Entity, SharedString, Window, div};

use super::{Glyph, PillButton};
use crate::ui::tokens;

#[derive(IntoElement)]
pub(crate) struct TextBox {
    state: Entity<InputState>,
    label: SharedString,
    disabled: bool,
    /// The reveal button's names while the value is hidden, then while it shows.
    reveal: Option<(SharedString, SharedString)>,
}

impl TextBox {
    /// `label` names the field for screen readers.
    pub(crate) fn new(state: &Entity<InputState>, label: impl Into<SharedString>) -> Self {
        Self {
            state: state.clone(),
            label: label.into(),
            disabled: false,
            reveal: None,
        }
    }

    pub(crate) fn disabled(mut self) -> Self {
        self.disabled = true;
        self
    }

    /// An eye button after a masked value that shows and hides it.
    pub(crate) fn reveal(
        mut self,
        show: impl Into<SharedString>,
        hide: impl Into<SharedString>,
    ) -> Self {
        self.reveal = Some((show.into(), hide.into()));
        self
    }
}

impl RenderOnce for TextBox {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let palette = tokens::palette(cx);
        let presentation = self.state.read(cx).presentation();
        let focused = !self.disabled && presentation.focus_handle().is_focused(window);
        let masked = presentation.is_masked();
        let (fill, edge) = match (self.disabled, focused) {
            (true, _) => (palette.control_disabled, palette.stroke),
            (false, true) => (palette.text_box_focused, tokens::accent(cx)),
            (false, false) => (palette.control, palette.stroke_strong),
        };

        let reveal = self.reveal.map(|(show, hide)| {
            let state = self.state.clone();
            let (glyph, label) = if masked {
                (Glyph::Reveal, show)
            } else {
                (Glyph::Conceal, hide)
            };
            let button = PillButton::icon(
                SharedString::from(format!("reveal-{}", self.state.entity_id())),
                glyph,
                label,
            )
            .on_click(move |_, window, cx| {
                state.update(cx, |state, cx| state.set_masked(!masked, window, cx));
            });

            if self.disabled {
                button.disabled()
            } else {
                button
            }
        });

        div()
            .flex()
            .items_center()
            .gap(tokens::BUTTON_GAP)
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_w_0()
                    .h(tokens::CONTROL_HEIGHT)
                    .rounded(tokens::RADIUS_CONTROL)
                    .bg(fill)
                    .border_1()
                    .border_color(palette.stroke)
                    .text_size(tokens::TEXT_BODY)
                    .child(
                        Input::new(&self.state)
                            .appearance(false)
                            .h_full()
                            .aria_label(self.label)
                            .disabled(self.disabled),
                    )
                    // GPUI strokes every side in one colour, so the accent edge is drawn over it.
                    .child(
                        div()
                            .absolute()
                            .bottom_0()
                            .left_0()
                            .w_full()
                            .h(if focused {
                                tokens::TEXT_BOX_FOCUS_EDGE
                            } else {
                                tokens::TEXT_BOX_EDGE
                            })
                            .rounded_b(tokens::RADIUS_CONTROL)
                            .bg(edge),
                    ),
            )
            .children(reveal)
    }
}
