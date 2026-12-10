//! The window's one view: the art, the top band, the navigation rail and the current page.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use compass_core::hyp::Region;
use compass_core::settings::{Appearance, CloseBehaviour, Launcher, Lenient};
use gpui_kit::base::{A11yDisabledExt as _, Transition, transition};
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::empty::{Empty, EmptyContent, EmptyDescription, EmptyHeader, EmptyTitle};
use gpui_kit::component::notification::Notification;
use gpui_kit::component::{
    ActiveTheme as _, Icon, IconName, Sizable as _, WindowExt as _, h_flex, v_flex,
};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, ClickEvent, Div, Entity, FocusHandle, Focusable, FontWeight, MouseButton,
    ObjectFit, Role, SharedString, Stateful, Subscription, Task, Text, Window, WindowControlArea,
    div, img, text, transparent_black,
};
use tokio::sync::mpsc;
use tracing::info;

use super::accent::{self, ArtColour};
use super::components::{
    Fills, Glyph, NavHeader, NavItem, NavRail, PillButton, Press, SelectorPill, side_sheet, tooltip,
};
use super::errors::{job_failure_text, launch_error_text, remove_error_text};
use super::game_settings::GameSettingsPage;
use super::home::Home;
use super::launcher_settings::LauncherSettings;
use super::notifications::{Inbox, age_text};
use super::{add_install, theme, tokens};
use crate::games::{Games, GamesEvent, Outcome, region_install, region_name, selected_region};
use crate::i18n::{t, tf, tp};
use crate::runtime::{self, RuntimeTask};
use crate::store::{SaveFailed, SettingsStore};

gpui_kit::actions!(compass, [OpenLauncherSettings, Quit]);

/// How long quitting waits for cancelled jobs to stop.
const QUIT_WAIT: Duration = Duration::from_secs(5);
const QUIT_POLL: Duration = Duration::from_millis(100);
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

        cx.update(|cx| cx.quit());
    })
    .detach();
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Page {
    Launcher,
    GameRepair,
    GameSettings,
    AppSettings,
}

impl Page {
    fn label(self) -> String {
        match self {
            Self::Launcher => t("nav.launcher"),
            Self::GameRepair => t("nav.game_repair"),
            Self::GameSettings => t("nav.game_settings"),
            Self::AppSettings => t("nav.app_settings"),
        }
    }

    fn glyph(self) -> Glyph {
        match self {
            Self::Launcher => Glyph::Home,
            Self::GameRepair => Glyph::Repair,
            Self::GameSettings => Glyph::GameSettings,
            Self::AppSettings => Glyph::AppSettings,
        }
    }
}

