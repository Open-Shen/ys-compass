//! The Linux runner section of Game Settings: runner, prefix and wrappers, saved as they change.

use std::path::PathBuf;

use compass_core::compat::{
    LinuxOptions, Runner, RunnerSource, below_floor, find_on_path, list_runners,
};
use compass_core::settings::{InstallId, Lenient};
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::component::notification::Notification;
use gpui_kit::component::{WindowExt as _, h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, Entity, PathPromptOptions, Role, SharedString, Subscription, Task, Window,
    div, text,
};

use super::components::{
    ComboBox, Glyph, PillButton, ProgressBar, TextBox, ToggleSwitch, labelled,
};
use super::play::percent;
use super::tokens;
use crate::games::{Games, RunnerDownload, prefixes_dir, runners_dir};
use crate::i18n::{self, t, tf};
use crate::store::SettingsStore;

#[derive(Clone, Copy)]
enum Wrapper {
    Gamemode,
    Gamescope,
    MangoHud,
}

impl Wrapper {
    const ALL: [Self; 3] = [Self::Gamemode, Self::Gamescope, Self::MangoHud];

    const fn binary(self) -> &'static str {
        match self {
            Self::Gamemode => "gamemoderun",
            Self::Gamescope => "gamescope",
            Self::MangoHud => "mangohud",
        }
    }

    fn label(self) -> String {
        match self {
            Self::Gamemode => t("launch_options.gamemode"),
            Self::Gamescope => t("launch_options.gamescope"),
            Self::MangoHud => t("launch_options.mangohud"),
        }
    }

    fn flag(self, options: &mut LinuxOptions) -> &mut bool {
        match self {
            Self::Gamemode => &mut options.wrappers.gamemode,
            Self::Gamescope => &mut options.wrappers.gamescope,
            Self::MangoHud => &mut options.wrappers.mangohud,
        }
    }
}

pub(crate) struct LaunchOptions {
    id: InstallId,
    store: Entity<SettingsStore>,
    games: Entity<Games>,
    runners: Option<Vec<Runner>>,
    prefix: Entity<InputState>,
    /// The download as last drawn, so the runner list is read again once it ends.
    download: RunnerDownload,
    /// Which wrapper binaries are on `PATH`, in `Wrapper::ALL` order.
    found: [bool; 3],
    _subscriptions: Vec<Subscription>,
    tasks: Vec<Task<()>>,
}

impl LaunchOptions {
    pub(crate) fn new(
        id: InstallId,
        store: Entity<SettingsStore>,
        games: Entity<Games>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Self {
        let options = linux_options(&store, &id, cx);
        let data_dir = store.read(cx).data_dir().to_owned();
        let default_prefix = options.prefix_dir(&prefixes_dir(&data_dir), &id.0);
        let typed = options
            .prefix
            .as_ref()
            .map_or_else(String::new, |prefix| prefix.display().to_string());
        let prefix = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(default_prefix.display().to_string())
                .default_value(typed)
        });
        let subscriptions = vec![
            cx.subscribe(&prefix, |this, _, event, cx| {
                if matches!(event, InputEvent::PressEnter { .. }) {
                    this.save_prefix(cx);
                }
            }),
            cx.observe_in(&games, window, |this, games, window, cx| {
                let download = games.read(cx).runner_download();
                if matches!(this.download, RunnerDownload::Running(..))
                    && !matches!(download, RunnerDownload::Running(..))
                {
                    this.list_runners(window, cx);
                }

                this.download = download;
                cx.notify();
            }),
        ];

        let found = Wrapper::ALL.map(|wrapper| find_on_path(wrapper.binary()).is_some());
        let download = games.read(cx).runner_download();
        let mut sheet = Self {
            id,
            store,
            games,
            runners: None,
            prefix,
            download,
            found,
            _subscriptions: subscriptions,
            tasks: Vec::new(),
        };

        sheet.list_runners(window, cx);

