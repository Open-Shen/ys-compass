//! The App Settings page, laid out like Collapse's: sections on the left, About on the right.

use std::fs;
use std::num::ParseIntError;
use std::path::Path;

use compass_core::compat::{Runner, list_runners};
use compass_core::settings::{Appearance, CloseBehaviour, Launcher, WindowSize};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::{ActiveTheme as _, h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, Div, Entity, FontWeight, Role, SharedString, Subscription, Task, Text, Window,
    div, text,
};

use super::components::{ComboBox, PillButton, RadioGroup, ToggleSwitch};
use super::shell::Quit;
use super::tokens::{self, WindowProfile};
use crate::games::runners_dir;
use crate::i18n::{Locale, t};
use crate::store::SettingsStore;

const APPEARANCES: [Appearance; 3] = [Appearance::System, Appearance::Light, Appearance::Dark];
const CLOSE_BEHAVIOURS: [CloseBehaviour; 2] = [CloseBehaviour::Quit, CloseBehaviour::Minimize];
const WINDOW_SIZES: [WindowSize; 2] = [WindowSize::Normal, WindowSize::Small];
const LICENCE_URL: &str = "https://www.gnu.org/licenses/agpl-3.0.html";

pub(crate) struct LauncherSettings {
    store: Entity<SettingsStore>,
    speed_limit: Entity<InputState>,
    speed_limit_invalid: bool,
    /// `None` until the runners folder and Steam have been read, and always off Linux.
    runners: Option<Vec<Runner>>,
    _subscriptions: Vec<Subscription>,
    _list: Option<Task<()>>,
}

impl LauncherSettings {
    pub(crate) fn new(
        store: Entity<SettingsStore>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Self {
        let launcher = store.read(cx).settings().launcher.clone();
        let limit = launcher
            .download_speed_limit_kb
            .map_or_else(String::new, |kb| kb.to_string());
        let speed_limit = cx.new(|cx| InputState::new(window, cx).default_value(limit));

        let subscriptions = vec![
            cx.subscribe(&speed_limit, |this, _, event, cx| {
                if matches!(event, InputEvent::Blur | InputEvent::PressEnter { .. }) {
                    this.commit_speed_limit(cx);
                }
            }),
            cx.observe(&store, |_, _, cx| cx.notify()),
        ];

        let list = cfg!(target_os = "linux").then(|| {
            let dir = runners_dir(store.read(cx).data_dir());
            let listed = cx.background_spawn(async move { list_runners(&dir) });
            cx.spawn(async move |this, cx| {
                let runners = listed.await;
                this.update(cx, |this, cx| {
                    this.runners = Some(runners);
                    cx.notify();
                })
                .ok();
            })
        });

        Self {
            store,
            speed_limit,
            speed_limit_invalid: false,
            runners: None,
            _subscriptions: subscriptions,
            _list: list,
        }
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
            save(
                &self.store,
                |launcher| launcher.download_speed_limit_kb = limit,
                cx,
            );
        }
    }
}