pub(crate) struct Shell {
    store: Entity<SettingsStore>,
    games: Entity<Games>,
    inbox: Entity<Inbox>,
    home: Option<Entity<Home>>,
    game_settings: Option<Entity<GameSettingsPage>>,
    launcher_settings: Option<Entity<LauncherSettings>>,
    page: Page,
    /// The pages Back returns to, most recent last.
    history: Vec<Page>,
    nav_open: bool,
    /// Notifications since the sheet was last opened, for the bell's badge.
    unread: usize,
    inbox_open: bool,
    /// The art drawn behind the pages, which the accent was last taken from.
    art: Option<PathBuf>,
    focus: FocusHandle,
    /// The launcher settings the window was last drawn with.
    applied: Launcher,
    _subscriptions: Vec<Subscription>,
    _home: Option<Subscription>,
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
                this.sync_home(window, cx);
                cx.notify();
            }),
            cx.subscribe_in(&games, window, |this, _, event: &GamesEvent, window, cx| {
                window.push_notification(notification(event), cx);
                if let Some(name) = inbox_name(event) {
                    let text = event_text(event);
                    if !this.inbox_shown(window, cx) {
                        this.unread += 1;
                    }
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
        let mut shell = Self {
            store,
            games,
            inbox: cx.new(|_| Inbox::default()),
            home: None,
            game_settings: None,
            launcher_settings: None,
            page: Page::Launcher,
            history: Vec::new(),
            nav_open: false,
            unread: 0,
            inbox_open: false,
            art: None,
            focus,
            applied,
            _subscriptions: subscriptions,
            _home: None,
            _show: show,
            _listener: listener,
        };
        shell.sync_home(window, cx);

        shell
    }

    /// Rebuilds Home and Game settings when the region's install or the language changed.
    #[expect(
        clippy::used_underscore_binding,
        reason = "`_home` is held, never read"
    )]
    fn sync_home(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let settings = self.store.read(cx).settings();
        let region = selected_region(&settings.launcher);
        let Some(install) = region_install(&settings.installs, region).cloned() else {
            self.home = None;
            self.game_settings = None;
            self._home = None;
            self.sync_art(window, cx);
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
        let home = cx.new(|cx| Home::new(&install, store, games, window, cx));
        self._home = Some(cx.observe_in(&home, window, |this, _, window, cx| {
            this.sync_art(window, cx);
        }));
        self.home = Some(home);
        self.sync_art(window, cx);
    }

    /// Follows Home's art, then reads the new art's colour off the UI thread for the accent.
    fn sync_art(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let art = self
            .home
            .as_ref()
            .and_then(|home| home.read(cx).background().map(PathBuf::from));
        // A new Home has no art until it loads, so the old art and accent stay up till then.
        if art == self.art || (art.is_none() && self.home.is_some()) {
            return;
        }

        self.art.clone_from(&art);
        let path = art.clone();
        let read =
            cx.background_spawn(async move { path.as_deref().and_then(accent::art_colour_of) });
        cx.spawn_in(window, async move |this, cx| {
            let colour = read.await;
            let _ = this.update_in(cx, |this, window, cx| {
                // A slow read of art that has since changed mustn't overwrite the newer accent.
                if this.art != art {
                    return;
                }
                cx.set_global(ArtColour(colour));
                let launcher = this.store.read(cx).settings().launcher.clone();
                theme::apply(&launcher, window, cx);
            });
        })
        .detach();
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
        if page == Page::AppSettings && self.launcher_settings.is_none() {
            let store = self.store.clone();
            self.launcher_settings = Some(cx.new(|cx| LauncherSettings::new(store, window, cx)));
        }
        cx.notify();
    }

    fn back(&mut self, cx: &mut Context<'_, Self>) {
        if let Some(page) = self.history.pop() {
            self.page = page;
            cx.notify();
        }
    }

    fn open_add_install(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        add_install::open(self.store.clone(), self.games.clone(), window, cx);
    }

    fn open_notifications(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        self.unread = 0;
        self.inbox_open = true;
        cx.notify();
        let inbox = self.inbox.clone();
        let shell = cx.entity().downgrade();
        window.open_sheet(cx, move |sheet, _, cx| {
            let shell = shell.clone();
            side_sheet(sheet, cx)
                .title(SharedString::from(t("titlebar.notifications")))
                .child(notifications_panel(&inbox, cx))
                .on_close(move |_, _, cx| {
                    let _ = shell.update(cx, |this, cx| {
                        this.inbox_open = false;
                        cx.notify();
                    });
                })
        });
    }

    /// Is the notifications sheet open?
    ///
    /// Asks Kit too, in case the sheet closed without calling back.
    fn inbox_shown(&self, window: &mut Window, cx: &mut App) -> bool {
        self.inbox_open && window.has_active_sheet(cx)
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
        if !window.has_active_dialog(cx) {
            self.navigate(Page::AppSettings, window, cx);
        }
    }

    fn render_top_band(&self, window: &mut Window, cx: &mut Context<'_, Self>) -> Stateful<Div> {
        let palette = tokens::palette(cx);
        let first = self.history.is_empty();
        let label = t("nav.back");
        let press = Press {
            disabled: first,
            ..band_press(label.clone().into(), palette)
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
            .relative()
            .flex_shrink_0()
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
            .child(logo_pill(cx))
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
                    .child(caption_pill(palette, window, cx)),
            )
    }

    fn render_selector(&self, cx: &mut Context<'_, Self>) -> SelectorPill {
        let region = selected_region(&self.store.read(cx).settings().launcher);
        let selected = Region::ALL
            .iter()
            .position(|known| *known == region)
            .unwrap_or(0);
        let options = Region::ALL
            .map(|region| region_name(region).into())
            .to_vec();
        let store = self.store.clone();

        SelectorPill::new(
            "region",
            t("add.region"),
            t("game.genshin"),
            options,
            selected,
            {
                move |index, _, cx| {
                    store.update(cx, |store, cx| {
                        store.update_launcher(
                            |launcher| launcher.region = Lenient::Known(Region::ALL[index]),
                            cx,
                        );
                    });
                }
            },
        )
    }

    fn render_bell(&self, window: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let palette = tokens::palette(cx);
        let label = t("titlebar.notifications");
        let fills = if self.inbox_shown(window, cx) {
            Fills::solid(palette.toggle_active)
        } else {
            Fills {
                rest: palette.toggle,
                hover: palette.toggle_hover,
                pressed: palette.toggle_pressed,
                disabled: palette.toggle,
            }
        };
        let press = Press { fills, ..band_press(label.clone().into(), palette) };

        band_button("bell", press, Glyph::Bell, window, cx)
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
            .on_click(cx.listener(|this, _, window, cx| this.open_notifications(window, cx)))
    }

    fn render_rail(&self, cx: &mut Context<'_, Self>) -> NavRail {
        let open = self.nav_open;
        let item = |page: Page, cx: &mut Context<'_, Self>| {
            NavItem::new(("nav", page as usize), page.glyph(), page.label())
                .when(self.page == page, NavItem::selected)
                .when(open, NavItem::expanded)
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
            .child(item(Page::GameSettings, cx))
            .footer(item(Page::AppSettings, cx))
    }

    fn render_page(&self, cx: &mut Context<'_, Self>) -> AnyElement {
        match (self.page, &self.home, &self.game_settings) {
            (Page::Launcher, Some(home), _) => home.clone().into_any_element(),
            (Page::Launcher | Page::GameSettings, None, _) | (Page::GameSettings, _, None) => div()
                .size_full()
                .p(tokens::PAGE_MARGIN_X)
                .child(no_installs(cx, &self.games))
                .into_any_element(),
            // The page draws its own title.
            (Page::GameSettings, _, Some(page)) => div()
                .size_full()
                .pt(tokens::PAGE_MARGIN_TOP)
                .px(tokens::PAGE_MARGIN_X)
                .child(page.clone())
                .into_any_element(),
            (Page::GameRepair, ..) => sub_page(Page::GameRepair, placeholder(cx)),
            (Page::AppSettings, ..) => {
                let quit = PillButton::standard("quit", t("settings.quit"))
                    .on_click(|_, window, cx| window.dispatch_action(Box::new(Quit), cx));
                sub_page(
                    Page::AppSettings,
                    v_flex()
                        .gap(tokens::PAGE_TITLE_GAP)
                        .children(self.launcher_settings.clone())
                        .child(h_flex().child(quit)),
                )
            }
        }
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

        div()
            .absolute()
            .size_full()
            .when_some(self.art.clone(), |el, art| {
                el.child(
                    img(art)
                        .absolute()
                        .top(bleed)
                        .left(bleed)
                        .right(bleed)
                        .bottom(bleed)
                        .object_fit(ObjectFit::Cover),
                )
            })
            .child(
                div()
                    .absolute()
                    .size_full()
                    .bg(palette.smoke)
                    .opacity(smoke),
            )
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
            .relative()
            .size_full()
            .overflow_hidden()
            .bg(palette.window)
            .text_color(palette.text)
            .child(self.render_art(window, cx))
            .child(
                v_flex()
                    .relative()
                    .size_full()
                    .child(self.render_top_band(window, cx))
                    .child(
                        div()
                            .relative()
                            .flex_1()
                            .min_h_0()
                            // The page comes first so the open pane draws over it.
                            .child(
                                div()
                                    .tab_index(2)
                                    .tab_group()
                                    .size_full()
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
                            ),
                    ),
            );
        root.text_style().font_fallbacks = Some(theme::font_fallbacks());

        root
    }
}

