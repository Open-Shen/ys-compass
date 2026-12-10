//! Collapse's notification drawer: under the top band, flush to the right edge, over a soft dim.

use std::rc::Rc;

use gpui_kit::base::FocusTrapElement as _;
use gpui_kit::component::v_flex;
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, FocusHandle, MouseButton, Window, div, linear_color_stop, linear_gradient,
};

use crate::ui::tokens;

/// The drawer, `shown` of the way in, holding `content`.
///
/// A press on the dim or Escape inside the drawer calls `on_dismiss`.
/// A closing drawer has none, so its fading dim lets presses through to the page.
pub(crate) fn side_sheet(
    shown: f32,
    focus: &FocusHandle,
    on_dismiss: Option<impl Fn(&mut Window, &mut App) + 'static>,
    content: AnyElement,
    cx: &App,
) -> impl IntoElement {
    let palette = tokens::palette(cx);
    let on_press = on_dismiss.map(Rc::new);
    let on_escape = on_press.as_ref().map(Rc::clone);

    let dim = div()
        .id("notifications-dim")
        .absolute()
        .size_full()
        .opacity(tokens::SHEET_DIM * shown)
        .bg(linear_gradient(
            90.,
            linear_color_stop(palette.sheet_dim_start, 0.),
            linear_color_stop(palette.sheet_dim_end, 0.6),
        ))
        .when_some(on_press, |dim, on_press| {
            dim.occlude()
                .on_mouse_down(MouseButton::Left, move |_, window, cx| on_press(window, cx))
        });

    let drawer = v_flex()
        .id("notifications-sheet")
        .absolute()
        .top_0()
        .bottom_0()
        .right(-tokens::SHEET_WIDTH * (1. - shown))
        .w(tokens::SHEET_WIDTH)
        .p(tokens::CARD_PAD)
        .occlude()
        .track_focus(focus)
        .when_some(on_escape, |drawer, on_escape| {
            drawer.on_key_down(move |event, window, cx| {
                if event.keystroke.key == "escape" {
                    cx.stop_propagation();
                    on_escape(window, cx);
                }
            })
        })
        .rounded_l(tokens::RADIUS_OVERLAY)
        .bg(palette.notification_panel)
        .text_color(palette.text)
        .shadow(tokens::shadow_z32())
        .child(content)
        .focus_trap("notifications-trap", focus);

    div()
        .absolute()
        .top(tokens::TOP_BAND)
        .left_0()
        .right_0()
        .bottom_0()
        .child(dim)
        .child(drawer)
}
