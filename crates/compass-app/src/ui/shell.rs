//! The window's one view: title bar with page tabs, the install switcher and the focus pane.

use std::collections::HashSet;
use std::time::{Duration, Instant};

use compass_core::openshen::ServerMode;
use compass_core::settings::{Appearance, CloseBehaviour, Install, InstallId, Launcher, Lenient};
use gpui_kit::component::badge::Badge;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::empty::{Empty, EmptyContent, EmptyDescription, EmptyHeader, EmptyTitle};
use gpui_kit::component::notification::Notification;
use gpui_kit::component::popover::Popover;
use gpui_kit::component::tab::{Tab, TabBar};
use gpui_kit::component::{
    ActiveTheme as _, IconName, Selectable as _, Sizable as _, TitleBar, WindowExt as _, h_flex,
    v_flex,
};
use gpui_kit::prelude::*;
use gpui_kit::{
    Action, AnyElement, App, Div, Entity, FocusHandle, Focusable, FontWeight, Role, SharedString,
    Subscription, Task, Text, Window, div, rems, text,
};
use tokio::sync::mpsc;
use tracing::info;

use super::errors::{job_failure_text, launch_error_text, remove_error_text};
use super::home::Home;
use super::launcher_settings::LauncherSettings;
use super::network::{self, NetworkPage};
use super::notifications::{Inbox, age_text};
use super::server::ServerPage;
use super::{add_install, theme};
use crate::games::{Games, GamesEvent, Outcome};
use crate::i18n::{t, tf, tp};
use crate::runtime::{self, RuntimeTask};
use crate::store::{SaveFailed, SettingsStore};

/// Below this window width, in rem, the switcher folds to an icon rail.
const RAIL_BELOW_REM: f32 = 64.;
const SWITCHER_REM: f32 = 12.;
const SWITCHER_MIN_REM: f32 = 10.;
const SWITCHER_MAX_REM: f32 = 14.;
const RAIL_REM: f32 = 3.5;
const NOTIFICATIONS_PANEL_REM: f32 = 16.;
const NOTIFICATIONS_LIST_REM: f32 = 20.;
const FOCUS_PANE_MIN_REM: f32 = 40.;
const SETTINGS_DIALOG_REM: f32 = 36.;

gpui_kit::actions!(compass, [OpenLauncherSettings, Quit]);

/// How long quitting waits for cancelled jobs to stop.
const QUIT_WAIT: Duration = Duration::from_secs(5);
const QUIT_POLL: Duration = Duration::from_millis(100);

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

/// Picks the install at this position in the switcher, where `Ctrl+1` is 0.
#[derive(Clone, Debug, PartialEq, Action)]
#[action(namespace = compass, no_json)]
pub(crate) struct SelectInstall(pub(crate) usize);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SwitcherWidth {
    Column,
    Rail,
}

