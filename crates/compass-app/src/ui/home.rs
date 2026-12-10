//! Home: the install's art, news and social links, and the play cluster that starts or fixes it.

use std::path::{Path, PathBuf};
use std::time::Duration;

use compass_core::game::{self, GameError, Hold};
use compass_core::hyp::{GameBranches, Language, Post, PostKind, Region, SocialMedia};
use compass_core::jobs::JobProgress;
use compass_core::openshen::ServerMode;
use compass_core::settings::{Install, InstallId};
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::carousel::{
    Carousel, CarouselContent, CarouselItem, CarouselPagination, CarouselPaginationItem,
    CarouselState,
};
use gpui_kit::component::live_region::LiveRegion;
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenuItem};
use gpui_kit::component::popover::Popover;
use gpui_kit::component::progress::Progress;
use gpui_kit::component::skeleton::Skeleton;
use gpui_kit::component::tab::{Tab, TabBar};
use gpui_kit::component::{
    ActiveTheme as _, Disableable as _, IconName, Sizable as _, WindowExt as _, h_flex, v_flex,
};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, Div, Entity, FocusHandle, Hsla, ObjectFit, Role, SharedString, Subscription,
    Task, Text, Window, div, img, rems, text,
};
use reqwest::Url;
use tokio::sync::oneshot;

use super::errors::job_failure_text;
use super::launch_options::LaunchOptions;
use super::play::{
    Disk, Figures, Live, PlayInput, PlayState, gigabytes, megabytes_per_second, offers_retry,
    percent, phase_text, play_state, remaining_text,
};
use super::remove_install::RemoveInstall;
use crate::art;
use crate::games::{Games, JobKind, region_code, region_name};
use crate::i18n::{self, t, tf};
use crate::news::{News, Social, fetch_news};
use crate::runtime::{self, RuntimeTask};
use crate::store::SettingsStore;

const NEWS_PANEL_REM: f32 = 24.;
/// The official launcher's banners are 690 by 320.
const BANNER_HEIGHT_REM: f32 = NEWS_PANEL_REM * 320. / 690.;
const POST_LIST_REM: f32 = 9.;
const SOCIAL_ICON_REM: f32 = 1.5;
const QR_REM: f32 = 8.;
const SHEET_REM: f32 = 28.;
const DIALOG_REM: f32 = 30.;
const POST_KINDS: [PostKind; 3] = [PostKind::Activity, PostKind::Announce, PostKind::Info];
const PLAY_CLUSTER_REM: f32 = 16.;
const PLAY_REASON_REM: f32 = 20.;
const CAROUSEL_INTERVAL: Duration = Duration::from_secs(6);
const SECS_PER_HOUR: u64 = 3600;

enum Remote<T> {
    Loading,
    Failed,
    Ready(T),
}

pub(crate) struct Home {
    id: InstallId,
    store: Entity<SettingsStore>,
    games: Entity<Games>,
    language: Language,
    region: Option<Region>,
    disk: Disk,
    branches: Remote<GameBranches>,
    news: Remote<News>,
    background: Option<PathBuf>,
    post_tab: usize,
    /// Shared by every button the primary slot shows, so focus survives a state change.
    play_focus: FocusHandle,
    carousel: Entity<CarouselState>,
    /// Tracked around the carousel only to tell when a banner inside it has focus.
    banners_focus: FocusHandle,
    banners_hovered: bool,
    job_was_running: bool,
    /// One task per kind of read, so a refresh replaces the one before it.
    disk_read: Option<Task<()>>,
    branches_fetch: Option<Fetch>,
    news_fetch: Option<Fetch>,
    carousel_timer: Option<Task<()>>,
    _subscriptions: Vec<Subscription>,
}

/// A read running on tokio and the GPUI task that applies its result.
struct Fetch {
    _run: RuntimeTask<()>,
    _apply: Task<()>,
}

