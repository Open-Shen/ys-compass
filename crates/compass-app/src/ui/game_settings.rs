//! The Game Settings page: the game's own settings, start-up arguments and, on Linux, the runner.

use std::path::PathBuf;

use compass_core::game::{self, GameError, GameSettings, Resolution, WindowMode};
use compass_core::hyp::Language;
use compass_core::settings::{Install, InstallId};
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::select::{Select, SelectEvent, SelectState};
use gpui_kit::component::{Disableable as _, IndexPath, h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, Entity, FontWeight, Role, SharedString, Subscription, Task, Text, Window, div,
    text,
};
use tracing::warn;

use super::add_install::voice_pack_name;
use super::components::PillButton;
use super::errors::game_error_text;
use super::launch_options::LaunchOptions;
use super::repair::game_running;
use super::tokens;
use crate::games::{Games, prefixes_dir};
use crate::i18n::{Locale, t};
use crate::store::SettingsStore;

/// Offered besides whatever the game saved.
const RESOLUTIONS: [Resolution; 8] = [
    Resolution { width: 1280, height: 720 },
    Resolution { width: 1366, height: 768 },
    Resolution { width: 1600, height: 900 },
    Resolution { width: 1920, height: 1080 },
    Resolution { width: 2560, height: 1080 },
    Resolution { width: 2560, height: 1440 },
    Resolution { width: 3440, height: 1440 },
    Resolution { width: 3840, height: 2160 },
];

type Choices = Entity<SelectState<Vec<SharedString>>>;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Saving {
    Idle,
    Busy,
}

enum Load {
    Reading,
    NotSaved,
    Failed(String),
    Ready,
}

pub(crate) struct GameSettingsPage {
    id: InstallId,
    folder: PathBuf,
    store: Entity<SettingsStore>,
    games: Entity<Games>,
    playing: bool,
    load: Load,
    saving: bool,
    save_error: Option<String>,
    text_language: Choices,
    voice_language: Choices,
    window_mode: Option<WindowMode>,
    resolution: Choices,
    resolutions: Vec<Resolution>,
    launch_args: Entity<InputState>,
    /// The Linux runner section; `None` on Windows.
    runner: Option<Entity<LaunchOptions>>,
    reading: Option<Task<()>>,
    writing: Option<Task<()>>,
    _subscriptions: Vec<Subscription>,
}

impl GameSettingsPage {
    pub(crate) fn new(
        install: &Install,
        store: &Entity<SettingsStore>,
        games: Entity<Games>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Self {
        let text_names = Locale::ALL.map(|locale| SharedString::from(locale.native_name()));
        let voice_names =
            game::VoicePack::ALL.map(|pack| SharedString::from(voice_pack_name(pack)));
        let text_language = cx.new(|cx| SelectState::new(text_names.to_vec(), None, window, cx));
        let voice_language = cx.new(|cx| SelectState::new(voice_names.to_vec(), None, window, cx));
        let resolution = cx.new(|cx| SelectState::new(Vec::new(), None, window, cx));
        let typed_args = join_args(&install.launch_args);
        let launch_args = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(t("game_settings.args_placeholder"))
                .default_value(typed_args)
        });
        let runner = (!cfg!(windows)).then(|| {
            let games = games.clone();
            cx.new(|cx| LaunchOptions::new(install.id.clone(), store.clone(), games, window, cx))
        });