impl SwitcherWidth {
    fn for_window(window: &Window) -> Self {
        if window.viewport_size().width < window.rem_size() * RAIL_BELOW_REM {
            Self::Rail
        } else {
            Self::Column
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Page {
    Home,
    Server,
    Network,
    Mods,
    GameSettings,
}

impl Page {
    /// The tabs for `install`: Server and Network for the Local server mode, or while it runs.
    fn for_install(install: Option<&Install>, server_install: Option<&InstallId>) -> Vec<Self> {
        let local = install.is_some_and(|install| {
            runs_local_server(install) || server_install == Some(&install.id)
        });
        [
            Self::Home,
            Self::Server,
            Self::Network,
            Self::Mods,
            Self::GameSettings,
        ]
        .into_iter()
        .filter(|page| !matches!(page, Self::Server | Self::Network) || local)
        .collect()
    }

    fn label(self) -> String {
        match self {
            Self::Home => t("page.home"),
            Self::Server => t("page.server"),
            Self::Network => t("page.network"),
            Self::Mods => t("page.mods"),
            Self::GameSettings => t("page.game_settings"),
        }
    }
}

pub(crate) struct Shell {
    store: Entity<SettingsStore>,
    games: Entity<Games>,
    inbox: Entity<Inbox>,
    home: Option<Entity<Home>>,
    selected: Option<usize>,
    page: Page,
    server: Entity<ServerPage>,
    network: Entity<NetworkPage>,
    /// The install whose server runs, kept so the shell redraws only when it changes.
    server_install: Option<InstallId>,
    focus: FocusHandle,
    /// The launcher settings the window was last drawn with.
    applied: Launcher,
    install_count: usize,
    /// Installs whose folder was gone at the last look.
    missing: HashSet<InstallId>,
    folder_check: Option<Task<()>>,
    _subscriptions: Vec<Subscription>,
    _show: Task<()>,
    _listener: RuntimeTask<()>,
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

        let subscriptions = vec![
            cx.observe_in(&store, window, |this, store, window, cx| {
                let launcher = store.read(cx).settings().launcher.clone();
                if super::look_changed(&this.applied, &launcher) {
                    super::apply_launcher(&launcher, window, cx);
                }

                this.applied = launcher;
                this.follow_installs(store.read(cx).settings().installs.len(), window, cx);
                this.check_folders(cx);
                cx.notify();
            }),
            cx.subscribe_in(&games, window, |this, _, event: &GamesEvent, window, cx| {
                window.push_notification(notification(event), cx);
                if let Some(name) = inbox_name(event) {
                    let text = event_text(event);
                    this.inbox.update(cx, |inbox, cx| {
                        inbox.push(Instant::now(), name.to_owned(), text);
                        cx.notify();
                    });
                }
            }),
            cx.observe(&games, |_, _, cx| cx.notify()),
            cx.subscribe_in(&store, window, |_, _, _: &SaveFailed, window, cx| {
                let message = Notification::error(t("settings.save_failed"));
                window.push_notification(message, cx);
            }),
            cx.observe_window_appearance(window, |this, window, cx| {
                let launcher = this.store.read(cx).settings().launcher.clone();
                if launcher.appearance == Appearance::System {
                    theme::apply(&launcher, window, cx);
                }
            }),
            cx.observe_window_activation(window, |this, _, cx| {
                gpui_kit::base::apply_system_reduce_motion(cx);
                this.check_folders(cx);
                cx.notify();
            }),
        ];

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

        let settings = store.read(cx).settings();
        let selected = (!settings.installs.is_empty()).then_some(0);
        let applied = settings.launcher.clone();
        let install_count = settings.installs.len();
        let first_install = settings.installs.first().map(|install| install.id.clone());
        let server = cx.new(|cx| ServerPage::new(store.clone(), first_install, cx));
        let network = cx.new(|cx| NetworkPage::new(store.clone(), server.clone(), window, cx));
        let mut subscriptions = subscriptions;
        subscriptions.push(cx.observe(&server, |this, server, cx| {
            let running = server.read(cx).running_install().cloned();
            if running != this.server_install {
                this.server_install = running;
                cx.notify();
            }
        }));

        let mut shell = Self {
            store,
            games,
            inbox: cx.new(|_| Inbox::default()),
            home: None,
            selected,
            page: Page::Home,
            server,
            network,
            server_install: None,
            focus,
            applied,
            missing: HashSet::new(),
            folder_check: None,
            _subscriptions: subscriptions,
            _show: show,
            _listener: listener,
            install_count,
        };
        shell.sync_home(window, cx);
        shell.check_folders(cx);

        shell
    }

    /// Selects a newly added install, keeps the selection in range after a removal.
    fn follow_installs(&mut self, count: usize, window: &mut Window, cx: &mut Context<'_, Self>) {
        self.selected = follow_selection(self.selected, self.install_count, count);
        self.install_count = count;

        let installs = &self.store.read(cx).settings().installs;
        let id = self
            .selected
            .and_then(|index| installs.get(index))
            .map(|install| install.id.clone());
        self.server
            .update(cx, |server, _| server.select_install(id));
        self.sync_home(window, cx);
    }

    /// Rebuilds Home when the selected install or the language changed.
    fn sync_home(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let settings = self.store.read(cx).settings();
        let Some(install) = self
            .selected
            .and_then(|index| settings.installs.get(index))
            .cloned()
        else {
            self.home = None;
            return;
        };

        let language = settings.launcher.language.parse().unwrap_or_default();
        let current = self.home.as_ref().map(|home| {
            let home = home.read(cx);
            (home.install_id().clone(), home.language())
        });
        if current == Some((install.id.clone(), language)) {
            return;
        }

        let (store, games) = (self.store.clone(), self.games.clone());
        self.home = Some(cx.new(|cx| Home::new(&install, store, games, window, cx)));
    }

    /// Looks for the installs whose folder is gone, off the UI thread.
    fn check_folders(&mut self, cx: &mut Context<'_, Self>) {
        let folders: Vec<_> = self
            .store
            .read(cx)
            .settings()
            .installs
            .iter()
            .map(|install| (install.id.clone(), install.folder.clone()))
            .collect();
        let gone = cx.background_spawn(async move {
            folders
                .into_iter()
                .filter(|(_, folder)| matches!(folder.try_exists(), Ok(false)))
                .map(|(id, _)| id)
                .collect::<HashSet<_>>()
        });

        self.folder_check = Some(cx.spawn(async move |this, cx| {
            let gone = gone.await;
            this.update(cx, |shell, cx| {
                if shell.missing != gone {
                    shell.missing = gone;
                    cx.notify();
                }
            })
            .ok();
        }));
    }

    fn open_add_install(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        add_install::open(self.store.clone(), self.games.clone(), window, cx);
    }

    /// Answers the close button, minimizing instead when the launcher is set to.
    pub(crate) fn should_close(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) -> bool {
        match self.store.read(cx).settings().launcher.close {
            CloseBehaviour::Quit if self.games.read(cx).has_jobs() || self.server_runs(cx) => {
                self.request_quit(window, cx);
                false
            }
            CloseBehaviour::Quit => true,
            CloseBehaviour::Minimize => {
                window.minimize_window();
                false
            }
        }
    }

    /// Quits, asking once first when a job would be cancelled or the Local server runs.
    pub(crate) fn request_quit(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        if !self.games.read(cx).has_jobs() {
            if self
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

        let (games, server) = (self.games.clone(), self.server.clone());
        let description = if self.server_runs(cx) {
            t("quit.description_server")
        } else {
            t("quit.description")
        };
        window.open_alert_dialog(cx, move |alert, _, _| {
            let (games, server) = (games.clone(), server.clone());
            alert
                .title(t("quit.title"))
                .description(description.clone())
                .ok_text(t("quit.confirm"))
                .cancel_text(t("quit.keep"))
                .show_cancel(true)
                .on_ok(move |_, _, cx| {
                    // The server's exit quits, so a slow save isn't cut short by the job wait.
                    if server.read(cx).running_install().is_some() {
                        games.read(cx).cancel_all();
                        server.update(cx, ServerPage::stop_then_quit);
                    } else {
                        quit_after_jobs(games.clone(), cx);
                    }
                    true
                })
        });
    }

    fn server_runs(&self, cx: &App) -> bool {
        self.server.read(cx).running_install().is_some()
    }

    fn select_install(
        &mut self,
        action: &SelectInstall,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let installs = &self.store.read(cx).settings().installs;
        let Some(install) = installs.get(action.0) else {
            return;
        };

        let id = install.id.clone();
        if !Page::for_install(Some(install), self.server_install.as_ref()).contains(&self.page) {
            self.page = Page::Home;
        }

        self.selected = Some(action.0);
        self.server
            .update(cx, |server, _| server.select_install(Some(id)));
        self.sync_home(window, cx);
        cx.notify();
    }

    fn open_launcher_settings(
        &mut self,
        _: &OpenLauncherSettings,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if window.has_active_dialog(cx) {
            return;
        }

        let store = self.store.clone();
        let panel = cx.new(|cx| LauncherSettings::new(store, window, cx));
        let width = window.rem_size() * SETTINGS_DIALOG_REM;
        window.open_dialog(cx, move |dialog, _, _| {
            let quit = Button::new("quit")
                .label(t("settings.quit"))
                .on_click(|_, window, cx| window.dispatch_action(Box::new(Quit), cx));

            dialog
                .title(t("settings.title"))
                .w(width)
                .child(panel.clone())
                .footer(h_flex().w_full().justify_end().child(quit))
        });
    }

    fn render_title_bar(
        &self,
        width: SwitcherWidth,
        window: &Window,
        cx: &mut Context<'_, Self>,
    ) -> TitleBar {
        let server_chip = self.render_server_chip(cx);
        let theme = cx.theme();
        let title_color = if window.is_window_active() {
            theme.foreground
        } else {
            theme.muted_foreground
        };

        let has_installs = self.selected.is_some();
        let rail = width == SwitcherWidth::Rail;
        let leading = if rail { RAIL_REM } else { SWITCHER_REM };
        let installs = &self.store.read(cx).settings().installs;
        let selected = self.selected.and_then(|index| installs.get(index));
        let pages = Page::for_install(selected, self.server_install.as_ref());
        let page_index = pages
            .iter()
            .position(|page| *page == self.page)
            .unwrap_or(0);

        TitleBar::new()
            .child(
                h_flex()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .items_center()
                    .child(
                        div()
                            .w(rems(leading))
                            .flex_shrink_0()
                            .text_sm()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(title_color)
                            .when(!rail, |el| el.child(text!(t("app.title")))),
                    )
                    .when(has_installs, |el| {
                        el.child(
                            TabBar::new("pages")
                                .underline()
                                .selected_index(page_index)
                                .children(pages.iter().map(|page| Tab::new().label(page.label())))
                                .on_click(cx.listener(move |this, index: &usize, window, cx| {
                                    let Some(page) = pages.get(*index) else {
                                        return;
                                    };

                                    this.page = *page;
                                    if this.page == Page::Server {
                                        this.server
                                            .update(cx, |server, cx| server.focus(window, cx));
                                    }
                                    if this.page == Page::Network {
                                        this.network.update(cx, NetworkPage::shown);
                                    }
                                    cx.notify();
                                })),
                        )
                    }),
            )
            .child(
                h_flex()
                    .gap_1()
                    .pr_2()
                    .children(server_chip)
                    .child(
                        Popover::new("notifications")
                            .trigger(
                                Button::new("notifications-button")
                                    .ghost()
                                    .small()
                                    .icon(IconName::Bell)
                                    .accessibility_label(t("titlebar.notifications"))
                                    .tooltip(t("titlebar.notifications")),
                            )
                            .content({
                                let inbox = self.inbox.clone();
                                move |_, _, cx| notifications_panel(&inbox, cx)
                            }),
                    )
                    .child(
                        Button::new("launcher-settings-button")
                            .ghost()
                            .small()
                            .icon(IconName::Settings)
                            .accessibility_label(t("titlebar.launcher_settings"))
                            .tooltip(t("titlebar.launcher_settings"))
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.open_launcher_settings(&OpenLauncherSettings, window, cx);
                            })),
                    ),
            )
    }

