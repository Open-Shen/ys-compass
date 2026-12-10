//! The GPUI side: window, theme, views.

mod launcher_settings;
mod server;
mod shell;
mod theme;

use compass_core::settings::Launcher;
use gpui_kit::component::TitleBar;
use gpui_kit::{
    App, AppContext as _, Bounds, KeyBinding, QuitMode, Window, WindowBounds, WindowOptions,
    open_window, size,
};

use self::shell::{OpenLauncherSettings, Quit, SelectInstall, Shell};
use crate::i18n::{self, Locale};
use crate::runtime::Runtime;
use crate::store::SettingsStore;

const MIN_SIZE_REM: (f32, f32) = (60., 36.);
const DEFAULT_SIZE_REM: (f32, f32) = (80., 45.);
const APP_ID: &str = "ys-compass";
const INSTALL_KEYS: [&str; 9] = [
    "ctrl-1", "ctrl-2", "ctrl-3", "ctrl-4", "ctrl-5", "ctrl-6", "ctrl-7", "ctrl-8", "ctrl-9",
];

pub(crate) fn run(store: SettingsStore, runtime: Runtime) {
    gpui_kit::application()
        .with_assets(gpui_kit::assets::Assets)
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
            let (window, shell) = open_window(window_options(cx), cx, |window, cx| {
                let launcher = store.read(cx).settings().launcher.clone();
                apply_launcher(&launcher, window, cx);

                let shell = cx.new(|cx| Shell::new(store, window, cx));
                let weak = shell.downgrade();
                window.on_window_should_close(cx, move |window, cx| {
                    weak.update(cx, |shell, cx| shell.should_close(window, cx))
                        .unwrap_or(true)
                });

                shell
            })
            .expect("open the main window");
            let shell = shell.downgrade();
            // Deferred, since a key binding dispatches while the window is still borrowed.
            cx.on_action(move |_: &Quit, cx| {
                let shell = shell.clone();
                cx.defer(move |cx| {
                    window
                        .update(cx, |_, window, cx| {
                            shell.update(cx, |shell, cx| shell.quit(window, cx)).ok();
                        })
                        .ok();
                });
            });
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
    let installs = INSTALL_KEYS
        .iter()
        .enumerate()
        .map(|(index, keys)| KeyBinding::new(keys, SelectInstall(index), Some("Shell")));
    cx.bind_keys(installs);
    crate::terminal::bind_keys(cx);
    cx.bind_keys([
        KeyBinding::new("ctrl-,", OpenLauncherSettings, None),
        KeyBinding::new("ctrl-q", Quit, None),
    ]);
}

fn window_options(cx: &App) -> WindowOptions {
    let rem = gpui_kit::component::ActiveTheme::theme(cx).font_size;
    let default = size(rem * DEFAULT_SIZE_REM.0, rem * DEFAULT_SIZE_REM.1);

    WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds::centered(None, default, cx))),
        window_min_size: Some(size(rem * MIN_SIZE_REM.0, rem * MIN_SIZE_REM.1)),
        app_id: Some(APP_ID.to_owned()),
        ..TitleBar::window_options()
    }
}