impl Home {
    pub(crate) fn new(
        install: &Install,
        store: Entity<SettingsStore>,
        games: Entity<Games>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Self {
        let language: Language = store
            .read(cx)
            .settings()
            .launcher
            .language
            .parse()
            .unwrap_or_default();
        let region = install.region.known().copied();
        let background = region.and_then(|region| {
            let dir = art::art_dir(store.read(cx).data_dir());
            art::last_background(&dir, region_code(region), language.code())
        });

        let subscriptions = vec![
            cx.observe(&store, |_, _, cx| cx.notify()),
            cx.observe(&games, |this, games, cx| {
                let running = games.read(cx).job(&this.id).is_some();
                if this.job_was_running && !running {
                    this.read_disk(cx);
                    this.fetch_branches(cx);
                }

                this.job_was_running = running;
                cx.notify();
            }),
        ];

        let play_focus = cx.focus_handle().tab_stop(true);
        let focus = play_focus.clone();
        // Deferred: the first Home is built before Kit's root, which the dialog check reads.
        window.defer(cx, move |window, cx| {
            if !window.has_active_dialog(cx) && !window.has_active_sheet(cx) {
                focus.focus(window, cx);
            }
        });

        let mut home = Self {
            id: install.id.clone(),
            store,
            games,
            language,
            region,
            disk: Disk::Checking,
            branches: Remote::Loading,
            news: Remote::Loading,
            background,
            post_tab: 0,
            play_focus,
            carousel: cx.new(|_| CarouselState::new(0).with_looping(true)),
            banners_focus: cx.focus_handle(),
            banners_hovered: false,
            job_was_running: false,
            disk_read: None,
            branches_fetch: None,
            news_fetch: None,
            carousel_timer: None,
            _subscriptions: subscriptions,
        };

        home.read_disk(cx);
        home.fetch_branches(cx);
        home.fetch_news(cx);
        home.advance_carousel(window, cx);

        home
    }

    pub(crate) fn install_id(&self) -> &InstallId {
        &self.id
    }

    pub(crate) fn language(&self) -> Language {
        self.language
    }

    fn install(&self, cx: &App) -> Option<Install> {
        let settings = self.store.read(cx).settings();
        settings
            .installs
            .iter()
            .find(|install| install.id == self.id)
            .cloned()
    }

    /// Reads the version and staged preload, and takes the region from the folder once it has one.
    fn read_disk(&mut self, cx: &mut Context<'_, Self>) {
        let Some(install) = self.install(cx) else {
            return;
        };

        let folder = install.folder;
        let read = cx.background_spawn(async move { read_disk(&folder) });
        self.disk_read = Some(cx.spawn(async move |this, cx| {
            let (disk, region) = read.await;
            this.update(cx, |home, cx| {
                home.disk = disk;
                if let Some(region) = region.filter(|region| home.region != Some(*region)) {
                    home.region = Some(region);
                    home.fetch_branches(cx);
                    home.fetch_news(cx);
                }

                cx.notify();
            })
            .ok();
        }));
    }

    fn fetch_branches(&mut self, cx: &mut Context<'_, Self>) {
        let Some(region) = self.region else {
            self.branches = Remote::Failed;
            return;
        };

        let client = self.games.read(cx).client().clone();
        self.branches_fetch = Some(Self::fetch_on_runtime(
            cx,
            async move { client.branches(region).await },
            |home, branches, _| {
                home.branches = match branches {
                    Ok(branches) => Remote::Ready(branches),
                    Err(error) => {
                        tracing::warn!("can't read the live build: {error}");
                        Remote::Failed
                    }
                };
            },
        ));
    }

    fn fetch_news(&mut self, cx: &mut Context<'_, Self>) {
        let Some(region) = self.region else {
            self.news = Remote::Failed;
            return;
        };

        self.news = Remote::Loading;
        let games = self.games.read(cx);
        let (client, http) = (games.client().clone(), games.http().clone());
        let dir = art::art_dir(self.store.read(cx).data_dir());
        let language = self.language;
        self.news_fetch = Some(Self::fetch_on_runtime(
            cx,
            async move { fetch_news(&client, &http, &dir, region, language).await },
            |home, fetched, cx| match fetched {
                Ok((news, background)) => {
                    home.background = background.or(home.background.take());
                    let banners = news.banners.len();
                    home.carousel
                        .update(cx, |carousel, cx| carousel.set_item_count(banners, cx));
                    home.news = Remote::Ready(news);
                }
                Err(error) => {
                    tracing::warn!("can't load the news: {error:#}");
                    home.news = Remote::Failed;
                }
            },
        ));
    }

    /// Moves the banners on every few seconds, unless motion is reduced or the user is on them.
    fn advance_carousel(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        self.carousel_timer = Some(cx.spawn_in(window, async move |this, cx| {
            loop {
                cx.background_executor().timer(CAROUSEL_INTERVAL).await;
                let advanced = this.update_in(cx, |home, window, cx| {
                    let focus = &home.banners_focus;
                    let on_banner = focus.contains_focused(window, cx) && !focus.is_focused(window);
                    if !cx.reduce_motion() && !home.banners_hovered && !on_banner {
                        home.carousel.update(cx, CarouselState::select_next);
                    }
                });
                if advanced.is_err() {
                    return;
                }
            }
        }));
    }

    /// Runs `future` on tokio and applies its output here, dropping it if Home goes first.
    fn fetch_on_runtime<T: Send + 'static>(
        cx: &mut Context<'_, Self>,
        future: impl Future<Output = T> + Send + 'static,
        apply: impl FnOnce(&mut Self, T, &mut Context<'_, Self>) + 'static,
    ) -> Fetch {
        let (sender, receiver) = oneshot::channel();
        let run = runtime::spawn(cx, async move {
            sender.send(future.await).ok();
        });
        let apply = cx.spawn(async move |this, cx| {
            let Ok(output) = receiver.await else {
                return;
            };

            this.update(cx, |home, cx| {
                apply(home, output, cx);
                cx.notify();
            })
            .ok();
        });

        Fetch { _run: run, _apply: apply }
    }

    fn start_job(&mut self, kind: JobKind, cx: &mut Context<'_, Self>) {
        let Some(install) = self.install(cx) else {
            return;
        };

        self.job_was_running = true;
        self.games
            .update(cx, |games, cx| games.start_job(&install, kind, cx));
    }

    fn play(&mut self, cx: &mut Context<'_, Self>) {
        let Some(install) = self.install(cx) else {
            return;
        };

        self.games.update(cx, |games, cx| games.play(&install, cx));
    }

    fn open_launch_options(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let options =
            cx.new(|cx| LaunchOptions::new(self.id.clone(), self.store.clone(), window, cx));
        let width = window.rem_size() * SHEET_REM;
        window.open_sheet(cx, move |sheet, _, _| {
            sheet
                .title(t("launch_options.title"))
                .size(width)
                .child(options.clone())
        });
    }

    fn open_remove(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some(install) = self.install(cx) else {
            return;
        };

        let confirm = cx.new(|cx| RemoveInstall::new(install.clone(), self.games.clone(), cx));
        let width = window.rem_size() * DIALOG_REM;
        let title = tf("remove.title", &[("name", &install.name)]);
        window.open_dialog(cx, move |dialog, _, _| {
            let body = confirm.clone();
            let remove = Button::new("remove-confirm")
                .danger()
                .label(t("remove.confirm"))
                .on_click(move |_, window, cx| {
                    body.update(cx, |body, cx| body.confirm(window, cx));
                });
            let cancel = Button::new("remove-cancel")
                .label(t("remove.cancel"))
                .on_click(|_, window, cx| window.close_dialog(cx));

            dialog
                .title(title.clone())
                .w(width)
                .child(confirm.clone())
                .footer(
                    h_flex()
                        .w_full()
                        .justify_end()
                        .gap_2()
                        .child(cancel)
                        .child(remove),
                )
        });
    }
}

impl Render for Home {
    fn render(&mut self, _: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let Some(install) = self.install(cx) else {
            return div().into_any_element();
        };

        let games = self.games.read(cx);
        let job = games.job(&self.id).map(|job| (job.kind, job.progress));
        let failure = games
            .failure(&self.id)
            .map(|failed| (failed.kind, job_failure_text(&failed.failure)));
        let activity = games.activity(&self.id);
        let runner_missing = cfg!(not(windows)) && install.linux.get_or_default().runner.is_none();
        let live = match &self.branches {
            Remote::Loading => Live::Loading,
            Remote::Failed => Live::Failed,
            Remote::Ready(branches) => Live::Known(branches),
        };
        let state = play_state(&PlayInput {
            disk: &self.disk,
            live,
            activity,
            hold: if install.version_hold {
                Hold::On
            } else {
                Hold::Off
            },
            runner_missing,
        });

        div()
            .id("home")
            .relative()
            .size_full()
            .bg(cx.theme().background)
            .when_some(self.background.clone(), |el, background| {
                el.child(
                    img(background)
                        .absolute()
                        .top_0()
                        .left_0()
                        .size_full()
                        .object_fit(ObjectFit::Cover),
                )
            })
            .child(
                v_flex()
                    .relative()
                    .size_full()
                    .p_4()
                    .gap_4()
                    .when_some(preload_of(state), |el, version| {
                        el.child(Self::render_preload_bar(version, cx))
                    })
                    .child(div().flex_1())
                    .child(
                        h_flex()
                            .items_end()
                            .justify_between()
                            .gap_4()
                            .child(self.render_news(cx))
                            .child(
                                v_flex()
                                    .items_end()
                                    .gap_4()
                                    .child(self.render_social(cx))
                                    .child(
                                        self.render_play_cluster(&install, state, job, failure, cx),
                                    ),
                            ),
                    ),
            )
            .into_any_element()
    }
}

impl Home {
    fn render_preload_bar(version: game::Version, cx: &Context<'_, Self>) -> AnyElement {
        panel(cx)
            .border_color(cx.theme().warning)
            .id("preload-bar")
            .role(Role::Status)
            .flex_row()
            .items_center()
            .justify_between()
            .child(
                div()
                    .text_sm()
                    .child(text!(tf("home.preload_offered", &[("version", &version)]))),
            )
            .child(
                Button::new("preload")
                    .outline()
                    .label(t("home.preload"))
                    .on_click(cx.listener(|this, _, _, cx| this.start_job(JobKind::Preload, cx))),
            )
            .into_any_element()
    }