        sheet
    }

    fn save(&self, change: impl FnOnce(&mut LinuxOptions), cx: &mut App) {
        let id = self.id.clone();
        self.store.update(cx, |store, cx| {
            store.update_installs(
                |installs| {
                    let install = installs.iter_mut().find(|install| install.id == id);
                    // A table a newer version wrote is never replaced.
                    if let Some(Lenient::Known(options)) = install.map(|install| &mut install.linux)
                    {
                        change(options);
                    }
                },
                cx,
            );
        });
    }

    fn save_prefix(&mut self, cx: &mut Context<'_, Self>) {
        let typed = self.prefix.read(cx).value().trim().to_owned();
        let chosen = (!typed.is_empty()).then(|| PathBuf::from(typed));
        if chosen != linux_options(&self.store, &self.id, cx).prefix {
            self.save(move |options| options.prefix = chosen, cx);
        }
    }

    fn browse_prefix(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let picked = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: None,
        });
        self.tasks.push(cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(paths))) = picked.await else {
                return;
            };
            let Some(path) = paths.into_iter().next() else {
                return;
            };

            this.update_in(cx, |this, window, cx| {
                // `compass.toml` is UTF-8, so a Latin-1 folder name could never be saved.
                let Some(typed) = path.to_str() else {
                    window.push_notification(Notification::error(t("settings.path_not_utf8")), cx);
                    return;
                };

                this.prefix.update(cx, |input, cx| {
                    input.set_value(typed.to_owned(), window, cx);
                });
                this.save_prefix(cx);
            })
            .ok();
        }));
    }

    fn list_runners(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let dir = runners_dir(self.store.read(cx).data_dir());
        let listed = cx.background_spawn(async move { list_runners(&dir) });
        self.tasks.push(cx.spawn_in(window, async move |this, cx| {
            let runners = listed.await;
            this.update(cx, |this, cx| {
                this.runners = Some(runners);
                cx.notify();
            })
            .ok();
        }));
    }
}

fn linux_options(store: &Entity<SettingsStore>, id: &InstallId, cx: &App) -> LinuxOptions {
    store
        .read(cx)
        .settings()
        .installs
        .iter()
        .find(|install| install.id == *id)
        .map_or_else(LinuxOptions::default, |install| {
            install.linux.get_or_default()
        })
}

/// The runner's name, its source, and the floor it falls below.
fn runner_label(runner: &Runner) -> SharedString {
    let source = match runner.source {
        RunnerSource::Downloaded => t("launch_options.source_downloaded"),
        RunnerSource::Steam => t("launch_options.source_steam"),
        RunnerSource::SystemWine => t("launch_options.source_system"),
    };

    let label = match below_floor(&runner.name) {
        Some(floor) => tf(
            "launch_options.runner_below_floor",
            &[
                ("name", &runner.name),
                ("source", &source),
                ("floor", &floor),
            ],
        ),
        None => tf(
            "launch_options.runner",
            &[("name", &runner.name), ("source", &source)],
        ),
    };

    label.into()
}

impl Render for LaunchOptions {
    fn render(&mut self, _: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        if self.saved_by_newer_version(cx) {
            return div()
                .id("launch-options-newer")
                .role(Role::Status)
                .text_size(tokens::TEXT_BODY)
                .child(text!(t("launch_options.newer_version")))
                .into_any_element();
        }

        let mut options = linux_options(&self.store, &self.id, cx);
        let this = cx.entity().downgrade();
        let wrappers = Wrapper::ALL
            .into_iter()
            .zip(self.found)
            .map(|(wrapper, found)| {
                let this = this.clone();
                let on = *wrapper.flag(&mut options);
                let toggle = ToggleSwitch::new(
                    SharedString::from(format!("wrapper-{}", wrapper.binary())),
                    wrapper.label(),
                    move |on, _, cx| {
                        this.update(cx, |this, cx| {
                            this.save(move |options| *wrapper.flag(options) = on, cx);
                        })
                        .ok();
                    },
                )
                .state_text(if on {
                    t("launch_options.enabled")
                } else {
                    t("launch_options.disabled")
                })
                .when(on, ToggleSwitch::on)
                .when(!found, ToggleSwitch::disabled);
                let missing = (!found)
                    .then(|| tf("launch_options.not_found", &[("binary", &wrapper.binary())]));

                with_help(wrapper.binary(), wrapper.label(), missing, toggle, cx)
            });

        v_flex()
            .gap(tokens::CARD_PAD)
            .child(self.runner_section(cx))
            .child(self.prefix_field(cx))
            .children(wrappers)
            .into_any_element()
    }
}

/// A control under its label, with a help line below it when there is one.
fn with_help(
    id: &str,
    label: String,
    help: Option<String>,
    control: impl IntoElement,
    cx: &App,
) -> AnyElement {
    v_flex()
        .gap(tokens::BUTTON_GAP)
        .child(labelled(label, control))
        .when_some(help, |el, text| el.child(self::help(id, text, cx)))
        .into_any_element()
}

