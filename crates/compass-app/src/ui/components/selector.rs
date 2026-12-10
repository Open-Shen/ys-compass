//! Collapse's game and region selector: two combos joined in one pill.

use std::rc::Rc;

use gpui_kit::base::A11yDisabledExt as _;
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenu};
use gpui_kit::component::{Icon, Sizable as _, h_flex};
use gpui_kit::prelude::*;
use gpui_kit::{
    Anchor, AnyElement, App, Div, ElementId, Hsla, Pixels, Role, SharedString, Stateful, Window,
    div, transparent_black,
};

use super::menu_flyout::OnPick;
use super::{Fills, Glyph, MenuTrigger, Press, choice_menu};
use crate::ui::tokens;

type MenuTail = Rc<dyn Fn(PopupMenu) -> PopupMenu>;

/// One half of the pill: a combo over its options, and any items its menu adds after them.
pub(crate) struct Segment {
    id: ElementId,
    label: SharedString,
    value: SharedString,
    options: Vec<SharedString>,
    selected: Option<usize>,
    on_pick: OnPick,
    tail: Option<MenuTail>,
}

impl Segment {
    /// `label` names the combo; `value` is what it shows, which needn't be one of `options`.
    pub(crate) fn new(
        id: impl Into<ElementId>,
        label: impl Into<SharedString>,
        value: impl Into<SharedString>,
        options: Vec<SharedString>,
        selected: Option<usize>,
        on_pick: impl Fn(usize, &mut Window, &mut App) + 'static,
    ) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            value: value.into(),
            options,
            selected,
            on_pick: Rc::new(on_pick),
            tail: None,
        }
    }

    /// Items the menu ends with, past the options: an action or an option that can't be picked.
    pub(crate) fn tail(mut self, tail: impl Fn(PopupMenu) -> PopupMenu + 'static) -> Self {
        self.tail = Some(Rc::new(tail));
        self
    }

    /// A lone item has nothing to pick, so it gets no menu at all.
    fn has_menu(&self) -> bool {
        self.options.len() + usize::from(self.tail.is_some()) > 1
    }

    fn combo(
        self,
        min_width: Pixels,
        fills: Fills,
        round: impl FnOnce(Stateful<Div>) -> Stateful<Div>,
        window: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        let palette = tokens::palette(cx);
        let disabled = !self.has_menu();
        let combo = Press {
            role: Role::ComboBox,
            label: self.label,
            fills,
            text: Fills::text(palette),
            disabled,
            focus: None,
        }
        .build(self.id, window, cx)
        .h(tokens::SELECTOR_HEIGHT)
        .min_w(min_width)
        .px(tokens::CONTROL_PAD_X)
        .gap(tokens::BUTTON_GAP)
        .justify_between()
        .text_size(tokens::TEXT_BODY)
        .child(self.value.clone())
        .child(Icon::new(Glyph::ChevronDown).with_size(tokens::ICON_SMALL))
        .aria_value(self.value);
        let combo = round(combo);

        if disabled {
            return combo.a11y_disabled(true).into_any_element();
        }

        let (options, on_pick, tail) = (self.options, self.on_pick, self.tail);
        let selected = self.selected.unwrap_or(usize::MAX);
        MenuTrigger::new(combo)
            .dropdown_menu_with_anchor(Anchor::TopLeft, move |menu, _, _| {
                let menu = choice_menu(menu.min_w(min_width), &options, selected, &on_pick);
                match &tail {
                    Some(tail) => tail(menu),
                    None => menu,
                }
            })
            .into_any_element()
    }

    /// The value as plain text, for a first half with nothing else to pick.
    fn label(self, fills: Fills, radius: Pixels, cx: &App) -> AnyElement {
        div()
            .h(tokens::SELECTOR_HEIGHT)
            .min_w(tokens::GAME_COMBO_MIN)
            .px(tokens::CONTROL_PAD_X)
            .flex()
            .items_center()
            .rounded_l(radius)
            .bg(fills.rest)
            .text_color(tokens::palette(cx).text)
            .text_size(tokens::TEXT_BODY)
            .child(self.value)
            .into_any_element()
    }
}

#[derive(IntoElement)]
pub(crate) struct SelectorPill {
    first: Segment,
    second: Segment,
    /// Blended into the fills while the pill sits over the smoke.
    lift: Hsla,
}

impl SelectorPill {
    pub(crate) fn new(first: Segment, second: Segment) -> Self {
        Self { first, second, lift: transparent_black() }
    }

    pub(crate) fn lift(mut self, lift: Hsla) -> Self {
        self.lift = lift;
        self
    }
}

impl RenderOnce for SelectorPill {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let palette = tokens::palette(cx);
        let radius = tokens::pill(tokens::SELECTOR_HEIGHT);
        let fills = Fills {
            rest: palette.combo,
            hover: palette.combo_hover,
            pressed: palette.combo_pressed,
            disabled: palette.combo_disabled,
        }
        .lifted(self.lift);

        let first = if self.first.has_menu() {
            self.first.combo(
                tokens::GAME_COMBO_MIN,
                fills,
                |el| el.rounded_l(radius),
                window,
                cx,
            )
        } else {
            self.first.label(fills, radius, cx)
        };
        let second = self.second.combo(
            tokens::REGION_COMBO_MIN,
            fills,
            |el| el.rounded_r(radius),
            window,
            cx,
        );

        h_flex()
            .shadow(tokens::shadow_z12())
            .rounded(radius)
            .child(first)
            .child(second)
    }
}