    /// Leads back to the running server's page from any other install.
    fn render_server_chip(&self, cx: &mut Context<'_, Self>) -> Option<Button> {
        let running = self.server_install.as_ref()?;
        let installs = &self.store.read(cx).settings().installs;
        let selected = self.selected.and_then(|index| installs.get(index));
        if selected.is_some_and(|install| &install.id == running) {
            return None;
        }

        let index = installs.iter().position(|install| &install.id == running)?;
        let tooltip = tf(
            "titlebar.server_running_tooltip",
            &[("install", &installs[index].name)],
        );
        let chip = Button::new("server-running")
            .ghost()
            .small()
            .icon(IconName::SquareTerminal)
            .label(t("titlebar.server_running"))
            .tooltip(tooltip)
            .on_click(cx.listener(move |this, _, window, cx| {
                this.select_install(&SelectInstall(index), window, cx);
                this.page = Page::Server;
                this.server
                    .update(cx, |server, cx| server.focus(window, cx));
            }));

        Some(chip)
    }

    fn render_switcher(
        &self,
        installs: &[Install],
        width: SwitcherWidth,
        cx: &mut Context<'_, Self>,
    ) -> Div {
        let rail = width == SwitcherWidth::Rail;
        let theme = cx.theme();
        let column = v_flex()
            .flex_shrink_0()
            .h_full()
            .gap_1()
            .p_2()
            .bg(theme.sidebar)
            .border_r_1()
            .border_color(theme.sidebar_border)
            .map(|el| {
                if rail {
                    el.w(rems(RAIL_REM)).items_center()
                } else {
                    el.w(rems(SWITCHER_REM))
                        .min_w(rems(SWITCHER_MIN_REM))
                        .max_w(rems(SWITCHER_MAX_REM))
                }
            });

        let detecting = self.games.read(cx).is_detecting();
        let action = |id: &'static str, icon: IconName, label: String| {
            let button = Button::new(id).ghost().icon(icon).tooltip(label.clone());
            if rail {
                button.accessibility_label(label)
            } else {
                button.label(label).w_full()
            }
        };
        let add = action("switcher-add-install", IconName::Plus, t("installs.add"))
            .on_click(cx.listener(|this, _, window, cx| this.open_add_install(window, cx)));

