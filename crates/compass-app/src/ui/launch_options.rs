//! Game Settings' Linux section: runner, prefix, wrappers and variables, saved as they change.

use std::collections::BTreeMap;
use std::path::PathBuf;

use compass_core::compat::{
    LinuxOptions, PREFIX_ENV, RUNTIME_ENV, Runner, RunnerSource, below_floor, find_on_path,
    list_runners,
};
use compass_core::settings::{InstallId, Lenient};
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::component::notification::Notification;
use gpui_kit::component::{WindowExt as _, h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, Entity, FocusHandle, PathPromptOptions, Role, SharedString, Subscription,
    Task, Window, div, text,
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

/// One launch variable's boxes, and why the last save refused it.
struct EnvRow {
    /// Stable across removals, so a row's element ids don't shift onto its neighbour.
    key: u64,
    name: Entity<InputState>,
    value: Entity<InputState>,
    error: Option<EnvError>,
    _subscriptions: [Subscription; 2],
}

pub(crate) struct LaunchOptions {
    id: InstallId,
    store: Entity<SettingsStore>,
    games: Entity<Games>,
    runners: Option<Vec<Runner>>,
    prefix: Entity<InputState>,
    env: Vec<EnvRow>,
    next_env_key: u64,
    add_env: FocusHandle,
    /// The download as last drawn, so the runner list is read again once it ends.
    download: RunnerDownload,
    /// Which wrapper binaries are on `PATH`, in `Wrapper::ALL` order.
    found: [bool; 3],
    _subscriptions: Vec<Subscription>,
    tasks: Vec<Task<()>>,
    /// The folder picker, kept so a second press can't open another.
    pick: Option<Task<()>>,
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
        let saved_env = install_env(&store, &id, cx);
        let mut sheet = Self {
            id,
            store,
            games,
            runners: None,
            prefix,
            env: Vec::new(),
            next_env_key: 0,
            add_env: cx.focus_handle(),
            download,
            found,
            _subscriptions: subscriptions,
            tasks: Vec::new(),
            pick: None,
        };

        sheet.env = saved_env
            .iter()
            .map(|(name, value)| sheet.env_row(name, value, window, cx))
            .collect();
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
        if self.pick.as_ref().is_some_and(|pick| !pick.is_ready()) {
            return;
        }

        let picked = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: None,
        });

        self.pick = Some(cx.spawn_in(window, async move |this, cx| {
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

    fn env_row(
        &mut self,
        name: &str,
        value: &str,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> EnvRow {
        let mut input = |placeholder: &str, typed: &str, cx: &mut Context<'_, Self>| {
            let typed = typed.to_owned();
            cx.new(|cx| {
                InputState::new(window, cx)
                    .placeholder(t(placeholder))
                    .default_value(typed)
            })
        };
        let name = input("launch_options.env_name_placeholder", name, cx);
        let value = input("launch_options.env_value_placeholder", value, cx);
        let subscriptions = [
            cx.subscribe(&name, Self::on_env_input),
            cx.subscribe(&value, Self::on_env_input),
        ];

        self.next_env_key += 1;

        EnvRow {
            key: self.next_env_key,
            name,
            value,
            error: None,
            _subscriptions: subscriptions,
        }
    }

    fn on_env_input(
        &mut self,
        input: Entity<InputState>,
        event: &InputEvent,
        cx: &mut Context<'_, Self>,
    ) {
        match event {
            InputEvent::PressEnter { .. } => self.save_env(cx),
            InputEvent::Change => {
                let edited = self
                    .env
                    .iter_mut()
                    .find(|row| row.name == input || row.value == input);
                if let Some(row) = edited {
                    row.error = None;
                }

                // The value box's and remove button's names carry the typed name.
                cx.notify();
            }
            InputEvent::Focus | InputEvent::Blur => {}
        }
    }

    fn add_env_row(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let row = self.env_row("", "", window, cx);
        row.name.update(cx, |input, cx| input.focus(window, cx));
        self.env.push(row);
        cx.notify();
    }

    fn remove_env_row(&mut self, key: u64, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some(index) = self.env.iter().position(|row| row.key == key) else {
            return;
        };

        self.env.remove(index);
        self.save_env(cx);

        match self.env.get(index) {
            Some(next) => next.name.update(cx, |input, cx| input.focus(window, cx)),
            None => self.add_env.focus(window, cx),
        }
    }

    /// Saves every valid row, and marks the rows that aren't.
    fn save_env(&mut self, cx: &mut Context<'_, Self>) {
        let rows: Vec<(String, String)> = self
            .env
            .iter()
            .map(|row| {
                (
                    row.name.read(cx).value().to_string(),
                    row.value.read(cx).value().to_string(),
                )
            })
            .collect();

        let saved = install_env(&self.store, &self.id, cx);
        let (env, errors) = env_map(&rows, &saved);
        if env != saved {
            self.save_install_env(env, cx);
        }

        for (row, error) in self.env.iter_mut().zip(errors) {
            row.error = error;
        }

        cx.notify();
    }

    fn save_install_env(&self, env: BTreeMap<String, String>, cx: &mut App) {
        let id = self.id.clone();
        self.store.update(cx, |store, cx| {
            store.update_installs(
                |installs| {
                    if let Some(install) = installs.iter_mut().find(|install| install.id == id) {
                        install.env = env;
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
            this.update(cx, |this, cx| {
                this.runners = Some(runners);
                cx.notify();
            })
            .ok();
        }));
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum EnvError {
    NoName,
    BadName,
    BadValue,
    Duplicate(String),
    /// Set by Compass from the Wine Prefix box.
    Prefix,
    /// Set by Compass for every launch.
    Reserved,
}

/// Turns the rows into the variables to save, and each row's error.
///
/// Names are trimmed, values kept as typed, and a row with neither is skipped.
/// A repeated name or bad value keeps its `saved` value; a refused name loses it.
fn env_map(
    rows: &[(String, String)],
    saved: &BTreeMap<String, String>,
) -> (BTreeMap<String, String>, Vec<Option<EnvError>>) {
    let names: Vec<&str> = rows.iter().map(|(name, _)| name.trim()).collect();
    let mut env = BTreeMap::new();
    let mut errors = Vec::with_capacity(rows.len());
    for (name, (_, value)) in names.iter().zip(rows) {
        let error = env_error(name, value, &names);
        let kept = match &error {
            None => (!name.is_empty()).then(|| value.clone()),
            Some(EnvError::Duplicate(_) | EnvError::BadValue) => saved.get(*name).cloned(),
            Some(EnvError::NoName | EnvError::BadName | EnvError::Prefix | EnvError::Reserved) => {
                None
            }
        };

        if let Some(kept) = kept {
            env.insert((*name).to_owned(), kept);
        }

        errors.push(error);
    }

    (env, errors)
}

fn env_error(name: &str, value: &str, names: &[&str]) -> Option<EnvError> {
    if name.is_empty() {
        return (!value.trim().is_empty()).then_some(EnvError::NoName);
    }

    if name.contains(|c: char| c == '=' || c == '\0' || c.is_whitespace()) {
        Some(EnvError::BadName)
    } else if PREFIX_ENV.contains(&name) {
        Some(EnvError::Prefix)
    } else if RUNTIME_ENV.contains(&name) {
        Some(EnvError::Reserved)
    } else if value.contains('\0') {
        Some(EnvError::BadValue)
    } else if names.iter().filter(|other| **other == name).count() > 1 {
        Some(EnvError::Duplicate(name.to_owned()))
    } else {
        None
    }
}

fn install_env(
    store: &Entity<SettingsStore>,
    id: &InstallId,
    cx: &App,
) -> BTreeMap<String, String> {
    store
        .read(cx)
        .settings()
        .installs
        .iter()
        .find(|install| install.id == *id)
        .map_or_else(BTreeMap::new, |install| install.env.clone())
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
            .child(self.env_section(cx))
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

    fn env_section(&self, cx: &Context<'_, Self>) -> AnyElement {
        let names: Vec<String> = self
            .env
            .iter()
            .map(|row| row.name.read(cx).value().trim().to_owned())
            .collect();
        let rows = self.env.iter().enumerate().map(|(index, row)| {
            let repeated = names.iter().filter(|name| **name == names[index]).count() > 1;
            Self::env_row_element(index + 1, repeated, row, cx)
        });
        let add = PillButton::standard("env-add", t("launch_options.env_add"))
            .track_focus(&self.add_env)
            .on_click(cx.listener(|this, _, window, cx| this.add_env_row(window, cx)));

        v_flex()
            .max_w(tokens::DIALOG_MAX)
            .gap(tokens::BUTTON_GAP)
            .child(
                v_flex()
                    .gap(tokens::LABEL_GAP)
                    .child(
                        div()
                            .text_size(tokens::TEXT_BODY)
                            .child(text!(id = "launch-env-label", t("launch_options.env"))),
                    )
                    .child(help("launch-env", t("launch_options.env_description"), cx)),
            )
            .children(rows)
            .child(h_flex().child(add))
            .into_any_element()
    }

    /// Draws one row, named by number when its name is empty or `repeated` by another row.
    fn env_row_element(
        number: usize,
        repeated: bool,
        row: &EnvRow,
        cx: &Context<'_, Self>,
    ) -> AnyElement {
        let typed = row.name.read(cx).value().trim().to_owned();
        let (value_label, remove_label) = if typed.is_empty() || repeated {
            (
                tf("launch_options.env_value_unnamed", &[("number", &number)]),
                tf("launch_options.env_remove_unnamed", &[("number", &number)]),
            )
        } else {
            (
                tf("launch_options.env_value", &[("name", &typed)]),
                tf("launch_options.env_remove", &[("name", &typed)]),
            )
        };

        let commit = || {
            let this = cx.entity().downgrade();
            move |_: &mut Window, cx: &mut App| {
                this.update(cx, Self::save_env).ok();
            }
        };
        let name_label = tf("launch_options.env_name", &[("number", &number)]);
        let name = TextBox::new(&row.name, name_label)
            .header_hidden()
            .width(tokens::COMBO_MIN_WIDTH)
            .on_commit(commit());
        let value = TextBox::new(&row.value, value_label)
            .header_hidden()
            .on_commit(commit());
        let key = row.key;
        let remove = PillButton::icon(
            SharedString::from(format!("env-remove-{key}")),
            Glyph::Close,
            remove_label,
        )
        .on_click(cx.listener(move |this, _, window, cx| this.remove_env_row(key, window, cx)));

        let error = row.error.as_ref().map(|error| match error {
            EnvError::NoName => t("launch_options.env_no_name"),
            EnvError::BadName => t("launch_options.env_bad_name"),
            EnvError::BadValue => t("launch_options.env_bad_value"),
            EnvError::Duplicate(name) => tf("launch_options.env_duplicate", &[("name", name)]),
            EnvError::Prefix => t("launch_options.env_prefix"),
            EnvError::Reserved => t("launch_options.env_reserved"),
        });

        v_flex()
            .gap(tokens::BUTTON_GAP)
            .child(
                h_flex()
                    .gap(tokens::BUTTON_GAP)
                    .child(name)
                    .child(div().flex_1().min_w_0().child(value))
                    .child(remove),
            )
            .when_some(error, |el, message| {
                el.child(
                    div()
                        .id(SharedString::from(format!("env-error-{key}")))
                        .role(Role::Alert)
                        .text_size(tokens::TEXT_CAPTION)
                        .text_color(tokens::palette(cx).critical)
                        .child(text!(message)),
                )
            })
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

    fn rows(pairs: &[(&str, &str)]) -> Vec<(String, String)> {
        pairs
            .iter()
            .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
            .collect()
    }

    #[test]
    fn rows_become_the_map_with_names_trimmed_and_values_kept() {
        let rows = rows(&[(" DXVK_HUD ", "fps"), ("PROTON_LOG", " a 'b c' \"d\" ")]);

        let (env, errors) = env_map(&rows, &BTreeMap::new());

        assert_eq!(
            env,
            BTreeMap::from([
                ("DXVK_HUD".to_owned(), "fps".to_owned()),
                ("PROTON_LOG".to_owned(), " a 'b c' \"d\" ".to_owned()),
            ])
        );
        assert_eq!(errors, vec![None, None]);
    }

    #[test]
    fn an_empty_row_is_skipped() {
        let rows = rows(&[("", ""), ("  ", " "), ("A", "1")]);

        let (env, errors) = env_map(&rows, &BTreeMap::new());

        assert_eq!(env, BTreeMap::from([("A".to_owned(), "1".to_owned())]));
        assert_eq!(errors, vec![None, None, None]);
    }

    #[test]
    fn an_empty_value_is_kept() {
        let (env, _) = env_map(&rows(&[("A", "")]), &BTreeMap::new());

        assert_eq!(env, BTreeMap::from([("A".to_owned(), String::new())]));
    }

    #[test]
    fn each_bad_row_gets_its_own_error() {
        let rows = rows(&[
            ("OK", "1"),
            (" ", "value"),
            ("A=B", "1"),
            ("A\0", "1"),
            ("MY VAR", "1"),
            ("C", "x\0y"),
        ]);

        let (_, errors) = env_map(&rows, &BTreeMap::new());

        assert_eq!(
            errors,
            vec![
                None,
                Some(EnvError::NoName),
                Some(EnvError::BadName),
                Some(EnvError::BadName),
                Some(EnvError::BadName),
                Some(EnvError::BadValue),
            ]
        );
    }

    #[test]
    fn a_shared_name_marks_every_row_using_it() {
        let rows = rows(&[("A", "1"), ("B", "2"), (" A", "3")]);

        let (_, errors) = env_map(&rows, &BTreeMap::new());

        assert_eq!(
            errors,
            vec![
                Some(EnvError::Duplicate("A".to_owned())),
                None,
                Some(EnvError::Duplicate("A".to_owned())),
            ]
        );
    }

    #[test]
    fn a_bad_row_doesnt_hold_back_a_removal_or_an_edit() {
        let saved = BTreeMap::from([
            ("A".to_owned(), "1".to_owned()),
            ("B".to_owned(), "2".to_owned()),
            ("C".to_owned(), "3".to_owned()),
        ]);
        let rows = rows(&[("A", "1"), ("C", "new"), ("A", "x"), ("D=", "4")]);

        let (env, _) = env_map(&rows, &saved);

        assert_eq!(
            env,
            BTreeMap::from([
                ("A".to_owned(), "1".to_owned()),
                ("C".to_owned(), "new".to_owned()),
            ])
        );
    }

    #[test]
    fn names_compass_sets_are_refused_but_dll_overrides_are_not() {
        let mut names: Vec<&str> = PREFIX_ENV.iter().chain(&RUNTIME_ENV).copied().collect();
        names.push("WINEDLLOVERRIDES");
        let rows: Vec<(String, String)> = names
            .iter()
            .map(|name| ((*name).to_owned(), "x".to_owned()))
            .collect();

        let (env, errors) = env_map(&rows, &BTreeMap::new());

        assert_eq!(
            env,
            BTreeMap::from([("WINEDLLOVERRIDES".to_owned(), "x".to_owned())])
        );
        assert_eq!(
            errors,
            [
                vec![Some(EnvError::Prefix); PREFIX_ENV.len()],
                vec![Some(EnvError::Reserved); RUNTIME_ENV.len()],
                vec![None],
            ]
            .concat()
        );
    }

    #[test]
    fn a_refused_name_drops_its_hand_written_value() {
        let saved = BTreeMap::from([
            ("WINEPREFIX".to_owned(), "/pfx".to_owned()),
            ("A B".to_owned(), "1".to_owned()),
        ]);
        let rows = rows(&[("WINEPREFIX", "/pfx"), ("A B", "1")]);

        let (env, _) = env_map(&rows, &saved);

        assert_eq!(env, BTreeMap::new());
    }
}