    fn render_social(&self, cx: &Context<'_, Self>) -> AnyElement {
        let Remote::Ready(news) = &self.news else {
            return div().into_any_element();
        };

        if news.social.is_empty() {
            return div().into_any_element();
        }

        // HoYoverse ships the icons white, so light mode needs a dark ground.
        let theme = cx.theme();
        panel(cx)
            .when(!theme.is_dark(), |bar| bar.bg(theme.foreground))
            .id("social-bar")
            .role(Role::Group)
            .aria_label(t("home.social"))
            .flex_row()
            .p_1()
            .gap_1()
            .children(news.social.iter().map(social_button))
            .into_any_element()
    }

    fn render_news(&self, cx: &Context<'_, Self>) -> AnyElement {
        let muted = cx.theme().muted_foreground;
        let body = match &self.news {
            Remote::Loading => v_flex()
                .gap_2()
                .child(Skeleton::new().h(rems(BANNER_HEIGHT_REM)).w_full())
                .child(Skeleton::new().h(rems(1.)).w_full())
                .child(Skeleton::new().h(rems(1.)).w_3_4())
                .into_any_element(),
            Remote::Failed => v_flex()
                .gap_2()
                .items_start()
                .child(
                    div()
                        .text_sm()
                        .text_color(muted)
                        .child(text!(t("home.news_failed"))),
                )
                .child(
                    Button::new("news-retry")
                        .small()
                        .label(t("home.retry"))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.fetch_news(cx);
                            cx.notify();
                        })),
                )
                .into_any_element(),
            Remote::Ready(news) => self.render_news_ready(news, cx),
        };

        panel(cx)
            .id("news")
            .role(Role::Region)
            .aria_label(t("home.news"))
            .w(rems(NEWS_PANEL_REM))
            .child(body)
            .into_any_element()
    }

    fn render_news_ready(&self, news: &News, cx: &Context<'_, Self>) -> AnyElement {
        let muted = cx.theme().muted_foreground;
        let kind = POST_KINDS[self.post_tab];
        let posts: Vec<&Post> = news.posts.iter().filter(|post| post.kind == kind).collect();
        let list = if posts.is_empty() {
            div()
                .text_sm()
                .text_color(muted)
                .child(text!(t("home.news_empty")))
                .into_any_element()
        } else {
            v_flex()
                .id("posts")
                .max_h(rems(POST_LIST_REM))
                .overflow_y_scroll()
                .children(posts.into_iter().map(|post| post_row(post, muted)))
                .into_any_element()
        };

        v_flex()
            .gap_2()
            .when(!news.banners.is_empty(), |el| {
                el.child(self.render_banners(news, cx))
            })
            .child(
                TabBar::new("post-tabs")
                    .underline()
                    .selected_index(self.post_tab)
                    .children([
                        Tab::new().label(t("home.posts_events")),
                        Tab::new().label(t("home.posts_notices")),
                        Tab::new().label(t("home.posts_info")),
                    ])
                    .on_click(cx.listener(|this, index: &usize, _, cx| {
                        this.post_tab = *index;
                        cx.notify();
                    })),
            )
            .child(list)
            .into_any_element()
    }

    fn render_banners(&self, news: &News, cx: &Context<'_, Self>) -> AnyElement {
        let state = &self.carousel;
        let count = news.banners.len();
        let items = news
            .banners
            .iter()
            .enumerate()
            .map(|(index, (banner, image))| {
                let item = CarouselItem::new(
                    SharedString::from(format!("banner-{}", banner.id)),
                    index,
                    state,
                );
                let picture = img(image.clone()).size_full().object_fit(ObjectFit::Cover);
                let link = banner.image.link.clone();
                if link.is_empty() {
                    return item.child(picture);
                }

                item.child(
                    Button::new(SharedString::from(format!("banner-link-{}", banner.id)))
                        .text()
                        .role(Role::Link)
                        .size_full()
                        .accessibility_label(banner_name(index, count))
                        .child(picture)
                        .on_click(move |_, _, cx| cx.open_url(&link)),
                )
            });
        let pips = news.banners.iter().enumerate().map(|(index, (banner, _))| {
            CarouselPaginationItem::new(
                SharedString::from(format!("pip-{}", banner.id)),
                index,
                state,
            )
        });

        div()
            .id("banner-area")
            .track_focus(&self.banners_focus)
            .on_hover(cx.listener(|this, hovered: &bool, _, _| {
                this.banners_hovered = *hovered;
            }))
            .child(
                Carousel::new("banners", state)
                    .accessibility_label(t("home.banners"))
                    .h(rems(BANNER_HEIGHT_REM))
                    .w_full()
                    .child(CarouselContent::new(state).children(items))
                    .child(CarouselPagination::new().children(pips)),
            )
            .into_any_element()
    }

    fn render_play_cluster(
        &self,
        install: &Install,
        state: PlayState,
        job: Option<(JobKind, JobProgress)>,
        failure: Option<(JobKind, String)>,
        cx: &mut Context<'_, Self>,
    ) -> AnyElement {
        let theme = cx.theme();
        let (figure, label) = match job {
            Some((_, progress)) => {
                let figures = Figures::of(&progress);
                let sizes = tf(
                    "job.sizes",
                    &[
                        ("phase", &phase_text(progress.phase)),
                        ("done", &gigabytes(figures.current)),
                        ("total", &gigabytes(figures.total)),
                    ],
                );
                (i18n::percent(figures.percent()), sizes)
            }
            None => (self.version_figure(), self.install_label(install)),
        };

        let mut cluster = panel(cx)
            .id("play-cluster")
            .items_end()
            .min_w(rems(PLAY_CLUSTER_REM))
            .child(
                div()
                    .text_3xl()
                    .font_family(theme.mono_font_family.clone())
                    .child(text!(figure)),
            )
            .child(if job.is_some() {
                LiveRegion::new("job-status", label)
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .into_any_element()
            } else {
                div()
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .child(text!(label))
                    .into_any_element()
            });

        if let Some((_, progress)) = job {
            cluster = cluster.child(job_detail(progress, cx));
        }

        if let Some((current, total)) = self.games.read(cx).runtime_download(&self.id) {
            cluster = cluster.child(runtime_detail(current, total, cx));
        }

        let reason = state_reason(state, install);
        let failed = reason.is_none() && failure.is_some();
        let retry = failure.as_ref().map(|(kind, _)| *kind).filter(|_| failed);
        if let Some(reason) = reason.or(failure.map(|(_, text)| text)) {
            cluster = cluster.child(
                div()
                    .id("play-reason")
                    .role(Role::Status)
                    .aria_label(reason.clone())
                    .max_w(rems(PLAY_REASON_REM))
                    .text_xs()
                    .text_color(if failed || matches!(state, PlayState::Missing) {
                        theme.danger
                    } else {
                        theme.muted_foreground
                    })
                    .child(Text::new_inaccessible(reason.into())),
            );
        }

        if let Some(kind) = retry.filter(|_| offers_retry(state)) {
            cluster = cluster.child(
                Button::new("job-retry")
                    .small()
                    .label(t("home.retry"))
                    .on_click(cx.listener(move |this, _, _, cx| this.start_job(kind, cx))),
            );
        }

        if matches!(self.branches, Remote::Failed) {
            cluster = cluster.child(
                Button::new("branches-retry")
                    .small()
                    .label(t("home.retry"))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.branches = Remote::Loading;
                        this.fetch_branches(cx);
                        cx.notify();
                    })),
            );
        }

        cluster
            .child(
                h_flex()
                    .gap_2()
                    .child(self.primary_button(state, cx))
                    .child(self.install_menu(state, cx)),
            )
            .into_any_element()
    }

    fn version_figure(&self) -> String {
        match &self.disk {
            Disk::Installed { version: Some(version), .. } => version.to_string(),
            Disk::Installed { version: None, .. } => t("home.version_unknown"),
            Disk::Checking | Disk::Missing | Disk::Empty => t("home.not_installed"),
        }
    }

    fn install_label(&self, install: &Install) -> String {
        let region = self.region.map_or_else(|| t("region.unknown"), region_name);
        let mode = server_mode_name(install.server_mode.known().copied());
        let hours = install.play_time_secs / SECS_PER_HOUR;
        if hours == 0 {
            return tf(
                "home.install_label",
                &[("region", &region), ("mode", &mode)],
            );
        }

        tf(
            "home.install_label_played",
            &[("region", &region), ("mode", &mode), ("hours", &hours)],
        )
    }

    fn primary_button(&self, state: PlayState, cx: &Context<'_, Self>) -> AnyElement {
        let button = Button::new("play").primary().large();
        let button = match state {
            PlayState::Checking => button.label(t("home.play")).loading(true).disabled(true),
            PlayState::Missing => button.label(t("home.play")).disabled(true),
            PlayState::Install { available } => button
                .label(t("home.install"))
                .disabled(!available)
                .on_click(cx.listener(|this, _, _, cx| this.start_job(JobKind::Install, cx))),
            PlayState::Update => button
                .label(t("home.update"))
                .on_click(cx.listener(|this, _, _, cx| this.start_job(JobKind::Update, cx))),
            PlayState::Resume => button
                .label(t("home.resume"))
                .on_click(cx.listener(|this, _, _, cx| this.start_job(JobKind::Update, cx))),
            PlayState::Play { .. } => button
                .label(t("home.play"))
                .on_click(cx.listener(|this, _, _, cx| this.play(cx))),
            PlayState::NeedsRunner => button
                .label(t("home.choose_runner"))
                .on_click(cx.listener(|this, _, window, cx| this.open_launch_options(window, cx))),
            PlayState::Running if self.games.read(cx).runtime_download(&self.id).is_some() => {
                Button::new("cancel-launch")
                    .large()
                    .label(t("home.cancel"))
                    .on_click(cx.listener(|this, _, _, cx| {
                        let id = this.id.clone();
                        this.games
                            .update(cx, |games, cx| games.stop_launch(&id, cx));
                    }))
            }
            PlayState::Running => {
                let running = self.games.read(cx).is_running(&self.id);
                let label = if running {
                    t("home.running")
                } else {
                    t("home.starting")
                };
                button.label(label).loading(!running).disabled(true)
            }
            PlayState::Removing => button
                .label(t("home.removing"))
                .loading(true)
                .disabled(true),
            PlayState::Job => Button::new("cancel-job")
                .large()
                .label(t("home.cancel"))
                .on_click(cx.listener(|this, _, _, cx| {
                    this.games.read(cx).cancel(&this.id);
                })),
        };

        button.track_focus(&self.play_focus).into_any_element()
    }

    fn install_menu(&self, state: PlayState, cx: &Context<'_, Self>) -> AnyElement {
        let home = cx.entity().downgrade();
        let can_repair = matches!(
            state,
            PlayState::Play { .. } | PlayState::Update | PlayState::Resume | PlayState::NeedsRunner
        );
        let can_remove = !matches!(
            state,
            PlayState::Job | PlayState::Running | PlayState::Removing
        );
        let install = self.install(cx);
        let env_ignored = cfg!(windows)
            && install
                .as_ref()
                .is_some_and(|install| !install.env.is_empty());
        let folder = install.map_or_else(PathBuf::new, |install| install.folder);

        Button::new("install-options")
            .large()
            .icon(IconName::EllipsisVertical)
            .accessibility_label(t("home.install_options"))
            .tooltip(t("home.install_options"))
            .dropdown_menu(move |menu, _, _| {
                let (repair, launch, remove) = (home.clone(), home.clone(), home.clone());
                let folder = folder.clone();
                let menu = menu
                    .item(
                        PopupMenuItem::new(t("home.repair"))
                            .disabled(!can_repair)
                            .on_click(move |_, _, cx| {
                                repair
                                    .update(cx, |home, cx| home.start_job(JobKind::Repair, cx))
                                    .ok();
                            }),
                    )
                    .item(
                        PopupMenuItem::new(t("home.open_folder"))
                            .on_click(move |_, _, cx| cx.open_with_system(&folder)),
                    );
                let menu = if env_ignored {
                    menu.separator()
                        .item(PopupMenuItem::label(t("home.env_ignored")))
                } else if cfg!(windows) {
                    menu
                } else {
                    menu.item(PopupMenuItem::new(t("home.launch_options")).on_click(
                        move |_, window, cx| {
                            launch
                                .update(cx, |home, cx| home.open_launch_options(window, cx))
                                .ok();
                        },
                    ))
                };

                menu.separator().item(
                    PopupMenuItem::new(t("home.remove"))
                        .danger()
                        .disabled(!can_remove)
                        .on_click(move |_, window, cx| {
                            remove
                                .update(cx, |home, cx| home.open_remove(window, cx))
                                .ok();
                        }),
                )
            })
            .into_any_element()
    }
}

