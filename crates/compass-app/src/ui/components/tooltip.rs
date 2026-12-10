//! The tooltip every icon-only control shows, in Kit's overlay with the theme's flyout colours.

use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::prelude::*;
use gpui_kit::{AnyView, App, SharedString, Window};

use crate::ui::tokens;

pub(crate) fn tooltip(text: impl Into<SharedString>) -> impl Fn(&mut Window, &mut App) -> AnyView {
    let text = text.into();
    move |window, cx| {
        Tooltip::new(text.clone())
            .text_size(tokens::TEXT_CAPTION)
            .rounded(tokens::RADIUS_OVERLAY)
            .build(window, cx)
    }
}