        let subscriptions = vec![
            cx.subscribe_in(&text_language, window, |this, _, event, window, cx| {
                let text_language = confirmed(event)
                    .and_then(|name| {
                        Locale::ALL
                            .iter()
                            .find(|locale| locale.native_name() == name)
                    })
                    .and_then(|locale| locale.code().parse::<Language>().ok());
                this.save(
                    GameSettings { text_language, ..GameSettings::default() },
                    window,
                    cx,
                );
            }),
            cx.subscribe_in(&voice_language, window, |this, _, event, window, cx| {
                let voice_language = confirmed(event).and_then(|name| {
                    game::VoicePack::ALL
                        .into_iter()
                        .find(|pack| voice_pack_name(*pack) == name)
                });
                this.save(
                    GameSettings { voice_language, ..GameSettings::default() },
                    window,
                    cx,
                );
            }),
            cx.subscribe(&launch_args, |this, input, event, cx| {
                if matches!(event, InputEvent::Blur | InputEvent::PressEnter { .. }) {
                    let args = split_args(&input.read(cx).value());
                    this.save_launch_args(args, cx);
                }
            }),
            cx.subscribe_in(&resolution, window, |this, _, event, window, cx| {
                let resolution = confirmed(event).and_then(|name| {
                    this.resolutions
                        .iter()
                        .find(|resolution| resolution_name(**resolution) == name)
                        .copied()
                });
                this.save(
                    GameSettings { resolution, ..GameSettings::default() },
                    window,
                    cx,
                );
            }),
            cx.observe_in(&games, window, |this, games, window, cx| {
                let playing = games.read(cx).is_playing(&this.id);
                if this.playing && !playing {
                    this.read(window, cx);
                }

                this.playing = playing;
                cx.notify();
            }),
        ];

        let mut page = Self {
            id: install.id.clone(),
            folder: install.folder.clone(),
            store: store.clone(),
            playing: games.read(cx).is_playing(&install.id),
            games,
            load: Load::Reading,
            saving: false,
            save_error: None,
            text_language,
            voice_language,
            window_mode: None,
            resolution,
            resolutions: Vec::new(),
            launch_args,
            runner,
            reading: None,
            writing: None,
            _subscriptions: subscriptions,
        };
        page.read(window, cx);

