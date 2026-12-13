//! The App Settings page, laid out like Collapse's: sections on the left, About on the right.

use std::ffi::OsStr;
use std::fs;
use std::path::{Path, PathBuf};

use compass_core::compat::{Runner, list_runners};
use compass_core::settings::{
    Appearance, BackgroundSettings, CloseBehaviour, Launcher, LogLevel, WindowSize,
};
use gpui_kit::component::notification::Notification;
use gpui_kit::component::{ActiveTheme as _, WindowExt as _, h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, Div, Entity, FontWeight, PathPromptOptions, Pixels, Role, SharedString, Size,
    Subscription, Task, Text, Window, div, text,
};

use super::app_update::{self, AppUpdate};
use super::backdrop::{self, FfmpegStatus};
use super::components::{
    ComboBox, Glyph, PillButton, RadioGroup, ToggleSwitch, heading, labelled, section,
};
use super::shell::Quit;
use super::tokens::{self, WindowProfile};
use crate::games::runners_dir;
use crate::i18n::{Locale, t, tf};
use crate::logging::{self, SaveLogError};
use crate::store::SettingsStore;
use crate::video;

const APPEARANCES: [Appearance; 3] = [Appearance::System, Appearance::Light, Appearance::Dark];
const CLOSE_BEHAVIOURS: [CloseBehaviour; 2] = [CloseBehaviour::Quit, CloseBehaviour::Minimize];
const WINDOW_SIZES: [WindowSize; 2] = [WindowSize::Normal, WindowSize::Small];
const LOG_LEVELS: [LogLevel; 5] = [
    LogLevel::Error,
    LogLevel::Warning,
    LogLevel::Info,
    LogLevel::Debug,
    LogLevel::Trace,
];
/// Keep in sync with the `image` features in the root `Cargo.toml`.
const IMAGE_EXTENSIONS: [&str; 4] = ["jpg", "jpeg", "png", "webp"];
const LICENCE_URL: &str = "https://www.gnu.org/licenses/agpl-3.0.html";
const COLLAPSE_URL: &str = "https://github.com/CollapseLauncher/Collapse";

pub(crate) struct LauncherSettings {
    store: Entity<SettingsStore>,
    update: Entity<AppUpdate>,
    /// `None` until the runners folder and Steam have been read, and always off Linux.
    runners: Option<Vec<Runner>>,
    _subscriptions: Vec<Subscription>,
    _list: Option<Task<()>>,
    /// The open file or folder picker, if any.
    pick: Option<Task<()>>,
    /// The running Save Logs copy, if any.
    log_copy: Option<Task<()>>,
}

impl LauncherSettings {
    pub(crate) fn new(
        store: Entity<SettingsStore>,
        update: Entity<AppUpdate>,
        cx: &mut Context<'_, Self>,
    ) -> Self {
        let subscriptions = vec![
            cx.observe(&store, |_, _, cx| cx.notify()),
            cx.observe(&update, |_, _, cx| cx.notify()),
            cx.observe_global::<FfmpegStatus>(|_, cx| cx.notify()),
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
            update,
            runners: None,
            _subscriptions: subscriptions,
            _list: list,
            pick: None,
            log_copy: None,
        }
    }
}

