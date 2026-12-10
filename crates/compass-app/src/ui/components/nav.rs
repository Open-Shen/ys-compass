//! Collapse's navigation rail: a 48px strip of glyphs that widens into a labelled pane.

use std::rc::Rc;
use std::sync::Arc;

use gpui_kit::base::{FocusTrapElement as _, Transition, transition};
use gpui_kit::component::{Icon, Sizable as _, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, ClickEvent, Div, ElementId, FocusHandle, FontWeight, Role, SharedString,
    Stateful, Text, Window, div, linear_color_stop, linear_gradient, transparent_black,
};

use super::{Fills, Glyph, Press, tooltip};
use crate::ui::tokens;

type OnClick = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;
type OnDismiss = Rc<dyn Fn(&mut Window, &mut App)>;

/// The rail itself, with its glass strip on hover and its pane when `open`.
#[derive(IntoElement)]
pub(crate) struct NavRail {
    id: ElementId,
    label: SharedString,
    open: bool,
    toggle: Option<(SharedString, OnClick)>,
    on_dismiss: Option<OnDismiss>,
    items: Vec<AnyElement>,
    footer: Vec<AnyElement>,
}

impl NavRail {
    pub(crate) fn new(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            open: false,
            toggle: None,
            on_dismiss: None,
            items: Vec::new(),
            footer: Vec::new(),
        }
    }

    /// Shows the pane, wide enough for the labels.
    pub(crate) fn open(mut self) -> Self {
        self.open = true;
        self
    }

    /// The menu button at the top of the rail, named `label`, that opens and shuts the pane.
    pub(crate) fn on_toggle(
        mut self,
        label: impl Into<SharedString>,
        handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.toggle = Some((label.into(), Rc::new(handler)));
        self
    }

    /// Called on a press outside the open pane.
    pub(crate) fn on_dismiss(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_dismiss = Some(Rc::new(handler));
        self
    }

    /// Pinned to the bottom of the rail, below every other item.
    pub(crate) fn footer(mut self, item: impl IntoElement) -> Self {
        self.footer.push(item.into_any_element());
        self
    }
}

impl ParentElement for NavRail {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.items.extend(elements);
    }
}

impl RenderOnce for NavRail {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let palette = tokens::palette(cx);
        let part =
            |name: &'static str| ElementId::NamedChild(Arc::new(self.id.clone()), name.into());
        let hovered = window.use_keyed_state(part("hover"), cx, |_, _| false);
        let focus = |name, tab_stop, window: &mut Window, cx: &mut App| {
            window
                .use_keyed_state(part(name), cx, move |_, cx| {
                    cx.focus_handle().tab_stop(tab_stop)
                })
                .read(cx)
                .clone()
        };
        let (trap, tabs, menu) = (
            focus("trap", false, window, cx),
            focus("tabs", false, window, cx),
            focus("menu", true, window, cx),
        );
        let shown = self.open || *hovered.read(cx);
        let strip = transition(
            part("strip"),
            if shown { 1_f32 } else { 0. },
            Transition::new(tokens::NAV_STRIP).ease(tokens::fast_out_slow_in),
            window,
            cx,
        );
        let open = self.open;
        let dismiss = self.on_dismiss.filter(|_| open);
        let trap_id = part("trap");

        let tab_list = v_flex()
            .id(part("tab-list"))
            .role(Role::TabList)
            .aria_label(self.label)
            .track_focus(&tabs)
            .flex_1()
            .on_key_down(move |event, window, cx| {
                let forward = match event.keystroke.key.as_str() {
                    "down" => true,
                    "up" => false,
                    _ => return,
                };
                cx.stop_propagation();
                step_within(&tabs, forward, window, cx);
            })
            .child(v_flex().flex_1().children(self.items))
            .child(v_flex().pb(tokens::NAV_ITEM_INSET).children(self.footer));

        let rail = v_flex()
            .id(self.id)
            .relative()
            .h_full()
            .flex_shrink_0()
            .w(if open {
                tokens::NAV_PANE_OPEN
            } else {
                tokens::NAV_RAIL
            })
            .on_hover(move |inside, _, cx| hovered.update(cx, |state, _| *state = *inside))
            .when(open, InteractiveElement::occlude)
            .when_some(dismiss, |el, dismiss| {
                let on_escape = dismiss.clone();
                el.on_mouse_down_out(move |_, window, cx| dismiss(window, cx))
                    .on_key_down(move |event, window, cx| {
                        if event.keystroke.key == "escape" {
                            cx.stop_propagation();
                            on_escape(window, cx);
                        }
                    })
            })
            .child(
                div()
                    .absolute()
                    .top_0()
                    .bottom_0()
                    .left(-tokens::NAV_RAIL * (1. - strip))
                    .w_full()
                    .opacity(strip)
                    .bg(palette.nav_pane)
                    .rounded_r(tokens::RADIUS_OVERLAY)
                    .shadow(tokens::shadow_z32())
                    .when(open, |el| {
                        el.child(div().size_full().rounded_r(tokens::RADIUS_OVERLAY).bg(
                            linear_gradient(
                                90.,
                                linear_color_stop(palette.nav_pane_shade, 0.),
                                linear_color_stop(palette.nav_pane_shade.opacity(0.), 0.15),
                            ),
                        ))
                    }),
            )
            .when_some(self.toggle, |el, (label, handler)| {
                el.child(menu_button(label, handler, menu, open, window, cx))
            })
            .child(tab_list);

        // Only while open, or the trap would keep holding Tab inside the collapsed rail.
        if open {
            rail.focus_trap(trap_id, &trap).into_any_element()
        } else {
            rail.into_any_element()
        }
    }
}

