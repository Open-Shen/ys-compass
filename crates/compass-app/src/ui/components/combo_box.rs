//! The combo box on Collapse's settings pages: the stock control fill and stroke, and a chevron.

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
    placeholder: SharedString,
    description: Option<SharedString>,
    disabled: bool,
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
            placeholder: SharedString::default(),
            description: None,
            disabled: false,
        }
    }

    /// Shown, dimmed, while nothing is picked.
    pub(crate) fn placeholder(mut self, placeholder: impl Into<SharedString>) -> Self {
        self.placeholder = placeholder.into();
        self
    }

    /// Sets what screen readers read after the value, without drawing it.
    pub(crate) fn description(mut self, description: impl Into<SharedString>) -> Self {
        self.description = Some(description.into());
        self
    }

    pub(crate) fn disabled(mut self) -> Self {
        self.disabled = true;
        self
    }
}

impl RenderOnce for ComboBox {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let palette = tokens::palette(cx);
        let fills = Fills {
            rest: palette.control,
            hover: palette.control_hover,
            pressed: palette.control_pressed,
            disabled: palette.control_disabled,
        };
        let value = self
            .selected
            .and_then(|index| self.options.get(index).cloned());
        let disabled = self.disabled || self.options.is_empty();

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
        .max_w(tokens::DIALOG_MAX)
        .px(tokens::CONTROL_PAD_X)
        .gap(tokens::BUTTON_GAP)
        .justify_between()
        .rounded(tokens::RADIUS_FIELD)
        .border_1()
        .border_color(palette.stroke)
        .text_size(tokens::TEXT_BODY)
        .child(
            div()
                .min_w_0()
                .truncate()
                .when(value.is_none(), |el| el.text_color(palette.text_secondary))
                .child(value.clone().unwrap_or(self.placeholder)),
        )
        .child(Icon::new(Glyph::ChevronDown).with_size(tokens::ICON_SMALL))
        .aria_value(value.unwrap_or_default())
        .when_some(self.description, |el, description| {
            el.aria_description(description)
        });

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
