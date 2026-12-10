//! Fluent's info bar, as Collapse shows a waiting preload or a failure: glyph, title, message.

use std::rc::Rc;

use gpui_kit::component::{Icon, Sizable as _, h_flex};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, ClickEvent, ElementId, FontWeight, Hsla, Role, SharedString, Text, Window, div,
};

use super::{Glyph, PillButton};
use crate::ui::tokens;

type OnClose = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

/// The info bar severities Compass uses, coloured as in Collapse.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Severity {
    Informational,
    Warning,
    Error,
}

impl Severity {
    /// The glyph and its colour, then the bar's fill.
    pub(crate) fn look(self, cx: &App) -> (Glyph, Hsla, Hsla) {
        let palette = tokens::palette(cx);
        match self {
            Self::Informational => (Glyph::Info, tokens::accent(cx), palette.info_bar),
            // Fluent's error circle is the "!" WinUI draws on a Warning bar.
            Self::Warning => (
                Glyph::ErrorCircle,
                palette.caution,
                palette.caution_background,
            ),
            Self::Error => (
                Glyph::ErrorCircle,
                palette.critical,
                palette.critical_background,
            ),
        }
    }
}

#[derive(IntoElement)]
pub(crate) struct InfoBar {
    id: ElementId,
    title: SharedString,
    message: SharedString,
    severity: Severity,
    wrap: bool,
    action: Option<AnyElement>,
    close_label: SharedString,
    on_close: Option<OnClose>,
}

impl InfoBar {
    pub(crate) fn new(
        id: impl Into<ElementId>,
        title: impl Into<SharedString>,
        message: impl Into<SharedString>,
    ) -> Self {
        Self {
            id: id.into(),
            title: title.into(),
            message: message.into(),
            severity: Severity::Informational,
            wrap: false,
            action: None,
            close_label: SharedString::default(),
            on_close: None,
        }
    }

    pub(crate) fn severity(mut self, severity: Severity) -> Self {
        self.severity = severity;
        self
    }

    /// Wraps a long message onto more lines instead of cutting it off.
    pub(crate) fn wrap(mut self) -> Self {
        self.wrap = true;
        self
    }

    pub(crate) fn action(mut self, action: impl IntoElement) -> Self {
        self.action = Some(action.into_any_element());
        self
    }

    /// Shows a close button named `label`.
    pub(crate) fn on_close(
        mut self,
        label: impl Into<SharedString>,
        handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.close_label = label.into();
        self.on_close = Some(Rc::new(handler));
        self
    }
}

impl RenderOnce for InfoBar {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let palette = tokens::palette(cx);
        let (glyph, glyph_colour, fill) = self.severity.look(cx);
        let close = self.on_close.map(|on_close| {
            PillButton::icon("info-bar-close", Glyph::Close, self.close_label)
                .on_click(move |event, window, cx| on_close(event, window, cx))
        });

        h_flex()
            .id(self.id)
            .role(Role::Status)
            .aria_label(format!("{}. {}", self.title, self.message))
            .max_w(tokens::INFO_BAR_MAX)
            .gap(tokens::BUTTON_GAP * 1.5)
            .px(tokens::CARD_PAD)
            .py(tokens::BUTTON_GAP)
            .rounded(tokens::RADIUS_TILE)
            .bg(fill)
            .text_color(palette.text)
            .text_size(tokens::TEXT_BODY)
            .child(
                Icon::new(glyph)
                    .with_size(tokens::ICON)
                    .text_color(glyph_colour),
            )
            .child(
                h_flex()
                    .flex_1()
                    .min_w_0()
                    .gap(tokens::BUTTON_GAP * 1.5)
                    .gap_y(tokens::INFO_BAR_STACK_GAP)
                    .when(self.wrap, Styled::flex_wrap)
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(Text::new_inaccessible(self.title)),
                    )
                    .child(
                        div()
                            .min_w_0()
                            .when(!self.wrap, Styled::truncate)
                            .child(Text::new_inaccessible(self.message)),
                    ),
            )
            .children(self.action)
            .children(close)
    }
}
