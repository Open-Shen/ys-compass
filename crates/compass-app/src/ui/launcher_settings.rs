//! The launcher settings dialog: grouped rows, each saved to `compass.toml` as it changes.

use std::num::ParseIntError;

use compass_core::settings::{Appearance, CloseBehaviour, Launcher};
use gpui_kit::component::button::Button;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::radio::RadioGroup;
use gpui_kit::component::select::{Select, SelectEvent, SelectState};
use gpui_kit::component::switch::Switch;
use gpui_kit::component::{ActiveTheme as _, IconName, IndexPath, h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, Entity, FontWeight, Role, SharedString, Subscription, Text, Window, div, rems,
    text,
};

use crate::i18n::{Locale, t};
use crate::store::SettingsStore;

const APPEARANCES: [Appearance; 3] = [Appearance::System, Appearance::Light, Appearance::Dark];
const CLOSE_BEHAVIOURS: [CloseBehaviour; 2] = [CloseBehaviour::Quit, CloseBehaviour::Minimize];

pub(crate) struct LauncherSettings {
    store: Entity<SettingsStore>,
    language: Entity<SelectState<Vec<SharedString>>>,
    speed_limit: Entity<InputState>,
    speed_limit_invalid: bool,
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
        let speed_limit = cx.new(|cx| InputState::new(window, cx).default_value(limit));

        let subscriptions = vec![
            cx.subscribe(&language, |this, _, event, cx| {
                let SelectEvent::Confirm(Some(name)) = event else {
                    return;
                };
                if let Some(locale) = Locale::ALL
                    .iter()
                    .find(|locale| name.as_ref() == locale.native_name())
                {
                    this.save(
                        |launcher| locale.code().clone_into(&mut launcher.language),
                        cx,
                    );
                }
            }),
            cx.subscribe(&speed_limit, |this, _, event, cx| {
                if matches!(event, InputEvent::Blur | InputEvent::PressEnter { .. }) {
                    this.commit_speed_limit(cx);
                }
            }),
            cx.observe(&store, |_, _, cx| cx.notify()),
        ];

        Self {
            store,
            language,
            speed_limit,
            speed_limit_invalid: false,
            _subscriptions: subscriptions,
        }
    }

    fn save(&self, change: impl FnOnce(&mut Launcher), cx: &mut App) {
        self.store
            .update(cx, |store, cx| store.update_launcher(change, cx));
    }

    /// Saves the typed limit, or flags the field when it isn't a whole number.
    fn commit_speed_limit(&mut self, cx: &mut Context<'_, Self>) {
        let parsed = parse_speed_limit(&self.speed_limit.read(cx).value());
        self.speed_limit_invalid = parsed.is_err();
        cx.notify();

        let Ok(limit) = parsed else {
            return;
        };

        if limit
            != self
                .store
                .read(cx)
                .settings()
                .launcher
                .download_speed_limit_kb
        {
            self.save(|launcher| launcher.download_speed_limit_kb = limit, cx);
        }
    }
}

/// Reads the typed limit, where empty or zero means no limit.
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
            .on_change(cx.listener(|this, index: &usize, _, cx| {
                this.save(|launcher| launcher.close = CLOSE_BEHAVIOURS[*index], cx);
            }));

        group(
            "group-general",
            t("settings.group_general"),
            vec![
                row(
                    "row-language",
                    t("settings.language"),
                    None,
                    language.into_any_element(),
                    cx,
                ),
                row(
                    "row-close",
                    t("settings.close"),
                    None,
                    close.into_any_element(),
                    cx,
                ),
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
            .on_change(cx.listener(|this, index: &usize, _, cx| {
                this.save(|launcher| launcher.appearance = APPEARANCES[*index], cx);
            }));
        let high_contrast = Switch::new("high-contrast")
            .checked(launcher.high_contrast)
            .accessibility_label(t("settings.high_contrast"))
            .on_change(cx.listener(|this, on: &bool, _, cx| {
                this.save(|launcher| launcher.high_contrast = *on, cx);
            }));
        let reduced_motion = Switch::new("reduced-motion")
            .checked(launcher.reduced_motion)
            .accessibility_label(t("settings.reduced_motion"))
            .on_change(cx.listener(|this, on: &bool, _, cx| {
                this.save(|launcher| launcher.reduced_motion = *on, cx);
            }));

        group(
            "group-appearance",
            t("settings.group_appearance"),
            vec![
                row(
                    "row-appearance",
                    t("settings.appearance"),
                    None,
                    appearance.into_any_element(),
                    cx,
                ),
                row(
                    "row-high-contrast",
                    t("settings.high_contrast"),
                    None,
                    high_contrast.into_any_element(),
                    cx,
                ),
                row(
                    "row-reduced-motion",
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
            .aria_label(t("settings.speed_limit"))
            .suffix(text!(t("settings.speed_limit_unit")))
            .w(rems(10.));
        let field =
            v_flex()
                .items_end()
                .gap_1()
                .child(limit)
                .when(self.speed_limit_invalid, |el| {
                    el.child(
                        div()
                            .text_xs()
                            .text_color(cx.theme().danger)
                            .child(text!(t("settings.speed_limit_invalid"))),
                    )
                });

        group(
            "group-downloads",
            t("settings.group_downloads"),
            vec![row(
                "row-speed-limit",
                t("settings.speed_limit"),
                Some(t("settings.speed_limit_description")),
                field.into_any_element(),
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
            "group-storage",
            t("settings.group_storage"),
            vec![row(
                "row-data-folder",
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

fn group(id: &'static str, title: String, rows: Vec<AnyElement>, cx: &App) -> AnyElement {
    let theme = cx.theme();

    v_flex()
        .gap_2()
        .child(
            div()
                .id(id)
                .role(Role::Heading)
                .aria_level(2)
                .aria_label(title.clone())
                .text_sm()
                .font_weight(FontWeight::MEDIUM)
                .child(Text::new_inaccessible(title.into())),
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

/// One setting, read out as a group named by its label, with the description after it.
fn row(
    id: &'static str,
    label: String,
    description: Option<String>,
    control: AnyElement,
    cx: &App,
) -> AnyElement {
    let muted = cx.theme().muted_foreground;

    h_flex()
        .id(id)
        .role(Role::Group)
        .aria_label(label.clone())
        .when_some(description.clone(), |el, description| {
            el.aria_description(description)
        })
        .justify_between()
        .gap_4()
        .px_3()
        .py_2()
        .child(
            v_flex()
                .flex_shrink_0()
                .child(div().text_sm().child(Text::new_inaccessible(label.into())))
                .when_some(description, |el, description| {
                    el.child(
                        div()
                            .text_xs()
                            .text_color(muted)
                            .child(Text::new_inaccessible(description.into())),
                    )
                }),
        )
        .child(control)
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_speed_limit_field_reads_empty_as_unlimited_and_rejects_junk() {
        assert_eq!(parse_speed_limit(""), Ok(None), "empty is unlimited");
        assert_eq!(
            parse_speed_limit(" 2500 "),
            Ok(Some(2500)),
            "a number is the limit"
        );
        assert_eq!(parse_speed_limit("0"), Ok(None), "zero is unlimited too");
        assert!(parse_speed_limit("12a").is_err(), "junk is an error");
    }
}
