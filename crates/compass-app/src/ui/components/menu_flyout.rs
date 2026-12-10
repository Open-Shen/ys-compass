//! Collapse's menu flyout: Kit's popup menu, opened from one of our own controls.

use std::rc::Rc;

use gpui_kit::component::Selectable;
use gpui_kit::component::menu::{DropdownMenu, PopupMenu, PopupMenuItem};
use gpui_kit::prelude::*;
use gpui_kit::{App, Div, Interactivity, SharedString, Stateful, StyleRefinement, Window};

pub(crate) type OnPick = Rc<dyn Fn(usize, &mut Window, &mut App)>;

/// Lets a `Press` control open a Kit dropdown menu, which only takes Kit-shaped triggers.
#[derive(IntoElement)]
pub(crate) struct MenuTrigger {
    base: Stateful<Div>,
    open: bool,
}

impl MenuTrigger {
    pub(crate) fn new(base: Stateful<Div>) -> Self {
        Self { base, open: false }
    }
}

impl Styled for MenuTrigger {
    fn style(&mut self) -> &mut StyleRefinement {
        self.base.style()
    }
}

impl InteractiveElement for MenuTrigger {
    fn interactivity(&mut self) -> &mut Interactivity {
        self.base.interactivity()
    }
}

impl Selectable for MenuTrigger {
    fn selected(mut self, selected: bool) -> Self {
        self.open = selected;
        self
    }

    fn is_selected(&self) -> bool {
        self.open
    }
}

impl RenderOnce for MenuTrigger {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        self.base.aria_expanded(self.open)
    }
}

impl DropdownMenu for MenuTrigger {}

/// One checked item per option, the `selected` one ticked; picking one calls `on_pick`.
pub(crate) fn choice_menu(
    mut menu: PopupMenu,
    options: &[SharedString],
    selected: usize,
    on_pick: &OnPick,
) -> PopupMenu {
    for (index, option) in options.iter().enumerate() {
        let on_pick = Rc::clone(on_pick);
        menu = menu.item(
            PopupMenuItem::new(option.clone())
                .checked(index == selected)
                .on_click(move |_, window, cx| on_pick(index, window, cx)),
        );
    }
    menu
}
