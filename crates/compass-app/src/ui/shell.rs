//! The window's one view: title bar with page tabs, the install switcher and the focus pane.

use compass_core::settings::{Appearance, CloseBehaviour, Install, InstallId, Launcher};
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::empty::{Empty, EmptyContent, EmptyDescription, EmptyHeader, EmptyTitle};
use gpui_kit::component::notification::Notification;
use gpui_kit::component::popover::Popover;
use gpui_kit::component::tab::{Tab, TabBar};
use gpui_kit::component::{
    ActiveTheme as _, Disableable as _, IconName, Selectable as _, Sizable as _, TitleBar,
    WindowExt as _, h_flex, v_flex,
};
use gpui_kit::prelude::*;
use gpui_kit::{
    Action, App, Div, Entity, FocusHandle, Focusable, FontWeight, Role, SharedString, Subscription,
    Task, Window, div, rems, text,
};
use tokio::sync::mpsc;
use tracing::info;

use super::launcher_settings::LauncherSettings;
use super::server::ServerPage;
use super::theme;
use crate::i18n::{t, tf};
use crate::runtime::{self, RuntimeTask};
use crate::store::{SaveFailed, SettingsStore};

/// Below this window width, in rem, the switcher folds to an icon rail.
const RAIL_BELOW_REM: f32 = 64.;
const SWITCHER_REM: f32 = 12.;
const SWITCHER_MIN_REM: f32 = 10.;
const SWITCHER_MAX_REM: f32 = 14.;
const RAIL_REM: f32 = 3.5;
const NEWS_PANEL_REM: f32 = 24.;
const NOTIFICATIONS_PANEL_REM: f32 = 16.;
const FOCUS_PANE_MIN_REM: f32 = 40.;
const SETTINGS_DIALOG_REM: f32 = 36.;

gpui_kit::actions!(compass, [OpenLauncherSettings, Quit]);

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
    Mods,
    GameSettings,
}

impl Page {
    /// The tabs for `install`: Server for the Local server mode, or while its server runs.
    fn for_install(install: Option<&Install>, server_install: Option<&InstallId>) -> Vec<Self> {
        let local = install.is_some_and(|install| {
            runs_local_server(install) || server_install == Some(&install.id)
        });
        [Self::Home, Self::Server, Self::Mods, Self::GameSettings]
            .into_iter()
            .filter(|page| *page != Self::Server || local)
            .collect()
    }

    fn label(self) -> String {
        match self {
            Self::Home => t("page.home"),
            Self::Server => t("page.server"),
            Self::Mods => t("page.mods"),
            Self::GameSettings => t("page.game_settings"),
        }
    }
}