        if installs.is_empty() {
            let detect = action(
                "switcher-detect-installs",
                IconName::Search,
                t("installs.detect"),
            )
            .loading(detecting)
            .on_click(cx.listener(|this, _, _, cx| {
                this.games.update(cx, Games::detect);
            }));

            return column.child(add).child(detect);
        }

        column
            .children(installs.iter().enumerate().map(|(index, install)| {
                let selected = self.selected == Some(index);
                let initial: String = install.name.chars().take(1).collect();
                let missing = self.missing.contains(&install.id);
                let name = if missing {
                    tf("installs.folder_gone", &[("name", &install.name)])
                } else {
                    install.name.clone()
                };
                let tile = Button::new(SharedString::from(format!("install-{}", install.id.0)))
                    .ghost()
                    .selected(selected)
                    .toggled(selected)
                    .tooltip(name.clone())
                    .accessibility_label(name)
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.select_install(&SelectInstall(index), window, cx);
                    }));
                let tile = if rail {
                    tile.label(initial)
                } else {
                    tile.label(install.name.clone()).w_full()
                };

                if missing {
                    Badge::new()
                        .icon(IconName::TriangleAlert)
                        .color(theme.warning)
                        .child(tile)
                        .into_any_element()
                } else {
                    tile.into_any_element()
                }
            }))
            .child(div().flex_1())
            .child(add)
    }

    fn render_focus_pane(&self, cx: &mut Context<'_, Self>) -> Div {
        let pane = v_flex().flex_1().min_w(rems(FOCUS_PANE_MIN_REM)).h_full();
        let Some(home) = self.home.clone() else {
            return pane.p_4().child(no_installs(cx, &self.games));
        };

        match self.page {
            Page::Home => pane.child(home),
            Page::Server => pane.p_4().child(self.server.clone()),
            Page::Network => pane.p_4().child(self.network.clone()),
            Page::Mods => pane
                .p_4()
                .child(placeholder_page(Page::Mods, t("mods.unavailable"), cx)),
            Page::GameSettings => pane.p_4().child(placeholder_page(
                Page::GameSettings,
                t("game_settings.unavailable"),
                cx,
            )),
        }
    }
}