        page
    }

    /// `None` on Windows, where the settings live in the registry.
    ///
    /// Looked up at each use, so a prefix changed in Launch options applies at once.
    fn wine_prefix(&self, cx: &App) -> Option<PathBuf> {
        if cfg!(windows) {
            return None;
        }

        let store = self.store.read(cx);
        let install = store
            .settings()
            .installs
            .iter()
            .find(|install| install.id == self.id)?;
        let prefixes = prefixes_dir(store.data_dir());

        Some(
            install
                .linux
                .get_or_default()
                .prefix_dir(&prefixes, &install.id.0),
        )
    }

    fn read(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let (folder, prefix) = (self.folder.clone(), self.wine_prefix(cx));
        let read = cx.background_spawn(async move {
            game::Install::open(&folder)?.read_settings(prefix.as_deref())
        });

        self.reading = Some(cx.spawn_in(window, async move |this, cx| {
            let read = read.await;
            this.update_in(cx, |this, window, cx| this.show(read, window, cx))
                .ok();
        }));
    }

    fn show(
        &mut self,
        read: Result<GameSettings, GameError>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let settings = match read {
            Ok(settings) => settings,
            Err(GameError::NoSettings) => {
                self.load = Load::NotSaved;
                cx.notify();
                return;
            }
            Err(error) => {
                warn!("reading the game settings of {} failed: {error}", self.id.0);
                self.load = Load::Failed(game_error_text(&error));
                cx.notify();
                return;
            }
        };

        let text = settings.text_language.and_then(|language| {
            Locale::ALL
                .iter()
                .position(|locale| locale.code() == language.code())
        });
        let voice = settings
            .voice_language
            .and_then(|voice| game::VoicePack::ALL.iter().position(|pack| *pack == voice));
        self.resolutions = resolution_choices(settings.resolution);
        let resolution = settings
            .resolution
            .and_then(|current| self.resolutions.iter().position(|known| *known == current));
        let labels = self
            .resolutions
            .iter()
            .copied()
            .map(resolution_name)
            .collect();

        select(&self.text_language, text, window, cx);
        select(&self.voice_language, voice, window, cx);
        self.window_mode = settings.window_mode;
        self.resolution.update(cx, |state, cx| {
            state.set_items(labels, window, cx);
        });
        select(&self.resolution, resolution, window, cx);

        self.load = Load::Ready;
        cx.notify();
    }

    /// Writes one picked value, then reads back what the game will see.
    fn save(&mut self, change: GameSettings, window: &mut Window, cx: &mut Context<'_, Self>) {
        if self.saving || change == GameSettings::default() {
            return;
        }

        self.saving = true;
        self.save_error = None;
        cx.notify();

        let (folder, prefix) = (self.folder.clone(), self.wine_prefix(cx));
        let written = cx.background_spawn(async move {
            game::Install::open(&folder)?.write_settings(prefix.as_deref(), &change)
        });

        self.writing = Some(cx.spawn_in(window, async move |this, cx| {
            let written = written.await;
            this.update_in(cx, |this, window, cx| {
                this.saving = false;
                if let Err(error) = written {
                    warn!("writing the game settings of {} failed: {error}", this.id.0);
                    this.save_error = Some(game_error_text(&error));
                }

                this.read(window, cx);
            })
            .ok();
        }));
    }

    fn save_launch_args(&self, args: Vec<String>, cx: &mut App) {
        let id = self.id.clone();
        self.store.update(cx, |store, cx| {
            store.update_installs(
                |installs| {
                    if let Some(install) = installs.iter_mut().find(|install| install.id == id) {
                        install.launch_args = args;
                    }
                },
                cx,
            );
        });
    }

    /// Game Resolution and Language Settings, Collapse's first two sections that apply here.
    fn render_settings(&self, cx: &Context<'_, Self>) -> AnyElement {
        let saving = if self.saving {
            Saving::Busy
        } else {
            Saving::Idle
        };
        let fullscreen = Checkbox::new("game-fullscreen")
            .label(t("game_settings.fullscreen"))
            .checked(self.window_mode == Some(WindowMode::Fullscreen))
            .indeterminate(self.window_mode.is_none())
            .disabled(self.saving)
            .on_click(cx.listener(|this, on: &bool, window, cx| {
                let window_mode = Some(if *on {
                    WindowMode::Fullscreen
                } else {
                    WindowMode::Windowed
                });
                this.save(
                    GameSettings { window_mode, ..GameSettings::default() },
                    window,
                    cx,
                );
            }));

        v_flex()
            .gap(tokens::PAGE_MARGIN_X)
            .child(section(
                "game-resolution",
                t("game_settings.section_resolution"),
                v_flex()
                    .gap(tokens::CARD_PAD)
                    .child(fullscreen)
                    .child(combo(
                        "game-resolution-combo",
                        &self.resolution,
                        t("game_settings.resolution"),
                        saving,
                    )),
            ))
            .child(section(
                "game-languages",
                t("game_settings.section_languages"),
                v_flex()
                    .gap(tokens::CARD_PAD)
                    .child(help(t("game_settings.description"), cx))
                    .child(
                        h_flex()
                            .flex_wrap()
                            .gap(tokens::CARD_PAD)
                            .child(combo(
                                "game-voice-language",
                                &self.voice_language,
                                t("game_settings.voice_language"),
                                saving,
                            ))
                            .child(combo(
                                "game-text-language",
                                &self.text_language,
                                t("game_settings.text_language"),
                                saving,
                            )),
                    ),
            ))
            .into_any_element()
    }

    fn render_load(&self, cx: &Context<'_, Self>) -> AnyElement {
        let palette = tokens::palette(cx);
        let (id, message, role, colour) = match &self.load {
            Load::Ready => return self.render_settings(cx),
            Load::Reading => (
                "game-settings-reading",
                t("game_settings.reading"),
                Role::Status,
                palette.text_secondary,
            ),
            Load::NotSaved => (
                "game-settings-not-saved",
                t("game_settings.no_settings"),
                Role::Status,
                palette.text_secondary,
            ),
            Load::Failed(reason) => (
                "game-settings-failed",
                reason.clone(),
                Role::Alert,
                palette.critical,
            ),
        };
        let retry = matches!(self.load, Load::NotSaved | Load::Failed(_)).then(|| {
            PillButton::standard("game-settings-retry", t("home.retry")).on_click(cx.listener(
                |this, _, window, cx| {
                    this.load = Load::Reading;
                    this.read(window, cx);
                },
            ))
        });

        v_flex()
            .gap(tokens::BUTTON_GAP)
            .items_start()
            .child(
                div()
                    .id(id)
                    .role(role)
                    .text_size(tokens::TEXT_BODY)
                    .text_color(colour)
                    .child(text!(message)),
            )
            .children(retry)
            .into_any_element()
    }

    fn render_advanced(&self, cx: &Context<'_, Self>) -> AnyElement {
        section(
            "game-advanced",
            t("game_settings.section_advanced"),
            v_flex()
                .gap(tokens::BUTTON_GAP)
                .child(
                    div()
                        .text_size(tokens::TEXT_BODY)
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(t("game_settings.args")),
                )
                .child(
                    div()
                        .max_w(tokens::DIALOG_MAX)
                        .child(Input::new(&self.launch_args).aria_label(t("game_settings.args"))),
                )
                .child(help(t("game_settings.args_help"), cx)),
        )
    }
}

