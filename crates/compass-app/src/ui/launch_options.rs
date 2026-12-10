//! The Linux launch options sheet: runner, prefix and wrappers, saved as they change.

use std::path::PathBuf;

use compass_core::compat::{
    LinuxOptions, ProtonFamily, Runner, RunnerSource, below_floor, download_runner, find_on_path,
    latest_release, list_runners,
};
use compass_core::settings::{InstallId, Lenient};
use gpui_kit::component::button::Button;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::progress::Progress;
use gpui_kit::component::select::{Select, SelectEvent, SelectState};
use gpui_kit::component::switch::Switch;
use gpui_kit::component::{
    ActiveTheme as _, Disableable as _, IconName, IndexPath, h_flex, v_flex,
};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, Entity, Role, SharedString, Subscription, Task, Window, div, text,
};
use tokio::sync::{oneshot, watch};

use super::play::percent;
use crate::games::{prefixes_dir, runners_dir};
use crate::i18n::{t, tf};
use crate::runtime::{self, RuntimeTask};
use crate::store::SettingsStore;

enum Download {
    Idle,
    Running { percent: f32, _run: RuntimeTask<()> },
    Failed(String),
}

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
    runners: Option<Vec<Runner>>,
    runner_select: Entity<SelectState<Vec<SharedString>>>,
    prefix: Entity<InputState>,
    download: Download,
    /// Which wrapper binaries are on `PATH`, in `Wrapper::ALL` order.
    found: [bool; 3],
    _subscriptions: Vec<Subscription>,
    tasks: Vec<Task<()>>,
}