/// Speed and time left under the figure, with the bar that carries the accent.
fn job_detail(progress: JobProgress, cx: &App) -> AnyElement {
    let figures = Figures::of(&progress);
    let mut detail = vec![tf(
        "job.speed",
        &[("speed", &megabytes_per_second(figures.bytes_per_second))],
    )];
    if let Some(remaining) = figures.remaining() {
        detail.push(remaining_text(remaining));
    }

    if progress.manifests > 1 {
        detail.push(tf(
            "job.part",
            &[("part", &progress.manifest), ("parts", &progress.manifests)],
        ));
    }

    v_flex()
        .w(rems(PLAY_CLUSTER_REM))
        .gap_1()
        .child(
            Progress::new("job-progress")
                .value(figures.percent())
                .accessibility_label(t("job.progress")),
        )
        .child(
            div()
                .text_xs()
                .text_color(cx.theme().muted_foreground)
                .child(text!(detail.join(", "))),
        )
        .into_any_element()
}

/// The runtime a Linux launch downloads first, with the bar that carries the accent.
fn runtime_detail(current: u64, total: u64, cx: &App) -> AnyElement {
    let percent = percent(current, total);

    v_flex()
        .w(rems(PLAY_CLUSTER_REM))
        .gap_1()
        .child(
            Progress::new("runtime-progress")
                .value(percent)
                .accessibility_label(t("home.runtime_downloading")),
        )
        .child(
            div()
                .text_xs()
                .text_color(cx.theme().muted_foreground)
                .child(text!(tf(
                    "home.runtime_progress",
                    &[("done", &gigabytes(current)), ("total", &gigabytes(total))]
                ))),
        )
        .into_any_element()
}

