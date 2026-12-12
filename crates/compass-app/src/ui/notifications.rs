//! This session's finished and failed jobs and failed launches, for the notifications sheet.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use gpui_kit::component::{Icon, Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, ClickEvent, Div, Entity, FocusHandle, FontWeight, Role, Stateful, Text,
    Window, div, text, transparent_black,
};

use super::components::{Fills, Glyph, PillButton, Press, Severity, tooltip};
use super::tokens;
use crate::i18n::{t, tf};

const SECS_PER_MINUTE: u64 = 60;
const MINUTES_PER_HOUR: u64 = 60;

#[derive(Clone, Debug)]
pub(crate) struct Entry {
    /// Unique within the session, so the popover's rows keep their ids.
    pub(crate) id: u64,
    pub(crate) at: Instant,
    pub(crate) name: String,
    pub(crate) text: String,
    pub(crate) severity: Severity,
}

#[derive(Debug, Default)]
pub(crate) struct Inbox {
    entries: VecDeque<Entry>,
    next_id: u64,
}

impl Inbox {
    pub(crate) fn push(&mut self, at: Instant, name: String, text: String, severity: Severity) {
        let id = self.next_id;
        self.next_id += 1;
        self.entries
            .push_front(Entry { id, at, name, text, severity });
    }

    pub(crate) fn dismiss(&mut self, id: u64) {
        self.entries.retain(|entry| entry.id != id);
    }

    pub(crate) fn clear(&mut self) {
        self.entries.clear();
    }