impl Focusable for Shell {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for Shell {
    fn render(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let width = SwitcherWidth::for_window(window);
        let installs = self.store.read(cx).settings().installs.clone();

        let mut root = v_flex()
            .id("shell")
            .key_context("Shell")
            .track_focus(&self.focus)
            .on_action(cx.listener(Self::select_install))
            .on_action(cx.listener(Self::open_launcher_settings))
            .size_full()
            .bg(cx.theme().background)
            .child(self.render_title_bar(width, window, cx))
            .child(
                h_flex()
                    .flex_1()
                    .min_h_0()
                    .child(self.render_switcher(&installs, width, cx))
                    .child(self.render_focus_pane(cx)),
            );
        root.text_style().font_fallbacks = Some(theme::font_fallbacks());

        root
    }
}

fn no_installs(cx: &mut Context<'_, Shell>, games: &Entity<Games>) -> impl IntoElement {
    let detecting = games.read(cx).is_detecting();
    let title = t("installs.empty_title");
    let description = t("installs.empty_description");

    div()
        .id("no-installs")
        .role(Role::Status)
        .flex()
        .size_full()
        .child(
            Empty::new()
                .header(
                    EmptyHeader::new()
                        .title(EmptyTitle::new().child(text!(title)))
                        .description(EmptyDescription::new().child(text!(description))),
                )
                .content(
                    EmptyContent::new().child(
                        h_flex()
                            .gap_2()
                            .child(
                                Button::new("detect-installs")
                                    .primary()
                                    .icon(IconName::Search)
                                    .label(t("installs.detect"))
                                    .loading(detecting)
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.games.update(cx, Games::detect);
                                    })),
                            )
                            .child(
                                Button::new("download-install")
                                    .label(t("installs.download"))
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.open_add_install(window, cx);
                                    })),
                            ),
                    ),
                ),
        )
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
        | GamesEvent::RemoveFailed { .. } => Notification::error(text),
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
        GamesEvent::Detected { added: 0 } => t("notify.detected_none"),
        GamesEvent::Detected { added } => tp("notify.detected", *added, &[]),
        GamesEvent::RemoveFailed { name, error } => tf(
            "notify.remove_failed",
            &[("name", name), ("reason", &remove_error_text(error))],
        ),
    }
}