fn save(store: &Entity<SettingsStore>, change: impl FnOnce(&mut Launcher), cx: &mut App) {
    store.update(cx, |store, cx| store.update_launcher(change, cx));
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

    /// Leaves out the close choice when the compositor can't minimize, Hyprland for one.
    fn behaviour(&self, launcher: &Launcher, window: &Window) -> Div {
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
        let check_for_updates = self.switch(
            "check-for-updates",
            t("settings.check_for_updates"),
            launcher,
            |launcher| &mut launcher.check_for_updates,
        );

        section("section-behaviour", t("settings.app_behaviour"))
            .when(window.window_controls().minimize, |section| {
                section.child(labelled(t("settings.close"), close))
            })
            .child(check_for_updates)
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

    fn app_background(&self, launcher: &Launcher, cx: &mut Context<'_, Self>) -> Div {
        let settings = launcher.background.get_or_default();
        let custom = self.switch(
            "custom-background",
            t("settings.custom_background"),
            launcher,
            |launcher| &mut launcher.background_mut().custom,
        );
        let select = settings.custom.then(|| {
            let pick = PillButton::standard("select-background", t("settings.select_image"))
                .glyph(Glyph::Picture)
                .on_click(cx.listener(|this, _, window, cx| this.pick_background(window, cx)));
            let path = settings.custom_path.as_deref().unwrap_or(Path::new(""));

            h_flex()
                .gap(tokens::BUTTON_GAP)
                .child(pick)
                .child(path_text(path, cx))
        });

        let flags = [
            self.switch(
                "force-static-background",
                t("settings.force_static_background"),
                launcher,
                |launcher| &mut launcher.background_mut().force_static,
            ),
            self.switch(
                "keep-video-playing",
                t("settings.keep_video_playing"),
                launcher,
                |launcher| &mut launcher.background_mut().keep_playing_unfocused,
            ),
            self.switch(
                "use-ffmpeg",
                t("settings.use_ffmpeg"),
                launcher,
                |launcher| &mut launcher.background_mut().use_ffmpeg,
            ),
        ];

        section("section-app-background", t("settings.app_background"))
            .child(custom)
            .children(select)
            .child(subheading(
                "video-background",
                t("settings.video_background"),
            ))
            .children(flags)
            .when(settings.use_ffmpeg, |el| {
                el.child(Self::ffmpeg(&settings, cx))
            })
    }

    /// Whether `ffmpeg` was found, the located folder if any, and a button to locate another.
    fn ffmpeg(settings: &BackgroundSettings, cx: &mut Context<'_, Self>) -> Div {
        let palette = tokens::palette(cx);
        let found = backdrop::ffmpeg_status(cx);
        let (status, colour) = if found.path.is_some() {
            (t("settings.ffmpeg_installed"), palette.success)
        } else {
            (t("settings.ffmpeg_not_installed"), palette.critical)
        };
        let locate = PillButton::accent("locate-ffmpeg", t("settings.ffmpeg_locate"))
            .compact()
            .glyph(Glyph::ChevronRight)
            .when(found.in_use, PillButton::disabled)
            .on_click(cx.listener(|this, _, window, cx| this.locate_ffmpeg(window, cx)));

        v_flex()
            .items_start()
            .gap(tokens::SECTION_GAP)
            .child(
                h_flex()
                    .gap(tokens::STATUS_GAP)
                    .text_size(tokens::TEXT_BODY)
                    .child(text!(t("settings.ffmpeg_status")))
                    .child(
                        div()
                            .font_weight(FontWeight::BOLD)
                            .text_color(colour)
                            .child(text!(status)),
                    )
                    .when_some(settings.ffmpeg_path.as_deref(), |el, folder| {
                        el.child("-").child(path_text(folder, cx))
                    }),
            )
            .child(locate)
    }

    fn pick_background(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        self.pick_path(
            PathPromptOptions {
                files: true,
                directories: false,
                multiple: false,
                prompt: None,
            },
            background_refusal,
            |launcher, path| launcher.background_mut().custom_path = Some(path),
            window,
            cx,
        );
    }

    fn locate_ffmpeg(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        self.pick_path(
            PathPromptOptions {
                files: false,
                directories: true,
                multiple: false,
                prompt: Some(t("settings.ffmpeg_locate_prompt").into()),
            },
            |path| (!storable(path)).then_some("settings.path_not_utf8"),
            |launcher, path| launcher.background_mut().ffmpeg_path = Some(path),
            window,
            cx,
        );
    }

    /// Opens the system picker, then saves the picked path with `apply`.
    ///
    /// `refusal` names the locale key of the reason a path can't be taken.
    fn pick_path(
        &mut self,
        options: PathPromptOptions,
        refusal: fn(&Path) -> Option<&'static str>,
        apply: fn(&mut Launcher, PathBuf),
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let picked = cx.prompt_for_paths(options);
        let store = self.store.clone();
        self.pick = Some(cx.spawn_in(window, async move |_, cx| {
            let Ok(Ok(Some(paths))) = picked.await else {
                return;
            };
            let Some(path) = paths.into_iter().next() else {
                return;
            };

            cx.update(|window, cx| match refusal(&path) {
                Some(key) => window.push_notification(Notification::error(t(key)), cx),
                None => save(&store, |launcher| apply(launcher, path), cx),
            })
            .ok();
        }));
    }

    fn window_size(&self, window: &Window) -> Div {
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
                .position(|size| *size == shown_size(window.viewport_size())),
            move |index, window, cx| {
                let size = WINDOW_SIZES[index];
                save(&store, |launcher| launcher.window_size = size, cx);
                let wanted = WindowProfile::from(size);
                let work_area = window
                    .display(cx)
                    .map(|display| display.visible_bounds().size);
                window.resize(
                    work_area.map_or(wanted.size(), |area| super::startup_size(wanted, area)),
                );
            },
        )
        .glyphs(vec![Glyph::Expand, Glyph::Compress])
        .horizontal();

        section("section-window-size", t("settings.window_size")).child(sizes)
    }

    fn app_files(&self, cx: &mut Context<'_, Self>) -> Div {
        let data_dir = self.store.read(cx).data_dir().to_owned();
        let open = PillButton::standard("open-data-folder", t("settings.open_folder"))
            .on_click(move |_, _, cx| cx.open_with_system(&data_dir));
        let save_logs = PillButton::standard("save-logs", t("settings.save_logs"))
            .when(self.log_copy.is_some(), PillButton::disabled)
            .on_click(cx.listener(|this, _, window, cx| this.save_logs(window, cx)));

        section("section-app-files", t("settings.app_files"))
            .child(labelled(
                t("settings.data_folder"),
                path_text(self.store.read(cx).data_dir(), cx),
            ))
            .child(
                h_flex()
                    .gap(tokens::BUTTON_GAP)
                    .child(open)
                    .child(save_logs),
            )
    }

    fn additional(&self, launcher: &Launcher, cx: &App) -> Div {
        let from_env = logging::level_from_env();
        let store = self.store.clone();
        let combo = ComboBox::new(
            "log-level",
            t("settings.log_level"),
            vec![
                t("settings.log_level_error").into(),
                t("settings.log_level_warning").into(),
                t("settings.log_level_info").into(),
                t("settings.log_level_debug").into(),
                t("settings.log_level_trace").into(),
            ],
            LOG_LEVELS
                .iter()
                .position(|level| *level == launcher.log_level),
            move |index, _, cx| {
                let level = LOG_LEVELS[index];
                save(&store, |launcher| launcher.log_level = level, cx);
                logging::set_level(level);
            },
        )
        .when(from_env, |combo| {
            combo
                .disabled()
                .description(t("settings.log_level_from_env"))
        });

        // Not stretched, or the `RUST_LOG` note would widen the combo.
        let level = labelled(t("settings.log_level"), combo)
            .items_start()
            .when(from_env, |el| {
                el.child(note(t("settings.log_level_from_env"), cx))
            });

        section("section-additional", t("settings.additional_settings")).child(level)
    }

    /// Copies the newest log to Downloads off the UI thread, then says where it went.
    fn save_logs(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let data_dir = self.store.read(cx).data_dir().to_owned();
        let saving = cx.background_spawn(async move { logging::save_latest(&data_dir) });

        self.log_copy = Some(cx.spawn_in(window, async move |this, cx| {
            let notification = match saving.await {
                Ok(path) => Notification::success(tf(
                    "settings.save_logs_done",
                    &[("path", &path.display())],
                )),
                Err(error) => {
                    tracing::warn!("couldn't save the log: {error}");
                    Notification::error(save_logs_failure(&error))
                }
            };

            cx.update(|window, cx| window.push_notification(notification, cx))
                .ok();
            this.update(cx, |this, cx| {
                this.log_copy = None;
                cx.notify();
            })
            .ok();
        }));

        cx.notify();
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

    fn about(&self, cx: &App) -> Div {
        let palette = tokens::palette(cx);
        let licence = PillButton::accent("licence", t("settings.about_license_link"))
            .width(tokens::ABOUT_COLUMN)
            .on_click(|_, _, cx| cx.open_url(LICENCE_URL));
        let collapse = PillButton::standard("collapse", t("settings.about_credit_link"))
            .width(tokens::ABOUT_COLUMN)
            .on_click(|_, _, cx| cx.open_url(COLLAPSE_URL));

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
                    .child(text!(t("settings.about_license")))
                    .child(text!(t("settings.about_credit"))),
            )
            .child(div().h_px().bg(palette.stroke))
            .child(heading("disclaimer", t("settings.disclaimer")))
            .child(text!(t("settings.disclaimer_text")))
            .child(licence)
            .child(collapse)
            .child(div().h_px().bg(palette.stroke))
            .child(app_update::about_block(&self.update, cx))
    }
}