/// Why the primary button is disabled or what it waits on, if anything.
fn state_reason(state: PlayState, install: &Install) -> Option<String> {
    match state {
        PlayState::Missing => Some(tf(
            "home.folder_missing",
            &[("folder", &install.folder.display())],
        )),
        PlayState::Install { available: false } => Some(t("home.offline")),
        PlayState::Install { available: true }
            if install
                .voice_packs
                .iter()
                .any(|pack| pack.known().is_none()) =>
        {
            Some(t("home.voice_pack_unknown"))
        }
        PlayState::Running => Some(t("home.running_reason")),
        PlayState::NeedsRunner => Some(t("home.needs_runner")),
        _ => None,
    }
}

fn preload_of(state: PlayState) -> Option<game::Version> {
    match state {
        PlayState::Play { preload } => preload,
        _ => None,
    }
}

fn panel(cx: &App) -> Div {
    let theme = cx.theme();

    v_flex()
        .gap_2()
        .p_4()
        .bg(theme.secondary)
        .border_1()
        .border_color(theme.border)
        .rounded(theme.radius)
}

fn post_row(post: &Post, muted: Hsla) -> AnyElement {
    let link = post.link.clone();

    Button::new(SharedString::from(format!("post-{}", post.id)))
        .ghost()
        .w_full()
        .accessibility_label(post.title.clone())
        .child(
            h_flex()
                .w_full()
                .gap_2()
                .justify_between()
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .text_sm()
                        .child(post.title.clone()),
                )
                .child(
                    div()
                        .flex_shrink_0()
                        .text_xs()
                        .text_color(muted)
                        .child(post.date.clone()),
                ),
        )
        .on_click(move |_, _, cx| cx.open_url(&link))
        .into_any_element()
}

