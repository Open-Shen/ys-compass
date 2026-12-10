//! A settings page's sections and labelled controls.

use gpui_kit::component::v_flex;
use gpui_kit::prelude::*;
use gpui_kit::{Div, FontWeight, Role, Stateful, Text, div};

use crate::ui::tokens;

/// A 20 px section header, read out as a level 2 heading.
pub(crate) fn heading(id: &'static str, title: String) -> Stateful<Div> {
    div()
        .id(id)
        .role(Role::Heading)
        .aria_level(2)
        .aria_label(title.clone())
        .text_size(tokens::TEXT_SUBTITLE)
        .font_weight(FontWeight::SEMIBOLD)
        .child(Text::new_inaccessible(title.into()))
}

/// A section header 16 px above its bare controls.
pub(crate) fn section(id: &'static str, title: String) -> Div {
    v_flex()
        .items_start()
        .gap(tokens::SECTION_GAP)
        .child(heading(id, title))
}

/// A control with its name 10 px above it.
pub(crate) fn labelled(label: String, control: impl IntoElement) -> Div {
    v_flex()
        .gap(tokens::LABEL_GAP)
        .child(
            div()
                .text_size(tokens::TEXT_BODY)
                .child(Text::new_inaccessible(label.into())),
        )
        .child(control)
}
