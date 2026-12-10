//! A settings card: the setting's name and help on the left, its control on the right.

use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, ElementId, Role, SharedString, Text, Window, div};

use crate::ui::tokens;

#[derive(IntoElement)]
pub(crate) struct SettingsRow {
    id: ElementId,
    title: SharedString,
    description: Option<SharedString>,
    control: AnyElement,
}

impl SettingsRow {
    pub(crate) fn new(
        id: impl Into<ElementId>,
        title: impl Into<SharedString>,
        control: impl IntoElement,
    ) -> Self {
        Self {
            id: id.into(),
            title: title.into(),
            description: None,
            control: control.into_any_element(),
        }
    }

    pub(crate) fn description(mut self, description: impl Into<SharedString>) -> Self {
        self.description = Some(description.into());
        self
    }
}

impl RenderOnce for SettingsRow {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let palette = tokens::palette(cx);

        h_flex()
            .id(self.id)
            .role(Role::Group)
            .aria_label(self.title.clone())
            .when_some(self.description.clone(), |el, description| {
                el.aria_description(description)
            })
            .w_full()
            .gap(tokens::CARD_PAD)
            .p(tokens::CARD_PAD)
            .rounded(tokens::RADIUS_CONTROL)
            .bg(palette.settings_card)
            .border_1()
            .border_color(palette.divider)
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .text_size(tokens::TEXT_BODY)
                            .text_color(palette.text)
                            .child(Text::new_inaccessible(self.title)),
                    )
                    .when_some(self.description, |el, description| {
                        el.child(
                            div()
                                .text_size(tokens::TEXT_CAPTION)
                                .text_color(palette.text_secondary)
                                .child(Text::new_inaccessible(description)),
                        )
                    }),
            )
            .child(div().flex_shrink_0().child(self.control))
    }
}
