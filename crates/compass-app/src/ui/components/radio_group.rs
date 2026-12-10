//! Fluent radio buttons: an outlined ring, or an accent disc with a dot once picked.

use std::rc::Rc;
use std::sync::Arc;

use gpui_kit::base::A11yDisabledExt as _;
use gpui_kit::component::{Icon, Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::{
    App, ElementId, FontWeight, Role, SharedString, Text, Toggled, Window, div, transparent_black,
};

use super::{Fills, Glyph, Press};
use crate::ui::tokens;

type OnPick = Rc<dyn Fn(usize, &mut Window, &mut App)>;

#[derive(IntoElement)]
pub(crate) struct RadioGroup {
    id: ElementId,
    label: SharedString,
    options: Vec<SharedString>,
    glyphs: Vec<Glyph>,
    selected: Option<usize>,
    horizontal: bool,
    on_pick: OnPick,
}

impl RadioGroup {
    /// `label` names the group; `selected` indexes into `options`.
    pub(crate) fn new(
        id: impl Into<ElementId>,
        label: impl Into<SharedString>,
        options: Vec<SharedString>,
        selected: Option<usize>,
        on_pick: impl Fn(usize, &mut Window, &mut App) + 'static,
    ) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            options,
            glyphs: Vec::new(),
            selected,
            horizontal: false,
            on_pick: Rc::new(on_pick),
        }
    }

    /// A glyph before each option's label, in the options' order.
    pub(crate) fn glyphs(mut self, glyphs: Vec<Glyph>) -> Self {
        self.glyphs = glyphs;
        self
    }

    /// Side by side, like Collapse's window size choice.
    pub(crate) fn horizontal(mut self) -> Self {
        self.horizontal = true;
        self
    }
}

impl RenderOnce for RadioGroup {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let palette = tokens::palette(cx);
        let accent = tokens::accent(cx);
        let clear = transparent_black();

        let radios = self.options.into_iter().enumerate().map(|(index, option)| {
            let picked = self.selected == Some(index);
            let glyph = self.glyphs.get(index).copied();
            let group = SharedString::from(format!("radio-{:?}-{index}", self.id));
            let (ring, dot) = if picked {
                (
                    Fills {
                        rest: accent,
                        hover: accent.opacity(0.9),
                        pressed: accent.opacity(0.8),
                        disabled: palette.accent_disabled,
                    },
                    palette.on_accent,
                )
            } else {
                (
                    Fills {
                        rest: palette.control,
                        hover: palette.control_hover,
                        pressed: palette.control_pressed,
                        disabled: clear,
                    },
                    clear,
                )
            };
            let on_pick = Rc::clone(&self.on_pick);

            Press {
                role: Role::RadioButton,
                label: option.clone(),
                fills: Fills {
                    rest: clear,
                    hover: clear,
                    pressed: clear,
                    disabled: clear,
                },
                text: Fills::text(palette),
                disabled: false,
                focus: None,
            }
            .build(
                ElementId::NamedChild(Arc::new(self.id.clone()), option.clone()),
                window,
                cx,
            )
            .group(group.clone())
            .aria_toggled(if picked {
                Toggled::True
            } else {
                Toggled::False
            })
            .min_h(tokens::CONTROL_HEIGHT)
            .gap(tokens::BUTTON_GAP)
            .rounded(tokens::RADIUS_CONTROL)
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_center()
                    .size(tokens::RADIO)
                    .rounded(tokens::pill(tokens::RADIO))
                    .bg(ring.rest)
                    .when(!picked, |el| {
                        el.border_1().border_color(palette.stroke_strong)
                    })
                    .group_hover(group, |style| style.bg(ring.hover))
                    .child(
                        div()
                            .size(tokens::RADIO_DOT)
                            .rounded(tokens::pill(tokens::RADIO_DOT))
                            .bg(dot),
                    ),
            )
            .child(
                h_flex()
                    .gap(tokens::LABEL_GAP)
                    .text_size(tokens::TEXT_BODY)
                    .children(glyph.map(|glyph| Icon::new(glyph).with_size(tokens::ICON_RADIO)))
                    .when(glyph.is_some(), |el| el.font_weight(FontWeight::MEDIUM))
                    .child(Text::new_inaccessible(option)),
            )
            .on_click(move |_, window, cx| on_pick(index, window, cx))
            .a11y_disabled(false)
        });

        let list = if self.horizontal {
            h_flex().gap(tokens::RADIO_COLUMN_GAP)
        } else {
            v_flex()
        };
        list.id(self.id.clone())
            .role(Role::RadioGroup)
            .aria_label(self.label)
            .children(radios)
    }
}