fn save(store: &Entity<SettingsStore>, change: impl FnOnce(&mut Launcher), cx: &mut App) {
    store.update(cx, |store, cx| store.update_launcher(change, cx));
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
    fn language(&self, cx: &App) -> Div {
        let code = &self.store.read(cx).settings().launcher.language;
        let names = Locale::ALL
            .map(|locale| SharedString::from(locale.native_name()))
            .to_vec();
        let current = Locale::ALL.iter().position(|locale| locale.code() == code);
        let store = self.store.clone();
        let combo = ComboBox::new(
            "language",
            t("settings.language"),
            names,
            current,
            move |index, _, cx| {
                let code = Locale::ALL[index].code();
                save(
                    &store,
                    |launcher| code.clone_into(&mut launcher.language),
                    cx,
                );
            },
        );

        section("section-language", t("settings.app_language")).child(combo)
    }

    fn behaviour(&self, launcher: &Launcher) -> Div {
        let store = self.store.clone();
        let close = ComboBox::new(
            "close-behaviour",
            t("settings.close"),
            vec![
                t("settings.close_quit").into(),
                t("settings.close_minimize").into(),
            ],
            CLOSE_BEHAVIOURS
                .iter()
                .position(|close| *close == launcher.close),
            move |index, _, cx| {
                save(
                    &store,
                    |launcher| launcher.close = CLOSE_BEHAVIOURS[index],
                    cx,
                );
            },
        );
        let quit = PillButton::standard("quit", t("settings.quit"))
            .on_click(|_, window, cx| window.dispatch_action(Box::new(Quit), cx));

        section("section-behaviour", t("settings.app_behaviour"))
            .child(labelled(t("settings.close"), close))
            .child(h_flex().child(quit))
    }

    fn themes(&self, launcher: &Launcher, cx: &App) -> Div {
        let store = self.store.clone();
        let appearance = RadioGroup::new(
            "appearance",
            t("settings.appearance"),
            vec![
                t("settings.appearance_system").into(),
                t("settings.appearance_light").into(),
                t("settings.appearance_dark").into(),
            ],
            APPEARANCES
                .iter()
                .position(|mode| *mode == launcher.appearance),
            move |index, _, cx| {
                save(
                    &store,
                    |launcher| launcher.appearance = APPEARANCES[index],
                    cx,
                );
            },
        );

        let high_contrast = self.switch(
            "high-contrast",
            t("settings.high_contrast"),
            launcher,
            |launcher| &mut launcher.high_contrast,
        );
        let reduced_motion = self
            .switch(
                "reduced-motion",
                t("settings.reduced_motion"),
                launcher,
                |launcher| &mut launcher.reduced_motion,
            )
            .child(note(t("settings.reduced_motion_description"), cx));

        section("section-themes", t("settings.app_themes"))
            .child(appearance)
            .child(high_contrast)
            .child(reduced_motion)
    }

    /// A toggle for one of the launcher's flags under its name, with Enabled or Disabled beside it.
    fn switch(
        &self,
        id: &'static str,
        label: String,
        launcher: &Launcher,
        flag: fn(&mut Launcher) -> &mut bool,
    ) -> Div {
        let on = *flag(&mut launcher.clone());
        let state = t(if on {
            "settings.enabled"
        } else {
            "settings.disabled"
        });
        let store = self.store.clone();
        let toggle = ToggleSwitch::new(id, label.clone(), move |on, _, cx| {
            save(&store, |launcher| *flag(launcher) = on, cx);
        })
        .state_text(state)
        .when(on, ToggleSwitch::on);

        labelled(label, toggle)
    }

    fn window_size(&self, launcher: &Launcher) -> Div {
        let store = self.store.clone();
        let sizes = RadioGroup::new(
            "window-size",
            t("settings.window_size"),
            vec![
                t("settings.window_size_normal").into(),
                t("settings.window_size_small").into(),
            ],
            WINDOW_SIZES
                .iter()
                .position(|size| *size == launcher.window_size),
            move |index, window, cx| {
                let size = WINDOW_SIZES[index];
                save(&store, |launcher| launcher.window_size = size, cx);
                window.resize(WindowProfile::from(size).size());
            },
        )
        .horizontal();

        section("section-window-size", t("settings.window_size")).child(sizes)
    }

    fn downloads(&self, cx: &App) -> Div {
        let palette = tokens::palette(cx);
        let limit = Input::new(&self.speed_limit)
            .aria_label(t("settings.speed_limit"))
            .suffix(text!(t("settings.speed_limit_unit")))
            .w(tokens::COMBO_MIN_WIDTH)
            .rounded(tokens::RADIUS_COMBO);
        let field = v_flex()
            .gap(tokens::NAV_ITEM_INSET)
            .child(
                div()
                    .text_size(tokens::TEXT_BODY)
                    .child(text!(t("settings.speed_limit"))),
            )
            .child(limit)
            .map(|el| {
                if self.speed_limit_invalid {
                    el.child(
                        div()
                            .id("speed-limit-invalid")
                            .role(Role::Alert)
                            .text_size(tokens::TEXT_CAPTION)
                            .text_color(palette.critical)
                            .child(text!(t("settings.speed_limit_invalid"))),
                    )
                } else {
                    el.child(note(t("settings.speed_limit_description"), cx))
                }
            });

        section("section-downloads", t("settings.download_settings")).child(field)
    }

    fn app_files(&self, cx: &App) -> Div {
        let data_dir = self.store.read(cx).data_dir().to_owned();
        let open = PillButton::standard("open-data-folder", t("settings.open_folder"))
            .on_click(move |_, _, cx| cx.open_with_system(&data_dir));

        section("section-app-files", t("settings.app_files"))
            .child(labelled(
                t("settings.data_folder"),
                path_text(self.store.read(cx).data_dir(), cx),
            ))
            .child(h_flex().child(open))
    }

    fn runners(&self, cx: &App) -> Div {
        let dir = runners_dir(self.store.read(cx).data_dir());
        let found: Vec<AnyElement> = match &self.runners {
            None => vec![note(t("launch_options.runners_loading"), cx).into_any_element()],
            Some(runners) if runners.is_empty() => {
                vec![note(t("settings.runners_empty"), cx).into_any_element()]
            }
            Some(runners) => runners
                .iter()
                .map(|runner| {
                    div()
                        .text_size(tokens::TEXT_BODY)
                        .child(text!(runner.name.clone()))
                        .into_any_element()
                })
                .collect(),
        };
        let open = PillButton::standard("open-runners-folder", t("settings.open_folder")).on_click(
            move |_, _, cx| {
                // The folder only exists once a runner has been downloaded.
                if let Err(error) = fs::create_dir_all(&dir) {
                    tracing::warn!("can't create {}: {error}", dir.display());
                }
                cx.open_with_system(&dir);
            },
        );

        section("section-runners", t("settings.runners"))
            .child(note(t("settings.runners_description"), cx))
            .child(
                v_flex()
                    .id("runner-list")
                    .role(Role::List)
                    .aria_label(t("settings.runners"))
                    .children(found),
            )
            .child(h_flex().child(open))
    }

    fn about(cx: &App) -> Div {
        let palette = tokens::palette(cx);
        let licence = PillButton::accent("licence", t("settings.about_license_link"))
            .width(tokens::ABOUT_COLUMN)
            .on_click(|_, _, cx| cx.open_url(LICENCE_URL));

        v_flex()
            .w(tokens::ABOUT_COLUMN)
            .flex_shrink_0()
            .gap(tokens::SECTION_GAP)
            .text_size(tokens::TEXT_BODY)
            .child(heading("about", t("settings.about")))
            .child(
                v_flex()
                    .child(
                        h_flex()
                            .gap(tokens::NAV_ITEM_INSET)
                            .child(
                                div()
                                    .font_weight(FontWeight::BOLD)
                                    .child(text!(t("app.title"))),
                            )
                            .child(env!("CARGO_PKG_VERSION")),
                    )
                    .child(text!(t("settings.about_license"))),
            )
            .child(div().h_px().bg(palette.stroke))
            .child(heading("disclaimer", t("settings.disclaimer")))
            .child(text!(t("settings.disclaimer_text")))
            .child(licence)
    }
}