impl Render for LauncherSettings {
    fn render(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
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
            .child(self.behaviour(&launcher, window))
            .child(self.themes(&launcher, cx))
            .child(self.app_background(&launcher, cx))
            .child(self.window_size(window))
            .child(self.app_files(cx))
            .child(self.additional(&launcher, cx))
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
                    .child(self.about(cx)),
            )
    }
}

/// Collapse's 16 px subsection title inside a section.
fn subheading(id: &'static str, title: String) -> impl IntoElement {
    div()
        .id(id)
        .role(Role::Heading)
        .aria_level(3)
        .aria_label(title.clone())
        .text_size(tokens::TEXT_DIALOG_TITLE)
        .font_weight(FontWeight::SEMIBOLD)
        .child(Text::new_inaccessible(title.into()))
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

fn save_logs_failure(error: &SaveLogError) -> String {
    match error {
        SaveLogError::NoDownloads => t("settings.save_logs_no_downloads"),
        SaveLogError::NoLog => t("settings.save_logs_no_log"),
        SaveLogError::Io(error) => tf("settings.save_logs_failed", &[("error", error)]),
    }
}

/// Can `compass.toml` hold this path? TOML is UTF-8, so a Latin-1 name would fail every save.
pub(crate) fn storable(path: &Path) -> bool {
    path.to_str().is_some()
}

/// The locale key saying why `path` can't be the custom background, if it can't.
fn background_refusal(path: &Path) -> Option<&'static str> {
    if !storable(path) {
        Some("settings.path_not_utf8")
    } else if !is_background_file(path) {
        Some("settings.background_unsupported")
    } else {
        None
    }
}

