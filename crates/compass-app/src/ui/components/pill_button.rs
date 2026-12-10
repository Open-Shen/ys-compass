//! Collapse's buttons: the accent Start pill, glass pills, round icon buttons, plain buttons.

use std::rc::Rc;
use std::sync::Arc;

use gpui_kit::base::{A11yDisabledExt as _, Transition, transition};
use gpui_kit::component::{Icon, Sizable as _};
use gpui_kit::prelude::*;
use gpui_kit::{
    App, ClickEvent, Div, ElementId, FocusHandle, FontWeight, Hsla, Pixels, Role, SharedString,
    Stateful, Text, Window, div,
};

use super::{Fills, Glyph, Press, tooltip};
use crate::ui::tokens::{self, Palette};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Accent,
    /// Collapse's accent tab, flush with the page's left edge.
    EdgeTab,
    Icon,
    Standard,
}

type OnClick = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

#[derive(IntoElement)]
pub(crate) struct PillButton {
    id: ElementId,
    kind: Kind,
    label: SharedString,
    icon: Option<Glyph>,
    disabled: bool,
    compact: bool,
    width: Option<Pixels>,
    focus: Option<FocusHandle>,
    on_click: Option<OnClick>,
}

impl PillButton {
    fn new(id: impl Into<ElementId>, kind: Kind, label: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            kind,
            label: label.into(),
            icon: None,
            disabled: false,
            compact: false,
            width: None,
            focus: None,
            on_click: None,
        }
    }

    /// The one accent action on a screen, with its label on the left and the glyph on the right.
    pub(crate) fn accent(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Self {
        Self::new(id, Kind::Accent, label)
    }

    /// An accent tab hanging off the page's left edge, its glyph before the label.
    pub(crate) fn edge_tab(
        id: impl Into<ElementId>,
        glyph: Glyph,
        label: impl Into<SharedString>,
    ) -> Self {
        Self::new(id, Kind::EdgeTab, label).glyph(glyph)
    }

    /// A round glass button showing only `glyph`.
    ///
    /// `label` names it and is its tooltip.
    pub(crate) fn icon(
        id: impl Into<ElementId>,
        glyph: Glyph,
        label: impl Into<SharedString>,
    ) -> Self {
        Self::new(id, Kind::Icon, label).glyph(glyph)
    }

    /// A dialog's or a settings page's plain button.
    pub(crate) fn standard(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Self {
        Self::new(id, Kind::Standard, label).compact()
    }

    pub(crate) fn glyph(mut self, glyph: Glyph) -> Self {
        self.icon = Some(glyph);
        self
    }

    pub(crate) fn disabled(mut self) -> Self {
        self.disabled = true;
        self
    }

    /// Control height instead of the bottom pills' height, for dialogs and settings.
    pub(crate) fn compact(mut self) -> Self {
        self.compact = true;
        self
    }

    pub(crate) fn width(mut self, width: Pixels) -> Self {
        self.width = Some(width);
        self
    }

    /// Uses the caller's focus handle, so it can focus the button or keep focus across states.
    pub(crate) fn track_focus(mut self, focus: &FocusHandle) -> Self {
        self.focus = Some(focus.clone());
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

fn fills(kind: Kind, accent: Hsla, palette: &Palette) -> (Fills, Fills) {
    match kind {
        Kind::Accent | Kind::EdgeTab => (
            Fills {
                rest: accent,
                hover: accent.opacity(0.9),
                pressed: accent.opacity(0.75),
                disabled: palette.accent_disabled,
            },
            Fills {
                rest: palette.on_accent,
                hover: palette.on_accent_hover,
                pressed: palette.on_accent_pressed,
                disabled: palette.on_accent_disabled,
            },
        ),
        Kind::Standard => (
            Fills {
                rest: palette.control,
                hover: palette.control_hover,
                pressed: palette.control_pressed,
                disabled: palette.control_disabled,
            },
            Fills::text(palette),
        ),
        Kind::Icon => (
            Fills {
                rest: palette.glass_button,
                hover: palette.glass_button_hover,
                pressed: palette.glass_button_pressed,
                disabled: palette.glass_button_disabled,
            },
            Fills::text(palette),
        ),
    }
}

/// Eases the fill toward `fill` and the accent pill's rise toward `lift`, 0 to 1.
fn hover_motion(
    id: &ElementId,
    fill: Hsla,
    lift: f32,
    window: &mut Window,
    cx: &mut App,
) -> (Hsla, f32) {
    let part = |name: &'static str| ElementId::NamedChild(Arc::new(id.clone()), name.into());
    let fill = transition(
        part("fill"),
        fill,
        Transition::new(tokens::BRUSH_FADE),
        window,
        cx,
    );
    let lift = transition(
        part("lift"),
        lift,
        Transition::new(tokens::LIFT_TIME).ease(tokens::fast_out_slow_in),
        window,
        cx,
    );

    (fill, lift)
}

impl RenderOnce for PillButton {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let palette = tokens::palette(cx);
        let (fills, text) = fills(self.kind, tokens::accent(cx), palette);
        let part =
            |name: &'static str| ElementId::NamedChild(Arc::new(self.id.clone()), name.into());
        let hovered = window.use_keyed_state(part("hover"), cx, |_, _| false);
        let over = *hovered.read(cx) && !self.disabled;
        let lifts = over && self.kind == Kind::Accent;
        let (fill, lift) = hover_motion(
            &self.id,
            if over { fills.hover } else { fills.rest },
            if lifts { 1. } else { 0. },
            window,
            cx,
        );
        let fills = Fills { rest: fill, hover: fill, ..fills };
        let wrap_id = part("wrap");
        let height = match self.kind {
            Kind::EdgeTab => tokens::EDGE_TAB_HEIGHT,
            Kind::Icon => tokens::CONTROL_HEIGHT,
            _ if self.compact => tokens::CONTROL_HEIGHT,
            _ => tokens::BUTTON_HEIGHT,
        };
        let shadow = match self.kind {
            Kind::Accent if !self.compact => tokens::shadow_z32(),
            Kind::Icon => tokens::shadow_z8(),
            _ => Vec::new(),
        };
        let icon = self.icon.map(|glyph| {
            Icon::new(glyph).with_size(match self.kind {
                Kind::Icon => tokens::ICON,
                Kind::EdgeTab => tokens::ICON_RADIO,
                Kind::Accent | Kind::Standard => tokens::ICON_LARGE,
            })
        });
        let label = (self.kind != Kind::Icon).then(|| {
            div()
                .min_w_0()
                .truncate()
                .child(Text::new_inaccessible(self.label.clone()))
        });
        let disabled = self.disabled;
        let radius = match self.kind {
            Kind::Standard => tokens::RADIUS_FIELD,
            Kind::EdgeTab => tokens::RADIUS_PANEL,
            Kind::Accent | Kind::Icon => tokens::pill(height),
        };
        let button = Press {
            role: Role::Button,
            label: self.label.clone(),
            fills,
            text,
            disabled,
            focus: self.focus.clone(),
        }
        .build(self.id, window, cx)
        .h(height)
        .relative()
        .top(-tokens::ACCENT_LIFT * lift)
        .rounded(radius)
        .shadow(shadow)
        .text_size(tokens::TEXT_BODY)
        .font_weight(FontWeight::SEMIBOLD)
        .map(|el| match self.kind {
            Kind::Icon => el.w(height).justify_center().children(icon),
            Kind::Accent => el
                .px(tokens::BUTTON_PAD_X)
                .gap(tokens::BUTTON_GAP)
                .justify_between()
                .children(label)
                .children(icon),
            Kind::EdgeTab => el
                .ml(-tokens::PAGE_MARGIN_X)
                .pl(tokens::PAGE_MARGIN_X)
                .pr(tokens::EDGE_TAB_PAD_RIGHT)
                .rounded_l(Pixels::ZERO)
                .gap(tokens::BUTTON_GAP)
                .font_weight(FontWeight::MEDIUM)
                .children(icon)
                .children(label),
            Kind::Standard => el
                .px(tokens::BUTTON_PAD_X)
                .gap(tokens::BUTTON_GAP)
                .justify_center()
                .children(icon)
                .children(label),
        })
        .when_some(self.width, Styled::w)
        .when(self.kind == Kind::Icon, |el| {
            el.tooltip(tooltip(self.label))
        })
        .when_some(self.on_click.filter(|_| !disabled), |el, on_click| {
            el.on_click(move |event, window, cx| on_click(event, window, cx))
        })
        .a11y_disabled(disabled);

        // The hover lives on a wrapper that stays put, or the lift would pull the edge away.
        div()
            .id(wrap_id)
            .flex_shrink_0()
            .on_hover(move |inside, _, cx| hovered.update(cx, |state, _| *state = *inside))
            .child(button)
    }
}

/// A glass pill with a glyph before its label, built bare so a flyout can open from it.
pub(crate) fn glass_pill(
    id: &'static str,
    glyph: Glyph,
    label: String,
    window: &mut Window,
    cx: &mut App,
) -> Stateful<Div> {
    let palette = tokens::palette(cx);
    let radius = tokens::pill(tokens::BUTTON_HEIGHT);

    Press {
        role: Role::Button,
        label: label.clone().into(),
        fills: Fills {
            rest: palette.glass_button,
            hover: palette.glass_button_hover,
            pressed: palette.glass_button_pressed,
            disabled: palette.glass_button_disabled,
        },
        text: Fills::text(palette),
        disabled: false,
        focus: None,
    }
    .build(id, window, cx)
    .relative()
    .h(tokens::BUTTON_HEIGHT)
    .px(tokens::BUTTON_PAD_X)
    .gap(tokens::BUTTON_GAP)
    .rounded(radius)
    .shadow(tokens::shadow_z32())
    .text_size(tokens::TEXT_BODY)
    .font_weight(FontWeight::SEMIBOLD)
    // A plain button under a near-opaque fill, so its states barely show, as in Collapse.
    .child(
        div()
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .rounded(radius)
            .bg(palette.pill),
    )
    .child(Icon::new(glyph).with_size(tokens::ICON_LARGE))
    .child(Text::new_inaccessible(label.into()))
}
