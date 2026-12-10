//! Collapse's game and region selector: a static game name joined to a region combo.

use std::rc::Rc;

use gpui_kit::base::A11yDisabledExt as _;
use gpui_kit::component::menu::DropdownMenu as _;
use gpui_kit::component::{Icon, Sizable as _, h_flex};
use gpui_kit::prelude::*;
use gpui_kit::{Anchor, App, ElementId, Hsla, Role, SharedString, Window, div, transparent_black};

use super::menu_flyout::OnPick;
use super::{Fills, Glyph, MenuTrigger, Press, choice_menu};
use crate::ui::tokens;

#[derive(IntoElement)]
pub(crate) struct SelectorPill {
    id: ElementId,
    label: SharedString,
    game: SharedString,
    options: Vec<SharedString>,
    selected: usize,
    on_pick: OnPick,
    /// Blended into the fills while the pill sits over the smoke.
    lift: Hsla,
}

impl SelectorPill {
    /// `label` names the combo, `options` are its choices and `selected` indexes into them.
    pub(crate) fn new(
        id: impl Into<ElementId>,
        label: impl Into<SharedString>,
        game: impl Into<SharedString>,
        options: Vec<SharedString>,
        selected: usize,
        on_pick: impl Fn(usize, &mut Window, &mut App) + 'static,
    ) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            game: game.into(),
            options,
            selected,
            on_pick: Rc::new(on_pick),
            lift: transparent_black(),
        }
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
        let disabled = self.options.len() < 2;
        let value = self.options.get(self.selected).cloned().unwrap_or_default();

        let game = div()
            .h(tokens::SELECTOR_HEIGHT)
            .min_w(tokens::GAME_COMBO_MIN)
            .px(tokens::CONTROL_PAD_X)
            .flex()
            .items_center()
            .rounded_l(radius)
            .bg(fills.rest)
            .text_color(palette.text)
            .text_size(tokens::TEXT_BODY)
            .child(self.game);

        let combo = Press {
            role: Role::ComboBox,
            label: self.label,
            fills,
            text: Fills::text(palette),
            disabled,
            focus: None,
        }
        .build(self.id.clone(), window, cx)
        .h(tokens::SELECTOR_HEIGHT)
        .min_w(tokens::REGION_COMBO_MIN)
        .px(tokens::CONTROL_PAD_X)
        .gap(tokens::BUTTON_GAP)
        .justify_between()
        .rounded_r(radius)
        .text_size(tokens::TEXT_BODY)
        .child(value.clone())
        .child(Icon::new(Glyph::ChevronDown).with_size(tokens::ICON_SMALL))
        .aria_value(value);

        // One region has nothing to pick, so it gets no menu at all.
        let menu = if disabled {
            combo.a11y_disabled(true).into_any_element()
        } else {
            let options = self.options;
            let selected = self.selected;
            let on_pick = self.on_pick;
            MenuTrigger::new(combo)
                .dropdown_menu_with_anchor(Anchor::TopLeft, move |menu, _, _| {
                    choice_menu(
                        menu.min_w(tokens::REGION_COMBO_MIN),
                        &options,
                        selected,
                        &on_pick,
                    )
                })
                .into_any_element()
        };

        h_flex()
            .shadow(tokens::shadow_z12())
            .rounded(radius)
            .child(game)
            .child(menu)
    }
}
