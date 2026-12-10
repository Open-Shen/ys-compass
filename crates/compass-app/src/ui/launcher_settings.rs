//! The launcher settings dialog: grouped rows, each saved to `compass.toml` as it changes.

use std::num::ParseIntError;

use compass_core::settings::{Appearance, CloseBehaviour, Launcher};
use gpui_kit::component::button::Button;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::notification::Notification;
use gpui_kit::component::radio::RadioGroup;
use gpui_kit::component::select::{Select, SelectEvent, SelectState};
use gpui_kit::component::switch::Switch;
use gpui_kit::component::{ActiveTheme as _, IconName, IndexPath, WindowExt as _, h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, Entity, FontWeight, SharedString, Subscription, Window, div, rems, text,
};

use crate::i18n::{Locale, t, tf};
use crate::store::SettingsStore;

const APPEARANCES: [Appearance; 3] = [Appearance::System, Appearance::Light, Appearance::Dark];
const CLOSE_BEHAVIOURS: [CloseBehaviour; 2] = [CloseBehaviour::Quit, CloseBehaviour::Minimize];

pub(crate) struct LauncherSettings {
    store: Entity<SettingsStore>,
    language: Entity<SelectState<Vec<SharedString>>>,
    speed_limit: Entity<InputState>,
    _subscriptions: Vec<Subscription>,
}

impl LauncherSettings {
    pub(crate) fn new(
        store: Entity<SettingsStore>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Self {
        let launcher = store.read(cx).settings().launcher.clone();
        let current = Locale::ALL
            .iter()
            .position(|locale| locale.code() == launcher.language)
            .map(IndexPath::new);
        let names = Locale::ALL
            .map(|locale| SharedString::from(locale.native_name()))
            .to_vec();
        let language = cx.new(|cx| SelectState::new(names, current, window, cx));

        let limit = launcher
            .download_speed_limit_kb
            .map_or_else(String::new, |kb| kb.to_string());
        let speed_limit = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(t("settings.speed_limit_unlimited"))
                .default_value(limit)
        });

        let subscriptions = vec![
            cx.subscribe_in(&language, window, |this, _, event, window, cx| {
                let SelectEvent::Confirm(Some(name)) = event else {
                    return;
                };
                if let Some(locale) = Locale::ALL
                    .iter()
                    .find(|locale| name.as_ref() == locale.native_name())
                {
                    this.save(
                        |launcher| locale.code().clone_into(&mut launcher.language),
                        window,
                        cx,
                    );
                }
            }),
            cx.subscribe_in(&speed_limit, window, |this, input, event, window, cx| {
                if !matches!(event, InputEvent::Change) {
                    return;
                }
                if let Ok(limit) = parse_speed_limit(&input.read(cx).value()) {
                    this.save(
                        |launcher| launcher.download_speed_limit_kb = limit,
                        window,
                        cx,
                    );
                }
            }),
            cx.observe(&store, |_, _, cx| cx.notify()),
        ];

        Self {
            store,
            language,
            speed_limit,
            _subscriptions: subscriptions,
        }
    }

    fn save(&self, change: impl FnOnce(&mut Launcher), window: &mut Window, cx: &mut App) {
        let saved = self
            .store
            .update(cx, |store, cx| store.update_launcher(change, cx));
        if let Err(error) = saved {
            tracing::warn!("couldn't save the launcher settings: {error}");
            let message = tf("settings.save_failed", &[("error", &error)]);
            window.push_notification(Notification::error(message), cx);
        }
    }
}

/// The limit typed so far: empty or zero is no limit; anything but a whole number is an error.
fn parse_speed_limit(text: &str) -> Result<Option<u32>, ParseIntError> {
    let text = text.trim();
    if text.is_empty() {
        return Ok(None);
    }

    text.parse::<u32>().map(|kb| (kb > 0).then_some(kb))
}

impl LauncherSettings {
    fn general(&self, launcher: &Launcher, cx: &mut Context<'_, Self>) -> AnyElement {
        let language = Select::new(&self.language)
            .accessibility_label(t("settings.language"))
            .w(rems(12.));
        let close = RadioGroup::horizontal("close-behaviour")
            .children([t("settings.close_quit"), t("settings.close_minimize")])
            .selected_index(
                CLOSE_BEHAVIOURS
                    .iter()
                    .position(|close| *close == launcher.close),
            )
            .on_change(cx.listener(|this, index: &usize, window, cx| {
                this.save(
                    |launcher| launcher.close = CLOSE_BEHAVIOURS[*index],
                    window,
                    cx,
                );
            }));

        group(
            t("settings.group_general"),
            vec![
                row(
                    t("settings.language"),
                    None,
                    language.into_any_element(),
                    cx,
                ),
                row(t("settings.close"), None, close.into_any_element(), cx),
            ],
            cx,
        )
    }

