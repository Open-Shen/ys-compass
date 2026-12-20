//! The window's one view: the art, the top band, the navigation rail and the current page.

use std::env;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use compass_core::hyp::{Language, Region};
use compass_core::openshen::ServerMode;
use compass_core::openshen::update::{Part, Why};
use compass_core::settings::{
    Appearance, BackgroundSettings, CloseBehaviour, Install, InstallId, Launcher, Lenient, Settings,
};
use gpui_kit::base::{A11yDisabledExt as _, Transition, transition};
use gpui_kit::component::notification::Notification;
use gpui_kit::component::progress::ProgressCircle;
use gpui_kit::component::{Icon, Sizable as _, WindowExt as _, h_flex};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, ClickEvent, Div, Entity, FocusHandle, Focusable, FontWeight, Hsla,
    MouseButton, ObjectFit, Role, SharedString, Stateful, Subscription, Task, Text, Window,
    WindowControlArea, div, img, text, transparent_black,
};
use tokio::sync::mpsc;
use tracing::info;

use super::accent::{self, ArtColour};
use super::app_update::{self, AppUpdate, Found};
use super::backdrop::{self, Backdrop, FfmpegStatus, Layer};
use super::components::{
    DialogTheme, Fills, Glyph, NavHeader, NavItem, NavRail, PillButton, Press, Segment,
    SelectorPill, Severity, action_item, dialog_shell, side_sheet, tooltip,
};
use super::errors::{
    job_failure_text, launch_error_text, leftover_text, remove_error_text, restore_error_text,
};
use super::game_settings::GameSettingsPage;
use super::home::{Home, HomeEvent, server_mode_name};
use super::launch_gate;
use super::launcher_settings::LauncherSettings;
use super::mods::ModsPage;
use super::network::{self, NetworkPage};
use super::notifications::{self, Inbox};
use super::open_shen_updates::{NoFit, OpenShenUpdates};
use super::repair::{self, RepairPage};
use super::server::ServerPage;
use super::{theme, tokens};
use crate::art;
use crate::games::{
    Games, GamesEvent, Outcome, RemoveError, region_name, selected_region, show_install,
    shown_install,
};
use crate::i18n::{t, tf, tp};
use crate::news::{self, BackgroundArt};
use crate::runtime::{self, RuntimeTask};
use crate::store::{SaveFailed, SettingsStore};
use crate::video::{self, FrameSize};

gpui_kit::actions!(compass, [OpenLauncherSettings, Quit]);

/// Shows the nth install in the list, Collapse's Ctrl+number game selection.
#[derive(Clone, Debug, PartialEq, Eq, gpui_kit::Action)]
#[action(namespace = compass, no_json)]
pub(crate) struct SelectInstall(pub(crate) usize);

/// How long quitting waits for cancelled jobs to stop.
const QUIT_WAIT: Duration = Duration::from_secs(5);
const QUIT_POLL: Duration = Duration::from_millis(100);
const RESIZE_SETTLE: Duration = Duration::from_millis(250);
/// How many Back steps are kept.
const HISTORY_MAX: usize = 32;

