//! Collapse's dialog: the title on an accent strip, the body, then a command bar.

use gpui_kit::component::dialog::Dialog;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::{App, FontWeight, IntoElement, Role, SharedString, Text, div};

use crate::ui::tokens;

/// Lays `body` and the `buttons` row out inside a dialog `window.open_dialog` built.
///
/// Kit names a dialog only from a plain-text title, so the strip carries a heading instead.
pub(crate) fn dialog_shell(
    dialog: Dialog,
    title: impl Into<SharedString>,
    body: impl IntoElement,
    buttons: impl IntoElement,
    cx: &App,
) -> Dialog {
    let palette = tokens::palette(cx);
    let title = title.into();
    let strip = div()
        .id("dialog-title")
        .role(Role::Heading)
        .aria_level(1)
        .aria_label(title.clone())
        .px(tokens::DIALOG_PAD_X)
        .py(tokens::DIALOG_TITLE_PAD_Y)
        .rounded_t(tokens::RADIUS_OVERLAY)
        .bg(tokens::accent(cx))
        .text_color(palette.on_accent)
        .text_size(tokens::TEXT_DIALOG_TITLE)
        .font_weight(FontWeight::SEMIBOLD)
        .child(Text::new_inaccessible(title));

    dialog
        .p_0()
        .min_w(tokens::DIALOG_MIN)
        .max_w(tokens::DIALOG_MAX)
        .bg(palette.dialog)
        .text_color(palette.text)
        .border_color(palette.stroke)
        .rounded(tokens::RADIUS_OVERLAY)
        .close_button(false)
        .child(
            v_flex().child(strip).child(
                div()
                    .px(tokens::DIALOG_PAD_X)
                    .py(tokens::DIALOG_PAD_Y)
                    .text_size(tokens::TEXT_BODY)
                    .child(body),
            ),
        )
        .footer(
            h_flex()
                .justify_end()
                .gap(tokens::BUTTON_GAP)
                .px(tokens::DIALOG_PAD_X)
                .py(tokens::DIALOG_PAD_Y)
                .rounded_b(tokens::RADIUS_OVERLAY)
                .bg(palette.dialog)
                .child(buttons),
        )
}
