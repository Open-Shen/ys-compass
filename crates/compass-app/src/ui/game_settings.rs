//! The Game Settings page: the game's own settings, start-up arguments and, on Linux, the runner.

use std::path::PathBuf;

use compass_core::game::{self, GameError, GameSettings, Resolution, WindowMode};
use compass_core::hyp::Language;
use compass_core::openshen::{AddressError, ServerAddress};
use compass_core::settings::{Install, InstallId};
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::{Disableable as _, h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, Entity, FontWeight, Role, SharedString, Subscription, Task, Text, Window, div,
    text,
};
use tracing::warn;

use super::add_install::voice_pack_name;
use super::components::{ComboBox, PillButton};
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
    /// Indexes into `Locale::ALL`, `VoicePack::ALL` and `resolutions`, as the game last saved.
    text_language: Option<usize>,
    voice_language: Option<usize>,
    window_mode: Option<WindowMode>,
    resolution: Option<usize>,
    resolutions: Vec<Resolution>,
    launch_args: Entity<InputState>,
    hosted_address: Entity<InputState>,
    address_error: Option<String>,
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
        let typed_args = join_args(&install.launch_args);
        let launch_args = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(t("game_settings.args_placeholder"))
                .default_value(typed_args)
        });
        let hosted_address = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(t("game_settings.hosted_placeholder"))
                .default_value(install.hosted_address.clone().unwrap_or_default())
        });
        let runner = (!cfg!(windows)).then(|| {
            let games = games.clone();
            cx.new(|cx| LaunchOptions::new(install.id.clone(), store.clone(), games, window, cx))
        });

        let subscriptions = vec![
            cx.subscribe(&launch_args, |this, input, event, cx| {
                if matches!(event, InputEvent::Blur | InputEvent::PressEnter { .. }) {
                    let args = split_args(&input.read(cx).value());
                    this.save_launch_args(args, cx);
                }
            }),
            cx.subscribe(&hosted_address, |this, input, event, cx| {
                if matches!(event, InputEvent::Blur | InputEvent::PressEnter { .. }) {
                    let typed = input.read(cx).value();
                    this.save_hosted_address(&typed, cx);
                }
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
            text_language: None,
            voice_language: None,
            window_mode: None,
            resolution: None,
            resolutions: Vec::new(),
            launch_args,
            hosted_address,
            address_error: None,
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
            this.update(cx, |this, cx| this.show(read, cx)).ok();
        }));
    }

    fn show(&mut self, read: Result<GameSettings, GameError>, cx: &mut Context<'_, Self>) {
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

        self.text_language = settings.text_language.and_then(|language| {
            Locale::ALL
                .iter()
                .position(|locale| locale.code() == language.code())
        });
        self.voice_language = settings
            .voice_language
            .and_then(|voice| game::VoicePack::ALL.iter().position(|pack| *pack == voice));
        self.resolutions = resolution_choices(settings.resolution);
        self.resolution = settings
            .resolution
            .and_then(|current| self.resolutions.iter().position(|known| *known == current));
        self.window_mode = settings.window_mode;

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

    /// Saves the address as the launch sends it, or shows why it can't be one.
    fn save_hosted_address(&mut self, typed: &str, cx: &mut Context<'_, Self>) {
        let Ok(address) = hosted_address(typed) else {
            self.address_error = Some(t("game_settings.hosted_invalid"));
            cx.notify();
            return;
        };

        self.address_error = None;
        cx.notify();
        let id = self.id.clone();
        self.store.update(cx, |store, cx| {
            store.update_installs(
                |installs| {
                    if let Some(install) = installs.iter_mut().find(|install| install.id == id) {
                        install.hosted_address = address;
                    }
                },
                cx,
            );
        });
    }

    /// A labelled combo whose pick is saved as the `GameSettings` that `change` builds.
    fn combo(
        &self,
        id: &'static str,
        label: String,
        options: Vec<SharedString>,
        selected: Option<usize>,
        change: fn(&Self, usize) -> GameSettings,
        cx: &Context<'_, Self>,
    ) -> AnyElement {
        let page = cx.entity().downgrade();
        let combo = ComboBox::new(
            id,
            label.clone(),
            options,
            selected,
            move |index, window, cx| {
                page.update(cx, |page, cx| page.save(change(page, index), window, cx))
                    .ok();
            },
        )
        .placeholder(t("game_settings.unknown"))
        .when(self.saving, ComboBox::disabled);

        v_flex()
            .gap(tokens::BUTTON_GAP)
            .child(
                div()
                    .text_size(tokens::TEXT_BODY)
                    .child(Text::new_inaccessible(label.into())),
            )
            .child(combo)
            .into_any_element()
    }

    /// Game Resolution and Language Settings, Collapse's first two sections that apply here.
    fn render_settings(&self, cx: &Context<'_, Self>) -> AnyElement {
        let resolution = self.combo(
            "game-resolution-combo",
            t("game_settings.resolution"),
            self.resolutions
                .iter()
                .copied()
                .map(resolution_name)
                .collect(),
            self.resolution,
            |page, index| GameSettings {
                resolution: page.resolutions.get(index).copied(),
                ..GameSettings::default()
            },
            cx,
        );
        let voice = self.combo(
            "game-voice-language",
            t("game_settings.voice_language"),
            game::VoicePack::ALL
                .map(|pack| SharedString::from(voice_pack_name(pack)))
                .to_vec(),
            self.voice_language,
            |_, index| GameSettings {
                voice_language: game::VoicePack::ALL.get(index).copied(),
                ..GameSettings::default()
            },
            cx,
        );
        let text = self.combo(
            "game-text-language",
            t("game_settings.text_language"),
            Locale::ALL
                .map(|locale| SharedString::from(locale.native_name()))
                .to_vec(),
            self.text_language,
            |_, index| GameSettings {
                text_language: Locale::ALL
                    .get(index)
                    .and_then(|locale| locale.code().parse::<Language>().ok()),
                ..GameSettings::default()
            },
            cx,
        );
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
                    .child(resolution),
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
                            .child(voice)
                            .child(text),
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

    fn render_server(&self, cx: &Context<'_, Self>) -> AnyElement {
        let note = match self.address_error.clone() {
            Some(error) => div()
                .id("game-hosted-error")
                .role(Role::Alert)
                .text_size(tokens::TEXT_CAPTION)
                .text_color(tokens::palette(cx).critical)
                .child(text!(error))
                .into_any_element(),
            None => help(t("game_settings.hosted_help"), cx).into_any_element(),
        };

        section(
            "game-server",
            t("game_settings.section_server"),
            v_flex()
                .gap(tokens::BUTTON_GAP)
                .child(
                    div()
                        .text_size(tokens::TEXT_BODY)
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(t("game_settings.hosted_address")),
                )
                .child(div().max_w(tokens::DIALOG_MAX).child(
                    Input::new(&self.hosted_address).aria_label(t("game_settings.hosted_address")),
                ))
                .child(note),
        )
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
            .child(self.render_server(cx))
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

fn help(message: String, cx: &App) -> impl IntoElement {
    div()
        .text_size(tokens::TEXT_CAPTION)
        .text_color(tokens::palette(cx).text_secondary)
        .child(text!(message))
}

fn resolution_name(resolution: Resolution) -> SharedString {
    format!("{}x{}", resolution.width, resolution.height).into()
}

/// The Hosted address as the launch sends it, `host:port`; an empty field clears it.
fn hosted_address(typed: &str) -> Result<Option<String>, AddressError> {
    if typed.trim().is_empty() {
        return Ok(None);
    }

    ServerAddress::parse(typed).map(|address| Some(address.to_string()))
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
    fn the_hosted_address_is_saved_with_its_port_and_a_blank_one_clears_it() {
        assert_eq!(
            hosted_address(" play.example.org "),
            Ok(Some("play.example.org:8080".to_owned())),
            "port written out"
        );
        assert_eq!(hosted_address("  "), Ok(None), "blank");
        assert_eq!(
            hosted_address("http://play.example.org"),
            Err(AddressError::Scheme),
            "scheme"
        );
    }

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
