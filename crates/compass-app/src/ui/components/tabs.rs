//! Collapse's news pivot: small bold labels, the selected one underlined.

use std::rc::Rc;

use gpui_kit::component::{Icon, Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::{
    App, ElementId, FontWeight, Role, SharedString, Text, Window, div, transparent_black,
};

use super::{Fills, Glyph, Press};
use crate::ui::tokens;

type OnSelect = Rc<dyn Fn(usize, &mut Window, &mut App)>;

#[derive(IntoElement)]
pub(crate) struct UnderlineTabs {
    id: ElementId,
    label: SharedString,
    tabs: Vec<(SharedString, Option<Glyph>)>,
    selected: usize,
    on_select: OnSelect,
}

impl UnderlineTabs {
    /// `label` names the tab list; `on_select` gets the index of the tab picked.
    pub(crate) fn new(
        id: impl Into<ElementId>,
        label: impl Into<SharedString>,
        tabs: Vec<(SharedString, Option<Glyph>)>,
        selected: usize,
        on_select: impl Fn(usize, &mut Window, &mut App) + 'static,
    ) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            tabs,
            selected,
            on_select: Rc::new(on_select),
        }
    }
}

impl RenderOnce for UnderlineTabs {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let palette = tokens::palette(cx);
        let clear = transparent_black();
        let tabs =
            self.tabs
                .into_iter()
                .enumerate()
                .map(|(index, (label, glyph))| {
                    let selected = index == self.selected;
                    let text = Fills {
                        rest: if selected {
                            palette.text
                        } else {
                            palette.text_secondary
                        },
                        hover: palette.text,
                        pressed: palette.text_tertiary,
                        disabled: palette.text_disabled,
                    };
                    let fills = Fills {
                        rest: clear,
                        hover: clear,
                        pressed: clear,
                        disabled: clear,
                    };
                    let on_select = Rc::clone(&self.on_select);

                    Press {
                        role: Role::Tab,
                        label: label.clone(),
                        fills,
                        text,
                        disabled: false,
                        focus: None,
                    }
                    .build(("tab", index), window, cx)
                    .aria_selected(selected)
                    .on_click(move |_, window, cx| on_select(index, window, cx))
                    .child(
                        v_flex()
                            .gap(tokens::NAV_ITEM_GAP * 2.)
                            .child(
                                h_flex()
                                    .gap(tokens::NAV_ITEM_INSET)
                                    .text_size(tokens::TEXT_CAPTION)
                                    .font_weight(FontWeight::BOLD)
                                    .children(glyph.map(|glyph| {
                                        Icon::new(glyph).with_size(tokens::ICON_SMALL)
                                    }))
                                    .child(Text::new_inaccessible(label)),
                            )
                            .child(
                                div()
                                    .w_full()
                                    .h(tokens::TAB_UNDERLINE.height)
                                    .rounded(tokens::pill(tokens::TAB_UNDERLINE.height))
                                    .when(selected, |el| el.bg(palette.text)),
                            ),
                    )
                });

        h_flex()
            .id(self.id.clone())
            .role(Role::TabList)
            .aria_label(self.label)
            .gap(tokens::CARD_PAD)
            .children(tabs)
    }
}