/// The link's title, else the QR caption, else the site it points to.
fn social_name(media: &SocialMedia) -> String {
    let link = media.links.first();
    if let Some(title) = link
        .map(|link| &link.title)
        .filter(|title| !title.is_empty())
    {
        return title.clone();
    }

    if !media.qr_desc.is_empty() {
        return media.qr_desc.clone();
    }

    let site = link
        .and_then(|link| Url::parse(&link.link).ok())
        .and_then(|url| {
            url.host_str()
                .map(|host| host.trim_start_matches("www.").to_owned())
        });
    match site {
        Some(site) => tf("home.social_link_site", &[("site", &site)]),
        None => t("home.social_link"),
    }
}

fn social_button(social: &Social) -> AnyElement {
    let media = social.media.clone();
    let name = social_name(&media);
    let qr = social.qr.clone();
    let id = SharedString::from(format!("social-{}", media.id));

    Popover::new(id.clone())
        .trigger(
            Button::new(id)
                .ghost()
                .accessibility_label(name.clone())
                .tooltip(name)
                .child(img(social.icon.clone()).size(rems(SOCIAL_ICON_REM))),
        )
        .content(move |_, _, cx| {
            let muted = cx.theme().muted_foreground;
            v_flex()
                .gap_2()
                .items_center()
                .when_some(qr.clone(), |el, qr| el.child(img(qr).size(rems(QR_REM))))
                .when(!media.qr_desc.is_empty(), |el| {
                    el.child(
                        div()
                            .text_xs()
                            .text_color(muted)
                            .child(media.qr_desc.clone()),
                    )
                })
                .children(media.links.iter().map(|link| {
                    let url = link.link.clone();
                    Button::new(SharedString::from(format!("social-link-{}", link.link)))
                        .ghost()
                        .small()
                        .label(link.title.clone())
                        .on_click(move |_, _, cx| cx.open_url(&url))
                }))
        })
        .into_any_element()
}