/// The install an event names, for the events the notifications popover keeps.
fn inbox_name(event: &GamesEvent) -> Option<&str> {
    match event {
        GamesEvent::JobEnded { name, .. } | GamesEvent::LaunchFailed { name, .. } => Some(name),
        GamesEvent::Detected { .. } | GamesEvent::RemoveFailed { .. } => None,
    }
}

fn notifications_panel(inbox: &Entity<Inbox>, cx: &App) -> AnyElement {
    let theme = cx.theme();
    let panel = v_flex().w(rems(NOTIFICATIONS_PANEL_REM)).gap_2();
    if inbox.read(cx).is_empty() {
        return panel
            .child(
                div()
                    .text_sm()
                    .text_color(theme.muted_foreground)
                    .child(text!(t("notifications.empty"))),
            )
            .into_any_element();
    }

    let rows = inbox.read(cx).entries().map(|entry| {
        let age = age_text(entry.at.elapsed());
        let label = tf(
            "notifications.entry",
            &[("text", &entry.text), ("age", &age)],
        );

        v_flex()
            .id(("notification", entry.id))
            .role(Role::ListItem)
            .aria_label(label)
            .gap_1()
            .child(
                h_flex()
                    .justify_between()
                    .gap_2()
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .text_sm()
                            .font_weight(FontWeight::MEDIUM)
                            .child(Text::new_inaccessible(entry.name.clone().into())),
                    )
                    .child(
                        div()
                            .flex_shrink_0()
                            .text_xs()
                            .text_color(theme.muted_foreground)
                            .child(Text::new_inaccessible(age.into())),
                    ),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .child(Text::new_inaccessible(entry.text.clone().into())),
            )
    });
    let clear = Button::new("notifications-clear")
        .ghost()
        .small()
        .label(t("notifications.clear_all"))
        .on_click({
            let inbox = inbox.clone();
            move |_, _, cx| {
                inbox.update(cx, |inbox, cx| {
                    inbox.clear();
                    cx.notify();
                });
            }
        });

    panel
        .child(
            v_flex()
                .id("notification-list")
                .role(Role::List)
                .aria_label(t("notifications.list"))
                .max_h(rems(NOTIFICATIONS_LIST_REM))
                .overflow_y_scroll()
                .gap_3()
                .children(rows),
        )
        .child(h_flex().justify_end().child(clear))
        .into_any_element()
}