fn help(id: &str, text: String, cx: &App) -> impl IntoElement {
    div()
        .text_size(tokens::TEXT_CAPTION)
        .text_color(tokens::palette(cx).text_secondary)
        .child(text!(id = SharedString::from(format!("{id}-help")), text))
}

impl LaunchOptions {
    fn saved_by_newer_version(&self, cx: &App) -> bool {
        self.store
            .read(cx)
            .settings()
            .installs
            .iter()
            .find(|install| install.id == self.id)
            .is_some_and(|install| install.linux.known().is_none())
    }

    fn prefix_field(&self, cx: &Context<'_, Self>) -> AnyElement {
        let this = cx.entity().downgrade();
        let prefix =
            TextBox::new(&self.prefix, t("launch_options.prefix")).on_commit(move |_, cx| {
                this.update(cx, Self::save_prefix).ok();
            });

        let browse =
            PillButton::standard("launch-prefix-browse", t("launch_options.prefix_browse"))
                .glyph(Glyph::Folder)
                .on_click(cx.listener(|this, _, window, cx| this.browse_prefix(window, cx)));

        v_flex()
            .gap(tokens::BUTTON_GAP)
            .child(
                h_flex()
                    .max_w(tokens::DIALOG_MAX)
                    .items_end()
                    .gap(tokens::BUTTON_GAP)
                    .child(div().flex_1().min_w_0().child(prefix))
                    .child(browse),
            )
            .child(help(
                "launch-prefix",
                t("launch_options.prefix_description"),
                cx,
            ))
            .into_any_element()
    }

    fn runner_section(&self, cx: &Context<'_, Self>) -> AnyElement {
        let palette = tokens::palette(cx);
        let runners = self.runners.clone().unwrap_or_default();
        let current = linux_options(&self.store, &self.id, cx).runner;
        let selected = runners
            .iter()
            .position(|runner| Some(runner.id()) == current);
        let this = cx.entity().downgrade();
        let select = ComboBox::new(
            "runner",
            t("launch_options.runner_label"),
            runners.iter().map(runner_label).collect(),
            selected,
            move |index, _, cx| {
                let Some(id) = runners.get(index).map(Runner::id) else {
                    return;
                };
                this.update(cx, |this, cx| {
                    this.save(move |options| options.runner = Some(id), cx);
                })
                .ok();
            },
        )
        .placeholder(if self.runners.is_some() {
            t("launch_options.runner_placeholder")
        } else {
            t("launch_options.runners_loading")
        });

        let download = match self.download {
            RunnerDownload::Running(current, total) => v_flex()
                .max_w(tokens::DIALOG_MAX)
                .gap(tokens::BUTTON_GAP)
                .child(div().text_size(tokens::TEXT_CAPTION).child(text!(tf(
                    "launch_options.downloading_percent",
                    &[("percent", &i18n::percent(percent(current, total)))]
                ))))
                .child(ProgressBar::new(
                    "ge-proton-progress",
                    t("launch_options.downloading"),
                    percent(current, total) / 100.,
                ))
                .into_any_element(),
            RunnerDownload::Idle | RunnerDownload::Failed => h_flex()
                .child(
                    PillButton::standard("download-ge-proton", t("launch_options.download_ge"))
                        .on_click(cx.listener(|this, _, _, cx| {
                            let id = this.id.clone();
                            this.games
                                .update(cx, |games, cx| games.download_ge_proton(id, cx));
                        })),
                )
                .into_any_element(),
        };

        let failed = self.download == RunnerDownload::Failed;

        v_flex()
            .gap(tokens::BUTTON_GAP)
            .child(with_help(
                "launch-runner",
                t("launch_options.runner_label"),
                Some(t("launch_options.runner_description")),
                select,
                cx,
            ))
            .child(download)
            .when(failed, |el| {
                el.child(
                    div()
                        .id("ge-proton-failed")
                        .role(Role::Alert)
                        .text_size(tokens::TEXT_CAPTION)
                        .text_color(palette.critical)
                        .child(text!(t("launch_options.download_failed"))),
                )
            })
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_runner_below_its_floor_names_the_floor() {
        let runner = Runner {
            name: "GE-Proton9-20".to_owned(),
            path: PathBuf::from("/runners/GE-Proton9-20"),
            source: RunnerSource::Downloaded,
            runtime: None,
        };

        let label = runner_label(&runner);

        assert!(label.contains("10.26-proton-ge"), "{label}");
    }
}