/// Moves focus to the next or previous stop, staying put at either end of `scope`.
fn step_within(scope: &FocusHandle, forward: bool, window: &mut Window, cx: &mut App) {
    let from = window.focused(cx);
    if forward {
        window.focus_next(cx);
    } else {
        window.focus_prev(cx);
    }
    if !scope.contains_focused(window, cx)
        && let Some(from) = from
    {
        from.focus(window, cx);
    }
}

fn menu_button(
    label: SharedString,
    handler: OnClick,
    focus: FocusHandle,
    open: bool,
    window: &mut Window,
    cx: &mut App,
) -> Stateful<Div> {
    let palette = tokens::palette(cx);
    let fills = Fills {
        rest: transparent_black(),
        hover: palette.nav_hover,
        pressed: palette.nav_pressed,
        disabled: transparent_black(),
    };

    Press {
        role: Role::Button,
        label: label.clone(),
        fills,
        text: Fills::text(palette),
        disabled: false,
        focus: Some(focus.clone()),
    }
    .build("nav-menu", window, cx)
    .aria_expanded(open)
    .justify_center()
    .w(tokens::NAV_ICON_BOX)
    .h(tokens::NAV_ITEM_HEIGHT)
    .mx(tokens::NAV_ITEM_INSET)
    .my(tokens::NAV_ITEM_GAP)
    .rounded(tokens::RADIUS_CONTROL)
    .child(Icon::new(Glyph::Menu).with_size(tokens::ICON))
    .tooltip(tooltip(label))
    .on_click(move |event, window, cx| {
        handler(event, window, cx);
        // Into the pane on open, so Tab can't reach the page it covers.
        if !open {
            focus.focus(window, cx);
        }
    })
}

/// One destination in the rail, marked by an accent bar while selected.
#[derive(IntoElement)]
pub(crate) struct NavItem {
    id: ElementId,
    glyph: Glyph,
    label: SharedString,
    selected: bool,
    expanded: bool,
    on_click: Option<OnClick>,
}

impl NavItem {
    pub(crate) fn new(
        id: impl Into<ElementId>,
        glyph: Glyph,
        label: impl Into<SharedString>,
    ) -> Self {
        Self {
            id: id.into(),
            glyph,
            label: label.into(),
            selected: false,
            expanded: false,
            on_click: None,
        }
    }

    pub(crate) fn selected(mut self) -> Self {
        self.selected = true;
        self
    }

    /// Shows the label beside the glyph, for the open pane.
    pub(crate) fn expanded(mut self) -> Self {
        self.expanded = true;
        self
    }

    pub(crate) fn on_click(
        mut self,
        handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_click = Some(Rc::new(handler));
        self
    }
}

impl RenderOnce for NavItem {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let palette = tokens::palette(cx);
        let fills = if self.selected {
            Fills {
                rest: palette.nav_selected,
                hover: palette.nav_selected_hover,
                pressed: palette.nav_selected_pressed,
                disabled: palette.nav_disabled,
            }
        } else {
            Fills {
                rest: transparent_black(),
                hover: palette.nav_hover,
                pressed: palette.nav_pressed,
                disabled: transparent_black(),
            }
        };
        let indicator_top = (tokens::NAV_ITEM_HEIGHT - tokens::NAV_INDICATOR.height) / 2.;
        let label = self.label.clone();

        Press {
            role: Role::Tab,
            label: self.label,
            fills,
            text: Fills::text(palette),
            disabled: false,
            focus: None,
        }
        .build(self.id, window, cx)
        .aria_selected(self.selected)
        .relative()
        .h(tokens::NAV_ITEM_HEIGHT)
        .mx(tokens::NAV_ITEM_INSET)
        .my(tokens::NAV_ITEM_GAP)
        .rounded(tokens::RADIUS_CONTROL)
        .text_size(tokens::TEXT_BODY)
        .child(
            div()
                .flex()
                .flex_shrink_0()
                .items_center()
                .justify_center()
                .w(tokens::NAV_ICON_BOX)
                .h_full()
                .child(Icon::new(self.glyph).with_size(tokens::ICON)),
        )
        .when(self.expanded, |el| {
            el.child(Text::new_inaccessible(label.clone()))
        })
        .when(!self.expanded, |el| el.tooltip(tooltip(label)))
        .when(self.selected, |el| {
            el.child(
                div()
                    .absolute()
                    .left_0()
                    .top(indicator_top)
                    .w(tokens::NAV_INDICATOR.width)
                    .h(tokens::NAV_INDICATOR.height)
                    .rounded(tokens::pill(tokens::NAV_INDICATOR.width))
                    .bg(tokens::accent(cx)),
            )
        })
        .when_some(self.on_click, |el, handler| {
            el.on_click(move |event, window, cx| handler(event, window, cx))
        })
    }
}

/// A section label in the open pane, hidden while collapsed.
///
/// Plain text, since a tab list may only hold tabs.
#[derive(IntoElement)]
pub(crate) struct NavHeader {
    text: SharedString,
    expanded: bool,
}

impl NavHeader {
    pub(crate) fn new(text: impl Into<SharedString>) -> Self {
        Self { text: text.into(), expanded: false }
    }

    pub(crate) fn expanded(mut self) -> Self {
        self.expanded = true;
        self
    }
}

impl RenderOnce for NavHeader {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let palette = tokens::palette(cx);
        if !self.expanded {
            return div().into_any_element();
        }
        div()
            .flex()
            .items_center()
            .h(tokens::NAV_ITEM_HEIGHT)
            .px(tokens::CONTROL_PAD_X)
            .text_size(tokens::TEXT_BODY)
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(palette.text_secondary)
            .child(Text::new_inaccessible(self.text))
            .into_any_element()
    }
}
