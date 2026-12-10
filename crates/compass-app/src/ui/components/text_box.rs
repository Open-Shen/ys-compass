//! Fluent's text box: its header above, a control fill and an accent underline while focused.

use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::v_flex;
use gpui_kit::prelude::*;
use gpui_kit::{App, Entity, Focusable as _, Pixels, SharedString, Text, Window, div};

use crate::ui::tokens;

#[derive(IntoElement)]
pub(crate) struct TextBox {
    state: Entity<InputState>,
    header: SharedString,
    disabled: bool,
    width: Option<Pixels>,
}

impl TextBox {
    /// A box over `state`, named by `header`.
    pub(crate) fn new(state: &Entity<InputState>, header: impl Into<SharedString>) -> Self {
        Self {
            state: state.clone(),
            header: header.into(),
            disabled: false,
            width: None,
        }
    }

    pub(crate) fn disabled(mut self) -> Self {
        self.disabled = true;
        self
    }

    pub(crate) fn width(mut self, width: Pixels) -> Self {
        self.width = Some(width);
        self
    }
}

impl RenderOnce for TextBox {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let palette = tokens::palette(cx);
        let focused = !self.disabled && self.state.focus_handle(cx).is_focused(window);
        let (fill, text) = match (self.disabled, focused) {
            (true, _) => (palette.control_disabled, palette.text_disabled),
            (false, true) => (palette.combo_pressed, palette.text),
            (false, false) => (palette.control, palette.text),
        };
        let (underline, thickness) = if focused {
            (tokens::accent(cx), tokens::TEXT_BOX_UNDERLINE)
        } else {
            (palette.stroke_strong, tokens::PROGRESS_TRACK)
        };

        let field = Input::new(&self.state)
            .appearance(false)
            .disabled(self.disabled)
            .aria_label(self.header.clone())
            .px(tokens::CONTROL_PAD_X)
            .text_size(tokens::TEXT_BODY)
            .text_color(text);

        v_flex()
            .gap(tokens::BUTTON_GAP)
            .when_some(self.width, Styled::w)
            .child(
                div()
                    .text_size(tokens::TEXT_BODY)
                    .text_color(if self.disabled {
                        palette.text_disabled
                    } else {
                        palette.text
                    })
                    .child(Text::new_inaccessible(self.header)),
            )
            .child(
                div()
                    .relative()
                    .h(tokens::CONTROL_HEIGHT)
                    .rounded(tokens::RADIUS_CONTROL)
                    .border_1()
                    .border_color(palette.stroke)
                    .bg(fill)
                    .overflow_hidden()
                    .when(!self.disabled && !focused, |el| {
                        el.hover(|style| style.bg(palette.control_hover))
                    })
                    .child(field)
                    .child(
                        div()
                            .absolute()
                            .left_0()
                            .bottom_0()
                            .w_full()
                            .h(thickness)
                            .bg(underline),
                    ),
            )
    }
}