/// The folder as Home shows it, plus the region the folder itself names.
fn read_disk(folder: &Path) -> (Disk, Option<Region>) {
    match game::Install::open(folder) {
        Ok(install) => {
            let disk = Disk::Installed {
                version: install.installed_version().ok().flatten(),
                preloaded: install.staged_preload().map(|record| record.tag),
                unfinished: install.unfinished_patch(),
                written: install.written_version().ok().flatten(),
            };

            (disk, Some(install.region()))
        }
        Err(GameError::NotAGameFolder(_)) if folder.is_dir() => (Disk::Empty, None),
        Err(error) => {
            tracing::debug!("{} isn't readable as an install: {error}", folder.display());
            (Disk::Missing, None)
        }
    }
}

/// `Banner 2 of 5`, since the API's banners have no title.
fn banner_name(index: usize, count: usize) -> String {
    tf(
        "home.banner_name",
        &[("number", &(index + 1)), ("count", &count)],
    )
}

pub(super) fn server_mode_name(mode: Option<ServerMode>) -> String {
    match mode {
        Some(ServerMode::Official) => t("server_mode.official"),
        Some(ServerMode::Offline) => t("server_mode.offline"),
        Some(ServerMode::Hosted) => t("server_mode.hosted"),
        Some(ServerMode::LocalServer) => t("server_mode.local"),
        None => t("server_mode.unknown"),
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use compass_core::hyp::{Image, SocialLink};

    use super::*;

    #[test]
    fn an_empty_folder_reads_as_empty_and_a_gone_one_as_missing() {
        let dir = tempfile::tempdir().expect("temp dir");
        let file = dir.path().join("file");
        fs::write(&file, b"").expect("file");

        assert_eq!(read_disk(dir.path()), (Disk::Empty, None), "empty");
        assert_eq!(
            read_disk(&dir.path().join("gone")),
            (Disk::Missing, None),
            "gone"
        );
        assert_eq!(read_disk(&file), (Disk::Missing, None), "a file");
    }

    fn media(title: &str, qr_desc: &str, link: &str) -> SocialMedia {
        let links = vec![SocialLink { title: title.to_owned(), link: link.to_owned() }];
        let icon = Image {
            url: String::new(),
            hover_url: String::new(),
            link: String::new(),
        };

        SocialMedia {
            id: "1".to_owned(),
            icon,
            qr_image: None,
            qr_desc: qr_desc.to_owned(),
            links,
        }
    }

    #[test]
    fn a_social_link_without_a_title_is_named_after_its_site() {
        let link = "https://www.youtube.com/@genshin";

        assert_eq!(
            social_name(&media("YouTube", "Scan", link)),
            "YouTube",
            "title"
        );
        assert_eq!(
            social_name(&media("", "Scan me", link)),
            "Scan me",
            "caption"
        );
        assert_eq!(
            social_name(&media("", "", link)),
            "Social link, youtube.com",
            "site"
        );
        assert_eq!(social_name(&media("", "", "")), "Social link", "nothing");
    }

    #[test]
    fn a_banner_is_named_by_its_place_in_the_carousel() {
        assert_eq!(banner_name(0, 3), "Banner 1 of 3", "first");
        assert_eq!(banner_name(2, 3), "Banner 3 of 3", "last");
    }
}
