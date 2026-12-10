//! The combo box on Collapse's settings pages: a glass field with the pick and a chevron.

use std::rc::Rc;

use gpui_kit::base::A11yDisabledExt as _;
use gpui_kit::component::menu::DropdownMenu as _;
use gpui_kit::component::{Icon, Sizable as _};
use gpui_kit::prelude::*;
use gpui_kit::{Anchor, App, ElementId, Role, SharedString, Window, div};

use super::menu_flyout::OnPick;
use super::{Fills, Glyph, MenuTrigger, Press, choice_menu};
use crate::ui::tokens;

#[derive(IntoElement)]
pub(crate) struct ComboBox {
    id: ElementId,
    label: SharedString,
    options: Vec<SharedString>,
    selected: Option<usize>,
    on_pick: OnPick,
}

impl ComboBox {
    /// `label` names the combo; `selected` indexes into `options`, `None` showing nothing picked.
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
            selected,
            on_pick: Rc::new(on_pick),
        }
    }
}

impl RenderOnce for ComboBox {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let palette = tokens::palette(cx);
        let fills = Fills {
            rest: palette.combo,
            hover: palette.combo_hover,
            pressed: palette.combo_pressed,
            disabled: palette.combo_disabled,
        };
        let value = self
            .selected
            .and_then(|index| self.options.get(index).cloned())
            .unwrap_or_default();
        let disabled = self.options.is_empty();

        let field = Press {
            role: Role::ComboBox,
            label: self.label,
            fills,
            text: Fills::text(palette),
            disabled,
            focus: None,
        }
        .build(self.id, window, cx)
        .h(tokens::CONTROL_HEIGHT)
        .min_w(tokens::COMBO_MIN_WIDTH)
        .px(tokens::CONTROL_PAD_X)
        .gap(tokens::BUTTON_GAP)
        .justify_between()
        .rounded(tokens::RADIUS_COMBO)
        .shadow(tokens::shadow_z8())
        .text_size(tokens::TEXT_BODY)
        .child(div().min_w_0().truncate().child(value.clone()))
        .child(Icon::new(Glyph::ChevronDown).with_size(tokens::ICON_SMALL))
        .aria_value(value);

        if disabled {
            return field.a11y_disabled(true).into_any_element();
        }

        let options = self.options;
        let selected = self.selected.unwrap_or(usize::MAX);
        let on_pick = self.on_pick;
        MenuTrigger::new(field)
            .dropdown_menu_with_anchor(Anchor::TopLeft, move |menu, _, _| {
                let menu = menu
                    .min_w(tokens::COMBO_MIN_WIDTH)
                    .max_h(tokens::COMBO_MENU_MAX)
                    .scrollable(true);
                choice_menu(menu, &options, selected, &on_pick)
            })
            .into_any_element()
    }
}