/// A video, or an image in a format the workspace's `image` features decode.
fn is_background_file(path: &Path) -> bool {
    let image = path
        .extension()
        .and_then(OsStr::to_str)
        .is_some_and(|extension| {
            IMAGE_EXTENSIONS
                .iter()
                .any(|known| known.eq_ignore_ascii_case(extension))
        });

    image || video::is_video(path)
}

/// The profile the window is drawn at, Small when a small display turned a saved Normal down.
fn shown_size(viewport: Size<Pixels>) -> WindowSize {
    match WindowProfile::drawn(viewport) {
        WindowProfile::Normal => WindowSize::Normal,
        WindowProfile::Small => WindowSize::Small,
    }
}

#[cfg(test)]
mod tests {
    use gpui_kit::{px, size};

    use super::*;

    #[test]
    fn a_custom_background_is_an_image_the_decoder_reads_or_a_video() {
        assert!(is_background_file(Path::new("/me/bg.PNG")), "png");
        assert!(is_background_file(Path::new("/me/bg.jpeg")), "jpeg");
        assert!(is_background_file(Path::new("/me/bg.webm")), "video");
        assert!(!is_background_file(Path::new("/me/bg.bmp")), "bmp");
        assert!(!is_background_file(Path::new("/me/bg.avif")), "avif");
        assert!(!is_background_file(Path::new("/me/bg")), "no extension");
    }

    #[cfg(unix)]
    #[test]
    fn a_path_that_isnt_utf8_is_refused() {
        use std::ffi::OsStr;
        use std::os::unix::ffi::OsStrExt as _;

        let latin1 = Path::new(OsStr::from_bytes(b"/home/me/caf\xe9.png"));

        assert!(!storable(latin1), "Latin-1");
        assert!(storable(Path::new("/home/me/café.png")), "UTF-8");
    }

    #[test]
    fn the_radio_shows_the_size_the_window_opened_at() {
        assert_eq!(
            shown_size(size(px(1280.), px(720.))),
            WindowSize::Normal,
            "Normal"
        );
        assert_eq!(
            shown_size(size(px(1024.), px(576.))),
            WindowSize::Small,
            "Small"
        );
        assert_eq!(
            shown_size(size(px(960.), px(500.))),
            WindowSize::Small,
            "clamped below Small"
        );
    }
}
