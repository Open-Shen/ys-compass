//! Fluent's progress bar: a hairline track with a thicker accent bar over it.

use gpui_kit::prelude::*;
use gpui_kit::{App, ElementId, Role, SharedString, Window, div, relative};

use crate::ui::tokens;

#[derive(IntoElement)]
pub(crate) struct ProgressBar {
    id: ElementId,
    label: SharedString,
    /// From 0 to 1.
    value: f32,
}

impl ProgressBar {
    pub(crate) fn new(
        id: impl Into<ElementId>,
        label: impl Into<SharedString>,
        value: f32,
    ) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            value: value.clamp(0., 1.),
        }
    }
}

impl RenderOnce for ProgressBar {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let palette = tokens::palette(cx);
        let percent = f64::from(self.value) * 100.;

        div()
            .id(self.id)
            .role(Role::ProgressIndicator)
            .aria_label(self.label)
            .aria_numeric_value(percent)
            .aria_min_numeric_value(0.)
            .aria_max_numeric_value(100.)
            .relative()
            .w_full()
            .h(tokens::PROGRESS_BAR)
            .flex()
            .items_center()
            .child(
                div()
                    .w_full()
                    .h(tokens::PROGRESS_TRACK)
                    .bg(palette.stroke_strong),
            )
            .child(
                div()
                    .absolute()
                    .left_0()
                    .top_0()
                    .h_full()
                    .w(relative(self.value))
                    .rounded(tokens::pill(tokens::PROGRESS_BAR))
                    .bg(tokens::accent(cx)),
            )
    }
}