/// Cancels every job, then quits once they've stopped or `QUIT_WAIT` runs out.
fn quit_after_jobs(games: Entity<Games>, cx: &mut App) {
    games.read(cx).cancel_all();
    cx.spawn(async move |cx| {
        let deadline = Instant::now() + QUIT_WAIT;
        while Instant::now() < deadline && games.read_with(cx, |games, _| games.has_jobs()) {
            cx.background_executor().timer(QUIT_POLL).await;
        }

        cx.update(network::quit_after_unmap);
    })
    .detach();
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Page {
    Launcher,
    GameRepair,
    Mods,
    Server,
    Network,
    GameSettings,
    AppSettings,
}

impl Page {
    fn label(self) -> String {
        match self {
            Self::Launcher => t("nav.launcher"),
            Self::GameRepair => t("nav.game_repair"),
            Self::Mods => t("nav.mods"),
            Self::Server => t("nav.server"),
            Self::Network => t("nav.network"),
            Self::GameSettings => t("nav.game_settings"),
            Self::AppSettings => t("nav.app_settings"),
        }
    }

    fn glyph(self) -> Glyph {
        match self {
            Self::Launcher => Glyph::Home,
            Self::GameRepair => Glyph::Repair,
            Self::Mods => Glyph::Mods,
            Self::Server => Glyph::Server,
            Self::Network => Glyph::Network,
            Self::GameSettings => Glyph::GameSettings,
            Self::AppSettings => Glyph::AppSettings,
        }
    }
}

/// The Open Shen pages, kept for the window's life so the server outlives a switch.
struct OpenShen {
    server: Entity<ServerPage>,
    mods: Entity<ModsPage>,
    network: Entity<NetworkPage>,
    updates: Entity<OpenShenUpdates>,
}

impl OpenShen {
    /// The pages for the install on show and the updater, with what the shell follows of them.
    fn new(
        store: &Entity<SettingsStore>,
        games: &Entity<Games>,
        window: &mut Window,
        cx: &mut Context<'_, Shell>,
    ) -> (Self, [Subscription; 2]) {
        let shown = shown_install(store.read(cx).settings()).map(|install| install.id.clone());
        let mods = cx.new(|cx| ModsPage::new(store.clone(), games.clone(), shown.clone(), cx));
        let server = cx.new(|cx| ServerPage::new(store.clone(), shown, cx));
        let network = cx.new(|cx| NetworkPage::new(store.clone(), server.clone(), window, cx));
        let observer = cx.observe_in(&server, window, |shell, server, window, cx| {
            let state = if server.read(cx).is_running() {
                ServerState::Running
            } else {
                ServerState::Stopped
            };
            if state == shell.server_state {
                return;
            }

            shell.server_state = state;
            if !shell.shows(shell.page, cx) {
                shell.navigate(Page::Launcher, window, cx);
            }
            cx.notify();
        });

        let updates =
            cx.new(|cx| OpenShenUpdates::new(store.clone(), games.clone(), server.clone(), cx));
        let no_fit = cx.subscribe(&updates, Shell::no_fit);

        (Self { server, mods, network, updates }, [observer, no_fit])
    }
}

/// The backdrop is told what to show again only when any of this changes.
#[derive(PartialEq)]
struct ArtKey {
    art: Option<BackgroundArt>,
    posters: Vec<PathBuf>,
    settings: BackgroundSettings,
    ffmpeg: Option<PathBuf>,
    reduce_motion: bool,
    size: FrameSize,
}

/// Home and the install pages are rebuilt when any of this changes, a re-located folder included.
#[derive(PartialEq)]
struct HomeKey {
    region: Region,
    install: Option<(InstallId, PathBuf)>,
    language: Language,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ServerState {
    Stopped,
    Running,
}

pub(crate) struct Shell {
    store: Entity<SettingsStore>,
    games: Entity<Games>,
    inbox: Entity<Inbox>,
    home: Option<Entity<Home>>,
    /// What the current Home was built for.
    home_key: Option<HomeKey>,
    game_settings: Option<Entity<GameSettingsPage>>,
    repair: Option<Entity<RepairPage>>,
    launcher_settings: Option<Entity<LauncherSettings>>,
    app_update: Entity<AppUpdate>,
    open_shen: OpenShen,
    /// Kept so the shell redraws only when the server starts or stops.
    server_state: ServerState,
    /// The install on show and its server mode, last time the settings changed.
    mode_key: Option<(InstallId, Lenient<ServerMode>)>,
    page: Page,
    /// The pages Back returns to, most recent last.
    history: Vec<Page>,
    nav_open: bool,
    /// Notifications since the sheet was last opened, for the bell's badge.
    unread: usize,
    inbox_open: bool,
    inbox_focus: FocusHandle,
    /// Where focus returns when the drawer closes.
    bell_focus: FocusHandle,
    backdrop: Entity<Backdrop>,
    /// What the backdrop was last told to show.
    art_key: Option<ArtKey>,
    /// Re-syncs the art once a resize settles.
    resized: Option<Task<()>>,
    /// Should `ffmpeg` be looked up again even if its located folder didn't change?
    ffmpeg_stale: bool,
    focus: FocusHandle,
    /// The launcher settings the window was last drawn with.
    applied: Launcher,
    _subscriptions: Vec<Subscription>,
    _home: Vec<Subscription>,
    _show: Task<()>,
    _listener: RuntimeTask<()>,
    _prune: RuntimeTask<()>,
    #[cfg(windows)]
    _touch: Option<super::touch::Registration>,
}

impl Shell {
    pub(crate) fn new(
        store: Entity<SettingsStore>,
        games: Entity<Games>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Self {
        let focus = cx.focus_handle();
        focus.focus(window, cx);

        let shown_mode = mode_key(store.read(cx).settings());
        let art_dir = art::art_dir(store.read(cx).data_dir());
        let backdrop = cx.new(|_| Backdrop::new(art_dir.clone()));
        let mut subscriptions = vec![
            cx.observe_in(&store, window, |this, store, window, cx| {
                let launcher = store.read(cx).settings().launcher.clone();
                if super::look_changed(&this.applied, &launcher) {
                    super::apply_launcher(&launcher, window, cx);
                }

                this.applied = launcher;
                let shown = mode_key(store.read(cx).settings());
                if leaves_for_home(this.page, this.mode_key.as_ref(), shown.as_ref()) {
                    this.navigate(Page::Launcher, window, cx);
                }
                this.mode_key = shown;
                this.sync_home(window, cx);
                this.sync_art(window, cx);
                cx.notify();
            }),
            cx.subscribe_in(&games, window, Self::games_event),
            cx.observe(&games, |_, _, cx| cx.notify()),
            cx.subscribe_in(&store, window, |_, _, _: &SaveFailed, window, cx| {
                let message = Notification::error(t("settings.save_failed"));
                window.push_notification(message, cx);
            }),
            // The accent changes in the frame its art lands in.
            cx.observe_in(&backdrop, window, |this, backdrop, window, cx| {
                let playing = backdrop.read(cx).playing_video();
                let status = backdrop::ffmpeg_status(cx);
                if status.in_use != playing {
                    cx.set_global(FfmpegStatus { in_use: playing, ..status });
                }

                let colour = backdrop.read(cx).accent();
                if accent::art_colour(cx) != colour {
                    cx.set_global(ArtColour(colour));
                    let launcher = this.store.read(cx).settings().launcher.clone();
                    theme::apply(&launcher, window, cx);
                }
                cx.notify();
            }),
        ];
        subscriptions.extend(Self::observe_window(window, cx));

        let (show_sender, mut show_receiver) = mpsc::channel(1);
        let listener = runtime::spawn(cx, crate::instance::listen(show_sender));
        let show = cx.spawn_in(window, async move |_, cx| {
            while show_receiver.recv().await.is_some() {
                info!("a second launch asked for the window");
                if cx.update(|window, _| window.activate_window()).is_err() {
                    break;
                }
            }
        });

        let (open_shen, observers) = OpenShen::new(&store, &games, window, cx);
        subscriptions.extend(observers);

        let server = open_shen.server.clone();
        let app_update = cx.new(|cx| AppUpdate::new(store.clone(), games.clone(), server, cx));
        subscriptions.push(cx.subscribe_in(&app_update, window, Self::update_found));

        let applied = store.read(cx).settings().launcher.clone();
        let client = games.read(cx).client().clone();
        let language = applied.language.parse().unwrap_or_default();
        let prune = runtime::spawn(cx, news::prune_art(client, art_dir, language));
        let mut shell = Self {
            store,
            games,
            inbox: cx.new(|_| Inbox::default()),
            home: None,
            home_key: None,
            game_settings: None,
            repair: None,
            launcher_settings: None,
            app_update,
            open_shen,
            server_state: ServerState::Stopped,
            mode_key: shown_mode,
            page: Page::Launcher,
            history: Vec::new(),
            nav_open: false,
            unread: 0,
            inbox_open: false,
            inbox_focus: cx.focus_handle(),
            bell_focus: cx.focus_handle(),
            backdrop,
            art_key: None,
            resized: None,
            ffmpeg_stale: true,
            focus,
            applied,
            _subscriptions: subscriptions,
            _home: Vec::new(),
            _show: show,
            _listener: listener,
            _prune: prune,
            #[cfg(windows)]
            _touch: super::touch::install(window, cx),
        };
        shell.sync_home(window, cx);

        shell
    }

    /// Follows the system appearance, and the window's focus and visibility for the art.
    fn observe_window(window: &mut Window, cx: &mut Context<'_, Self>) -> Vec<Subscription> {
        vec![
            cx.observe_window_appearance(window, |this, window, cx| {
                let launcher = this.store.read(cx).settings().launcher.clone();
                if launcher.appearance == Appearance::System {
                    theme::apply(&launcher, window, cx);
                }
            }),
            cx.observe_window_visibility(window, |this, _, window, cx| {
                this.sync_art(window, cx);
            }),
            // A new size or scale restarts a video, so wait for the resize to settle first.
            cx.observe_window_bounds(window, |this, window, cx| {
                this.resized = Some(cx.spawn_in(window, async move |this, cx| {
                    cx.background_executor().timer(RESIZE_SETTLE).await;
                    this.update_in(cx, Self::sync_art).ok();
                }));
            }),
            cx.observe_window_activation(window, |this, window, cx| {
                if window.is_window_active() {
                    this.open_shen
                        .updates
                        .update(cx, |updates, cx| updates.check(Why::Refocused, cx));
                }
                gpui_kit::base::apply_system_reduce_motion(cx);
                // FFmpeg may have been installed while the window was away.
                this.ffmpeg_stale = true;
                this.sync_art(window, cx);
                cx.notify();
            }),
        ]
    }

    /// Rebuilds Home and the install pages when what's on show or the language changed.
    #[expect(
        clippy::used_underscore_binding,
        reason = "`_home` is held, never read"
    )]
    fn sync_home(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let settings = self.store.read(cx).settings();
        let region = selected_region(&settings.launcher);
        let install = shown_install(settings).cloned();
        let language = settings.launcher.language.parse().unwrap_or_default();
        let wanted = HomeKey {
            region,
            install: install
                .as_ref()
                .map(|install| (install.id.clone(), install.folder.clone())),
            language,
        };
        if self.home_key.as_ref() == Some(&wanted) {
            return;
        }

        self.home_key = Some(wanted);

        let id = install.as_ref().map(|install| install.id.clone());
        self.open_shen
            .mods
            .update(cx, |mods, cx| mods.select_install(id.clone(), cx));
        self.open_shen
            .server
            .update(cx, |server, _| server.select_install(id));
        if !self.shows(self.page, cx) {
            self.page = Page::Launcher;
        }

        let (store, games) = (self.store.clone(), self.games.clone());
        self.game_settings = install.as_ref().map(|install| {
            cx.new(|cx| GameSettingsPage::new(install, &store, games.clone(), window, cx))
        });
        if self.page == Page::GameSettings {
            self.game_settings_shown(cx);
        }
        self.repair = install
            .as_ref()
            .map(|install| cx.new(|cx| RepairPage::new(install, store.clone(), games.clone(), cx)));
        let (backdrop, network) = (self.backdrop.clone(), self.open_shen.network.clone());
        let home = cx.new(|cx| {
            Home::new(
                region,
                install.as_ref(),
                store,
                games,
                backdrop,
                network,
                window,
                cx,
            )
        });
        self._home = vec![
            // Notified too, so Repair and Game Settings follow what Home read from disk.
            cx.observe_in(&home, window, |this, _, window, cx| {
                this.sync_art(window, cx);
                cx.notify();
            }),
            cx.subscribe_in(&home, window, |this, _, event: &HomeEvent, window, cx| {
                let page = match event {
                    HomeEvent::OpenRepair => Page::GameRepair,
                    HomeEvent::OpenGameSettings => Page::GameSettings,
                    HomeEvent::Play(install) => {
                        let (games, store) = (this.games.clone(), this.store.clone());
                        let server = this.open_shen.server.clone();
                        launch_gate::play((**install).clone(), games, store, server, window, cx);
                        return;
                    }
                };
                this.navigate(page, window, cx);
            }),
        ];

        // Only a Home on screen takes focus, or a rebuild behind a sub-page loses the user's place.
        if self.page == Page::Launcher && !self.inbox_open {
            home.update(cx, Home::focus_start);
        }

        self.home = Some(home);
        self.sync_art(window, cx);
    }

    fn games_event(
        &mut self,
        games: &Entity<Games>,
        event: &GamesEvent,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if let GamesEvent::Leftover { id, leftover } = event
            && launch_gate::offer_fix(
                id.clone(),
                *leftover,
                games.clone(),
                self.open_shen.mods.clone(),
                window,
                cx,
            )
        {
            return;
        }

        window.push_notification(notification(event), cx);
        if let Some(name) = inbox_name(event) {
            let text = event_text(event);
            let severity = severity(event);
            if !self.inbox_open {
                self.unread += 1;
            }
            self.inbox.update(cx, |inbox, cx| {
                inbox.push(Instant::now(), name.to_owned(), text, severity);
                cx.notify();
            });
        }
    }

    /// Asks about a newer Compass, noting one a background check found in the inbox too.
    fn update_found(
        &mut self,
        update: &Entity<AppUpdate>,
        found: &Found,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if found.automatic {
            let text = tf("settings.update_available", &[("version", &found.version)]);
            if !self.inbox_open {
                self.unread += 1;
            }
            self.inbox.update(cx, |inbox, cx| {
                inbox.push(
                    Instant::now(),
                    t("update.title"),
                    text,
                    Severity::Informational,
                );
                cx.notify();
            });
        }

        // Never over another dialog; App Settings still offers it.
        if !window.has_active_dialog(cx) {
            app_update::open_dialog(update.clone(), window, cx);
        }
    }

    /// Notes in the inbox that no Open Shen release fits the game, so its latest stands in.
    fn no_fit(&mut self, _: Entity<OpenShenUpdates>, no_fit: &NoFit, cx: &mut Context<'_, Self>) {
        let name = match no_fit.part {
            Part::Client(_) => t("mods.patch"),
            Part::Server | Part::Resources => t("update.server"),
        };
        let text = tf("update.no_fit", &[("version", &no_fit.game)]);
        if !self.inbox_open {
            self.unread += 1;
        }
        self.inbox.update(cx, |inbox, cx| {
            inbox.push(Instant::now(), name, text, Severity::Warning);
            cx.notify();
        });
    }

    /// Tells the backdrop what to show: the custom background or Home's art, as a still or video.
    fn sync_art(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let settings = self
            .store
            .read(cx)
            .settings()
            .launcher
            .background
            .get_or_default();
        self.find_ffmpeg(&settings, cx);
        let viewport = window.viewport_size();
        let scale = window.scale_factor();
        let size = video::frame_size(
            f32::from(viewport.width) * scale,
            f32::from(viewport.height) * scale,
        );
        let home = self.home.as_ref().map(|home| home.read(cx));
        let key = ArtKey {
            art: home.and_then(Home::background).cloned(),
            posters: home.map_or_else(Vec::new, Home::posters),
            settings,
            ffmpeg: backdrop::ffmpeg_status(cx).path,
            reduce_motion: cx.reduce_motion(),
            size,
        };

        self.backdrop.update(cx, |backdrop, cx| {
            backdrop.set_window(window, &key.settings, cx);
        });
        if self.art_key.as_ref() == Some(&key) {
            return;
        }

        let ffmpeg = key.ffmpeg.as_deref().filter(|_| !key.reduce_motion);
        let playable = ffmpeg.is_some() && key.settings.use_ffmpeg && !key.settings.force_static;
        if let Some(home) = self.home.as_ref().filter(|_| playable) {
            home.update(cx, Home::download_videos);
        }

        let region = selected_region(&self.store.read(cx).settings().launcher);
        let wanted = backdrop::choose(key.art.as_ref(), &key.settings, ffmpeg, region);
        let posters = key.posters.clone();
        self.backdrop.update(cx, |backdrop, cx| {
            backdrop.show(wanted, posters, key.size, cx);
        });
        self.art_key = Some(key);
    }

    /// Looks `ffmpeg` up again once its located folder changed or the window came back.
    fn find_ffmpeg(&mut self, settings: &BackgroundSettings, cx: &mut App) {
        let status = backdrop::ffmpeg_status(cx);
        if !self.ffmpeg_stale && status.searched == settings.ffmpeg_path {
            return;
        }

        let path_var = env::var_os("PATH");
        let path = video::find_ffmpeg(settings.ffmpeg_path.as_deref(), path_var.as_deref());
        self.ffmpeg_stale = false;
        cx.set_global(FfmpegStatus {
            path,
            searched: settings.ffmpeg_path.clone(),
            ..status
        });
    }

    /// Is the page in the rail for the install on show?
    fn shows(&self, page: Page, cx: &App) -> bool {
        match page {
            Page::Server | Page::Network => {
                shows_server(self.store.read(cx).settings(), self.server_state)
            }
            _ => true,
        }
    }

    fn navigate(&mut self, page: Page, window: &mut Window, cx: &mut Context<'_, Self>) {
        self.nav_open = false;
        if page != self.page {
            if self.history.len() == HISTORY_MAX {
                self.history.remove(0);
            }
            self.history.push(self.page);
            self.page = page;
        }
        match page {
            Page::AppSettings if self.launcher_settings.is_none() => {
                let (store, update) = (self.store.clone(), self.app_update.clone());
                self.launcher_settings =
                    Some(cx.new(|cx| LauncherSettings::new(store, update, cx)));
            }
            Page::Server => self
                .open_shen
                .server
                .update(cx, |server, cx| server.focus(window, cx)),
            Page::Network => self.open_shen.network.update(cx, NetworkPage::shown),
            Page::Mods => self.open_shen.mods.update(cx, ModsPage::read_version),
            Page::Launcher => self.home_shown(cx),
            Page::GameSettings => self.game_settings_shown(cx),
            _ => {}
        }
        cx.notify();
    }

    fn home_shown(&self, cx: &mut Context<'_, Self>) {
        if let Some(home) = &self.home {
            home.update(cx, Home::retry_socials);
        }
    }

    fn game_settings_shown(&self, cx: &mut Context<'_, Self>) {
        if let Some(page) = &self.game_settings {
            page.update(cx, GameSettingsPage::shown);
        }
    }

    /// Returns to the last page left that the rail still shows.
    fn back(&mut self, cx: &mut Context<'_, Self>) {
        while let Some(page) = self.history.pop() {
            if self.shows(page, cx) {
                self.page = page;
                if page == Page::Launcher {
                    self.home_shown(cx);
                }
                if page == Page::GameSettings {
                    self.game_settings_shown(cx);
                }
                if page == Page::Mods {
                    self.open_shen.mods.update(cx, ModsPage::read_version);
                }
                cx.notify();
                return;
            }
        }
    }

    fn toggle_notifications(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        self.inbox_open = !self.inbox_open;
        if self.inbox_open {
            self.unread = 0;
            self.inbox_focus.focus(window, cx);
        } else {
            self.bell_focus.focus(window, cx);
        }

        cx.notify();
    }

    fn render_notifications(
        &self,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Option<impl IntoElement> {
        let shown = transition(
            "notifications",
            if self.inbox_open { 1_f32 } else { 0. },
            Transition::new(tokens::FADE).ease(tokens::fast_out_slow_in),
            window,
            cx,
        );
        if shown <= 0. {
            return None;
        }

        let shell = cx.entity().downgrade();
        let dismiss = move |window: &mut Window, cx: &mut App| {
            let _ = shell.update(cx, |this, cx| {
                if this.inbox_open {
                    this.toggle_notifications(window, cx);
                }
            });
        };

        Some(side_sheet(
            shown,
            &self.inbox_focus,
            self.inbox_open.then_some(dismiss),
            notifications::panel(&self.inbox, &self.inbox_focus, window, cx),
            cx,
        ))
    }

    /// Answers the close button, minimizing instead when set to and the compositor can.
    pub(crate) fn should_close(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) -> bool {
        let close = self.store.read(cx).settings().launcher.close;
        if close == CloseBehaviour::Minimize && window.window_controls().minimize {
            window.minimize_window();
            return false;
        }

        if self.games.read(cx).has_jobs() || self.server_runs(cx) {
            self.request_quit(window, cx);
            return false;
        }

        true
    }

    /// Quits, asking once first when a job would be cancelled or the Local server runs.
    pub(crate) fn request_quit(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        if !self.games.read(cx).has_jobs() {
            if self
                .open_shen
                .server
                .update(cx, |server, cx| server.request_quit(window, cx))
            {
                network::quit_after_unmap(cx);
            }
            return;
        }

        if window.has_active_dialog(cx) {
            window.close_dialog(cx);
        }

        let (games, server) = (self.games.clone(), self.open_shen.server.clone());
        window.open_dialog(cx, move |dialog, _, cx| {
            let (games, server) = (games.clone(), server.clone());
            let quit = PillButton::accent("quit-confirm", t("quit.confirm"))
                .compact()
                .on_click(move |_, window, cx| {
                    window.close_dialog(cx);
                    // The server's exit quits, so a slow save isn't cut short by the job wait.
                    if server.read(cx).is_running() {
                        games.read(cx).cancel_all();
                        server.update(cx, ServerPage::stop_then_quit);
                    } else {
                        quit_after_jobs(games.clone(), cx);
                    }
                });
            let keep = PillButton::standard("quit-keep", t("quit.keep"))
                .on_click(|_, window, cx| window.close_dialog(cx));

            dialog_shell(
                dialog,
                DialogTheme::Informational,
                t("quit.title"),
                text!(t("quit.description")),
                h_flex().gap(tokens::BUTTON_GAP).child(quit).child(keep),
                cx,
            )
        });
    }

    fn server_runs(&self, cx: &App) -> bool {
        self.open_shen.server.read(cx).is_running()
    }

    /// Shows the install, from the band or Ctrl+number.
    fn select_install(&mut self, index: usize, cx: &mut Context<'_, Self>) {
        let Some(id) = self
            .store
            .read(cx)
            .settings()
            .installs
            .get(index)
            .map(|install| install.id.clone())
        else {
            return;
        };

        self.store.update(cx, |store, cx| {
            store.update_settings(|settings| show_install(settings, &id), cx);
        });
    }

    fn on_select_install(
        &mut self,
        action: &SelectInstall,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if !window.has_active_dialog(cx) {
            self.select_install(action.0, cx);
        }
    }

    fn open_launcher_settings(
        &mut self,
        _: &OpenLauncherSettings,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if !window.has_active_dialog(cx) {
            self.navigate(Page::AppSettings, window, cx);
        }
    }

    /// The band's glass blends this in off Home, or the smoke swallows it in dark mode.
    // taste: allow raw-colour, the lint reads `-> Hsla {` as a struct literal
    fn band_lift(&self, cx: &App) -> Hsla {
        if self.page == Page::Launcher {
            transparent_black()
        } else {
            tokens::palette(cx).smoke_lift
        }
    }

    fn render_top_band(&self, window: &mut Window, cx: &mut Context<'_, Self>) -> Stateful<Div> {
        let palette = tokens::palette(cx);
        let lift = self.band_lift(cx);
        let first = self.history.is_empty();
        let label = t("nav.back");
        let press = Press {
            disabled: first,
            ..band_press(label.clone().into(), palette, lift)
        };
        let back = band_button("back", press, Glyph::Back, window, cx)
            .occlude()
            .tooltip(tooltip(label))
            .when(!first, |el| {
                el.on_click(cx.listener(|this, _, _, cx| this.back(cx)))
            })
            .a11y_disabled(first);

        div()
            .id("top-band")
            .tab_index(0)
            .tab_group()
            .absolute()
            .top_0()
            .left_0()
            .right_0()
            .h(tokens::TOP_BAND)
            // Controls occlude the band, or Windows' hit test reads them as caption too.
            .window_control_area(WindowControlArea::Drag)
            .on_mouse_down(MouseButton::Left, |_, window, _| {
                if !window.default_prevented() {
                    window.start_window_move();
                }
            })
            .child(
                div()
                    .absolute()
                    .left(tokens::BAND_INSET)
                    .top(tokens::BAND_INSET)
                    .child(back),
            )
            .child(logo_pill(lift, cx))
            .child(
                h_flex()
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full()
                    .justify_center()
                    .child(div().occlude().child(self.render_selector(cx))),
            )
            .child(
                h_flex()
                    .absolute()
                    .top(tokens::BAND_INSET)
                    .right(tokens::BAND_INSET)
                    .gap(tokens::BELL_GAP)
                    .child(self.render_bell(window, cx))
                    .child(caption_pill(palette, lift, window, cx)),
            )
    }

    /// Collapse's game and region pill: the install on show, then its server mode.
    fn render_selector(&self, cx: &mut Context<'_, Self>) -> SelectorPill {
        let settings = self.store.read(cx).settings();
        let shown = shown_install(settings);
        let selected = shown.and_then(|shown| {
            settings
                .installs
                .iter()
                .position(|install| install.id == shown.id)
        });
        let labels = install_labels(&settings.installs);
        let value =
            selected.map_or_else(|| t("game.genshin").into(), |index| labels[index].clone());
        let shell = cx.entity().downgrade();
        let store = self.store.clone();
        let installs = Segment::new(
            "install",
            t("installs.picker"),
            value,
            labels,
            selected,
            move |index, _, cx| {
                shell
                    .update(cx, |this, cx| this.select_install(index, cx))
                    .ok();
            },
        )
        .tail(move |menu| {
            let store = store.clone();
            menu.separator()
                .item(action_item(t("installs.add").into(), move |_, cx| {
                    store.update(cx, |store, cx| {
                        store.update_launcher(|launcher| launcher.install = None, cx);
                    });
                }))
        });

        let second = match shown {
            Some(install) => self.server_segment(install),
            None => self.region_segment(cx),
        };

        SelectorPill::new(installs, second).lift(self.band_lift(cx))
    }

    fn server_segment(&self, install: &Install) -> Segment {
        let store = self.store.clone();
        let id = install.id.clone();
        let options = ServerMode::ALL
            .map(|mode| server_mode_name(Some(mode)).into())
            .to_vec();

        Segment::new(
            "server-mode",
            t("server_mode.label"),
            server_mode_name(install.server_mode.known().copied()),
            options,
            server_choice(&install.server_mode),
            move |index, _, cx| {
                store.update(cx, |store, cx| {
                    store.update_installs(
                        |installs| {
                            let picked = installs.iter_mut().find(|install| install.id == id);
                            if let Some(install) = picked {
                                install.server_mode = Lenient::Known(ServerMode::ALL[index]);
                            }
                        },
                        cx,
                    );
                });
            },
        )
    }

    /// The region a new install takes, while none is on show.
    fn region_segment(&self, cx: &App) -> Segment {
        let store = self.store.clone();
        let region = selected_region(&self.store.read(cx).settings().launcher);

        Segment::new(
            "region",
            t("add.region"),
            region_name(region),
            Region::ALL
                .map(|region| region_name(region).into())
                .to_vec(),
            Region::ALL.iter().position(|known| *known == region),
            move |index, _, cx| {
                store.update(cx, |store, cx| {
                    store.update_launcher(
                        |launcher| launcher.region = Lenient::Known(Region::ALL[index]),
                        cx,
                    );
                });
            },
        )
    }

    fn render_bell(&self, window: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let palette = tokens::palette(cx);
        let label = t("titlebar.notifications");
        let lift = self.band_lift(cx);
        let fills = if self.inbox_open {
            Fills::solid(palette.toggle_active)
        } else {
            Fills {
                rest: palette.toggle,
                hover: palette.toggle_hover,
                pressed: palette.toggle_pressed,
                disabled: palette.toggle,
            }
        };
        let press = Press {
            fills: fills.lifted(lift),
            focus: Some(self.bell_focus.clone()),
            ..band_press(label.clone().into(), palette, lift)
        };

        press
            .build("bell", window, cx)
            .justify_center()
            .size(tokens::BELL)
            .rounded(tokens::RADIUS_CONTROL)
            .child(
                Icon::new(if self.inbox_open {
                    Glyph::BellOpen
                } else {
                    Glyph::Bell
                })
                .with_size(tokens::ICON_LARGE),
            )
            .relative()
            .occlude()
            .when(self.unread > 0, |el| {
                el.child(
                    div()
                        .absolute()
                        .top(tokens::BADGE_OFFSET)
                        .right(tokens::BADGE_OFFSET)
                        .flex()
                        .items_center()
                        .justify_center()
                        .size(tokens::BADGE)
                        .rounded(tokens::pill(tokens::BADGE))
                        .bg(tokens::accent(cx))
                        .text_color(palette.on_accent)
                        .text_size(tokens::TEXT_BADGE)
                        .font_weight(FontWeight::BOLD)
                        .child(self.unread.min(99).to_string()),
                )
            })
            .tooltip(tooltip(label))
            .aria_expanded(self.inbox_open)
            .on_click(cx.listener(|this, _, window, cx| this.toggle_notifications(window, cx)))
    }

    fn render_rail(&self, cx: &mut Context<'_, Self>) -> NavRail {
        let open = self.nav_open;
        let running = self.server_state == ServerState::Running;
        let item = |page: Page, cx: &mut Context<'_, Self>| {
            NavItem::new(("nav", page as usize), page.glyph(), page.label())
                .when(self.page == page, NavItem::selected)
                .when(open, NavItem::expanded)
                .when(page == Page::Server && running, |item| {
                    item.dot(t("nav.server_running"))
                })
                .on_click(cx.listener(move |this, _, window, cx| this.navigate(page, window, cx)))
        };

        NavRail::new("nav-rail", t("nav.label"))
            .when(open, NavRail::open)
            .on_toggle(
                t("nav.menu"),
                cx.listener(|this, _, _, cx| {
                    this.nav_open = !this.nav_open;
                    cx.notify();
                }),
            )
            .on_dismiss({
                let shell = cx.entity().downgrade();
                move |_, cx| {
                    let _ = shell.update(cx, |this, cx| {
                        this.nav_open = false;
                        cx.notify();
                    });
                }
            })
            .child(item(Page::Launcher, cx))
            .child(NavHeader::new(t("nav.utilities")).when(open, NavHeader::expanded))
            .child(item(Page::GameRepair, cx))
            .child(item(Page::Mods, cx))
            .when(self.shows(Page::Server, cx), |rail| {
                rail.child(NavHeader::new(t("nav.open_shen")).when(open, NavHeader::expanded))
                    .child(item(Page::Server, cx))
                    .child(item(Page::Network, cx))
            })
            .footer(item(Page::GameSettings, cx))
            .footer(item(Page::AppSettings, cx))
    }

    fn render_page(&self, cx: &mut Context<'_, Self>) -> AnyElement {
        let installed = self
            .home
            .as_ref()
            .is_some_and(|home| home.read(cx).holds_game());
        match (self.page, &self.game_settings, &self.repair) {
            (Page::Launcher, ..) => div()
                .size_full()
                .children(self.home.clone())
                .into_any_element(),
            (Page::GameSettings | Page::GameRepair, ..) if !installed => repair::not_installed(cx),
            (Page::GameSettings, Some(page), _) => page.clone().into_any_element(),
            (Page::GameRepair, _, Some(page)) => page.clone().into_any_element(),
            (Page::GameSettings | Page::GameRepair, ..) => repair::not_installed(cx),
            (Page::AppSettings, ..) => div()
                .size_full()
                .children(self.launcher_settings.clone())
                .into_any_element(),
            (Page::Mods, ..) if !self.has_install() => repair::not_installed(cx),
            (Page::Mods, ..) => open_shen_page(self.open_shen.mods.clone()),
            (Page::Server, ..) => open_shen_page(self.open_shen.server.clone()),
            (Page::Network, ..) => open_shen_page(self.open_shen.network.clone()),
        }
    }

    fn has_install(&self) -> bool {
        self.home_key
            .as_ref()
            .is_some_and(|key| key.install.is_some())
    }

    fn render_art(&self, window: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let palette = tokens::palette(cx);
        let away = if self.page == Page::Launcher {
            0_f32
        } else {
            1.
        };
        let zoom = transition(
            "art-zoom",
            away,
            Transition::new(tokens::ART_ZOOM_TIME).ease(tokens::expo_out),
            window,
            cx,
        );
        let smoke = transition(
            "art-smoke",
            away,
            Transition::new(tokens::SMOKE),
            window,
            cx,
        );
        let bleed = -tokens::ART_ZOOM * zoom;

        let backdrop = self.backdrop.read(cx);
        let (leaving, shown, landed) = backdrop.layers();
        let (leaving, shown) = (leaving.cloned(), shown.cloned());
        let (outgoing, incoming) = match landed {
            Some(landed) if !cx.reduce_motion() => backdrop::fade(landed.elapsed()),
            _ => (0., 1.),
        };
        if incoming < 1. || outgoing > 0. {
            window.request_animation_frame();
        }

        let layers = [(leaving, outgoing), (shown, incoming)];
        let layers = layers.into_iter().filter_map(|(layer, opacity)| {
            layer.filter(|_| opacity > 0.).map(|layer| (layer, opacity))
        });
        let mut art = div()
            .absolute()
            .top(bleed)
            .left(bleed)
            .right(bleed)
            .bottom(bleed);
        let mut themes = Vec::new();
        for (Layer { image, theme, .. }, opacity) in layers {
            // An absolute img takes no size from its insets, so the wrapper sizes it.
            art = art.child(
                div()
                    .absolute()
                    .size_full()
                    .opacity(opacity)
                    .child(img(image).size_full().object_fit(ObjectFit::Cover)),
            );
            themes.extend(theme.map(|theme| {
                img(theme)
                    .absolute()
                    .size_full()
                    .object_fit(ObjectFit::Cover)
                    .opacity(opacity * (1. - smoke))
            }));
        }

        div()
            .absolute()
            .size_full()
            .child(art)
            .children(themes)
            .child(
                div()
                    .absolute()
                    .size_full()
                    .bg(palette.smoke)
                    .opacity(smoke),
            )
            .child(self.render_loading(window, cx))
    }

    /// Collapse's "Loading Background Image" toast, top left, while the art isn't ready.
    fn render_loading(&self, window: &mut Window, cx: &mut Context<'_, Self>) -> Div {
        let palette = tokens::palette(cx);
        let backdrop = self.backdrop.read(cx);
        let home = self.home.as_ref().map(|home| home.read(cx));
        let downloading =
            home.is_some_and(|home| home.backgrounds_pending() && home.background().is_none());
        let loading = self.page == Page::Launcher
            && (backdrop.loading() || (downloading && !backdrop.showing_custom()));
        let shown = transition(
            "art-loading",
            if loading { 1_f32 } else { 0. },
            Transition::new(tokens::FADE),
            window,
            cx,
        );
        let label = t("home.loading_background");

        div()
            .absolute()
            .top(tokens::LOADING_TOAST_INSET)
            .left(tokens::LOADING_TOAST_INSET)
            .when(shown > 0., |el| {
                el.child(
                    h_flex()
                        .gap(tokens::BUTTON_GAP)
                        .px(tokens::LOADING_TOAST_PAD.width)
                        .py(tokens::LOADING_TOAST_PAD.height)
                        .rounded(tokens::RADIUS_OVERLAY)
                        .bg(palette.carousel_pips)
                        .shadow(tokens::shadow_z32())
                        .opacity(shown)
                        .text_size(tokens::TEXT_BODY)
                        .child(
                            ProgressCircle::new("art-loading-ring")
                                .loading(true)
                                .color(palette.text)
                                .accessibility_label(label.clone())
                                .size(tokens::LOADING_RING),
                        )
                        .child(Text::new_inaccessible(label.into())),
                )
            })
    }
}

impl Focusable for Shell {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for Shell {
    fn render(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let palette = tokens::palette(cx);
        let mut root = div()
            .id("shell")
            .key_context("Shell")
            .track_focus(&self.focus)
            .on_action(cx.listener(Self::open_launcher_settings))
            .on_action(cx.listener(Self::on_select_install))
            .relative()
            .size_full()
            .overflow_hidden()
            .bg(palette.window)
            .text_color(palette.text)
            .child(self.render_art(window, cx))
            // Page, rail, drawer, then band: each draws over the ones before it.
            .child(
                div()
                    .tab_index(2)
                    .tab_group()
                    .absolute()
                    .top(tokens::TOP_BAND)
                    .left_0()
                    .right_0()
                    .bottom_0()
                    .pl(tokens::NAV_RAIL)
                    .child(self.render_page(cx)),
            )
            .child(
                div()
                    .tab_index(1)
                    .tab_group()
                    .absolute()
                    .top_0()
                    .left_0()
                    .h_full()
                    .child(self.render_rail(cx)),
            )
            .children(self.render_notifications(window, cx))
            .child(self.render_top_band(window, cx));
        root.text_style().font_fallbacks = Some(theme::font_fallbacks());

        root
    }
}

/// One of the Open Shen pages, inside the page margins.
fn open_shen_page(page: impl IntoElement) -> AnyElement {
    div()
        .size_full()
        .pt(tokens::PAGE_MARGIN_TOP)
        .px(tokens::PAGE_MARGIN_X)
        .pb(tokens::PAGE_MARGIN_X)
        .child(page)
        .into_any_element()
}

/// A glyph button that only shows a fill under the pointer, like Collapse's band buttons.
fn band_press(label: SharedString, palette: &tokens::Palette, lift: Hsla) -> Press {
    let clear = transparent_black();
    Press {
        role: Role::Button,
        label,
        fills: Fills {
            rest: clear,
            hover: palette.glass_button_hover,
            pressed: palette.glass_button_pressed,
            disabled: clear,
        }
        .lifted(lift),
        text: Fills::text(palette),
        disabled: false,
        focus: None,
    }
}

fn band_button(
    id: &'static str,
    press: Press,
    glyph: Glyph,
    window: &mut Window,
    cx: &mut App,
) -> Stateful<Div> {
    press
        .build(id, window, cx)
        .justify_center()
        .size(tokens::BELL)
        .rounded(tokens::pill(tokens::BELL))
        .child(Icon::new(glyph).with_size(tokens::ICON))
}

/// The wordmark and version badge, a plain label rather than a button.
fn logo_pill(lift: Hsla, cx: &App) -> impl IntoElement {
    let palette = tokens::palette(cx);

    h_flex()
        .absolute()
        .left(tokens::LOGO_LEFT)
        .top((tokens::TOP_BAND - tokens::LOGO_HEIGHT) / 2.)
        .h(tokens::LOGO_HEIGHT)
        .px(tokens::CONTROL_PAD_X)
        .gap(tokens::BUTTON_GAP)
        .rounded(tokens::RADIUS_CONTROL)
        .bg(palette.glass_button.blend(lift))
        .shadow(tokens::shadow_z8())
        .child(
            div()
                .text_size(tokens::TEXT_BODY)
                .font_weight(FontWeight::BOLD)
                .child(t("app.title")),
        )
        .child(
            div()
                .px(tokens::VERSION_PAD_X)
                .rounded(tokens::RADIUS_BADGE)
                .bg(tokens::accent(cx))
                .text_color(palette.on_accent)
                .text_size(tokens::TEXT_VERSION)
                .font_weight(FontWeight::BOLD)
                .child(env!("CARGO_PKG_VERSION")),
        )
}

/// Minimize and close, joined in one pill like Collapse's caption buttons.
fn caption_pill(
    palette: &tokens::Palette,
    lift: Hsla,
    window: &mut Window,
    cx: &mut Context<'_, Shell>,
) -> impl IntoElement {
    let clear = transparent_black();
    let minimize = Fills {
        rest: clear,
        hover: palette.caption_hover,
        pressed: palette.caption_pressed,
        disabled: clear,
    };
    let close = Fills {
        hover: palette.close_hover,
        pressed: palette.close_pressed,
        ..minimize
    };
    let close_text = Fills {
        hover: palette.close_glyph,
        pressed: palette.close_glyph,
        ..Fills::text(palette)
    };
    let button = |id: &'static str,
                  glyph: Glyph,
                  label: String,
                  fills,
                  text,
                  area,
                  window: &mut Window,
                  cx: &mut App| {
        Press {
            role: Role::Button,
            label: label.clone().into(),
            fills,
            text,
            disabled: false,
            focus: None,
        }
        .build(id, window, cx)
        .justify_center()
        .w(tokens::CAPTION_BUTTON.width)
        .h(tokens::CAPTION_BUTTON.height)
        .child(Icon::new(glyph).with_size(tokens::CAPTION_GLYPH))
        .tooltip(tooltip(label))
        .when(cfg!(windows), |el| el.window_control_area(area))
    };

    h_flex()
        .occlude()
        .rounded(tokens::RADIUS_OVERLAY)
        .overflow_hidden()
        .bg(palette.caption.blend(lift))
        .when(window.window_controls().minimize, |pill| {
            pill.child(
                button(
                    "minimize",
                    Glyph::Minimize,
                    t("titlebar.minimize"),
                    minimize,
                    Fills::text(palette),
                    WindowControlArea::Min,
                    window,
                    cx,
                )
                .rounded_l(tokens::RADIUS_OVERLAY)
                .on_click(|event, window, _| {
                    if caption_click(event) {
                        window.minimize_window();
                    }
                }),
            )
        })
        .child(
            button(
                "close",
                Glyph::CaptionClose,
                t("titlebar.close"),
                close,
                close_text,
                WindowControlArea::Close,
                window,
                cx,
            )
            .rounded_r(tokens::RADIUS_OVERLAY)
            .on_click(cx.listener(|this, event, window, cx| {
                if caption_click(event) && this.should_close(window, cx) {
                    window.remove_window();
                }
            })),
        )
}

/// Should a caption button act on this click?
///
/// On Windows the system handles mouse clicks on its caption areas, so only keys count.
fn caption_click(event: &ClickEvent) -> bool {
    !cfg!(windows) || event.is_keyboard()
}

/// The finished, failed or refused work a notification reports.
fn notification(event: &GamesEvent) -> Notification {
    let text = event_text(event);
    match event {
        GamesEvent::JobEnded { outcome: Outcome::Done, .. } | GamesEvent::Detected { .. } => {
            Notification::success(text)
        }
        GamesEvent::JobEnded { outcome: Outcome::Cancelled, .. } => Notification::info(text),
        GamesEvent::JobEnded { outcome: Outcome::Failed(_), .. }
        | GamesEvent::LaunchFailed { .. }
        | GamesEvent::RemoveFailed { .. }
        | GamesEvent::RelocateFailed { .. }
        | GamesEvent::Leftover { .. } => Notification::error(text),
    }
}

fn event_text(event: &GamesEvent) -> String {
    match event {
        GamesEvent::JobEnded { name, kind, outcome } => {
            let job = kind.label();
            match outcome {
                Outcome::Done => tf("notify.job_done", &[("job", &job), ("name", name)]),
                Outcome::Cancelled => tf("notify.job_cancelled", &[("job", &job), ("name", name)]),
                Outcome::Failed(failure) => tf(
                    "notify.job_failed",
                    &[
                        ("job", &job),
                        ("name", name),
                        ("reason", &job_failure_text(failure)),
                    ],
                ),
            }
        }
        GamesEvent::LaunchFailed { name, error } => tf(
            "notify.launch_failed",
            &[("name", name), ("reason", &launch_error_text(error))],
        ),
        GamesEvent::Detected { added } => tp("notify.detected", *added, &[]),
        GamesEvent::RemoveFailed { name, error: error @ RemoveError::Restore(_) } => tf(
            "notify.remove_kept",
            &[("name", name), ("reason", &remove_error_text(error))],
        ),
        GamesEvent::RemoveFailed { name, error } => tf(
            "notify.remove_failed",
            &[("name", name), ("reason", &remove_error_text(error))],
        ),
        GamesEvent::RelocateFailed { name, error } => tf(
            "notify.relocate_failed",
            &[("name", name), ("reason", &restore_error_text(error))],
        ),
        GamesEvent::Leftover { leftover, .. } => leftover_text(*leftover),
    }
}

fn severity(event: &GamesEvent) -> Severity {
    match event {
        GamesEvent::JobEnded { outcome: Outcome::Failed(_), .. }
        | GamesEvent::LaunchFailed { .. }
        | GamesEvent::RemoveFailed { .. }
        | GamesEvent::RelocateFailed { .. }
        | GamesEvent::Leftover { .. } => Severity::Error,
        GamesEvent::JobEnded { .. } | GamesEvent::Detected { .. } => Severity::Informational,
    }
}

/// The install an event names, for the events the notifications popover keeps.
fn inbox_name(event: &GamesEvent) -> Option<&str> {
    match event {
        GamesEvent::JobEnded { name, .. }
        | GamesEvent::LaunchFailed { name, .. }
        | GamesEvent::RelocateFailed { name, .. } => Some(name),
        GamesEvent::Detected { .. }
        | GamesEvent::RemoveFailed { .. }
        | GamesEvent::Leftover { .. } => None,
    }
}

/// Each install's name, with its folder's name after any name another install shares.
fn install_labels(installs: &[Install]) -> Vec<SharedString> {
    installs
        .iter()
        .map(|install| {
            let shared = installs
                .iter()
                .filter(|other| other.name == install.name)
                .count()
                > 1;
            let folder = install
                .folder
                .file_name()
                .map(|name| name.to_string_lossy());
            match folder.filter(|_| shared) {
                Some(folder) => format!("{} · {folder}", install.name).into(),
                None => install.name.clone().into(),
            }
        })
        .collect()
}

/// The band's item for `mode`, none for a mode this version can't read.
fn server_choice(mode: &Lenient<ServerMode>) -> Option<usize> {
    let mode = mode.known()?;
    ServerMode::ALL.iter().position(|known| known == mode)
}

/// Should a change of the install on show, or of its server mode, leave `page` for Home?
fn leaves_for_home(
    page: Page,
    before: Option<&(InstallId, Lenient<ServerMode>)>,
    after: Option<&(InstallId, Lenient<ServerMode>)>,
) -> bool {
    matches!(page, Page::Server | Page::Network) && before != after
}

/// The install on show and its server mode, for spotting a change of either.
fn mode_key(settings: &Settings) -> Option<(InstallId, Lenient<ServerMode>)> {
    shown_install(settings).map(|install| (install.id.clone(), install.server_mode.clone()))
}

/// Server and Network show with no installs, in Local server mode, or while the server runs.
fn shows_server(settings: &Settings, server: ServerState) -> bool {
    server == ServerState::Running
        || settings.installs.is_empty()
        || shown_install(settings)
            .is_some_and(|install| install.server_mode == Lenient::Known(ServerMode::LocalServer))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn install(server_mode: ServerMode) -> Install {
        Install {
            server_mode: Lenient::Known(server_mode),
            ..Install::default()
        }
    }

    #[test]
    fn installs_sharing_a_name_are_told_apart_by_their_folder() {
        let named = |name: &str, folder: &str| Install {
            name: name.to_owned(),
            folder: PathBuf::from(folder),
            ..Install::default()
        };
        let installs = [
            named("Genshin Impact (Global)", "/games/global"),
            named("Genshin Impact (Global)", "/games/global-2"),
            named("Testing", "/games/cn"),
        ];

        assert_eq!(
            install_labels(&installs),
            [
                "Genshin Impact (Global) · global",
                "Genshin Impact (Global) · global-2",
                "Testing",
            ]
        );
    }

    #[test]
    fn a_mode_change_sends_only_the_server_pages_home() {
        let local = Some((
            InstallId("global-1".to_owned()),
            Lenient::Known(ServerMode::LocalServer),
        ));
        let official = Some((
            InstallId("global-1".to_owned()),
            Lenient::Known(ServerMode::Official),
        ));
        let other = Some((
            InstallId("global-2".to_owned()),
            Lenient::Known(ServerMode::LocalServer),
        ));

        assert!(
            leaves_for_home(Page::Server, local.as_ref(), official.as_ref()),
            "server page, mode changed"
        );
        assert!(
            leaves_for_home(Page::Network, local.as_ref(), official.as_ref()),
            "network page, mode changed"
        );
        assert!(
            leaves_for_home(Page::Server, local.as_ref(), other.as_ref()),
            "another install on show"
        );
        assert!(
            !leaves_for_home(Page::Server, local.as_ref(), local.as_ref()),
            "nothing changed"
        );
        assert!(
            !leaves_for_home(Page::Mods, local.as_ref(), official.as_ref()),
            "mods follows every mode"
        );
        assert!(
            !leaves_for_home(Page::GameSettings, local.as_ref(), official.as_ref()),
            "game settings"
        );
    }

    #[test]
    fn server_and_network_show_with_no_installs_in_local_server_mode_or_while_it_runs() {
        let showing = |mode: ServerMode, shown: bool| {
            let install = install(mode);
            let mut settings = Settings::default();
            if shown {
                settings.launcher.install = Some(install.id.clone());
            }
            settings.installs.push(install);
            settings
        };
        let none = Settings::default();
        let local = showing(ServerMode::LocalServer, true);
        let official = showing(ServerMode::Official, true);
        let adding = showing(ServerMode::LocalServer, false);

        assert!(shows_server(&none, ServerState::Stopped), "no installs");
        assert!(shows_server(&local, ServerState::Stopped), "local server");
        assert!(!shows_server(&official, ServerState::Stopped), "official");
        assert!(
            !shows_server(&adding, ServerState::Stopped),
            "installs listed, adding another"
        );
        assert!(
            shows_server(&official, ServerState::Running),
            "the server runs"
        );
        assert!(
            shows_server(&adding, ServerState::Running),
            "the server runs, adding an install"
        );
    }

    #[test]
    fn each_pickable_server_mode_is_one_band_item_and_the_rest_are_none() {
        for (index, mode) in ServerMode::ALL.into_iter().enumerate() {
            assert_eq!(
                server_choice(&Lenient::Known(mode)),
                Some(index),
                "{mode:?}"
            );
        }

        let unknown = serde_json::from_str("\"lan_party\"").expect("any string");
        assert_eq!(server_choice(&unknown), None, "unknown");
    }
}
