//! The window's one view: title bar with page tabs, the region select and the focus pane.

use std::time::{Duration, Instant};

use compass_core::hyp::Region;
use compass_core::settings::{Appearance, CloseBehaviour, Launcher, Lenient};
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::empty::{Empty, EmptyContent, EmptyDescription, EmptyHeader, EmptyTitle};
use gpui_kit::component::notification::Notification;
use gpui_kit::component::popover::Popover;
use gpui_kit::component::select::{Select, SelectEvent, SelectState};
use gpui_kit::component::tab::{Tab, TabBar};
use gpui_kit::component::{
    ActiveTheme as _, IconName, IndexPath, Sizable as _, TitleBar, WindowExt as _, h_flex, v_flex,
};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, Div, Entity, FocusHandle, Focusable, FontWeight, Role, SharedString,
    Subscription, Task, Text, Window, div, rems, text,
};
use tokio::sync::mpsc;
use tracing::info;

use super::errors::{job_failure_text, launch_error_text, remove_error_text};
use super::game_settings::GameSettingsPage;
use super::home::Home;
use super::launcher_settings::LauncherSettings;
use super::notifications::{Inbox, age_text};
use super::{add_install, theme};
use crate::games::{Games, GamesEvent, Outcome, region_install, region_name, selected_region};
use crate::i18n::{t, tf, tp};
use crate::runtime::{self, RuntimeTask};
use crate::store::{SaveFailed, SettingsStore};

const REGION_PANE_REM: f32 = 12.;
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

        cx.update(|cx| cx.quit());
    })
    .detach();
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Page {
    Home,
    GameSettings,
}

impl Page {
    const ALL: [Self; 2] = [Self::Home, Self::GameSettings];

    fn label(self) -> String {
        match self {
            Self::Home => t("page.home"),
            Self::GameSettings => t("page.game_settings"),
        }
    }
}

pub(crate) struct Shell {
    store: Entity<SettingsStore>,
    games: Entity<Games>,
    inbox: Entity<Inbox>,
    home: Option<Entity<Home>>,
    game_settings: Option<Entity<GameSettingsPage>>,
    /// The region the select shows, so other saves leave an open select alone.
    region: Region,
    region_select: Entity<SelectState<Vec<SharedString>>>,
    page: Page,
    focus: FocusHandle,
    /// The launcher settings the window was last drawn with.
    applied: Launcher,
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

                let relabel = this.applied.language != launcher.language;
                this.applied = launcher;
                if relabel {
                    this.relabel_region_select(window, cx);
                }

