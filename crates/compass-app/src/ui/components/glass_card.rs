//! The translucent card Collapse floats over the art, like the news panel on Home.

use gpui_kit::prelude::*;
use gpui_kit::{App, Div, div};

use crate::ui::tokens;

pub(crate) fn glass_card(cx: &App) -> Div {
    div()
        .bg(tokens::palette(cx).card)
        .rounded(tokens::RADIUS_CARD)
        .shadow(tokens::shadow_z16())
}