impl Render for LauncherSettings {
    fn render(&mut self, _: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let launcher = self.store.read(cx).settings().launcher.clone();
        let title = div()
            .id("page-title")
            .role(Role::Heading)
            .aria_level(1)
            .text_size(tokens::TEXT_TITLE_LARGE)
            .font_weight(FontWeight::SEMIBOLD)
            .child(t("nav.app_settings"));

        let settings = v_flex()
            .flex_1()
            .min_w_0()
            .gap(tokens::SECTION_GAP + tokens::BUTTON_GAP)
            .child(title)
            .child(self.language(cx))
            .child(self.behaviour(&launcher))
            .child(self.themes(&launcher, cx))
            .child(self.window_size(&launcher))
            .child(self.downloads(cx))
            .child(self.app_files(cx))
            .when(cfg!(target_os = "linux"), |el| el.child(self.runners(cx)));

        div()
            .id("app-settings")
            .size_full()
            .overflow_y_scroll()
            .child(
                h_flex()
                    .items_start()
                    .gap(tokens::PAGE_MARGIN_X)
                    .pt(tokens::PAGE_MARGIN_TOP)
                    .px(tokens::PAGE_MARGIN_X)
                    .pb(tokens::PAGE_MARGIN_X)
                    .child(settings)
                    .child(Self::about(cx)),
            )
    }
}

/// Collapse's 20 px section header, read out as a level 2 heading.
fn heading(id: &'static str, title: String) -> impl IntoElement {
    div()
        .id(id)
        .role(Role::Heading)
        .aria_level(2)
        .aria_label(title.clone())
        .text_size(tokens::TEXT_SUBTITLE)
        .font_weight(FontWeight::SEMIBOLD)
        .child(Text::new_inaccessible(title.into()))
}

fn section(id: &'static str, title: String) -> Div {
    v_flex()
        .items_start()
        .gap(tokens::BUTTON_GAP)
        .child(heading(id, title))
}

/// A control with its name above it.
fn labelled(label: String, control: impl IntoElement) -> Div {
    v_flex()
        .gap(tokens::NAV_ITEM_INSET)
        .child(
            div()
                .text_size(tokens::TEXT_BODY)
                .child(Text::new_inaccessible(label.into())),
        )
        .child(control)
}

fn note(text: String, cx: &App) -> Div {
    div()
        .text_size(tokens::TEXT_CAPTION)
        .text_color(tokens::palette(cx).text_secondary)
        .child(text!(text))
}

fn path_text(path: &Path, cx: &App) -> Div {
    div()
        .max_w(tokens::COMBO_MIN_WIDTH * 2.)
        .truncate()
        .text_size(tokens::TEXT_CAPTION)
        .font_family(cx.theme().mono_font_family.clone())
        .text_color(tokens::palette(cx).text_secondary)
        .child(text!(path.display().to_string()))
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