pub(crate) struct Shell {
    store: Entity<SettingsStore>,
    selected: Option<usize>,
    page: Page,
    server: Entity<ServerPage>,
    /// The install whose server runs, kept so the shell redraws only when it changes.
    server_install: Option<InstallId>,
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
                cx.notify();
            }),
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

        let settings = store.read(cx).settings();
        let selected = (!settings.installs.is_empty()).then_some(0);
        let applied = settings.launcher.clone();
        let first_install = settings.installs.first().map(|install| install.id.clone());
        let server = cx.new(|cx| ServerPage::new(store.clone(), first_install, cx));
        let mut subscriptions = subscriptions;
        subscriptions.push(cx.observe(&server, |this, server, cx| {
            let running = server.read(cx).running_install().cloned();
            if running != this.server_install {
                this.server_install = running;
                cx.notify();
            }
        }));

        Self {
            store,
            selected,
            page: Page::Home,
            server,
            server_install: None,
            focus,
            applied,
            _subscriptions: subscriptions,
            _show: show,
            _listener: listener,
        }
    }

    /// Answers the close button, minimizing instead when the launcher is set to.
    pub(crate) fn should_close(&self, window: &mut Window, cx: &mut App) -> bool {
        match self.store.read(cx).settings().launcher.close {
            CloseBehaviour::Quit => self.may_quit(window, cx),
            CloseBehaviour::Minimize => {
                window.minimize_window();
                false
            }
        }
    }

    /// Quits now, or once the Local server has stopped if the user agrees to stop it.
    pub(crate) fn quit(&self, window: &mut Window, cx: &mut App) {
        if self.may_quit(window, cx) {
            cx.quit();
        }
    }

    fn may_quit(&self, window: &mut Window, cx: &mut App) -> bool {
        self.server
            .update(cx, |server, cx| server.request_quit(window, cx))
    }

    fn select_install(
        &mut self,
        action: &SelectInstall,
        _: &mut Window,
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
        let elsewhere = self
            .server_install
            .as_ref()
            .filter(|running| selected.is_none_or(|install| &install.id != *running))
            .and_then(|running| installs.iter().position(|install| &install.id == running));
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
                                    cx.notify();
                                })),
                        )
                    }),
            )
            .child(
                h_flex()
                    .gap_1()
                    .pr_2()
                    .when_some(elsewhere, |el, index| {
                        let name = installs[index].name.clone();
                        el.child(
                            Button::new("server-running")
                                .ghost()
                                .small()
                                .icon(IconName::SquareTerminal)
                                .label(t("titlebar.server_running"))
                                .tooltip(tf(
                                    "titlebar.server_running_tooltip",
                                    &[("install", &name)],
                                ))
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.select_install(&SelectInstall(index), window, cx);
                                    this.page = Page::Server;
                                    this.server
                                        .update(cx, |server, cx| server.focus(window, cx));
                                })),
                        )
                    })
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
                            .content(|_, _, cx| {
                                div()
                                    .w(rems(NOTIFICATIONS_PANEL_REM))
                                    .text_sm()
                                    .text_color(cx.theme().muted_foreground)
                                    .child(text!(t("notifications.empty")))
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

        if installs.is_empty() {
            let action = |id: &'static str, icon: IconName, label: String| {
                let button = Button::new(id)
                    .ghost()
                    .icon(icon)
                    .disabled(true)
                    .tooltip(t("installs.unavailable"));
                if rail {
                    button.accessibility_label(label)
                } else {
                    button.label(label).w_full()
                }
            };

            return column
                .child(action(
                    "switcher-add-install",
                    IconName::Plus,
                    t("installs.add"),
                ))
                .child(action(
                    "switcher-detect-installs",
                    IconName::Search,
                    t("installs.detect"),
                ));
        }

        column.children(installs.iter().enumerate().map(|(index, install)| {
            let selected = self.selected == Some(index);
            let initial: String = install.name.chars().take(1).collect();
            let tile = Button::new(SharedString::from(format!("install-{}", install.id.0)))
                .ghost()
                .selected(selected)
                .toggled(selected)
                .tooltip(install.name.clone())
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.select_install(&SelectInstall(index), window, cx);
                }));

            if rail {
                tile.label(initial)
                    .accessibility_label(install.name.clone())
            } else {
                tile.label(install.name.clone()).w_full()
            }
        }))
    }

    fn render_focus_pane(&self, installs: &[Install], cx: &mut Context<'_, Self>) -> Div {
        let pane = v_flex()
            .flex_1()
            .min_w(rems(FOCUS_PANE_MIN_REM))
            .h_full()
            .p_4();
        let Some(install) = self.selected.and_then(|index| installs.get(index)) else {
            return pane.child(no_installs(cx));
        };

        match self.page {
            Page::Home => pane.child(home(install, cx)),
            Page::Server => pane.child(self.server.clone()),
            Page::Mods => pane.child(placeholder_page(Page::Mods, t("mods.unavailable"), cx)),
            Page::GameSettings => pane.child(placeholder_page(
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
                    .child(self.render_focus_pane(&installs, cx)),
            );
        root.text_style().font_fallbacks = Some(theme::font_fallbacks());

        root
    }
}

fn no_installs(cx: &App) -> impl IntoElement {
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
                        v_flex()
                            .items_center()
                            .gap_2()
                            .child(
                                h_flex()
                                    .gap_2()
                                    .child(
                                        Button::new("detect-installs")
                                            .primary()
                                            .icon(IconName::Search)
                                            .label(t("installs.detect"))
                                            .disabled(true),
                                    )
                                    .child(
                                        Button::new("download-install")
                                            .label(t("installs.download"))
                                            .disabled(true),
                                    ),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(cx.theme().muted_foreground)
                                    .child(text!(t("installs.unavailable"))),
                            ),
                    ),
                ),
        )
}