                this.sync_region_select(window, cx);
                this.sync_home(window, cx);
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
            cx.observe_window_activation(window, |_, _, cx| {
                gpui_kit::base::apply_system_reduce_motion(cx);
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

        let applied = store.read(cx).settings().launcher.clone();
        let region = selected_region(&applied);
        let region_select =
            cx.new(|cx| SelectState::new(region_names(), region_index(region), window, cx));
        let mut subscriptions = subscriptions;
        subscriptions.push(cx.subscribe(&region_select, |this, _, event, cx| {
            let SelectEvent::Confirm(Some(name)) = event else {
                return;
            };

            let Some(region) = Region::ALL
                .into_iter()
                .find(|region| region_name(*region) == name.as_ref())
            else {
                return;
            };

            this.store.update(cx, |store, cx| {
                store.update_launcher(|launcher| launcher.region = Lenient::Known(region), cx);
            });
        }));

        let mut shell = Self {
            store,
            games,
            inbox: cx.new(|_| Inbox::default()),
            home: None,
            game_settings: None,
            region,
            region_select,
            page: Page::Home,
            focus,
            applied,
            _subscriptions: subscriptions,
            _show: show,
            _listener: listener,
        };
        shell.sync_home(window, cx);

        shell
    }

    fn relabel_region_select(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let region = self.region;
        self.region_select.update(cx, |select, cx| {
            select.set_items(region_names(), window, cx);
            select.set_selected_index(region_index(region), window, cx);
        });
    }

    /// Points the select at the saved region when it changed.
    fn sync_region_select(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let region = selected_region(&self.store.read(cx).settings().launcher);
        if region == self.region {
            return;
        }

        self.region = region;
        self.region_select.update(cx, |select, cx| {
            select.set_selected_index(region_index(region), window, cx);
        });
    }

    /// Rebuilds Home and Game settings when the region's install or the language changed.
    fn sync_home(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let settings = self.store.read(cx).settings();
        let region = selected_region(&settings.launcher);
        let Some(install) = region_install(&settings.installs, region).cloned() else {
            self.home = None;
            self.game_settings = None;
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
        let page = cx.new(|cx| GameSettingsPage::new(&install, &store, games.clone(), window, cx));
        self.game_settings = Some(page);
        self.home = Some(cx.new(|cx| Home::new(&install, store, games, window, cx)));
    }

    fn open_add_install(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        add_install::open(self.store.clone(), self.games.clone(), window, cx);
    }

    /// Answers the close button, minimizing instead when the launcher is set to.
    pub(crate) fn should_close(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) -> bool {
        match self.store.read(cx).settings().launcher.close {
            CloseBehaviour::Quit if self.games.read(cx).has_jobs() => {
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

    /// Quits, asking once first when a job would be cancelled.
    pub(crate) fn request_quit(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        if !self.games.read(cx).has_jobs() {
            cx.quit();
            return;
        }

        if window.has_active_dialog(cx) {
            window.close_dialog(cx);
        }

        let games = self.games.clone();
        window.open_alert_dialog(cx, move |alert, _, _| {
            let games = games.clone();
            alert
                .title(t("quit.title"))
                .description(t("quit.description"))
                .ok_text(t("quit.confirm"))
                .cancel_text(t("quit.keep"))
                .show_cancel(true)
                .on_ok(move |_, _, cx| {
                    quit_after_jobs(games.clone(), cx);
                    true
                })
        });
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

    fn render_title_bar(&self, window: &Window, cx: &mut Context<'_, Self>) -> TitleBar {
        let theme = cx.theme();
        let title_color = if window.is_window_active() {
            theme.foreground
        } else {
            theme.muted_foreground
        };

        let page_index = Page::ALL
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
                            .w(rems(REGION_PANE_REM))
                            .flex_shrink_0()
                            .text_sm()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(title_color)
                            .child(text!(t("app.title"))),
                    )
                    .when(self.home.is_some(), |el| {
                        el.child(
                            TabBar::new("pages")
                                .underline()
                                .selected_index(page_index)
                                .children(Page::ALL.map(|page| Tab::new().label(page.label())))
                                .on_click(cx.listener(|this, index: &usize, _, cx| {
                                    this.page = Page::ALL[*index];
                                    cx.notify();
                                })),
                        )
                    }),
            )
            .child(
                h_flex()
                    .gap_1()
                    .pr_2()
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

    fn render_region_pane(&self, cx: &Context<'_, Self>) -> Div {
        let theme = cx.theme();

        v_flex()
            .flex_shrink_0()
            .h_full()
            .w(rems(REGION_PANE_REM))
            .p_2()
            .bg(theme.sidebar)
            .border_r_1()
            .border_color(theme.sidebar_border)
            .child(Select::new(&self.region_select).accessibility_label(t("add.region")))
    }

    fn render_focus_pane(&self, cx: &mut Context<'_, Self>) -> Div {
        let pane = v_flex().flex_1().min_w(rems(FOCUS_PANE_MIN_REM)).h_full();
        let Some(home) = self.home.clone() else {
            return pane.p_4().child(no_installs(cx, &self.games));
        };

        match self.page {
            Page::Home => pane.child(home),
            Page::GameSettings => pane.p_4().children(self.game_settings.clone()),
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
        let mut root = v_flex()
            .id("shell")
            .key_context("Shell")
            .track_focus(&self.focus)
            .on_action(cx.listener(Self::open_launcher_settings))
            .size_full()
            .bg(cx.theme().background)
            .child(self.render_title_bar(window, cx))
            .child(
                h_flex()
                    .flex_1()
                    .min_h_0()
                    .child(self.render_region_pane(cx))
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

fn region_names() -> Vec<SharedString> {
    Region::ALL
        .map(|region| region_name(region).into())
        .to_vec()
}

fn region_index(region: Region) -> Option<IndexPath> {
    Region::ALL
        .iter()
        .position(|known| *known == region)
        .map(IndexPath::new)
}
