//! The GPUI side: window, theme, views.

mod accent;
mod add_install;
mod components;
mod errors;
mod game_settings;
mod home;
mod launch_options;
mod launcher_settings;
mod notifications;
mod play;
mod remove_install;
mod shell;
mod theme;
mod tokens;

use compass_core::settings::Launcher;
use gpui_kit::component::{ActiveTheme as _, TitleBar, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, Bounds, Entity, KeyBinding, QuitMode, Role, Text, Window, WindowBounds,
    WindowDecorations, WindowOptions, div, open_window,
};

use self::shell::{OpenLauncherSettings, Quit, Shell};
use crate::games::Games;
use crate::i18n::{self, Locale};
use crate::runtime::Runtime;
use crate::store::SettingsStore;

const APP_ID: &str = "ys-compass";

pub(crate) fn run(store: SettingsStore, runtime: Runtime) {
    gpui_kit::application()
        .with_assets(components::AppAssets)
        .with_quit_mode(QuitMode::LastWindowClosed)
        .run(move |cx| {
            gpui_kit::init(cx);
            cx.set_global(runtime);
            theme::install_fonts(cx);
            theme::install_themes(cx);
            bind_keys(cx);

            let store = cx.new(|cx| {
                cx.on_app_quit(SettingsStore::finish_saving).detach();
                store
            });
            let games = cx.new(|cx| {
                cx.on_app_quit(Games::save_sessions).detach();
                Games::new(store.clone())
            });
            open_window(window_options(&store, cx), cx, |window, cx| {
                let launcher = store.read(cx).settings().launcher.clone();
                apply_launcher(&launcher, window, cx);

                let shell = cx.new(|cx| Shell::new(store, games, window, cx));
                let (quitting, handle) = (shell.downgrade(), window.window_handle());
                // Deferred: Ctrl+Q dispatches while the window is borrowed, so an update now fails.
                cx.on_action(move |_: &Quit, cx| {
                    let quitting = quitting.clone();
                    cx.defer(move |cx| {
                        let asked = handle.update(cx, |_, window, cx| {
                            quitting.update(cx, |shell, cx| shell.request_quit(window, cx))
                        });
                        if !matches!(asked, Ok(Ok(()))) {
                            cx.quit();
                        }
                    });
                });

                let weak = shell.downgrade();
                window.on_window_should_close(cx, move |window, cx| {
                    weak.update(cx, |shell, cx| shell.should_close(window, cx))
                        .unwrap_or(true)
                });

                shell
            })
            .expect("open the main window");
            cx.activate(true);
        });
}

/// Applies the language, then the look, since the language picks the UI face.
fn apply_launcher(launcher: &Launcher, window: &mut Window, cx: &mut App) {
    i18n::set_locale(Locale::from_code(&launcher.language).unwrap_or_default());
    window.set_window_title(&i18n::t("app.title"));
    theme::apply(launcher, window, cx);
    cx.refresh_windows();
}

/// Does going from `old` to `new` change how the window draws?
fn look_changed(old: &Launcher, new: &Launcher) -> bool {
    old.language != new.language
        || old.appearance != new.appearance
        || old.high_contrast != new.high_contrast
        || old.reduced_motion != new.reduced_motion
}

fn bind_keys(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("ctrl-,", OpenLauncherSettings, None),
        KeyBinding::new("ctrl-q", Quit, None),
    ]);
}

/// Fixed at the saved profile's size; the top band is the title bar, so there's no system one.
fn window_options(store: &Entity<SettingsStore>, cx: &App) -> WindowOptions {
    let saved = store.read(cx).settings().launcher.window_size;
    let size = tokens::WindowProfile::from(saved).size();

    WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds::centered(None, size, cx))),
        is_resizable: false,
        window_decorations: Some(WindowDecorations::Client),
        app_id: Some(APP_ID.to_owned()),
        ..TitleBar::window_options()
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
        .when_some(description.clone(), |el, description| {
            el.aria_description(description)
        })
        .gap_1()
        .child(div().text_sm().child(Text::new_inaccessible(label.into())))
        .child(control)
        .when_some(description, |el, description| {
            el.child(
                div()
                    .text_xs()
                    .text_color(muted)
                    .child(Text::new_inaccessible(description.into())),
            )
        })
        .into_any_element()
}