impl Render for GameSettingsPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        if self.games.read(cx).is_running(&self.id) {
            return game_running(cx);
        }

        let palette = tokens::palette(cx);
        let title = t("nav.game_settings");
        let status = if let Some(error) = self.save_error.clone() {
            Some(("game-settings-error", Role::Alert, palette.critical, error))
        } else if self.saving {
            let saving = t("game_settings.saving");
            Some((
                "game-settings-saving",
                Role::Status,
                palette.text_secondary,
                saving,
            ))
        } else {
            None
        };

        v_flex()
            .id("game-settings")
            .size_full()
            .overflow_y_scroll()
            .pb(tokens::PAGE_MARGIN_X)
            .gap(tokens::PAGE_MARGIN_X)
            .child(
                div()
                    .id("game-settings-title")
                    .role(Role::Heading)
                    .aria_level(1)
                    .aria_label(title.clone())
                    .text_size(tokens::TEXT_TITLE_LARGE)
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(title),
            )
            .child(self.render_load(cx))
            .when_some(status, |el, (id, role, colour, message)| {
                el.child(
                    div()
                        .id(id)
                        .role(role)
                        .text_size(tokens::TEXT_BODY)
                        .text_color(colour)
                        .child(text!(message)),
                )
            })
            .child(self.render_advanced(cx))
            .when_some(self.runner.clone(), |el, runner| {
                el.child(section("game-runner", t("launch_options.title"), runner))
            })
            .into_any_element()
    }
}

/// A Collapse settings section: its 20 px header, then the controls.
fn section(id: &'static str, title: String, body: impl IntoElement) -> AnyElement {
    v_flex()
        .id(id)
        .role(Role::Group)
        .aria_label(title.clone())
        .gap(tokens::PAGE_TITLE_GAP)
        .child(
            div()
                .text_size(tokens::TEXT_SUBTITLE)
                .font_weight(FontWeight::SEMIBOLD)
                .child(title),
        )
        .child(body)
        .into_any_element()
}

/// A labelled combo box at Collapse's settings width and radius, disabled while saving.
fn combo(id: &'static str, state: &Choices, label: String, saving: Saving) -> AnyElement {
    v_flex()
        .id(id)
        .gap(tokens::BUTTON_GAP)
        .child(
            div()
                .text_size(tokens::TEXT_BODY)
                .child(Text::new_inaccessible(label.clone().into())),
        )
        .child(
            Select::new(state)
                .placeholder(t("game_settings.unknown"))
                .accessibility_label(label)
                .disabled(saving == Saving::Busy)
                .w(tokens::COMBO_MIN_WIDTH)
                .rounded(tokens::RADIUS_FIELD),
        )
        .into_any_element()
}