impl LaunchOptions {
    pub(crate) fn new(
        id: InstallId,
        store: Entity<SettingsStore>,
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
        let runner_select = cx.new(|cx| SelectState::new(Vec::new(), None, window, cx));

        let subscriptions = vec![
            cx.subscribe(&runner_select, |this, _, event: &SelectEvent<_>, cx| {
                let SelectEvent::Confirm(Some(label)) = event else {
                    return;
                };
                let picked = this
                    .runners
                    .iter()
                    .flatten()
                    .find(|runner| runner_label(runner) == *label);
                if let Some(id) = picked.map(Runner::id) {
                    this.save(move |options| options.runner = Some(id), cx);
                }
            }),
            cx.subscribe(&prefix, |this, prefix, event, cx| {
                if matches!(event, InputEvent::Blur | InputEvent::PressEnter { .. }) {
                    let typed = prefix.read(cx).value().trim().to_owned();
                    let chosen = (!typed.is_empty()).then(|| PathBuf::from(typed));
                    this.save(move |options| options.prefix = chosen, cx);
                }
            }),
        ];

        let found = Wrapper::ALL.map(|wrapper| find_on_path(wrapper.binary()).is_some());
        let mut sheet = Self {
            id,
            store,
            runners: None,
            runner_select,
            prefix,
            download: Download::Idle,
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

    fn list_runners(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let dir = runners_dir(self.store.read(cx).data_dir());
        let listed = cx.background_spawn(async move { list_runners(&dir) });
        self.tasks.push(cx.spawn_in(window, async move |this, cx| {
            let runners = listed.await;
            this.update_in(cx, |this, window, cx| {
                this.show_runners(runners, window, cx);
            })
            .ok();
        }));
    }

    fn show_runners(
        &mut self,
        runners: Vec<Runner>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let current = linux_options(&self.store, &self.id, cx).runner;
        let labels: Vec<SharedString> = runners.iter().map(runner_label).collect();
        let selected = runners
            .iter()
            .position(|runner| Some(runner.id()) == current)
            .map(IndexPath::new);

        self.runner_select.update(cx, |select, cx| {
            select.set_items(labels, window, cx);
            select.set_selected_index(selected, window, cx);
        });
        self.runners = Some(runners);
        cx.notify();
    }

    /// Downloads the newest GE-Proton into the runners folder and picks it for this install.
    fn download_ge_proton(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        if matches!(self.download, Download::Running { .. }) {
            return;
        }

        let dir = runners_dir(self.store.read(cx).data_dir());
        let (progress_sender, mut progress) = watch::channel((0_u64, 0_u64));
        let (done_sender, done) = oneshot::channel();
        let run = runtime::spawn(cx, async move {
            let result = async {
                let release = latest_release(ProtonFamily::Ge).await?;
                let report = move |current, total, _, _| {
                    progress_sender.send_replace((current, total));
                };
                download_runner(&release, &dir, report, |_, _| {}).await?;

                Ok::<_, compass_core::compat::CompatError>(release.tag)
            }
            .await;
            done_sender.send(result).ok();
        });
        self.download = Download::Running { percent: 0., _run: run };
        cx.notify();

        self.tasks.push(cx.spawn_in(window, async move |this, cx| {
            while progress.changed().await.is_ok() {
                let (current, total) = *progress.borrow_and_update();
                let percent = percent(current, total);
                let updated = this.update(cx, |this, cx| {
                    if let Download::Running { percent: shown, .. } = &mut this.download {
                        *shown = percent;
                        cx.notify();
                    }
                });
                if updated.is_err() {
                    return;
                }
            }

            let done = done.await;
            this.update_in(cx, |this, window, cx| {
                this.download = match done {
                    Ok(Ok(tag)) => {
                        let id = compass_core::compat::RunnerId::Downloaded(tag);
                        this.save(move |options| options.runner = Some(id), cx);
                        this.list_runners(window, cx);
                        Download::Idle
                    }
                    Ok(Err(error)) => {
                        tracing::warn!("GE-Proton download failed: {error}");
                        Download::Failed(tf("launch_options.download_failed", &[("error", &error)]))
                    }
                    Err(_) => Download::Idle,
                };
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
                .text_sm()
                .child(text!(t("launch_options.newer_version")))
                .into_any_element();
        }

        let mut options = linux_options(&self.store, &self.id, cx);

        v_flex()
            .gap_4()
            .child(self.runner_section(cx))
            .child(field(
                "launch-prefix",
                t("launch_options.prefix"),
                Some(t("launch_options.prefix_description")),
                Input::new(&self.prefix)
                    .aria_label(t("launch_options.prefix"))
                    .into_any_element(),
                cx,
            ))
            .children(
                Wrapper::ALL
                    .into_iter()
                    .zip(self.found)
                    .map(|(wrapper, found)| {
                        let toggle = Switch::new(SharedString::from(format!(
                            "wrapper-{}",
                            wrapper.binary()
                        )))
                        .checked(*wrapper.flag(&mut options))
                        .disabled(!found)
                        .accessibility_label(wrapper.label())
                        .on_click(cx.listener(
                            move |this, on: &bool, _, cx| {
                                let on = *on;
                                this.save(move |options| *wrapper.flag(options) = on, cx);
                            },
                        ));

                        h_flex()
                            .justify_between()
                            .child(
                                v_flex()
                                    .child(div().text_sm().child(text!(
                                        id = SharedString::from(format!(
                                            "wrapper-label-{}",
                                            wrapper.binary()
                                        )),
                                        wrapper.label()
                                    )))
                                    .when(!found, |column| {
                                        column.child(
                                            div()
                                                .text_xs()
                                                .text_color(cx.theme().muted_foreground)
                                                .child(text!(
                                                    id = SharedString::from(format!(
                                                        "wrapper-missing-{}",
                                                        wrapper.binary()
                                                    )),
                                                    tf(
                                                        "launch_options.not_found",
                                                        &[("binary", &wrapper.binary())],
                                                    )
                                                )),
                                        )
                                    }),
                            )
                            .child(toggle)
                    }),
            )
            .into_any_element()
    }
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

    fn runner_section(&self, cx: &Context<'_, Self>) -> AnyElement {
        let muted = cx.theme().muted_foreground;
        let select = Select::new(&self.runner_select)
            .placeholder(if self.runners.is_some() {
                t("launch_options.runner_placeholder")
            } else {
                t("launch_options.runners_loading")
            })
            .accessibility_label(t("launch_options.runner_label"))
            .w_full();

        let download = match &self.download {
            Download::Running { percent, .. } => v_flex()
                .gap_1()
                .child(
                    Progress::new("ge-proton-progress")
                        .value(*percent)
                        .accessibility_label(t("launch_options.downloading")),
                )
                .child(div().text_xs().text_color(muted).child(text!(tf(
                    "launch_options.downloading_percent",
                    &[("percent", &format!("{percent:.0}"))]
                ))))
                .into_any_element(),
            Download::Idle | Download::Failed(_) => Button::new("download-ge-proton")
                .icon(IconName::ArrowDown)
                .label(t("launch_options.download_ge"))
                .on_click(cx.listener(|this, _, window, cx| this.download_ge_proton(window, cx)))
                .into_any_element(),
        };

        let failed = match &self.download {
            Download::Failed(reason) => Some(reason.clone()),
            _ => None,
        };

        v_flex()
            .gap_2()
            .child(field(
                "launch-runner",
                t("launch_options.runner_label"),
                Some(t("launch_options.runner_description")),
                select.into_any_element(),
                cx,
            ))
            .child(download)
            .when_some(failed, |el, reason| {
                el.child(
                    div()
                        .id("ge-proton-failed")
                        .role(Role::Alert)
                        .text_xs()
                        .text_color(cx.theme().danger)
                        .child(text!(reason)),
                )
            })
            .into_any_element()
    }
}

/// A labelled control stacked over its description.
fn field(
    id: &'static str,
    label: String,
    description: Option<String>,
    control: AnyElement,
    cx: &App,
) -> AnyElement {
    let muted = cx.theme().muted_foreground;

    v_flex()
        .id(id)
        .role(Role::Group)
        .aria_label(label.clone())
        .gap_1()
        .child(
            div()
                .text_sm()
                .child(gpui_kit::Text::new_inaccessible(label.into())),
        )
        .child(control)
        .when_some(description, |el, description| {
            el.child(
                div()
                    .text_xs()
                    .text_color(muted)
                    .child(gpui_kit::Text::new_inaccessible(description.into())),
            )
        })
        .into_any_element()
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
