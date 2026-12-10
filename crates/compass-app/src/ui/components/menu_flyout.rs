//! Collapse's menu flyout: Kit's popup menu, opened from one of our own controls.

use std::rc::Rc;

use gpui_kit::component::menu::{DropdownMenu, PopupMenu, PopupMenuItem};
use gpui_kit::component::{Icon, Selectable, Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::{App, Div, Interactivity, SharedString, Stateful, StyleRefinement, Window, div, px};

use crate::ui::tokens;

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

/// One item per option, the `selected` one filled and marked with the accent pill.
///
/// Every item takes an empty icon so Kit's check glyph stays hidden while it reports the pick.
pub(crate) fn choice_menu(
    mut menu: PopupMenu,
    options: &[SharedString],
    selected: usize,
    on_pick: &OnPick,
) -> PopupMenu {
    for (index, option) in options.iter().enumerate() {
        let on_pick = Rc::clone(on_pick);
        let label = option.clone();
        let picked = index == selected;
        menu = menu.item(
            PopupMenuItem::element(move |_, cx| {
                choice_row(label.clone()).when(picked, |row| {
                    row.bg(tokens::palette(cx).choice_selected)
                        .child(picked_marker(cx))
                })
            })
            .icon(Icon::empty().with_size(px(0.)))
            .checked(picked)
            .accessibility_label(option.clone())
            .on_click(move |_, window, cx| on_pick(index, window, cx)),
        );
    }
    menu
}

/// A menu item that runs `action` instead of picking an option.
pub(crate) fn action_item(
    label: SharedString,
    action: impl Fn(&mut Window, &mut App) + 'static,
) -> PopupMenuItem {
    let row = label.clone();
    PopupMenuItem::element(move |_, _| choice_row(row.clone()))
        .icon(Icon::empty().with_size(px(0.)))
        .accessibility_label(label)
        .on_click(move |_, window, cx| action(window, cx))
}

/// An option that can't be picked, with the reason under its label.
pub(crate) fn blocked_item(label: SharedString, reason: SharedString) -> PopupMenuItem {
    let name = SharedString::from(format!("{label}: {reason}"));
    PopupMenuItem::element(move |_, cx| {
        let palette = tokens::palette(cx);
        v_flex()
            .ml(-tokens::MENU_ROW_REACH)
            .pl(tokens::MENU_ITEM_INSET)
            .py(tokens::MENU_ITEM_INSET)
            .child(label.clone())
            .child(
                div()
                    .text_size(tokens::TEXT_CAPTION)
                    .text_color(palette.text_secondary)
                    .child(reason.clone()),
            )
    })
    .icon(Icon::empty().with_size(px(0.)))
    .accessibility_label(name)
    .disabled(true)
}

/// One option, reaching over Kit's item padding so the picked fill covers the whole item.
fn choice_row(label: SharedString) -> Div {
    h_flex()
        .relative()
        .flex_1()
        .h(tokens::MENU_ITEM_HEIGHT)
        .ml(-tokens::MENU_ROW_REACH)
        .mr(-tokens::MENU_ITEM_INSET)
        .px(tokens::MENU_ITEM_INSET)
        .rounded(tokens::RADIUS_CONTROL)
        .child(label)
}

/// The accent pill on the picked row's left edge.
fn picked_marker(cx: &App) -> Div {
    div()
        .absolute()
        .left_0()
        .top_0()
        .bottom_0()
        .flex()
        .items_center()
        .child(
            div()
                .w(tokens::NAV_INDICATOR.width)
                .h(tokens::NAV_INDICATOR.height)
                .rounded(tokens::pill(tokens::NAV_INDICATOR.width))
                .bg(tokens::accent(cx)),
        )
}