/// Home before game management: the news and play panels, solid, where the art will sit behind.
fn home(install: &Install, cx: &App) -> impl IntoElement {
    let theme = cx.theme();
    let panel = || {
        v_flex()
            .gap_2()
            .p_4()
            .bg(theme.secondary)
            .border_1()
            .border_color(theme.border)
            .rounded(theme.radius)
    };

    let label = tf(
        "home.install_label",
        &[
            ("region", &region_name(&install.region)),
            ("mode", &server_mode_name(&install.server_mode)),
        ],
    );

    v_flex().size_full().justify_end().child(
        h_flex()
            .items_end()
            .justify_between()
            .gap_4()
            .child(
                panel()
                    .w(rems(NEWS_PANEL_REM))
                    .child(
                        div()
                            .text_sm()
                            .font_weight(FontWeight::MEDIUM)
                            .child(text!(t("home.news"))),
                    )
                    .child(
                        div()
                            .text_sm()
                            .text_color(theme.muted_foreground)
                            .child(text!(t("home.news_unavailable"))),
                    ),
            )
            .child(
                panel()
                    .items_end()
                    .child(
                        div()
                            .text_base()
                            .font_weight(FontWeight::MEDIUM)
                            .child(text!(install.name.clone())),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme.muted_foreground)
                            .child(text!(label)),
                    )
                    .child(
                        h_flex()
                            .gap_2()
                            .child(
                                Button::new("play")
                                    .primary()
                                    .large()
                                    .label(t("home.play"))
                                    .disabled(true)
                                    .tooltip(t("installs.unavailable")),
                            )
                            .child(
                                Button::new("install-options")
                                    .large()
                                    .icon(IconName::EllipsisVertical)
                                    .accessibility_label(t("home.install_options"))
                                    .tooltip(t("home.install_options"))
                                    .disabled(true),
                            ),
                    ),
            ),
    )
}

/// Takes the shell's `local` and `ServerMode`'s `local_server` until the mode field is typed.
fn runs_local_server(install: &Install) -> bool {
    matches!(install.server_mode.as_str(), "local" | "local_server")
}

/// The region in the UI language, or as saved when Compass doesn't know it.
fn region_name(region: &str) -> String {
    match region {
        "global" => t("region.global"),
        "cn" => t("region.cn"),
        "bilibili" => t("region.bilibili"),
        unknown => unknown.to_owned(),
    }
}

/// The server mode in the UI language, or as saved when Compass doesn't know it.
fn server_mode_name(mode: &str) -> String {
    match mode {
        "official" => t("server_mode.official"),
        "offline" => t("server_mode.offline"),
        "hosted" => t("server_mode.hosted"),
        "local" | "local_server" => t("server_mode.local"),
        unknown => unknown.to_owned(),
    }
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

    fn install(server_mode: &str) -> Install {
        Install {
            server_mode: server_mode.to_owned(),
            ..Install::default()
        }
    }

    #[test]
    fn the_server_tab_shows_only_for_the_local_server_mode() {
        let with_server = vec![Page::Home, Page::Server, Page::Mods, Page::GameSettings];
        let without = vec![Page::Home, Page::Mods, Page::GameSettings];

        assert_eq!(
            Page::for_install(Some(&install("local")), None),
            with_server,
            "local"
        );
        assert_eq!(
            Page::for_install(Some(&install("local_server")), None),
            with_server,
            "serde name"
        );
        assert_eq!(
            Page::for_install(Some(&install("official")), None),
            without,
            "official"
        );
        assert_eq!(Page::for_install(None, None), without, "no install");
    }

    #[test]
    fn the_server_tab_stays_for_the_install_whose_server_runs() {
        let switched = install("official");
        let with_server = vec![Page::Home, Page::Server, Page::Mods, Page::GameSettings];

        let pages = Page::for_install(Some(&switched), Some(&switched.id));
        let elsewhere = Page::for_install(Some(&switched), Some(&InstallId("other".to_owned())));

        assert_eq!(pages, with_server, "mode changed while running");
        assert!(
            !elsewhere.contains(&Page::Server),
            "another install's server"
        );
    }
}