/// A round glyph button that only shows a fill under the pointer, like Collapse's band buttons.
fn band_press(label: SharedString, palette: &tokens::Palette) -> Press {
    let clear = transparent_black();
    Press {
        role: Role::Button,
        label,
        fills: Fills {
            rest: clear,
            hover: palette.glass_button_hover,
            pressed: palette.glass_button_pressed,
            disabled: clear,
        },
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

/// A sub-page: its title over a scrolling body.
fn sub_page(page: Page, body: impl IntoElement) -> AnyElement {
    v_flex()
        .size_full()
        .pt(tokens::PAGE_MARGIN_TOP)
        .gap(tokens::PAGE_TITLE_GAP)
        .child(
            div()
                .id("page-title")
                .role(Role::Heading)
                .aria_level(1)
                .px(tokens::PAGE_MARGIN_X)
                .text_size(tokens::TEXT_TITLE_LARGE)
                .font_weight(FontWeight::SEMIBOLD)
                .child(page.label()),
        )
        .child(
            div()
                .id("page-body")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .px(tokens::PAGE_MARGIN_X)
                .pb(tokens::PAGE_MARGIN_X)
                .child(body),
        )
        .into_any_element()
}

fn placeholder(cx: &App) -> impl IntoElement {
    div()
        .id("placeholder")
        .role(Role::Status)
        .text_size(tokens::TEXT_BODY)
        .text_color(tokens::palette(cx).text_secondary)
        .child(text!(t("page.placeholder")))
}

/// The wordmark and version badge, a plain label rather than a button.
fn logo_pill(cx: &App) -> impl IntoElement {
    let palette = tokens::palette(cx);

    h_flex()
        .absolute()
        .left(tokens::LOGO_LEFT)
        .top((tokens::TOP_BAND - tokens::LOGO_HEIGHT) / 2.)
        .h(tokens::LOGO_HEIGHT)
        .px(tokens::CONTROL_PAD_X)
        .gap(tokens::BUTTON_GAP)
        .rounded(tokens::RADIUS_CONTROL)
        .bg(palette.glass_button)
        .shadow(tokens::shadow_z8())
        .child(
            div()
                .text_size(tokens::TEXT_BODY)
                .font_weight(FontWeight::BOLD)
                .child(t("app.title")),
        )
        .child(
            div()
                .mt(tokens::VERSION_RAISE)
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
        .bg(palette.caption)
        .child(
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
            .on_click(|event, window, _| {
                if caption_click(event) {
                    window.minimize_window();
                }
            }),
        )
        .child(
            button(
                "close",
                Glyph::Close,
                t("titlebar.close"),
                close,
                close_text,
                WindowControlArea::Close,
                window,
                cx,
            )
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
    let panel = v_flex().size_full().gap_2();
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
                .flex_1()
                .overflow_y_scroll()
                .gap_3()
                .children(rows),
        )
        .child(h_flex().justify_end().child(clear))
        .into_any_element()
}