fn runs_local_server(install: &Install) -> bool {
    install.server_mode == Lenient::Known(ServerMode::LocalServer)
}

/// The selection once the switcher goes from `before` installs to `count`.
fn follow_selection(selected: Option<usize>, before: usize, count: usize) -> Option<usize> {
    let last = count.checked_sub(1)?;
    if count > before || selected.is_none_or(|index| index > last) {
        return Some(last);
    }

    selected
}

fn placeholder_page(page: Page, body: String, cx: &App) -> impl IntoElement {
    let theme = cx.theme();
    let title = page.label();

    v_flex()
        .gap_2()
        .child(
            div()
                .id("page-title")
                .role(Role::Heading)
                .aria_level(1)
                .aria_label(title.clone())
                .text_xl()
                .font_family(theme::DISPLAY_FONT)
                .font_weight(FontWeight::BOLD)
                .child(title),
        )
        .child(
            div()
                .text_sm()
                .text_color(theme.muted_foreground)
                .child(text!(body)),
        )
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
    fn the_server_tab_shows_only_for_the_local_server_mode() {
        let with_server = vec![
            Page::Home,
            Page::Server,
            Page::Network,
            Page::Mods,
            Page::GameSettings,
        ];
        let without = vec![Page::Home, Page::Mods, Page::GameSettings];

        assert_eq!(
            Page::for_install(Some(&install(ServerMode::LocalServer)), None),
            with_server,
            "local server"
        );
        assert_eq!(
            Page::for_install(Some(&install(ServerMode::Official)), None),
            without,
            "official"
        );
        assert_eq!(Page::for_install(None, None), without, "no install");
    }

    #[test]
    fn the_server_tab_stays_for_the_install_whose_server_runs() {
        let switched = install(ServerMode::Official);
        let with_server = vec![
            Page::Home,
            Page::Server,
            Page::Network,
            Page::Mods,
            Page::GameSettings,
        ];

        let pages = Page::for_install(Some(&switched), Some(&switched.id));
        let elsewhere = Page::for_install(Some(&switched), Some(&InstallId("other".to_owned())));

        assert_eq!(pages, with_server, "mode changed while running");
        assert!(
            !elsewhere.contains(&Page::Server) && !elsewhere.contains(&Page::Network),
            "another install's server"
        );
    }

    #[test]
    fn the_selection_follows_a_new_install_and_stays_in_range_after_a_removal() {
        assert_eq!(follow_selection(None, 0, 1), Some(0), "first install");
        assert_eq!(follow_selection(Some(0), 2, 3), Some(2), "added");
        assert_eq!(follow_selection(Some(1), 2, 2), Some(1), "renamed");
        assert_eq!(follow_selection(Some(0), 3, 2), Some(0), "another removed");
        assert_eq!(follow_selection(Some(2), 3, 2), Some(1), "selected removed");
        assert_eq!(follow_selection(Some(0), 1, 0), None, "none left");
    }
}
