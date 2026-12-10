//! Collapse's pips pager: one dot per item, the selected one larger and brighter.

use std::rc::Rc;

use gpui_kit::component::h_flex;
use gpui_kit::prelude::*;
use gpui_kit::{App, ElementId, Pixels, Role, SharedString, Window, div, transparent_black};

use super::{Fills, Press};
use crate::ui::tokens;

type OnSelect = Rc<dyn Fn(usize, &mut Window, &mut App)>;

#[derive(IntoElement)]
pub(crate) struct PipsPager {
    id: ElementId,
    label: SharedString,
    /// One per item, naming it for screen readers.
    names: Vec<SharedString>,
    selected: usize,
    pip: Pixels,
    on_select: OnSelect,
}

impl PipsPager {
    /// `pip` is each dot's hit box: [`tokens::PIP_MINI`] or [`tokens::PIP_MEDIUM`].
    pub(crate) fn new(
        id: impl Into<ElementId>,
        label: impl Into<SharedString>,
        names: Vec<SharedString>,
        selected: usize,
        pip: Pixels,
        on_select: impl Fn(usize, &mut Window, &mut App) + 'static,
    ) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            names,
            selected,
            pip,
            on_select: Rc::new(on_select),
        }
    }
}

impl RenderOnce for PipsPager {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let palette = tokens::palette(cx);
        let clear = transparent_black();
        let fills = Fills {
            rest: clear,
            hover: palette.nav_hover,
            pressed: palette.nav_pressed,
            disabled: clear,
        };
        let pips = self.names.into_iter().enumerate().map(|(index, name)| {
            let selected = index == self.selected;
            let dot = if selected {
                tokens::PIP_DOT_SELECTED
            } else {
                tokens::PIP_DOT
            };
            let on_select = Rc::clone(&self.on_select);

            Press {
                role: Role::Tab,
                label: name,
                fills,
                text: Fills::text(palette),
                disabled: false,
                focus: None,
            }
            .build(("pip", index), window, cx)
            .aria_selected(selected)
            .justify_center()
            .size(self.pip)
            .rounded(tokens::pill(self.pip))
            .on_click(move |_, window, cx| on_select(index, window, cx))
            .child(div().size(dot).rounded(tokens::pill(dot)).bg(if selected {
                palette.text
            } else {
                palette.text_secondary
            }))
        });

        h_flex()
            .id(self.id)
            .role(Role::TabList)
            .aria_label(self.label)
            .children(pips)
    }
}
