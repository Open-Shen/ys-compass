//! Fluent radio buttons: an outlined ring, or an accent disc with a dot once picked.

use std::rc::Rc;
use std::sync::Arc;

use gpui_kit::base::A11yDisabledExt as _;
use gpui_kit::component::{Icon, Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::{
    App, ElementId, FontWeight, Hsla, Role, SharedString, Text, Toggled, Window, div,
    transparent_black,
};

use super::{Fills, Glyph, Press};
use crate::ui::tokens::{self, Palette};

type OnPick = Rc<dyn Fn(usize, &mut Window, &mut App)>;

#[derive(IntoElement)]
pub(crate) struct RadioGroup {
    id: ElementId,
    label: SharedString,
    options: Vec<SharedString>,
    glyphs: Vec<Glyph>,
    descriptions: Vec<SharedString>,
    selected: Option<usize>,
    horizontal: bool,
    disabled: bool,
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
            descriptions: Vec::new(),
            selected,
            horizontal: false,
            disabled: false,
            on_pick: Rc::new(on_pick),
        }
    }

    /// A glyph before each option's label, in the options' order.
    pub(crate) fn glyphs(mut self, glyphs: Vec<Glyph>) -> Self {
        self.glyphs = glyphs;
        self
    }

    /// A caption under each option's label, in the options' order.
    pub(crate) fn descriptions(mut self, descriptions: Vec<SharedString>) -> Self {
        self.descriptions = descriptions;
        self
    }

    pub(crate) fn disabled(mut self) -> Self {
        self.disabled = true;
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
            let description = self.descriptions.get(index).cloned();
            let disabled = self.disabled;
            let group = SharedString::from(format!("radio-{:?}-{index}", self.id));
            let (ring, dot) = ring_fills(OptionState { picked, disabled }, accent, palette);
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
                disabled,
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
            .when_some(description.clone(), |el, description| {
                el.aria_description(description)
            })
            .min_h(tokens::CONTROL_HEIGHT)
            .when(description.is_some(), |el| el.py(tokens::STATUS_GAP))
            .gap(tokens::BUTTON_GAP)
            .rounded(tokens::RADIUS_CONTROL)
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_center()
                    .size(tokens::RADIO)
                    .rounded(tokens::pill(tokens::RADIO))
                    .bg(if disabled { ring.disabled } else { ring.rest })
                    .when(!picked, |el| {
                        el.border_1().border_color(if disabled {
                            palette.text_disabled
                        } else {
                            palette.stroke_strong
                        })
                    })
                    .when(!disabled, |el| {
                        el.group_hover(group, |style| style.bg(ring.hover))
                    })
                    .child(
                        div()
                            .size(tokens::RADIO_DOT)
                            .rounded(tokens::pill(tokens::RADIO_DOT))
                            .bg(dot),
                    ),
            )
            .child(option_label(
                option,
                glyph,
                description,
                OptionState { picked, disabled },
                palette,
            ))
            .when(!disabled, |el| {
                el.on_click(move |_, window, cx| on_pick(index, window, cx))
            })
            .a11y_disabled(disabled)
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

#[derive(Clone, Copy)]
struct OptionState {
    picked: bool,
    disabled: bool,
}

/// The ring's fills, then its dot's colour.
fn ring_fills(state: OptionState, accent: Hsla, palette: &Palette) -> (Fills, Hsla) {
    let clear = transparent_black();
    if !state.picked {
        let ring = Fills {
            rest: palette.control,
            hover: palette.control_hover,
            pressed: palette.control_pressed,
            disabled: clear,
        };
        return (ring, clear);
    }

    let ring = Fills {
        rest: accent,
        hover: accent.opacity(0.9),
        pressed: accent.opacity(0.8),
        disabled: palette.text_disabled,
    };
    let dot = if state.disabled {
        palette.on_accent_disabled
    } else {
        palette.on_accent
    };

    (ring, dot)
}

/// An option's name, after its glyph if it has one, over its caption if it has one.
fn option_label(
    option: SharedString,
    glyph: Option<Glyph>,
    description: Option<SharedString>,
    state: OptionState,
    palette: &Palette,
) -> impl IntoElement {
    v_flex()
        .child(
            h_flex()
                .gap(tokens::LABEL_GAP)
                .text_size(tokens::TEXT_BODY)
                .children(glyph.map(|glyph| Icon::new(glyph).with_size(tokens::ICON_RADIO)))
                .when(glyph.is_some(), |el| el.font_weight(FontWeight::MEDIUM))
                .child(Text::new_inaccessible(option)),
        )
        .children(description.map(|description| {
            div()
                .text_size(tokens::TEXT_CAPTION)
                .text_color(if state.disabled {
                    palette.text_disabled
                } else {
                    palette.text_secondary
                })
                .child(Text::new_inaccessible(description))
        }))
}