    fn appearance(launcher: &Launcher, cx: &mut Context<'_, Self>) -> AnyElement {
        let appearance = RadioGroup::horizontal("appearance")
            .children([
                t("settings.appearance_system"),
                t("settings.appearance_light"),
                t("settings.appearance_dark"),
            ])
            .selected_index(
                APPEARANCES
                    .iter()
                    .position(|mode| *mode == launcher.appearance),
            )
            .on_change(cx.listener(|this, index: &usize, window, cx| {
                this.save(
                    |launcher| launcher.appearance = APPEARANCES[*index],
                    window,
                    cx,
                );
            }));
        let high_contrast = Switch::new("high-contrast")
            .checked(launcher.high_contrast)
            .accessibility_label(t("settings.high_contrast"))
            .on_change(cx.listener(|this, on: &bool, window, cx| {
                this.save(|launcher| launcher.high_contrast = *on, window, cx);
            }));
        let reduced_motion = Switch::new("reduced-motion")
            .checked(launcher.reduced_motion)
            .accessibility_label(t("settings.reduced_motion"))
            .on_change(cx.listener(|this, on: &bool, window, cx| {
                this.save(|launcher| launcher.reduced_motion = *on, window, cx);
            }));

        group(
            t("settings.group_appearance"),
            vec![
                row(
                    t("settings.appearance"),
                    None,
                    appearance.into_any_element(),
                    cx,
                ),
                row(
                    t("settings.high_contrast"),
                    None,
                    high_contrast.into_any_element(),
                    cx,
                ),
                row(
                    t("settings.reduced_motion"),
                    Some(t("settings.reduced_motion_description")),
                    reduced_motion.into_any_element(),
                    cx,
                ),
            ],
            cx,
        )
    }

    fn downloads(&self, cx: &App) -> AnyElement {
        let limit = Input::new(&self.speed_limit)
            .suffix(text!(t("settings.speed_limit_unit")))
            .w(rems(10.));

        group(
            t("settings.group_downloads"),
            vec![row(
                t("settings.speed_limit"),
                Some(t("settings.speed_limit_description")),
                limit.into_any_element(),
                cx,
            )],
            cx,
        )
    }

    fn storage(&self, cx: &App) -> AnyElement {
        let data_dir = self.store.read(cx).data_dir().to_owned();
        let folder = h_flex()
            .flex_1()
            .justify_end()
            .gap_2()
            .min_w_0()
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .text_xs()
                    .font_family(cx.theme().mono_font_family.clone())
                    .text_color(cx.theme().muted_foreground)
                    .child(text!(data_dir.display().to_string())),
            )
            .child(
                Button::new("open-data-folder")
                    .icon(IconName::FolderOpen)
                    .label(t("settings.open_folder"))
                    .on_click(move |_, _, cx| cx.open_with_system(&data_dir)),
            );

        group(
            t("settings.group_storage"),
            vec![row(
                t("settings.data_folder"),
                None,
                folder.into_any_element(),
                cx,
            )],
            cx,
        )
    }
}

impl Render for LauncherSettings {
    fn render(&mut self, _: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let launcher = self.store.read(cx).settings().launcher.clone();

        v_flex()
            .gap_4()
            .child(self.general(&launcher, cx))
            .child(Self::appearance(&launcher, cx))
            .child(self.downloads(cx))
            .child(self.storage(cx))
    }
}

fn group(title: String, rows: Vec<AnyElement>, cx: &App) -> AnyElement {
    let theme = cx.theme();

    v_flex()
        .gap_2()
        .child(
            div()
                .text_sm()
                .font_weight(FontWeight::MEDIUM)
                .child(text!(title)),
        )
        .child(
            v_flex()
                .bg(theme.secondary)
                .border_1()
                .border_color(theme.border)
                .rounded(theme.radius)
                .children(rows),
        )
        .into_any_element()
}

fn row(label: String, description: Option<String>, control: AnyElement, cx: &App) -> AnyElement {
    let muted = cx.theme().muted_foreground;

    h_flex()
        .justify_between()
        .gap_4()
        .px_3()
        .py_2()
        .child(
            v_flex()
                .flex_shrink_0()
                .child(div().text_sm().child(text!(label)))
                .when_some(description, |el, description| {
                    el.child(div().text_xs().text_color(muted).child(text!(description)))
                }),
        )
        .child(control)
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_speed_limit_field_reads_empty_as_unlimited_and_skips_junk() {
        assert_eq!(parse_speed_limit(""), Ok(None), "empty is unlimited");
        assert_eq!(
            parse_speed_limit(" 2500 "),
            Ok(Some(2500)),
            "a number is the limit"
        );
        assert_eq!(parse_speed_limit("0"), Ok(None), "zero is unlimited too");
        assert!(parse_speed_limit("12a").is_err(), "junk is skipped");
    }
}
