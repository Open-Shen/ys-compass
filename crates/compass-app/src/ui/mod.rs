//! The GPUI side: window, theme, views.

mod accent;
mod add_install;
mod add_mod;
mod backdrop;
mod components;
mod errors;
mod game_settings;
mod home;
mod launch_gate;
mod launch_options;
mod launcher_settings;
mod mods;
mod network;
mod notifications;
mod play;
mod remove_install;
mod repair;
mod server;
mod shell;
mod theme;
mod tokens;

use compass_core::settings::Launcher;
use gpui_kit::component::{ActiveTheme as _, TitleBar, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, Bounds, Entity, KeyBinding, Pixels, QuitMode, Role, Size, Text, Window,
    WindowBounds, WindowDecorations, WindowOptions, div, open_window,
};

use self::shell::{OpenLauncherSettings, Quit, SelectInstall, Shell};
use self::tokens::WindowProfile;
use crate::games::Games;
use crate::i18n::{self, Locale};
use crate::runtime::Runtime;
use crate::store::SettingsStore;

const APP_ID: &str = "ys-compass";
const INSTALL_KEYS: [&str; 9] = [
    "ctrl-1", "ctrl-2", "ctrl-3", "ctrl-4", "ctrl-5", "ctrl-6", "ctrl-7", "ctrl-8", "ctrl-9",
];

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
                let games = Games::new(store.clone());
                games.settle_leftovers(cx);
                games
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
    cx.set_global(crate::terminal::HighContrast(launcher.high_contrast));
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
    crate::terminal::bind_keys(cx);
    cx.bind_keys([
        KeyBinding::new("ctrl-,", OpenLauncherSettings, None),
        KeyBinding::new("ctrl-q", Quit, None),
    ]);
    cx.bind_keys(
        INSTALL_KEYS
            .into_iter()
            .enumerate()
            .map(|(index, keys)| KeyBinding::new(keys, SelectInstall(index), Some("Shell"))),
    );
}

/// The saved profile's size, with no system title bar since the top band is one.
fn window_options(store: &Entity<SettingsStore>, cx: &App) -> WindowOptions {
    let saved = WindowProfile::from(store.read(cx).settings().launcher.window_size);
    let work_area = cx
        .primary_display()
        .map(|display| display.visible_bounds().size);
    let size = work_area.map_or(saved.size(), |work_area| startup_size(saved, work_area));

    WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds::centered(None, size, cx))),
        is_resizable: false,
        window_decorations: Some(WindowDecorations::Client),
        app_id: Some(APP_ID.to_owned()),
        ..TitleBar::window_options()
    }
}

/// The saved profile when the work area holds it, else Small, shrunk to the work area if needed.
fn startup_size(saved: WindowProfile, work_area: Size<Pixels>) -> Size<Pixels> {
    let wanted = saved.size();
    if wanted.width <= work_area.width && wanted.height <= work_area.height {
        wanted
    } else {
        WindowProfile::Small.size().min(&work_area)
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

#[cfg(test)]
mod tests {
    use gpui_kit::{px, size};

    use super::*;

    #[test]
    fn the_window_opens_at_the_saved_profile_if_the_work_area_holds_it() {
        let normal = WindowProfile::Normal.size();
        let small = WindowProfile::Small.size();

        assert_eq!(
            startup_size(WindowProfile::Normal, size(px(1920.), px(1040.))),
            normal,
            "1080p"
        );
        assert_eq!(
            startup_size(WindowProfile::Normal, normal),
            normal,
            "exactly Normal"
        );
        assert_eq!(
            startup_size(WindowProfile::Normal, size(px(1097.), px(587.))),
            small,
            "1080p at 175%"
        );
        assert_eq!(
            startup_size(WindowProfile::Normal, size(px(1280.), px(700.))),
            small,
            "too short"
        );
        assert_eq!(
            startup_size(WindowProfile::Normal, size(px(960.), px(500.))),
            size(px(960.), px(500.)),
            "clamped"
        );
        assert_eq!(
            startup_size(WindowProfile::Normal, size(px(1000.), px(700.))),
            size(px(1000.), px(576.)),
            "only the short side clamped"
        );
        assert_eq!(
            startup_size(WindowProfile::Small, size(px(1920.), px(1040.))),
            small,
            "saved Small"
        );
    }
}