    /// Newest first.
    pub(crate) fn entries(&self) -> impl Iterator<Item = &Entry> {
        self.entries.iter()
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

/// `Just now`, `12 min ago` or `3 h ago`.
pub(crate) fn age_text(age: Duration) -> String {
    let minutes = age.as_secs() / SECS_PER_MINUTE;
    match (minutes / MINUTES_PER_HOUR, minutes) {
        (0, 0) => t("notifications.just_now"),
        (0, minutes) => tf("notifications.minutes_ago", &[("minutes", &minutes)]),
        (hours, _) => tf("notifications.hours_ago", &[("hours", &hours)]),
    }
}

/// The sheet's body: Collapse's informational bars, newest first, over "Clear All Notifications".
pub(crate) fn panel(
    inbox: &Entity<Inbox>,
    sheet: &FocusHandle,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let palette = tokens::palette(cx);
    if inbox.read(cx).is_empty() {
        return v_flex()
            .size_full()
            .justify_center()
            .child(
                div()
                    .id("notifications-empty")
                    .role(Role::Status)
                    .w_full()
                    .text_center()
                    .text_size(tokens::TEXT_SUBTITLE)
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(palette.text_tertiary)
                    .child(text!(t("notifications.empty"))),
            )
            .into_any_element();
    }

    let entries: Vec<Entry> = inbox.read(cx).entries().cloned().collect();
    let rows = entries
        .iter()
        .map(|entry| row(entry, inbox, sheet, window, cx));
    let clear =
        PillButton::standard("notifications-clear", t("notifications.clear_all")).on_click({
            let (inbox, sheet) = (inbox.clone(), sheet.clone());
            move |_, window, cx| {
                let inside = sheet.contains_focused(window, cx);
                inbox.update(cx, |inbox, cx| {
                    inbox.clear();
                    cx.notify();
                });
                if inside {
                    sheet.focus(window, cx);
                }
            }
        });

    v_flex()
        .size_full()
        .gap(tokens::SECTION_GAP)
        .child(
            v_flex()
                .id("notification-list")
                .role(Role::List)
                .aria_label(t("notifications.list"))
                .flex_1()
                .overflow_y_scroll()
                .gap(tokens::BUTTON_GAP)
                .children(rows),
        )
        .child(h_flex().justify_end().child(clear))
        .into_any_element()
}

fn row(
    entry: &Entry,
    inbox: &Entity<Inbox>,
    sheet: &FocusHandle,
    window: &mut Window,
    cx: &mut App,
) -> Stateful<Div> {
    let palette = tokens::palette(cx);
    let age = age_text(entry.at.elapsed());
    let (glyph, glyph_colour, _) = entry.severity.look(cx);
    let gap = tokens::CONTROL_PAD_X;

    // We keep the glyph and close on the title line so they centre at any font size.
    let title_line = h_flex()
        .gap(gap)
        .child(
            Icon::new(glyph)
                .with_size(tokens::ICON)
                .text_color(glyph_colour),
        )
        .child(
            h_flex()
                .flex_1()
                .min_w_0()
                .justify_between()
                .gap(tokens::BUTTON_GAP)
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(Text::new_inaccessible(entry.name.clone().into())),
                )
                .child(
                    div()
                        .flex_shrink_0()
                        .text_size(tokens::TEXT_CAPTION)
                        .text_color(palette.text_secondary)
                        .child(Text::new_inaccessible(age.clone().into())),
                ),
        )
        .child(dismiss_button(entry, &age, inbox, sheet, window, cx));

    let label = tf(
        "notifications.entry",
        &[("text", &entry.text), ("age", &age)],
    );

    v_flex()
        .id(("notification", entry.id))
        .role(Role::ListItem)
        .aria_label(label)
        .p(tokens::CARD_PAD)
        .rounded(tokens::RADIUS_CONTROL)
        .bg(palette.settings_card)
        .border_1()
        .border_color(palette.stroke)
        .text_size(tokens::TEXT_BODY)
        .child(title_line)
        .child(
            div()
                .pl(tokens::ICON + gap)
                .pr(tokens::NOTIFICATION_CLOSE + gap)
                .child(Text::new_inaccessible(entry.text.clone().into())),
        )
}

/// A shrunk `InfoBar` close: a transparent square that only fills under the pointer.
fn dismiss_button(
    entry: &Entry,
    age: &str,
    inbox: &Entity<Inbox>,
    sheet: &FocusHandle,
    window: &mut Window,
    cx: &mut App,
) -> Stateful<Div> {
    let palette = tokens::palette(cx);
    let clear = transparent_black();
    let label = tf(
        "notifications.dismiss",
        &[("name", &entry.name), ("age", &age)],
    );
    let (inbox, sheet, id) = (inbox.clone(), sheet.clone(), entry.id);

    Press {
        role: Role::Button,
        label: label.clone().into(),
        fills: Fills {
            rest: clear,
            hover: palette.subtle_hover,
            pressed: palette.subtle_pressed,
            disabled: clear,
        },
        text: Fills::text(palette),
        disabled: false,
        focus: None,
    }
    .build(("notification-dismiss", id), window, cx)
    .justify_center()
    .size(tokens::NOTIFICATION_CLOSE)
    .rounded(tokens::RADIUS_CONTROL)
    .tooltip(tooltip(label))
    .child(Icon::new(Glyph::Close).with_size(tokens::ICON))
    .on_click(move |event, window, cx| dismiss(&inbox, &sheet, id, event, window, cx))
}

fn dismiss(
    inbox: &Entity<Inbox>,
    sheet: &FocusHandle,
    id: u64,
    event: &ClickEvent,
    window: &mut Window,
    cx: &mut App,
) {
    let inside = sheet.contains_focused(window, cx);
    let (count, bottom) = {
        let inbox = inbox.read(cx);
        (
            inbox.entries().count(),
            inbox.entries().last().map(|entry| entry.id),
        )
    };

    let to_neighbour = inside && event.is_keyboard() && count > 1;

    // Before the dismiss, while the frame's tab order still holds this button.
    if to_neighbour && bottom == Some(id) {
        window.focus_prev(cx);
    } else if to_neighbour {
        window.focus_next(cx);
    }

    inbox.update(cx, |inbox, cx| {
        inbox.dismiss(id);
        cx.notify();
    });

    // Focus left on the removed button would stop Escape closing the sheet.
    if inside && !to_neighbour {
        sheet.focus(window, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(inbox: &Inbox) -> Vec<&str> {
        inbox.entries().map(|entry| entry.name.as_str()).collect()
    }

    #[test]
    fn the_newest_entry_comes_first_and_clear_all_empties_the_list() {
        let mut inbox = Inbox::default();
        let now = Instant::now();
        inbox.push(now, "first".to_owned(), String::new(), Severity::Error);
        inbox.push(now, "second".to_owned(), String::new(), Severity::Error);

        assert_eq!(names(&inbox), ["second", "first"], "newest first");

        let ids: Vec<u64> = inbox.entries().map(|entry| entry.id).collect();
        assert_ne!(ids[0], ids[1], "distinct ids");

        inbox.clear();
        assert!(inbox.is_empty(), "cleared");

        inbox.push(now, "third".to_owned(), String::new(), Severity::Error);
        let reused = inbox.entries().any(|entry| ids.contains(&entry.id));
        assert!(!reused, "ids aren't reused after a clear");
    }

    #[test]
    fn dismiss_removes_only_that_entry_and_ignores_unknown_ids() {
        let mut inbox = Inbox::default();
        let now = Instant::now();
        for name in ["first", "second", "third"] {
            inbox.push(now, name.to_owned(), String::new(), Severity::Error);
        }

        let second = inbox.entries().nth(1).expect("three entries").id;

        inbox.dismiss(second);
        assert_eq!(names(&inbox), ["third", "first"], "only the second goes");

        inbox.dismiss(u64::MAX);
        assert_eq!(names(&inbox), ["third", "first"], "unknown id is a no-op");

        inbox.push(now, "fourth".to_owned(), String::new(), Severity::Error);
        let mut ids: Vec<u64> = inbox.entries().map(|entry| entry.id).collect();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), 3, "ids stay unique after a dismiss");
        assert!(!ids.contains(&second), "the dismissed id isn't reused");
    }

    #[test]
    fn an_entry_reads_its_age_in_minutes_then_hours() {
        assert_eq!(age_text(Duration::from_secs(30)), "Just now", "seconds");
        assert_eq!(age_text(Duration::from_secs(150)), "2 min ago", "minutes");
        assert_eq!(age_text(Duration::from_mins(185)), "3 h ago", "hours");
    }
}
