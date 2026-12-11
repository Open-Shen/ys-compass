//! Fluent's text box: its header above, a control fill and an accent bottom edge while focused.

use std::rc::Rc;

use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::{App, Entity, Global, Pixels, SharedString, Text, Window, div};

use super::{Glyph, PillButton};
use crate::ui::tokens;

type OnCommit = Rc<dyn Fn(&mut Window, &mut App)>;

/// The focused box's commit, which a press runs before its own click.
struct FocusedBox(OnCommit);

impl Global for FocusedBox {}

/// Commits the focused box, since a press never takes focus from it.
pub(crate) fn commit_focused(window: &mut Window, cx: &mut App) {
    // Taken, not read: a box that's gone stays focused but never renders to clear it.
    if cx.has_global::<FocusedBox>() {
        let FocusedBox(commit) = cx.remove_global::<FocusedBox>();
        commit(window, cx);
    }
}

#[derive(IntoElement)]
pub(crate) struct TextBox {
    state: Entity<InputState>,
    header: SharedString,
    header_hidden: bool,
    disabled: bool,
    width: Option<Pixels>,
    /// The reveal button's names while the value is hidden, then while it shows.
    reveal: Option<(SharedString, SharedString)>,
    on_commit: Option<OnCommit>,
}

impl TextBox {
    /// A box over `state`, named by `header`.
    pub(crate) fn new(state: &Entity<InputState>, header: impl Into<SharedString>) -> Self {
        Self {
            state: state.clone(),
            header: header.into(),
            header_hidden: false,
            disabled: false,
            width: None,
            reveal: None,
            on_commit: None,
        }
    }

    pub(crate) fn disabled(mut self) -> Self {
        self.disabled = true;
        self
    }

    /// Keeps `header` as the box's accessible name without drawing it.
    pub(crate) fn header_hidden(mut self) -> Self {
        self.header_hidden = true;
        self
    }

    pub(crate) fn width(mut self, width: Pixels) -> Self {
        self.width = Some(width);
        self
    }

    /// An eye button after a masked value that shows and hides it.
    pub(crate) fn reveal(
        mut self,
        show: impl Into<SharedString>,
        hide: impl Into<SharedString>,
    ) -> Self {
        self.reveal = Some((show.into(), hide.into()));
        self
    }

    /// Called once focus leaves the box, and before any press while it has focus.
    pub(crate) fn on_commit(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_commit = Some(Rc::new(handler));
        self
    }

    /// Whether the box has focus now, running `on_commit` if it lost it since the last render.
    fn track_focus(&self, window: &mut Window, cx: &mut App) -> bool {
        let focused = self
            .state
            .read(cx)
            .presentation()
            .focus_handle()
            .is_focused(window);
        let Some(on_commit) = self.on_commit.clone() else {
            return focused;
        };

        // Kit's input never emits `Blur` here, so leaving the box is caught by comparing renders.
        let key = ("text-box-focus", self.state.entity_id().as_u64());
        let held = window.use_keyed_state(key, cx, |_, _| false);
        let was_focused = held.update(cx, |held, _| std::mem::replace(held, focused));
        if focused {
            cx.set_global(FocusedBox(Rc::clone(&on_commit)));
        } else if was_focused {
            let ours = cx
                .try_global::<FocusedBox>()
                .is_some_and(|focused| Rc::ptr_eq(&focused.0, &on_commit));
            if ours {
                cx.remove_global::<FocusedBox>();
            }
            window.defer(cx, move |window, cx| on_commit(window, cx));
        }
        focused
    }
}

impl RenderOnce for TextBox {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let palette = tokens::palette(cx);
        let has_focus = self.track_focus(window, cx);
        let masked = self.state.read(cx).presentation().is_masked();
        let focused = !self.disabled && has_focus;
        let (fill, edge, text) = match (self.disabled, focused) {
            (true, _) => (
                palette.control_disabled,
                palette.stroke,
                palette.text_disabled,
            ),
            (false, true) => (palette.text_box_focused, tokens::accent(cx), palette.text),
            (false, false) => (palette.control, palette.stroke_strong, palette.text),
        };

        let reveal = self.reveal.map(|(show, hide)| {
            let state = self.state.clone();
            let (glyph, label) = if masked {
                (Glyph::Reveal, show)
            } else {
                (Glyph::Conceal, hide)
            };
            let button = PillButton::icon(
                SharedString::from(format!("reveal-{}", self.state.entity_id())),
                glyph,
                label,
            )
            .on_click(move |_, window, cx| {
                state.update(cx, |state, cx| state.set_masked(!masked, window, cx));
            });

            if self.disabled {
                button.disabled()
            } else {
                button
            }
        });

        let field = Input::new(&self.state)
            .appearance(false)
            .h_full()
            .disabled(self.disabled)
            .aria_label(self.header.clone())
            .px(tokens::CONTROL_PAD_X)
            .text_size(tokens::TEXT_BODY)
            .text_color(text);

        v_flex()
            .gap(tokens::LABEL_GAP)
            .when_some(self.width, Styled::w)
            .when(!self.header_hidden, |el| {
                el.child(
                    div()
                        .text_size(tokens::TEXT_BODY)
                        .text_color(if self.disabled {
                            palette.text_disabled
                        } else {
                            palette.text
                        })
                        .child(Text::new_inaccessible(self.header)),
                )
            })
            .child(
                h_flex()
                    .gap(tokens::BUTTON_GAP)
                    .child(
                        div()
                            .relative()
                            .flex_1()
                            .min_w_0()
                            .h(tokens::CONTROL_HEIGHT)
                            .rounded(tokens::RADIUS_CONTROL)
                            .border_1()
                            .border_color(palette.stroke)
                            .bg(fill)
                            .overflow_hidden()
                            .when(!self.disabled && !focused, |el| {
                                el.hover(|style| style.bg(palette.control_hover))
                            })
                            .child(field)
                            // GPUI strokes every side alike, so the edge is drawn on top.
                            .child(
                                div()
                                    .absolute()
                                    .left_0()
                                    .bottom_0()
                                    .w_full()
                                    .h(if focused {
                                        tokens::TEXT_BOX_FOCUS_EDGE
                                    } else {
                                        tokens::TEXT_BOX_EDGE
                                    })
                                    .bg(edge),
                            ),
                    )
                    .children(reveal),
            )
    }
}