fn help(message: String, cx: &App) -> impl IntoElement {
    div()
        .text_size(tokens::TEXT_CAPTION)
        .text_color(tokens::palette(cx).text_secondary)
        .child(text!(message))
}

fn confirmed(event: &SelectEvent<Vec<SharedString>>) -> Option<&str> {
    match event {
        SelectEvent::Confirm(Some(name)) => Some(name.as_ref()),
        SelectEvent::Confirm(None) => None,
    }
}

fn select(state: &Choices, index: Option<usize>, window: &mut Window, cx: &mut App) {
    state.update(cx, |state, cx| {
        state.set_selected_index(index.map(IndexPath::new), window, cx);
    });
}

fn resolution_name(resolution: Resolution) -> SharedString {
    format!("{}x{}", resolution.width, resolution.height).into()
}

/// The arguments the game starts with, typed as one line split at whitespace outside `"`s.
fn split_args(typed: &str) -> Vec<String> {
    let mut args = Vec::new();
    let mut arg = String::new();
    let (mut quoted, mut started) = (false, false);
    for character in typed.chars() {
        match character {
            '"' => (quoted, started) = (!quoted, true),
            space if space.is_whitespace() && !quoted => {
                if started {
                    args.push(std::mem::take(&mut arg));
                }
                started = false;
            }
            other => {
                arg.push(other);
                started = true;
            }
        }
    }

    if started {
        args.push(arg);
    }
    args
}

/// The saved arguments as one line, quoting the ones `split_args` would otherwise break up.
fn join_args(args: &[String]) -> String {
    args.iter()
        .map(|arg| {
            if arg.is_empty() || arg.contains(char::is_whitespace) {
                format!("\"{arg}\"")
            } else {
                arg.clone()
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// The offered resolutions, with the saved one added in size order when it isn't among them.
fn resolution_choices(current: Option<Resolution>) -> Vec<Resolution> {
    let mut choices = RESOLUTIONS.to_vec();
    if let Some(current) = current.filter(|current| !choices.contains(current)) {
        choices.push(current);
        choices.sort_by_key(|resolution| (resolution.width, resolution.height));
    }

    choices
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quoted_arguments_keep_their_spaces_and_round_trip() {
        let typed = r#"-logFile "C:\My Logs\g.txt"  -popupwindow """#;
        let args = split_args(typed);

        assert_eq!(
            args,
            ["-logFile", r"C:\My Logs\g.txt", "-popupwindow", ""],
            "split"
        );
        assert_eq!(split_args(&join_args(&args)), args, "round trip");
        assert_eq!(split_args("  "), Vec::<String>::new(), "blank");
        assert_eq!(split_args(r#"a"b c"d"#), ["ab cd"], "quotes inside a word");
    }

    #[test]
    fn an_unlisted_saved_resolution_joins_the_list_in_size_order() {
        let odd = Resolution { width: 1728, height: 1080 };

        let choices = resolution_choices(Some(odd));

        assert_eq!(choices.len(), RESOLUTIONS.len() + 1, "added once");
        assert_eq!(choices[3], odd, "after 1600 x 900: {choices:?}");
        assert_eq!(
            resolution_choices(Some(RESOLUTIONS[0])),
            RESOLUTIONS,
            "a listed one isn't repeated"
        );
        assert_eq!(resolution_choices(None), RESOLUTIONS, "nothing saved");
    }

    #[test]
    fn every_text_language_maps_to_the_game_language_with_its_code() {
        for locale in Locale::ALL {
            let language = locale.code().parse::<Language>().ok();

            assert_eq!(
                language.map(Language::code),
                Some(locale.code()),
                "{locale:?}"
            );
        }
    }
}
