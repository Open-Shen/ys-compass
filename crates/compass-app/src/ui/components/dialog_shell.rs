//! Collapse's dialog: the title on a strip coloured by its theme, the body, then a command bar.

use gpui_kit::component::dialog::Dialog;
use gpui_kit::component::{Icon, Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::{App, FontWeight, IntoElement, Role, SharedString, Text, div};

use super::Glyph;
use crate::ui::tokens;

/// Collapse's dialog themes that Compass uses.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum DialogTheme {
    /// The accent strip, no glyph.
    Informational,
    /// The critical strip with Font Awesome's circle-xmark: uninstalling, no disk space.
    Error,
}

/// Lays out a dialog that `window.open_dialog` built.
///
/// Its title strip is a heading, since Kit can't name the dialog.
pub(crate) fn dialog_shell(
    dialog: Dialog,
    theme: DialogTheme,
    title: impl Into<SharedString>,
    body: impl IntoElement,
    buttons: impl IntoElement,
    cx: &App,
) -> Dialog {
    let palette = tokens::palette(cx);
    let title = title.into();
    let (fill, glyph) = match theme {
        DialogTheme::Informational => (tokens::accent(cx), None),
        DialogTheme::Error => (palette.critical, Some(Glyph::DialogError)),
    };
    let strip = h_flex()
        .id("dialog-title")
        .role(Role::Heading)
        .aria_level(1)
        .aria_label(title.clone())
        .px(tokens::DIALOG_PAD_X)
        .py(tokens::DIALOG_TITLE_PAD_Y)
        .gap(tokens::BUTTON_GAP)
        .rounded_t(tokens::RADIUS_OVERLAY)
        .bg(fill)
        .text_color(palette.on_accent)
        .text_size(tokens::TEXT_DIALOG_TITLE)
        .font_weight(FontWeight::SEMIBOLD)
        .children(glyph.map(|glyph| Icon::new(glyph).with_size(tokens::DIALOG_GLYPH)))
        .child(Text::new_inaccessible(title));

    dialog
        .centered()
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
