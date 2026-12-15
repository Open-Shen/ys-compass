//! Home: the region's art, banners, news and social links, and the Start button that runs the game.

use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Duration;

use compass_core::game::{self, GameError, Hold, Version};
use compass_core::hyp::{GameBranches, Language, Post, PostKind, Region, SocialLink, SocialMedia};
use compass_core::jobs::JobProgress;
use compass_core::network::Method;
use compass_core::openshen::ServerMode;
use compass_core::openshen::gm::{self, Panel};
use compass_core::openshen::local::{DownloadProgress, ServerFile};
use compass_core::openshen::socials::{Network, ServerSocial, web_link};
use compass_core::settings::{Install, InstallId, Lenient};
use gpui_kit::base::A11yDisabledExt as _;
use gpui_kit::component::carousel::{Carousel, CarouselContent, CarouselItem, CarouselState};
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::hover_card::HoverCard;
use gpui_kit::component::live_region::LiveRegion;
use gpui_kit::component::popover::Popover;
use gpui_kit::component::{
    ActiveTheme as _, Disableable as _, Icon, Sizable as _, WindowExt as _, h_flex, v_flex,
};
use gpui_kit::prelude::*;
use gpui_kit::{
    Anchor, AnyElement, App, ClickEvent, Div, Entity, EventEmitter, FocusHandle, FontWeight,
    ObjectFit, Pixels, Rems, Role, SharedString, Stateful, StyleRefinement, Subscription, Task,
    Text, WeakEntity, Window, div, img, text, transparent_black,
};
use reqwest::Url;
use tokio::sync::oneshot;

use super::add_install;
use super::backdrop::Backdrop;
use super::components::{
    DialogTheme, Fills, Glyph, InfoBar, MenuTrigger, PillButton, PipsPager, Press, ProgressBar,
    Severity, ToggleSwitch, UnderlineTabs, commit_focused, dialog_shell, glass_card, glass_pill,
    labelled, tooltip,
};
use super::errors::job_failure_text;
use super::hosted_address::{AddressBox, AddressLayout};
use super::mods;
use super::network::NetworkPage;
use super::play::{
    Disk, Figures, Live, OpeningFocus, PlayInput, PlayState, early_preload, gigabytes,
    hours_and_minutes, megabytes_per_second, offers_retry, opening_focus, percent, phase_text,
    play_state, remaining_text,
};
use super::remove_install;
use super::server::megabytes;
use super::tokens::{self, SidePanel, WindowProfile};
use crate::art;
use crate::games::{Games, JobKind, LaunchStep, local_http_address, region_code, selected_region};
use crate::i18n::{self, t, tf};
use crate::news::{
    BackgroundArt, News, Social, cached_server_socials, fetch_backgrounds, fetch_news,
    fetch_videos, read_server_socials,
};
use crate::runtime::{self, RuntimeTask};
use crate::store::SettingsStore;

const POST_KINDS: [PostKind; 3] = [PostKind::Activity, PostKind::Announce, PostKind::Info];
const CAROUSEL_INTERVAL: Duration = Duration::from_secs(10);

enum Remote<T> {
    Loading,
    Failed,
    Ready(T),
}

/// Whose links the social rail shows.
#[derive(Clone, Debug, PartialEq, Eq)]
enum SocialSource {
    /// Offline shows no rail.
    Hidden,
    HoYoverse,
    /// The saved Hosted address, none while unset.
    Hosted(Option<String>),
    /// The Local server, whose config file holds its address.
    Local {
        data_dir: PathBuf,
        port: u16,
    },
}

impl SocialSource {
    /// The server to read, which for Local server means reading its config file.
    fn server_address(self) -> Option<String> {
        match self {
            Self::Hosted(address) => address,
            Self::Local { data_dir, port } => {
                Some(format!("http://{}", local_http_address(port, &data_dir)))
            }
            Self::Hidden | Self::HoYoverse => None,
        }
    }
}

/// Pages Home sends the shell to.
pub(crate) enum HomeEvent {
    OpenRepair,
    OpenGameSettings,
    /// The shell runs it, since a Local launch may start the server first.
    Play(Box<Install>),
}

#[expect(
    clippy::struct_excessive_bools,
    reason = "independent hover and fetch flags"
)]
pub(crate) struct Home {
    /// The region the news comes from: the folder's own once it's read.
    region: Region,
    /// The install on show, none while a new one is being added.
    id: Option<InstallId>,
    store: Entity<SettingsStore>,
    games: Entity<Games>,
    /// Open to LAN goes through the Network page, so it locks while the server runs.
    network: Entity<NetworkPage>,
    /// Quick Settings' Server Address, while an install is on show.
    address: Option<Entity<AddressBox>>,
    /// Open Screenshot Folder's target, looked for each time Quick Settings opens.
    screenshots: Option<PathBuf>,
    language: Language,
    disk: Disk,
    branches: Remote<GameBranches>,
    news: Remote<News>,
    social_source: SocialSource,
    server_socials: Remote<Vec<ServerSocial>>,
    backgrounds: Vec<BackgroundArt>,
    background: usize,
    /// The art last shown for this region, until the fetched backgrounds arrive.
    cached_background: Option<BackgroundArt>,
    /// Is the background list still downloading?
    backgrounds_pending: bool,
    backdrop: Entity<Backdrop>,
    post_tab: usize,
    /// Shared by every button the Start slot shows, so focus survives a state change.
    play_focus: FocusHandle,
    /// Set when Home opens; Start takes focus once its state shows it starts the game.
    focus_pending: bool,
    carousel: Entity<CarouselState>,
    /// Tracked around the carousel only to tell when a banner inside it has focus.
    banners_focus: FocusHandle,
    banners_hovered: bool,
    pager_hovered: bool,
    /// The preload whose info bar was closed, so it stays closed for that version.
    dismissed_preload: Option<game::Version>,
    job_was_running: bool,
    /// One task per kind of read, so a refresh replaces the one before it.
    disk_read: Option<Task<()>>,
    branches_fetch: Option<Fetch>,
    news_fetch: Option<Fetch>,
    socials_fetch: Option<Fetch>,
    /// Apart from the news, so a slow 20 MB background doesn't hold the banners back.
    backgrounds_fetch: Option<Fetch>,
    /// The second pass that downloads the backgrounds' videos, once one can play.
    videos_fetch: Option<Fetch>,
    carousel_timer: Option<Task<()>>,
    _subscriptions: Vec<Subscription>,
}

/// A read running on tokio and the GPUI task that applies its result.
struct Fetch {
    _run: RuntimeTask<()>,
    _apply: Task<()>,
}

/// The message the info bar over the art carries, most urgent first.
enum Notice {
    Failed {
        kind: JobKind,
        text: String,
        retry: bool,
    },
    Blocked {
        title: String,
        text: String,
    },
    UpdateCheckFailed,
    Preload(game::Version),
}

impl EventEmitter<HomeEvent> for Home {}

impl Home {
    #[expect(
        clippy::too_many_arguments,
        reason = "one call site, each a handle the shell owns"
    )]
    pub(crate) fn new(
        selected: Region,
        install: Option<&Install>,
        store: Entity<SettingsStore>,
        games: Entity<Games>,
        backdrop: Entity<Backdrop>,
        network: Entity<NetworkPage>,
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
        let region = install
            .and_then(|install| install.region.known().copied())
            .unwrap_or(selected);
        let dir = art::art_dir(store.read(cx).data_dir());
        let cached_background = art::last_background(&dir, region_code(region), language.code())
            .map(|image| BackgroundArt { image, video: None, video_url: None, theme: None });

        let subscriptions = vec![
            cx.observe(&store, |this, _, cx| {
                this.sync_socials(cx);
                cx.notify();
            }),
            cx.observe(&games, |this, games, cx| {
                let running = this
                    .id
                    .as_ref()
                    .is_some_and(|id| games.read(cx).job(id).is_some());
                if this.job_was_running && !running {
                    this.read_disk(cx);
                    this.fetch_branches(cx);
                }

                this.job_was_running = running;
                cx.notify();
            }),
        ];

        let play_focus = cx.focus_handle().tab_stop(true);
        let address = install.map(|install| {
            let header = t("home.server_address");
            cx.new(|cx| {
                AddressBox::new(install, &store, header, AddressLayout::Compact, window, cx)
            })
        });

        let mut home = Self {
            region,
            id: install.map(|install| install.id.clone()),
            store,
            games,
            network,
            address,
            screenshots: None,
            language,
            disk: if install.is_some() {
                Disk::Checking
            } else {
                Disk::Empty
            },
            branches: Remote::Loading,
            news: Remote::Loading,
            social_source: SocialSource::HoYoverse,
            server_socials: Remote::Loading,
            backgrounds: Vec::new(),
            background: 0,
            cached_background,
            backgrounds_pending: true,
            backdrop,
            post_tab: 0,
            play_focus,
            focus_pending: false,
            carousel: cx.new(|_| CarouselState::new(0).with_looping(true)),
            banners_focus: cx.focus_handle(),
            banners_hovered: false,
            pager_hovered: false,
            dismissed_preload: None,
            job_was_running: false,
            disk_read: None,
            branches_fetch: None,
            news_fetch: None,
            socials_fetch: None,
            backgrounds_fetch: None,
            videos_fetch: None,
            carousel_timer: None,
            _subscriptions: subscriptions,
        };

        home.read_disk(cx);
        home.fetch_branches(cx);
        home.fetch_news(cx);
        home.sync_socials(cx);
        home.advance_carousel(window, cx);

        home
    }

    /// Focuses Start once it starts the game, unless a dialog holds focus.
    pub(crate) fn focus_start(&mut self, cx: &mut Context<'_, Self>) {
        self.focus_pending = true;
        cx.notify();
    }

    fn settle_opening_focus(&mut self, state: PlayState, window: &mut Window, cx: &mut App) {
        if !self.focus_pending {
            return;
        }

        match opening_focus(state) {
            OpeningFocus::Wait => return,
            OpeningFocus::Drop => {}
            OpeningFocus::Take => {
                let focus = self.play_focus.clone();
                // Deferred: the first Home is built before Kit's root, which the dialog check reads.
                window.defer(cx, move |window, cx| {
                    if !window.has_active_dialog(cx) {
                        focus.focus(window, cx);
                    }
                });
            }
        }

        self.focus_pending = false;
    }

    /// Does the folder hold the game, as far as Home has read it?
    pub(crate) fn holds_game(&self) -> bool {
        matches!(self.disk, Disk::Checking | Disk::Installed { .. })
    }

    /// The launcher art, which the shell draws behind every page.
    pub(crate) fn background(&self) -> Option<&BackgroundArt> {
        self.backgrounds
            .get(self.background)
            .or(self.cached_background.as_ref())
    }

    /// Every background's poster, decoded ahead so the pager switches at once.
    pub(crate) fn posters(&self) -> Vec<PathBuf> {
        self.backgrounds
            .iter()
            .map(|background| background.image.clone())
            .collect()
    }

    pub(crate) fn backgrounds_pending(&self) -> bool {
        self.backgrounds_pending
    }

    fn install(&self, cx: &App) -> Option<Install> {
        let id = self.id.as_ref()?;
        let settings = self.store.read(cx).settings();
        settings
            .installs
            .iter()
            .find(|install| install.id == *id)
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
                if let Some(region) = region.filter(|region| home.region != *region) {
                    home.region = region;
                    home.fetch_branches(cx);
                    home.fetch_news(cx);
                }

                cx.notify();
            })
            .ok();
        }));
    }

    fn fetch_branches(&mut self, cx: &mut Context<'_, Self>) {
        let region = self.region;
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
        self.news = Remote::Loading;
        self.backgrounds_pending = true;
        self.videos_fetch = None;
        let games = self.games.read(cx);
        let (client, http) = (games.client().clone(), games.http().clone());
        let dir = art::art_dir(self.store.read(cx).data_dir());
        let (region, language) = (self.region, self.language);
        let (art_client, art_http, art_dir) = (client.clone(), http.clone(), dir.clone());
        self.backgrounds_fetch = Some(Self::fetch_on_runtime(
            cx,
            async move { fetch_backgrounds(&art_client, &art_http, &art_dir, region, language).await },
            |home, backgrounds, _| {
                home.backgrounds_pending = false;
                if !backgrounds.is_empty() {
                    home.backgrounds = backgrounds;
                    home.background = 0;
                }
            },
        ));
        self.news_fetch = Some(Self::fetch_on_runtime(
            cx,
            async move { fetch_news(&client, &http, &dir, region, language).await },
            |home, fetched, cx| match fetched {
                Ok(news) => {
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

    /// Points the social rail at the mode's links; true when they changed and a read began.
    fn sync_socials(&mut self, cx: &mut Context<'_, Self>) -> bool {
        let data_dir = self.store.read(cx).data_dir().to_path_buf();
        let source = self.install(cx).map_or(SocialSource::HoYoverse, |install| {
            social_source(&install, data_dir)
        });
        if source == self.social_source {
            return false;
        }

        self.social_source = source;
        self.server_socials = Remote::Loading;
        self.load_socials(cx);
        true
    }

    /// Reads the server's socials again after a miss, and the Local config in case it was edited.
    pub(crate) fn retry_socials(&mut self, cx: &mut Context<'_, Self>) {
        if self.sync_socials(cx) {
            return;
        }

        let local = matches!(self.social_source, SocialSource::Local { .. });
        if local || matches!(self.server_socials, Remote::Failed) {
            self.load_socials(cx);
        }
    }

    /// Reads the source's socials, keeping what the rail shows until they're in.
    fn load_socials(&mut self, cx: &mut Context<'_, Self>) {
        self.socials_fetch = None;
        let source = self.social_source.clone();
        if let SocialSource::Hosted(Some(address)) = &source
            && let Some(cached) = cached_server_socials(address)
        {
            self.server_socials = Remote::Ready(cached);
            return;
        }
        if !matches!(
            source,
            SocialSource::Hosted(Some(_)) | SocialSource::Local { .. }
        ) {
            self.server_socials = Remote::Failed;
            return;
        }

        let read = async move { read_server_socials(source.server_address()?).await };
        self.socials_fetch = Some(Self::fetch_on_runtime(cx, read, |home, found, _| {
            home.server_socials = found.map_or_else(
                || {
                    tracing::debug!("no server socials, the rail stays hidden");
                    Remote::Failed
                },
                Remote::Ready,
            );
        }));
    }

    /// Downloads the backgrounds' videos, once; the shell calls it only while one could play.
    pub(crate) fn download_videos(&mut self, cx: &mut Context<'_, Self>) {
        let urls: Vec<Option<String>> = self
            .backgrounds
            .iter()
            .map(|background| {
                background
                    .video_url
                    .clone()
                    .filter(|_| background.video.is_none())
            })
            .collect();
        if self.videos_fetch.is_some() || urls.iter().all(Option::is_none) {
            return;
        }

        let games = self.games.read(cx);
        let http = games.http().clone();
        let dir = art::art_dir(self.store.read(cx).data_dir());
        self.videos_fetch = Some(Self::fetch_on_runtime(
            cx,
            async move { fetch_videos(&http, &dir, urls).await },
            |home, videos, _| {
                for (background, video) in home.backgrounds.iter_mut().zip(videos) {
                    if video.is_some() {
                        background.video = video;
                    }
                }
            },
        ));
    }

    /// Moves the banners on every 10 s, unless motion is reduced or the user is on them.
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

    /// Asks before installing the preload, which official servers refuse until it's out.
    fn confirm_install_preload(version: Version, window: &mut Window, cx: &mut Context<'_, Self>) {
        if window.has_active_dialog(cx) {
            return;
        }

        let home = cx.entity().downgrade();
        window.open_dialog(cx, move |dialog, _, cx| {
            let home = home.clone();
            let install =
                PillButton::standard("install-preload-confirm", t("home.install_preload"))
                    .on_click(move |_, window, cx| {
                        window.close_dialog(cx);
                        home.update(cx, |home, cx| home.start_job(JobKind::ApplyPreload, cx))
                            .ok();
                    });
            let cancel = PillButton::accent("install-preload-cancel", t("home.cancel"))
                .compact()
                .on_click(|_, window, cx| window.close_dialog(cx));

            dialog_shell(
                dialog,
                DialogTheme::Error,
                t("home.install_preload_title"),
                text!(tf("home.install_preload_confirm", &[("version", &version)])),
                h_flex()
                    .gap(tokens::BUTTON_GAP)
                    .child(install)
                    .child(cancel),
                cx,
            )
        });
    }

    fn play(&mut self, cx: &mut Context<'_, Self>) {
        if let Some(install) = self.install(cx) {
            cx.emit(HomeEvent::Play(Box::new(install)));
        }
    }

    fn open_add_install(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        add_install::open(self.store.clone(), self.games.clone(), window, cx);
    }

    fn select_background(&mut self, index: usize, cx: &mut Context<'_, Self>) {
        if index < self.backgrounds.len() {
            self.background = index;
            cx.notify();
        }
    }

    fn open_remove(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some(install) = self.install(cx) else {
            return;
        };

        remove_install::open(install, self.games.clone(), window, cx);
    }

    /// The Start slot's state, plus whether the game is running and a Linux runtime downloading.
    fn state(&self, install: Option<&Install>, cx: &App) -> PlayState {
        let Some(install) = install else {
            return PlayState::Install { available: true };
        };

        play_state(&self.play_input(install, cx))
    }

    fn play_input(&self, install: &Install, cx: &App) -> PlayInput<'_> {
        let activity = self.games.read(cx).activity(&install.id);
        let runner_missing = cfg!(not(windows)) && install.linux.get_or_default().runner.is_none();
        let live = match &self.branches {
            Remote::Loading => Live::Loading,
            Remote::Failed => Live::Failed,
            Remote::Ready(branches) => Live::Known(branches),
        };

        PlayInput {
            disk: &self.disk,
            live,
            activity,
            hold: if install.version_hold {
                Hold::On
            } else {
                Hold::Off
            },
            server_mode: install.server_mode.known().copied(),
            runner_missing,
        }
    }

    fn notice(&self, install: Option<&Install>, state: PlayState, cx: &App) -> Option<Notice> {
        let install = install?;
        let failure = self.games.read(cx).failure(&install.id);
        if let Some(failed) = failure.filter(|_| state_reason(state, install).is_none()) {
            return Some(Notice::Failed {
                kind: failed.kind,
                text: job_failure_text(&failed.failure),
                retry: offers_retry(failed.kind, state),
            });
        }

        if let Some((title, text)) = state_reason(state, install) {
            return Some(Notice::Blocked { title, text });
        }

        if matches!(self.branches, Remote::Failed) {
            return Some(Notice::UpdateCheckFailed);
        }

        match state {
            PlayState::Play { preload: Some(version) }
                if self.dismissed_preload != Some(version) =>
            {
                Some(Notice::Preload(version))
            }
            _ => None,
        }
    }
}

impl Render for Home {
    fn render(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let install = self.install(cx);
        let state = self.state(install.as_ref(), cx);
        self.settle_opening_focus(state, window, cx);

        let job = self
            .id
            .as_ref()
            .and_then(|id| self.games.read(cx).job(id))
            .map(|job| (job.kind, job.progress));
        let step = self
            .id
            .as_ref()
            .and_then(|id| self.games.read(cx).launch_step(id));
        let side = WindowProfile::drawn(window.viewport_size()).side_panel();
        let panel = match (job, step) {
            (Some((kind, progress)), _) => job_card(kind, progress, cx),
            (None, Some(LaunchStep::Runtime(current, total))) => runtime_card(current, total, cx),
            (None, Some(LaunchStep::Server(progress))) => server_card(progress, cx),
            (None, Some(LaunchStep::Wineserver) | None) => self.render_news(side, window, cx),
        };
        let notice = self
            .notice(install.as_ref(), state, cx)
            .map(|notice| Self::render_notice(notice, cx));

        div()
            .id("home")
            .relative()
            .size_full()
            .child(
                v_flex()
                    .size_full()
                    .pt(tokens::HOME_MARGIN_TOP)
                    .px(tokens::PAGE_MARGIN_X)
                    .pb(tokens::PAGE_MARGIN_X)
                    .child(div().flex_1().min_h_0())
                    .child(div().w(side.width).mb(side.gap).child(panel))
                    .child(
                        h_flex()
                            .h(tokens::BUTTON_HEIGHT)
                            .justify_between()
                            .child(self.render_start(install.as_ref(), state, side.width, cx))
                            .child(
                                h_flex()
                                    .gap(tokens::BUTTON_GAP)
                                    .child(Self::render_playtime(install.as_ref(), window, cx))
                                    .child(self.render_quick_settings(
                                        install.as_ref().filter(|_| {
                                            matches!(self.disk, Disk::Installed { .. })
                                        }),
                                        state,
                                        window,
                                        cx,
                                    )),
                            ),
                    ),
            )
            .when_some(notice, |el, notice| {
                el.child(
                    h_flex()
                        .absolute()
                        .top(tokens::PRELOAD_TOP)
                        .left(tokens::PAGE_MARGIN_X)
                        .right(tokens::PAGE_MARGIN_X + tokens::PRELOAD_RIGHT)
                        .justify_center()
                        .child(notice),
                )
            })
            .children(self.render_social(window, cx))
            .when(
                self.backgrounds.len() > 1 || self.backdrop.read(cx).playing_video(),
                |el| el.child(self.render_pager(window, cx)),
            )
    }
}

impl Home {
    fn render_notice(notice: Notice, cx: &mut Context<'_, Self>) -> AnyElement {
        let bar = match notice {
            Notice::Failed { kind, text, retry } => {
                let title = tf("home.job_failed_title", &[("job", &kind.label())]);
                let bar = InfoBar::new("home-notice", title, text).severity(Severity::Error);
                bar.when(retry, |bar| {
                    bar.action(
                        PillButton::standard("job-retry", t("home.retry"))
                            .on_click(cx.listener(move |this, _, _, cx| this.start_job(kind, cx))),
                    )
                })
            }
            Notice::Blocked { title, text } => InfoBar::new("home-notice", title, text),
            Notice::UpdateCheckFailed => InfoBar::new(
                "home-notice",
                t("home.update_check_failed"),
                t("home.update_check_failed_detail"),
            )
            .action(
                PillButton::standard("branches-retry", t("home.retry")).on_click(cx.listener(
                    |this, _, _, cx| {
                        this.branches = Remote::Loading;
                        this.fetch_branches(cx);
                        cx.notify();
                    },
                )),
            ),
            Notice::Preload(version) => InfoBar::new(
                "home-notice",
                t("home.preload_title"),
                tf("home.preload_offered", &[("version", &version)]),
            )
            .action(
                PillButton::accent("preload", t("home.preload"))
                    .compact()
                    .on_click(cx.listener(|this, _, _, cx| this.start_job(JobKind::Preload, cx))),
            )
            .on_close(
                t("home.dismiss"),
                cx.listener(move |this, _, _, cx| {
                    this.dismissed_preload = Some(version);
                    cx.notify();
                }),
            ),
        };

        div()
            .w_full()
            .max_w(tokens::INFO_BAR_MAX)
            .shadow(tokens::shadow_z16())
            .rounded(tokens::RADIUS_TILE)
            .child(bar)
            .into_any_element()
    }

    /// The carousel over the Events, Notices and Info tabs, in one glass card.
    fn render_news(
        &self,
        side: SidePanel,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> AnyElement {
        let palette = tokens::palette(cx);
        let banners = match &self.news {
            Remote::Ready(news) if !news.banners.is_empty() => {
                Some(self.render_banners(news, window, cx))
            }
            _ => None,
        };
        let home = cx.entity().downgrade();
        let tabs = UnderlineTabs::new(
            "post-tabs",
            t("home.news"),
            vec![
                (t("home.posts_events").into(), Some(Glyph::Calendar)),
                (t("home.posts_notices").into(), Some(Glyph::Megaphone)),
                (t("home.posts_info").into(), Some(Glyph::Info)),
            ],
            self.post_tab,
            move |index, _, cx| {
                let _ = home.update(cx, |home, cx| {
                    home.post_tab = index;
                    cx.notify();
                });
            },
        );

        glass_card(cx)
            .id("news")
            .role(Role::Region)
            .aria_label(t("home.news"))
            .w_full()
            .p(tokens::CAROUSEL_INSET)
            .child(
                div()
                    .relative()
                    .h(side.carousel)
                    .rounded(tokens::RADIUS_PANEL)
                    .overflow_hidden()
                    .bg(palette.carousel)
                    .children(banners),
            )
            .child(
                v_flex()
                    .h(side.news)
                    .pt(tokens::BUTTON_GAP)
                    .px(tokens::NEWS_INSET)
                    .gap(tokens::BUTTON_GAP)
                    .child(tabs)
                    .child(self.render_posts(window, cx)),
            )
            .into_any_element()
    }

    fn render_posts(&self, window: &mut Window, cx: &mut Context<'_, Self>) -> AnyElement {
        let palette = tokens::palette(cx);
        let status = |text: String| {
            div()
                .text_size(tokens::TEXT_CAPTION)
                .text_color(palette.text_secondary)
                .child(Text::new_inaccessible(text.into()))
        };
        let news = match &self.news {
            Remote::Loading => return div().into_any_element(),
            Remote::Failed => {
                return h_flex()
                    .id("news-failed")
                    .role(Role::Status)
                    .aria_label(t("home.news_failed"))
                    .gap(tokens::BUTTON_GAP)
                    .child(status(t("home.news_failed")).flex_1())
                    .child(
                        PillButton::standard("news-retry", t("home.retry")).on_click(cx.listener(
                            |this, _, _, cx| {
                                this.fetch_news(cx);
                                cx.notify();
                            },
                        )),
                    )
                    .into_any_element();
            }
            Remote::Ready(news) => news,
        };

        let kind = POST_KINDS[self.post_tab];
        let posts: Vec<&Post> = news.posts.iter().filter(|post| post.kind == kind).collect();
        if posts.is_empty() {
            return status(t("home.news_empty")).into_any_element();
        }

        v_flex()
            .id("posts")
            .role(Role::List)
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .gap(tokens::NEWS_ROW_GAP)
            .children(posts.into_iter().map(|post| post_row(post, window, cx)))
            .into_any_element()
    }

    fn render_banners(
        &self,
        news: &News,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> AnyElement {
        let palette = tokens::palette(cx);
        let state = &self.carousel;
        let count = news.banners.len();
        let clear = transparent_black();
        let items = news
            .banners
            .iter()
            .enumerate()
            .map(|(index, (banner, image))| {
                // Kit pads each slide 16 px, which shows as a dark gap while they move.
                let item = CarouselItem::new(
                    SharedString::from(format!("banner-{}", banner.id)),
                    index,
                    state,
                )
                .pl_0();
                // GPUI doesn't clip a child to its parent's corners, so the image rounds itself.
                let picture = img(image.clone())
                    .size_full()
                    .rounded(tokens::RADIUS_PANEL)
                    .object_fit(ObjectFit::Cover);
                let link = banner.image.link.clone();
                if link.is_empty() {
                    return item.child(picture);
                }

                let press = Press {
                    role: Role::Link,
                    label: banner_name(index, count).into(),
                    fills: Fills {
                        rest: clear,
                        hover: clear,
                        pressed: clear,
                        disabled: clear,
                    },
                    text: Fills::text(palette),
                    disabled: false,
                    focus: None,
                };

                item.child(
                    press
                        .build(("banner-link", index), window, cx)
                        .size_full()
                        .child(picture)
                        .on_click(move |_, _, cx| cx.open_url(&link)),
                )
            })
            .collect::<Vec<_>>();
        let selected = state.read(cx).selected_index().unwrap_or(0);
        let names = (0..count)
            .map(|index| banner_name(index, count).into())
            .collect();
        let carousel = state.clone();
        let pips = PipsPager::new(
            "banner-pips",
            t("home.banners"),
            names,
            selected,
            tokens::PIP_MINI,
            move |index, _, cx| {
                carousel.update(cx, |carousel, cx| {
                    carousel.select_index(index, cx);
                });
            },
        );

        div()
            .id("banner-area")
            .relative()
            .size_full()
            .track_focus(&self.banners_focus)
            .on_hover(cx.listener(|this, hovered: &bool, _, _| {
                this.banners_hovered = *hovered;
            }))
            .child(
                Carousel::new("banners", state)
                    .accessibility_label(t("home.banners"))
                    .size_full()
                    .child(
                        CarouselContent::new(state)
                            .track_style(StyleRefinement::default().ml_0())
                            .size_full()
                            .children(items),
                    ),
            )
            .when(count > 1, |el| {
                el.child(
                    h_flex()
                        .absolute()
                        .bottom_0()
                        .left_0()
                        .right_0()
                        .justify_center()
                        .child(
                            // Sits over the banner's link, so a press on the pips mustn't open it.
                            div()
                                .occlude()
                                .px(tokens::CAROUSEL_INSET)
                                .rounded_t(tokens::RADIUS_OVERLAY)
                                .bg(palette.carousel_pips)
                                .child(pips),
                        ),
                )
            })
            .into_any_element()
    }

    /// The accent Start pill, or Install Game on a region without the game.
    fn render_start(
        &self,
        install: Option<&Install>,
        state: PlayState,
        width: Pixels,
        cx: &mut Context<'_, Self>,
    ) -> AnyElement {
        let listed = install.is_some();
        let running = self
            .id
            .as_ref()
            .is_some_and(|id| self.games.read(cx).is_running(id));
        let launching = self
            .id
            .as_ref()
            .is_some_and(|id| self.games.read(cx).launch_step(id).is_some());
        let waiting = self
            .id
            .as_ref()
            .is_some_and(|id| self.games.read(cx).waits_for_game(id));
        let button = |label: String, glyph: Glyph| {
            PillButton::accent("start", label)
                .glyph(glyph)
                .width(width)
                .track_focus(&self.play_focus)
        };

        let start = match state {
            PlayState::Install { available } => button(t("home.install_game"), Glyph::Download)
                .when(listed && !available, PillButton::disabled)
                .on_click(cx.listener(move |this, _, window, cx| {
                    if listed {
                        this.start_job(JobKind::Install, cx);
                    } else {
                        this.open_add_install(window, cx);
                    }
                })),
            PlayState::Checking | PlayState::Missing | PlayState::Unreleased { .. } => {
                button(t("home.start_game"), Glyph::ChevronDoubleRight).disabled()
            }
            PlayState::Update => button(t("home.update_game"), Glyph::Sync)
                .on_click(cx.listener(|this, _, _, cx| this.start_job(JobKind::Update, cx))),
            PlayState::Resume => button(t("home.resume"), Glyph::Play)
                .on_click(cx.listener(|this, _, _, cx| this.start_job(JobKind::Update, cx))),
            PlayState::Play { .. } => button(t("home.start_game"), Glyph::ChevronDoubleRight)
                .on_click(cx.listener(|this, _, _, cx| this.play(cx))),
            PlayState::NeedsRunner => button(t("home.choose_runner"), Glyph::ChevronDoubleRight)
                .on_click(cx.listener(|_, _, _, cx| cx.emit(HomeEvent::OpenGameSettings))),
            PlayState::Running if launching => {
                button(t("home.cancel"), Glyph::Close).on_click(cx.listener(|this, _, _, cx| {
                    if let Some(id) = this.id.clone() {
                        this.games.update(cx, |games, _| games.stop_launch(&id));
                    }
                }))
            }
            PlayState::Running if running => {
                button(t("home.game_running"), Glyph::ChevronDoubleRight).disabled()
            }
            PlayState::Running => button(t("home.starting"), Glyph::ChevronDoubleRight).disabled(),
            PlayState::Removing => button(t("home.removing"), Glyph::Delete).disabled(),
            PlayState::Settling if waiting => {
                button(t("home.cancel"), Glyph::Close).on_click(cx.listener(|this, _, _, cx| {
                    if let Some(id) = this.id.clone() {
                        this.games
                            .update(cx, |games, cx| games.stop_waiting(&id, cx));
                    }
                }))
            }
            PlayState::Settling => button(t("home.restoring"), Glyph::Sync).disabled(),
            PlayState::Job => button(t("home.pause_cancel"), Glyph::Pause).on_click(cx.listener(
                |this, _, _, cx| {
                    if let Some(id) = &this.id {
                        this.games.read(cx).cancel(id);
                    }
                },
            )),
        };

        let tip = match (state, &self.disk) {
            (PlayState::Running, _) => Some(t("home.running_reason")),
            (PlayState::Settling, _) if waiting => Some(t("job.error_settling_running")),
            (_, Disk::Installed { version: Some(version), .. }) => {
                Some(tf("home.version_tooltip", &[("version", version)]))
            }
            _ => None,
        };

        div()
            .id("start-slot")
            .when_some(tip, |el, tip| el.tooltip(tooltip(tip)))
            .child(start)
            .into_any_element()
    }

    /// The glass pill with the total playtime; its flyout holds the statistics Compass keeps.
    fn render_playtime(
        install: Option<&Install>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> AnyElement {
        let secs = install.map_or(0, |install| install.play_time_secs);
        let (hours, minutes) = hours_and_minutes(secs);
        let figure = tf("home.playtime", &[("hours", &hours), ("minutes", &minutes)]);
        let label = tf("home.playtime_label", &[("time", &figure)]);
        let pill =
            glass_pill("playtime", Glyph::Clock, figure.clone(), window, cx).aria_label(label);

        Popover::new("playtime-stats")
            .anchor(Anchor::BottomRight)
            .trigger(MenuTrigger::new(pill))
            .content(move |_, _, cx| {
                let palette = tokens::palette(cx);
                let total = if secs == 0 {
                    t("home.never_played")
                } else {
                    figure.clone()
                };

                v_flex()
                    .w(tokens::FLYOUT_WIDTH)
                    .gap(tokens::BUTTON_GAP)
                    .child(
                        div()
                            .text_size(tokens::TEXT_BODY)
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(t("home.playtime_stats")),
                    )
                    .child(
                        h_flex()
                            .justify_between()
                            .text_size(tokens::TEXT_CAPTION)
                            .child(
                                div()
                                    .text_color(palette.text_secondary)
                                    .child(t("home.playtime_total")),
                            )
                            .child(
                                div()
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(tokens::accent(cx))
                                    .child(total),
                            ),
                    )
            })
            .into_any_element()
    }

    /// Collapse's Quick Settings; `installed` is the install only while its game is on disk.
    fn render_quick_settings(
        &self,
        installed: Option<&Install>,
        state: PlayState,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> AnyElement {
        let home = cx.entity().downgrade();
        let probe = home.clone();
        let folder = installed.map(|install| install.folder.clone());
        let version = match &self.disk {
            Disk::Installed { version, .. } => *version,
            _ => None,
        };
        let early_preload =
            installed.and_then(|install| early_preload(&self.play_input(install, cx)));
        let actions = Rc::new(QuickActions {
            install: installed.cloned(),
            version,
            early_preload,
            store: self.store.clone(),
            games: self.games.clone(),
            network: self.network.clone(),
            address: self.address.clone(),
            screenshots: installed.and(self.screenshots.clone()),
            can_repair: matches!(
                state,
                PlayState::Resume
                    | PlayState::Play { .. }
                    | PlayState::NeedsRunner
                    | PlayState::Unreleased { .. }
            ),
            busy: matches!(
                state,
                PlayState::Job | PlayState::Running | PlayState::Settling | PlayState::Removing
            ),
        });
        let pill = glass_pill(
            "quick-settings",
            Glyph::AppSettings,
            t("home.quick_settings"),
            window,
            cx,
        );

        Popover::new("quick-settings-flyout")
            .anchor(Anchor::BottomRight)
            .offset(tokens::POPOVER_GAP)
            .p(tokens::CARD_PAD)
            .trigger(MenuTrigger::new(pill))
            .on_open_change(move |open, window, cx| {
                if *open {
                    let screenshots = folder.as_deref().and_then(screenshots_folder);
                    let _ = probe.update(cx, |home, cx| {
                        home.screenshots = screenshots;
                        cx.notify();
                    });
                } else {
                    // Closing saves a half-typed address, as leaving any box does.
                    commit_focused(window, cx);
                }
            })
            .content(move |_, window, cx| {
                let popover = cx.entity().downgrade();
                let dismiss: Dismiss = Rc::new(move |window, cx| {
                    let _ = popover.update(cx, |popover, cx| popover.dismiss(window, cx));
                });
                quick_settings_flyout(&actions, &home, &dismiss, window, cx)
            })
            .into_any_element()
    }

    /// Collapse's social rail: the region's community icons, under the band on the right edge.
    fn render_social(&self, window: &mut Window, cx: &mut Context<'_, Self>) -> Option<AnyElement> {
        let tiles: Vec<AnyElement> = match (&self.social_source, &self.news, &self.server_socials) {
            (SocialSource::HoYoverse, Remote::Ready(news), _) => news
                .social
                .iter()
                .map(|social| social_tile(social, window, cx))
                .collect(),
            (SocialSource::Hosted(_) | SocialSource::Local { .. }, _, Remote::Ready(socials)) => {
                socials
                    .iter()
                    .map(|social| server_social_tile(social, window, cx))
                    .collect()
            }
            _ => return None,
        };
        if tiles.is_empty() {
            return None;
        }

        let palette = tokens::palette(cx);
        let bottom = tokens::PAGE_MARGIN_X + tokens::BUTTON_HEIGHT + tokens::SOCIAL_BOTTOM;
        let room = window.viewport_size().height - tokens::TOP_BAND - tokens::SOCIAL_TOP - bottom;

        Some(
            // Collapse's rail scrolls, hiding its bar, when the window is too short for it.
            v_flex()
                .id("social-rail")
                .absolute()
                .top(tokens::SOCIAL_TOP)
                .right(tokens::SOCIAL_EDGE)
                .max_h(social_rail_height(room))
                .overflow_y_scroll()
                .role(Role::Group)
                .aria_label(t("home.social"))
                .p(tokens::SOCIAL_PAD * 2.)
                .gap(tokens::SOCIAL_PAD * 2.)
                .rounded(tokens::RADIUS_PANEL)
                .bg(palette.social_rail)
                .shadow(tokens::shadow_z32())
                .children(tiles)
                .into_any_element(),
        )
    }

    /// The background pager, then the video's controls, shown on hover over the top of the art.
    fn render_pager(&self, window: &mut Window, cx: &mut Context<'_, Self>) -> Div {
        let shown = self.pager_hovered || window.last_input_was_keyboard();
        let video = shown
            .then(|| self.render_video_controls(window, cx))
            .flatten();
        let palette = tokens::palette(cx);
        let custom = self.backdrop.read(cx).showing_custom();
        let count = if custom { 0 } else { self.backgrounds.len() };
        let current = self.background;
        let names = (0..count)
            .map(|index| background_name(index, count).into())
            .collect();
        let home = cx.entity().downgrade();
        let pips = PipsPager::new(
            "background-pips",
            t("home.backgrounds"),
            names,
            current,
            tokens::PIP_MEDIUM,
            move |index, _, cx| {
                let _ = home.update(cx, |home, cx| home.select_background(index, cx));
            },
        );
        let pill = (shown && count > 1).then(|| {
            let previous = (current + count - 1) % count;
            let next = (current + 1) % count;
            h_flex()
                .max_w(tokens::INFO_BAR_MAX)
                .px(tokens::PAGER_PAD.width)
                .py(tokens::PAGER_PAD.height)
                .gap(tokens::BUTTON_GAP)
                .rounded(tokens::RADIUS_CARD)
                .bg(palette.combo)
                .child(
                    div()
                        .pl(tokens::BUTTON_GAP)
                        .text_size(tokens::TEXT_CAPTION)
                        .font_weight(FontWeight::BOLD)
                        .child(format!("{} / {count}", current + 1)),
                )
                .child(
                    round_button(
                        "background-previous",
                        Glyph::ChevronLeft,
                        t("home.previous"),
                        window,
                        cx,
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.select_background(previous, cx);
                    })),
                )
                .child(pips)
                .child(
                    round_button(
                        "background-next",
                        Glyph::ChevronRight,
                        t("home.next"),
                        window,
                        cx,
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.select_background(next, cx);
                    })),
                )
        });

        h_flex()
            .absolute()
            .top_0()
            .left_0()
            .right(tokens::PRELOAD_RIGHT)
            .justify_center()
            .child(
                h_flex()
                    .id("background-pager")
                    .min_w(tokens::PAGER_HOVER.width)
                    .min_h(tokens::PAGER_HOVER.height)
                    .pt(tokens::PAGER_TOP)
                    .justify_center()
                    .items_start()
                    .on_hover(cx.listener(|this, hovered: &bool, _, cx| {
                        this.pager_hovered = *hovered;
                        cx.notify();
                    }))
                    .child(
                        v_flex()
                            .items_center()
                            .gap(tokens::CARD_PAD)
                            .children(pill)
                            .children(video),
                    ),
            )
    }

    /// Play or Pause in their own glass pill, while a video background plays.
    fn render_video_controls(
        &self,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Option<Div> {
        let paused = self.backdrop.read(cx).video()?;
        let (glyph, label) = if paused {
            (Glyph::Play, t("home.video_play"))
        } else {
            (Glyph::Pause, t("home.video_pause"))
        };
        let store = self.store.clone();
        let toggle = round_button("background-video-play", glyph, label, window, cx).on_click(
            move |_, _, cx| {
                store.update(cx, |store, cx| {
                    store.update_launcher(
                        |launcher| {
                            let region = selected_region(launcher);
                            let paused = &mut launcher.background_mut().paused;
                            if paused.contains(&region) {
                                paused.retain(|known| *known != region);
                            } else {
                                paused.push(region);
                            }
                        },
                        cx,
                    );
                });
            },
        );

        Some(
            h_flex()
                .p(tokens::CAROUSEL_INSET)
                .rounded(tokens::RADIUS_OVERLAY)
                .bg(tokens::palette(cx).combo)
                .child(toggle),
        )
    }
}

/// What the Quick Settings flyout can offer for the install as it stands.
struct QuickActions {
    /// The install, while its game is on disk.
    install: Option<Install>,
    version: Option<Version>,
    /// The finished preload Install Preload offers, before its version is out.
    early_preload: Option<Version>,
    screenshots: Option<PathBuf>,
    store: Entity<SettingsStore>,
    games: Entity<Games>,
    network: Entity<NetworkPage>,
    address: Option<Entity<AddressBox>>,
    can_repair: bool,
    busy: bool,
}

type Dismiss = Rc<dyn Fn(&mut Window, &mut App)>;

/// Closes the flyout, then runs `action`.
fn dismissing(
    dismiss: &Dismiss,
    action: impl Fn(&mut Window, &mut App) + 'static,
) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
    let dismiss = Rc::clone(dismiss);
    move |_, window, cx| {
        dismiss(window, cx);
        action(window, cx);
    }
}

/// Collapse's Quick Settings groups, minus what Compass doesn't do, plus Custom Server.
fn quick_settings_flyout(
    actions: &QuickActions,
    home: &WeakEntity<Home>,
    dismiss: &Dismiss,
    window: &mut Window,
    cx: &mut App,
) -> Stateful<Div> {
    let folder = actions
        .install
        .as_ref()
        .map(|install| install.folder.clone());
    let screenshots = actions.screenshots.clone();
    let custom_server = custom_server(actions, cx);
    let room = window.viewport_size().height
        - tokens::TOP_BAND
        - tokens::PAGE_MARGIN_X
        - tokens::BUTTON_HEIGHT
        - tokens::POPOVER_GAP
        - tokens::POPOVER_RING;
    // The padding sits inside the cap, so the scrolling body gets what's left.
    let body = room.min(tokens::QUICK_SETTINGS_MAX_HEIGHT) - tokens::CARD_PAD * 2.;

    v_flex()
        .id("quick-settings-body")
        .w(tokens::QUICK_SETTINGS_WIDTH)
        .max_h(body)
        .overflow_y_scroll()
        .gap(tokens::CARD_PAD)
        .child(flyout_title(t("home.quick_settings")))
        .child(flyout_button(
            "open-game-folder",
            Glyph::Folder,
            t("home.open_game_folder"),
            Emphasis::Accent,
            folder.map(|folder| {
                dismissing(dismiss, move |_, cx| {
                    cx.open_with_system(&folder);
                })
            }),
            window,
            cx,
        ))
        .when_some(screenshots, |el, screenshots| {
            el.child(flyout_button(
                "open-screenshots",
                Glyph::Image,
                t("home.open_screenshots"),
                Emphasis::Standard,
                Some(dismissing(dismiss, move |_, cx| {
                    cx.open_with_system(&screenshots);
                })),
                window,
                cx,
            ))
        })
        .child(flyout_title(t("home.game_installation")))
        .children(installation_buttons(actions, home, dismiss, window, cx))
        .when_some(actions.install.as_ref(), |el, install| {
            el.child(flyout_title(t("home.startup_args_group")))
                .child(other_mods_switch(install, &actions.store, cx))
        })
        .when(!custom_server.is_empty(), |el| {
            el.child(flyout_title(t("home.custom_server")))
                .children(custom_server)
        })
}

/// Switches the install's library mods on or off, all at once.
///
/// The GM UI isn't a library mod.
fn other_mods_switch(install: &Install, store: &Entity<SettingsStore>, cx: &App) -> AnyElement {
    let label = t("home.enable_other_mods");
    let on = install.mods.known().map(|mods| mods.others_enabled);
    let (id, store) = (install.id.clone(), store.clone());
    let switch = ToggleSwitch::new("quick-other-mods", label.clone(), move |on, _, cx| {
        store.update(cx, |store, cx| {
            store.update_installs(
                |installs| {
                    let found = installs.iter_mut().find(|install| install.id == id);
                    if let Some(Lenient::Known(mods)) = found.map(|install| &mut install.mods) {
                        mods.others_enabled = on;
                    }
                },
                cx,
            );
        });
    })
    .state_text(t(if on == Some(true) {
        "settings.enabled"
    } else {
        "settings.disabled"
    }))
    .when(on == Some(true), ToggleSwitch::on)
    // A newer version's mods table launches nothing and is read only, as on the Mods page.
    .when(on.is_none(), ToggleSwitch::disabled);

    v_flex()
        .gap(tokens::LABEL_GAP)
        .child(labelled(label, switch))
        .when(on.is_none(), |row| {
            row.child(flyout_caption(t("mods.newer_version"), cx))
        })
        .into_any_element()
}

/// Draws the Custom Server group's rows, none in Official.
fn custom_server(actions: &QuickActions, cx: &App) -> Vec<AnyElement> {
    let Some(install) = &actions.install else {
        return Vec::new();
    };
    let Some(&mode) = install.server_mode.known() else {
        return Vec::new();
    };

    let gm_panel = actions.games.read(cx).gm_panel();
    custom_server_rows(mode, install.region.known(), actions.version, gm_panel)
        .into_iter()
        .filter_map(|row| match row {
            ServerRow::GmUi => Some(gm_ui_switch(install, &actions.games, cx)),
            ServerRow::Address => actions.address.clone().map(IntoElement::into_any_element),
            ServerRow::OpenToLan => Some(open_to_lan(&actions.store, &actions.network, cx)),
        })
        .collect()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ServerRow {
    GmUi,
    Address,
    OpenToLan,
}

/// Picks the Custom Server rows for an install's mode, with the GM UI only where the panel fits.
fn custom_server_rows(
    mode: ServerMode,
    region: Option<&Region>,
    version: Option<Version>,
    gm_panel: Panel,
) -> Vec<ServerRow> {
    let last = match mode {
        ServerMode::Official => return Vec::new(),
        ServerMode::Offline => None,
        ServerMode::Hosted => Some(ServerRow::Address),
        ServerMode::LocalServer => Some(ServerRow::OpenToLan),
    };
    let gm_ui = gm::fits(region, version, gm_panel).then_some(ServerRow::GmUi);

    gm_ui.into_iter().chain(last).collect()
}

/// The Mods page's GM panel switch, with its download caption.
fn gm_ui_switch(install: &Install, games: &Entity<Games>, cx: &App) -> AnyElement {
    let label = t("home.enable_gm_ui");
    let switch = mods::gm_switch("quick-gm-ui", label.clone(), install, games);
    let games = games.read(cx);
    let caption = mods::gm_caption(games.gm_download(), install, games.gm_panel());

    v_flex()
        .gap(tokens::LABEL_GAP)
        .child(labelled(label, switch))
        .child(flyout_caption(caption, cx))
        .into_any_element()
}

/// Bound to the global network method, through the Network page so a running server locks it.
fn open_to_lan(
    store: &Entity<SettingsStore>,
    network: &Entity<NetworkPage>,
    cx: &App,
) -> AnyElement {
    let method = store.read(cx).settings().network.get_or_default().method;
    let page = network.read(cx);
    let (locked, read_only) = (page.method_locked(cx), page.read_only(cx));
    let (store, network) = (store.clone(), network.clone());
    let checkbox = Checkbox::new("quick-open-to-lan")
        .label(t("home.open_to_lan"))
        .checked(lan_open(method))
        .disabled(locked)
        .on_click(move |_, _, cx| {
            let method = store.read(cx).settings().network.get_or_default().method;
            network.update(cx, |page, cx| page.select_method(lan_toggled(method), cx));
        });

    let caption = if read_only {
        t("network.read_only")
    } else if locked {
        t("network.locked")
    } else {
        t("home.open_to_lan_help")
    };

    v_flex()
        .gap(tokens::LABEL_GAP)
        .child(checkbox)
        .child(flyout_caption(caption, cx))
        .into_any_element()
}

/// Is Open to LAN ticked? Any method but Local only lets others join.
fn lan_open(method: Method) -> bool {
    method != Method::LocalOnly
}

/// Picks the method a press on Open to LAN switches to.
fn lan_toggled(method: Method) -> Method {
    if lan_open(method) {
        Method::LocalOnly
    } else {
        Method::Lan
    }
}

fn flyout_caption(text: String, cx: &App) -> Div {
    div()
        .text_size(tokens::TEXT_CAPTION)
        .text_color(tokens::palette(cx).text_secondary)
        .child(text)
}

fn flyout_title(text: String) -> Div {
    div()
        .text_size(tokens::TEXT_BODY)
        .font_weight(FontWeight::SEMIBOLD)
        .child(text)
}

/// Game Installation group; Repair and Uninstall need the game, Install Preload a finished preload.
fn installation_buttons(
    actions: &QuickActions,
    home: &WeakEntity<Home>,
    dismiss: &Dismiss,
    window: &mut Window,
    cx: &mut App,
) -> Vec<AnyElement> {
    let (repair, remove, relocate, early) =
        (home.clone(), home.clone(), home.clone(), home.clone());
    let installed = actions.install.is_some();
    let relocate = flyout_button(
        "change-game-location",
        Glyph::FolderOpen,
        t("home.change_game_location"),
        Emphasis::Standard,
        (!actions.busy).then(|| {
            dismissing(dismiss, move |window, cx| {
                let _ = relocate.update(cx, |home, cx| {
                    let (store, games) = (home.store.clone(), home.games.clone());
                    add_install::change_location(store, games, window, cx);
                });
            })
        }),
        window,
        cx,
    )
    .into_any_element();
    if !installed {
        return vec![relocate];
    }

    let install_preload = actions.early_preload.map(|version| {
        flyout_button(
            "install-preload",
            Glyph::Download,
            t("home.install_preload"),
            Emphasis::Standard,
            Some(dismissing(dismiss, move |window, cx| {
                let _ = early.update(cx, |_, cx| {
                    Home::confirm_install_preload(version, window, cx);
                });
            })),
            window,
            cx,
        )
        .into_any_element()
    });

    let mut buttons = vec![
        flyout_button(
            "repair-game",
            Glyph::Repair,
            t("home.repair_game"),
            Emphasis::Accent,
            actions.can_repair.then(|| {
                dismissing(dismiss, move |_, cx| {
                    let _ = repair.update(cx, |_, cx| cx.emit(HomeEvent::OpenRepair));
                })
            }),
            window,
            cx,
        )
        .into_any_element(),
        flyout_button(
            "uninstall-game",
            Glyph::Delete,
            t("home.uninstall_game"),
            Emphasis::Standard,
            (!actions.busy).then(|| {
                dismissing(dismiss, move |window, cx| {
                    let _ = remove.update(cx, |home, cx| home.open_remove(window, cx));
                })
            }),
            window,
            cx,
        )
        .into_any_element(),
        relocate,
    ];
    if let Some(install_preload) = install_preload {
        buttons.insert(1, install_preload);
    }

    buttons
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Emphasis {
    Accent,
    Standard,
}

/// A full-width flyout button, its glyph and label on the left, disabled without `on_click`.
fn flyout_button(
    id: &'static str,
    glyph: Glyph,
    label: String,
    emphasis: Emphasis,
    on_click: Option<impl Fn(&ClickEvent, &mut Window, &mut App) + 'static>,
    window: &mut Window,
    cx: &mut App,
) -> impl IntoElement {
    let palette = tokens::palette(cx);
    let accent = tokens::accent(cx);
    let enabled = on_click.is_some();
    let (fills, text) = match emphasis {
        Emphasis::Accent => (
            Fills {
                rest: accent,
                hover: accent.opacity(0.9),
                pressed: accent.opacity(0.8),
                disabled: palette.accent_disabled,
            },
            Fills {
                rest: palette.on_accent,
                hover: palette.on_accent_hover,
                pressed: palette.on_accent_pressed,
                disabled: palette.on_accent_disabled,
            },
        ),
        Emphasis::Standard => (
            Fills {
                rest: palette.control,
                hover: palette.control_hover,
                pressed: palette.control_pressed,
                disabled: palette.control_disabled,
            },
            Fills::text(palette),
        ),
    };

    Press {
        role: Role::Button,
        label: label.clone().into(),
        fills,
        text,
        disabled: !enabled,
        focus: None,
    }
    .build(id, window, cx)
    .w_full()
    .h(tokens::CONTROL_HEIGHT)
    .px(tokens::BUTTON_PAD_X)
    .gap(tokens::BUTTON_GAP)
    .rounded(tokens::RADIUS_FIELD)
    .text_size(tokens::TEXT_BODY)
    .font_weight(FontWeight::MEDIUM)
    .child(Icon::new(glyph).with_size(tokens::ICON))
    .child(Text::new_inaccessible(label.into()))
    .when_some(on_click, StatefulInteractiveElement::on_click)
    .a11y_disabled(!enabled)
}

/// Finds `ScreenShot` inside the game folder, once the game has made it.
fn screenshots_folder(folder: &Path) -> Option<PathBuf> {
    // Wine ignores case, so the game writes into a `screenshot` copied over from elsewhere.
    std::fs::read_dir(folder)
        .ok()?
        .flatten()
        .map(|entry| entry.path())
        .find(|path| {
            let named = path
                .file_name()
                .is_some_and(|name| name.eq_ignore_ascii_case("ScreenShot"));
            named && path.is_dir()
        })
}

/// A small round button that only fills under the pointer, for the pager's steps.
fn round_button(
    id: &'static str,
    glyph: Glyph,
    label: String,
    window: &mut Window,
    cx: &mut App,
) -> Stateful<Div> {
    let palette = tokens::palette(cx);
    let clear = transparent_black();

    Press {
        role: Role::Button,
        label: label.clone().into(),
        fills: Fills {
            rest: clear,
            hover: palette.nav_hover,
            pressed: palette.nav_pressed,
            disabled: clear,
        },
        text: Fills::text(palette),
        disabled: false,
        focus: None,
    }
    .build(id, window, cx)
    .justify_center()
    .size(tokens::PIP_MEDIUM)
    .rounded(tokens::pill(tokens::PIP_MEDIUM))
    .tooltip(tooltip(label))
    .child(Icon::new(glyph).with_size(tokens::ICON_SMALL))
}

/// The progress card that stands in for the news while a job runs.
fn job_card(kind: JobKind, progress: JobProgress, cx: &App) -> AnyElement {
    let figures = Figures::of(&progress);
    let title = tf(
        "home.job_phase",
        &[
            ("job", &kind.label()),
            ("phase", &phase_text(progress.phase)),
        ],
    );
    let sizes = tf(
        "home.sizes",
        &[
            ("done", &gigabytes(figures.current)),
            ("total", &gigabytes(figures.total)),
        ],
    );
    let speed = tf(
        "job.speed",
        &[("speed", &megabytes_per_second(figures.bytes_per_second))],
    );
    let part = (progress.manifests > 1).then(|| {
        tf(
            "job.part",
            &[("part", &progress.manifest), ("parts", &progress.manifests)],
        )
    });
    let remaining = figures.remaining().map(remaining_text);

    progress_card(
        title,
        figures.percent(),
        sizes,
        part,
        Some(speed),
        remaining,
        cx,
    )
}

/// The runtime a Linux launch downloads first, in the same card a job uses.
fn runtime_card(current: u64, total: u64, cx: &App) -> AnyElement {
    let sizes = tf(
        "home.sizes",
        &[("done", &gigabytes(current)), ("total", &gigabytes(total))],
    );

    progress_card(
        t("home.runtime_downloading"),
        percent(current, total),
        sizes,
        None,
        None,
        None,
        cx,
    )
}

/// The Open Shen server an Offline launch downloads first, as the Server page shows it.
fn server_card(progress: DownloadProgress, cx: &App) -> AnyElement {
    let title = match progress.file {
        Some(ServerFile::Binary) => t("server.downloading_binary"),
        Some(ServerFile::Resources) => t("server.downloading_resources"),
        None => t("server.download_preparing"),
    };
    let total = progress.total.unwrap_or(0);
    let sizes = if total == 0 {
        String::new()
    } else {
        tf(
            "server.download_size",
            &[
                ("done", &megabytes(progress.done)),
                ("total", &megabytes(total)),
            ],
        )
    };

    progress_card(
        title,
        percent(progress.done, total),
        sizes,
        None,
        None,
        None,
        cx,
    )
}

fn progress_card(
    title: String,
    percent: f32,
    sizes: String,
    part: Option<String>,
    speed: Option<String>,
    remaining: Option<String>,
    cx: &App,
) -> AnyElement {
    let palette = tokens::palette(cx);
    let figure = i18n::percent(percent);

    glass_card(cx)
        .id("job-card")
        .w_full()
        .p(tokens::CARD_PAD)
        .flex()
        .flex_col()
        .gap(tokens::BUTTON_GAP)
        .child(
            h_flex()
                .justify_between()
                .gap(tokens::BUTTON_GAP)
                .child(accent_chip(
                    Some(Glyph::Download),
                    title,
                    tokens::TEXT_CHIP,
                    cx,
                ))
                .child(
                    div()
                        .text_size(tokens::TEXT_BODY)
                        .font_weight(FontWeight::BOLD)
                        .child(Text::new_inaccessible(figure.into())),
                ),
        )
        .child(ProgressBar::new(
            "job-progress",
            t("job.progress"),
            percent / 100.,
        ))
        .child(
            h_flex()
                .justify_between()
                .text_size(tokens::TEXT_CAPTION)
                .font_weight(FontWeight::BOLD)
                .child(LiveRegion::new("job-status", sizes))
                .children(part.map(|part| {
                    div()
                        .text_color(palette.text_secondary)
                        .child(Text::new_inaccessible(part.into()))
                })),
        )
        .when(speed.is_some() || remaining.is_some(), |el| {
            el.child(
                h_flex()
                    .justify_between()
                    .children(speed.map(|speed| accent_chip(None, speed, tokens::TEXT_MICRO, cx)))
                    .children(remaining.map(|remaining| {
                        div()
                            .text_size(tokens::TEXT_BADGE)
                            .font_weight(FontWeight::BOLD)
                            .child(Text::new_inaccessible(remaining.into()))
                    })),
            )
        })
        .into_any_element()
}

/// Collapse's small accent status chip.
fn accent_chip(glyph: Option<Glyph>, text: String, size: Rems, cx: &App) -> Div {
    h_flex()
        .gap(tokens::NAV_ITEM_INSET)
        .px(tokens::NAV_ITEM_INSET * 1.5)
        .py(tokens::NAV_ITEM_GAP)
        .rounded(tokens::RADIUS_CONTROL)
        .bg(tokens::accent(cx))
        .text_color(tokens::palette(cx).on_accent)
        .text_size(size)
        .font_weight(FontWeight::MEDIUM)
        .children(glyph.map(|glyph| Icon::new(glyph).with_size(tokens::ICON_SMALL)))
        .child(Text::new_inaccessible(text.into()))
}

/// Why the Start slot is blocked or what it waits on, as a title and a message, if anything.
fn state_reason(state: PlayState, install: &Install) -> Option<(String, String)> {
    match state {
        PlayState::Missing => Some((
            t("home.folder_missing_title"),
            tf(
                "home.folder_missing",
                &[("folder", &install.folder.display())],
            ),
        )),
        PlayState::Install { available: false } => {
            Some((t("home.update_check_failed"), t("home.offline")))
        }
        PlayState::Install { available: true }
            if install
                .voice_packs
                .iter()
                .any(|pack| pack.known().is_none()) =>
        {
            Some((t("home.voice_pack_title"), t("home.voice_pack_unknown")))
        }
        PlayState::NeedsRunner => Some((t("home.runner_title"), t("home.needs_runner"))),
        PlayState::Unreleased { version } => Some((
            t("home.unreleased_title"),
            tf("home.unreleased", &[("version", &version)]),
        )),
        _ => None,
    }
}

/// A news row: the title, then its date in bold accent; the title turns accent on hover.
fn post_row(post: &Post, window: &mut Window, cx: &mut App) -> AnyElement {
    let palette = tokens::palette(cx);
    let accent = tokens::accent(cx);
    let clear = transparent_black();
    let link = post.link.clone();

    Press {
        role: Role::Link,
        label: post.title.clone().into(),
        fills: Fills {
            rest: clear,
            hover: clear,
            pressed: clear,
            disabled: clear,
        },
        text: Fills {
            rest: palette.text,
            hover: accent,
            pressed: accent,
            disabled: palette.text_disabled,
        },
        disabled: false,
        focus: None,
    }
    .build(SharedString::from(format!("post-{}", post.id)), window, cx)
    .w_full()
    .gap(tokens::BUTTON_GAP)
    .justify_between()
    .text_size(tokens::TEXT_CAPTION)
    .on_click(move |_, _, cx| cx.open_url(&link))
    .child(
        div()
            .min_w_0()
            .truncate()
            .child(Text::new_inaccessible(post.title.clone().into())),
    )
    .child(
        div()
            .flex_shrink_0()
            .font_weight(FontWeight::BOLD)
            .text_color(accent)
            .child(Text::new_inaccessible(post.date.clone().into())),
    )
    .into_any_element()
}

/// The first link's title, else the QR caption, else the site a click opens.
fn social_name(media: &SocialMedia) -> String {
    if let Some(title) = media
        .links
        .first()
        .map(|link| &link.title)
        .filter(|title| !title.is_empty())
    {
        return title.clone();
    }

    if !media.qr_desc.is_empty() {
        return media.qr_desc.clone();
    }

    social_click(media).map_or_else(|| t("home.social_link"), |link| site_name(&link))
}

/// The tile's name for a link: its host without `www.`.
fn site_name(link: &str) -> String {
    let site = Url::parse(link).ok().and_then(|url| {
        url.host_str()
            .map(|host| host.trim_start_matches("www.").to_owned())
    });
    match site {
        Some(site) => tf("home.social_link_site", &[("site", &site)]),
        None => t("home.social_link"),
    }
}

/// What a click on the tile opens: the icon's link, else the entry's only link, as Collapse does.
fn social_click(media: &SocialMedia) -> Option<String> {
    let link = match media.links.as_slice() {
        [only] if media.icon.link.is_empty() => &only.link,
        _ => &media.icon.link,
    };

    web_link(link)
}

/// The flyout's rows, without any link that isn't a web link.
fn flyout_links(media: &SocialMedia) -> Vec<SocialLink> {
    media
        .links
        .iter()
        .filter_map(|link| {
            let url = web_link(&link.link)?;
            Some(SocialLink { title: link.title.clone(), link: url })
        })
        .collect()
}

/// A rail tile's button, whose `picture` grows and lifts under the pointer. It has no tooltip.
fn rail_tile(
    id: &str,
    name: &str,
    picture: impl IntoElement,
    window: &mut Window,
    cx: &mut App,
) -> Stateful<Div> {
    let palette = tokens::palette(cx);
    let clear = transparent_black();
    let group = SharedString::from(format!("social-tile-{id}"));

    Press {
        role: Role::Button,
        label: name.to_owned().into(),
        fills: Fills {
            rest: clear,
            hover: palette.nav_selected_hover,
            pressed: palette.social_pressed,
            disabled: clear,
        },
        text: Fills::text(palette),
        disabled: false,
        focus: None,
    }
    .build(SharedString::from(format!("social-{id}")), window, cx)
    .group(group.clone())
    .justify_center()
    .size(tokens::SOCIAL_TILE)
    .rounded(tokens::RADIUS_TILE)
    .child(
        div()
            .relative()
            .size(tokens::SOCIAL_ICON)
            .group_hover(group, |style| {
                style
                    .size(tokens::SOCIAL_ICON_HOVER)
                    .top(-tokens::SOCIAL_LIFT)
            })
            .child(picture),
    )
}

/// One rail tile: a click opens its link, and a QR code or child links show in a flyout on hover.
fn social_tile(social: &Social, window: &mut Window, cx: &mut App) -> AnyElement {
    let media = social.media.clone();
    let name = social_name(&media);
    let icon = if cx.theme().is_dark() {
        social.icon.clone()
    } else {
        social
            .icon_dark
            .clone()
            .unwrap_or_else(|| social.icon.clone())
    };
    let tile = rail_tile(&media.id, &name, img(icon).size_full(), window, cx);

    let click = social_click(&media);
    let links = flyout_links(&media);
    let qr = social.qr.clone();
    if qr.is_none() && links.is_empty() {
        return tile
            .tooltip(tooltip(name))
            .when_some(click, |el, link| {
                el.on_click(move |_, _, cx| cx.open_url(&link))
            })
            .into_any_element();
    }

    let id = SharedString::from(format!("social-flyout-{}", media.id));
    let flyout = move |window: &mut Window, cx: &mut App| {
        social_flyout(&media, qr.clone(), &links, window, cx)
    };
    let Some(link) = click else {
        // Nothing to open, so a click opens the flyout and the keyboard can still reach it.
        return Popover::new(id)
            .anchor(Anchor::RightCenter)
            .trigger(MenuTrigger::new(tile.tooltip(tooltip(name))))
            .content(move |_, window, cx| flyout(window, cx))
            .into_any_element();
    };

    HoverCard::new(id)
        .anchor(Anchor::RightCenter)
        .trigger(tile.on_click(move |_, _, cx| cx.open_url(&link)))
        .content(move |_, window, cx| flyout(window, cx))
        .into_any_element()
}

/// The flyout's QR code, its caption and the entry's link rows.
fn social_flyout(
    media: &SocialMedia,
    qr: Option<PathBuf>,
    links: &[SocialLink],
    window: &mut Window,
    cx: &mut App,
) -> Div {
    let palette = tokens::palette(cx);

    v_flex()
        .w(tokens::QR + tokens::CARD_PAD * 2.)
        .gap(tokens::BUTTON_GAP)
        .items_center()
        .when_some(qr, |el, qr| {
            el.child(img(qr).size(tokens::QR).rounded(tokens::RADIUS_QR))
        })
        .when(!media.qr_desc.is_empty(), |el| {
            el.child(
                div()
                    .text_size(tokens::TEXT_CAPTION)
                    .font_weight(FontWeight::BOLD)
                    .text_color(palette.text)
                    .child(media.qr_desc.clone()),
            )
        })
        .children(
            links
                .iter()
                .enumerate()
                .map(|(index, link)| social_link(index, link, window, cx))
                .collect::<Vec<_>>(),
        )
}

/// A row in a social flyout: the link's title and a chevron, opening the link.
fn social_link(
    index: usize,
    link: &SocialLink,
    window: &mut Window,
    cx: &mut App,
) -> Stateful<Div> {
    let palette = tokens::palette(cx);
    let url = link.link.clone();
    let link_title = if link.title.is_empty() {
        t("home.social_link")
    } else {
        link.title.clone()
    };

    Press {
        role: Role::Link,
        label: link_title.clone().into(),
        fills: Fills {
            rest: palette.control,
            hover: palette.control_hover,
            pressed: palette.control_pressed,
            disabled: palette.control_disabled,
        },
        text: Fills::text(palette),
        disabled: false,
        focus: None,
    }
    .build(("social-link", index), window, cx)
    .w_full()
    .justify_between()
    .px(tokens::CONTROL_PAD_X)
    .h(tokens::CONTROL_HEIGHT)
    .rounded(tokens::RADIUS_QR)
    .text_size(tokens::TEXT_CAPTION)
    .on_click(move |_, _, cx| cx.open_url(&url))
    .child(Text::new_inaccessible(link_title.into()))
    .child(Icon::new(Glyph::ChevronRight).with_size(tokens::ICON_SMALL))
}

/// A tile for a link the server's `server.json` lists.
fn server_social_tile(social: &ServerSocial, window: &mut Window, cx: &mut App) -> AnyElement {
    let glyph = match social.network {
        Network::YouTube => Glyph::YouTube,
        Network::Twitter => Glyph::Twitter,
        Network::Discord => Glyph::Discord,
        Network::Reddit => Glyph::Reddit,
        Network::Messenger => Glyph::Messenger,
        Network::WhatsApp => Glyph::WhatsApp,
        Network::Homepage => Glyph::Homepage,
    };
    let url = social.url.clone();
    let (id, name) = (format!("server-{}", social.network.key()), site_name(&url));

    rail_tile(
        &id,
        &name,
        div()
            .size_full()
            .p(tokens::SOCIAL_GLYPH_INSET)
            .child(Icon::new(glyph).size_full()),
        window,
        cx,
    )
    .tooltip(tooltip(name))
    .on_click(move |_, _, cx| cx.open_url(&url))
    .into_any_element()
}

/// Where the rail's links come from: Hosted and Local server read the server's `server.json`.
fn social_source(install: &Install, data_dir: PathBuf) -> SocialSource {
    match install.server_mode.known() {
        Some(ServerMode::Hosted) => SocialSource::Hosted(install.hosted_address.clone()),
        Some(ServerMode::LocalServer) => {
            SocialSource::Local { data_dir, port: install.server.http_port }
        }
        Some(ServerMode::Offline) => SocialSource::Hidden,
        Some(ServerMode::Official) | None => SocialSource::HoYoverse,
    }
}

/// The social rail's height for as many whole tiles as fit in `room`, so none shows cut off.
fn social_rail_height(room: Pixels) -> Pixels {
    let pad = tokens::SOCIAL_PAD * 2.;
    let pitch = tokens::SOCIAL_TILE + pad;
    let tiles = ((room - pad) / pitch).floor().max(1.);

    pad + pitch * tiles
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

fn background_name(index: usize, count: usize) -> String {
    tf(
        "home.background_name",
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

    use compass_core::hyp::Image;
    use gpui_kit::px;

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

    fn with_icon_link(mut entry: SocialMedia, link: &str) -> SocialMedia {
        entry.icon.link = link.to_owned();
        entry
    }

    #[test]
    fn a_click_opens_the_icon_link_else_the_only_child_link() {
        let icon = "https://hoyo.link/56v1BCAd";
        let child = "https://www.hoyolab.com/";
        let mut bare = media("", "", "");
        bare.links.clear();

        assert_eq!(
            social_click(&with_icon_link(bare.clone(), icon)).as_deref(),
            Some(icon),
            "icon only"
        );
        assert_eq!(
            social_click(&with_icon_link(media("HoYoLAB", "", child), icon)).as_deref(),
            Some(icon),
            "the icon's wins"
        );
        assert_eq!(
            social_click(&media("HoYoLAB", "", child)).as_deref(),
            Some(child),
            "one child"
        );

        let mut two = media("HoYoLAB", "", child);
        two.links.push(SocialLink {
            title: "Forum".to_owned(),
            link: "https://forum.example.org/".to_owned(),
        });
        assert_eq!(social_click(&two), None, "two children");
        assert_eq!(social_click(&bare), None, "nothing");
    }

    #[test]
    fn a_link_that_isnt_a_web_link_never_opens() {
        let entry = with_icon_link(media("Files", "", "file:///C:/Windows"), "javascript:x");
        assert_eq!(social_click(&entry), None, "icon");
        assert_eq!(social_click(&media("", "", "\\\\host\\share")), None, "UNC");

        let mut entry = media("HoYoLAB", "", "https://www.hoyolab.com/");
        entry.links.push(SocialLink {
            title: "App".to_owned(),
            link: "hoyolab://open".to_owned(),
        });
        let rows: Vec<String> = flyout_links(&entry)
            .into_iter()
            .map(|link| link.title)
            .collect();
        assert_eq!(rows, ["HoYoLAB"], "flyout rows");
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
            tf("home.social_link_site", &[("site", &"youtube.com")]),
            "site"
        );
        assert_eq!(
            social_name(&media("", "", "")),
            t("home.social_link"),
            "nothing"
        );

        let mut bare = media("", "", "");
        bare.links.clear();
        assert_eq!(
            social_name(&with_icon_link(bare, link)),
            tf("home.social_link_site", &[("site", &"youtube.com")]),
            "icon link"
        );
    }

    #[test]
    fn the_social_rail_fits_only_whole_tiles() {
        assert_eq!(
            social_rail_height(px(411.)),
            px(400.),
            "seven of 56 px, plus 8"
        );
        assert_eq!(social_rail_height(px(400.)), px(400.), "exactly seven");
        assert_eq!(social_rail_height(px(20.)), px(64.), "always one");
    }

    #[test]
    fn a_banner_is_named_by_its_place_in_the_carousel() {
        assert_eq!(banner_name(0, 3), "Banner 1 of 3", "first");
        assert_eq!(banner_name(2, 3), "Banner 3 of 3", "last");
    }

    #[test]
    fn the_screenshot_folder_is_offered_only_once_the_game_made_it() {
        let dir = tempfile::tempdir().expect("temp dir");

        assert_eq!(screenshots_folder(dir.path()), None, "none yet");
        fs::create_dir(dir.path().join("ScreenShot")).expect("screenshots");
        assert_eq!(
            screenshots_folder(dir.path()),
            Some(dir.path().join("ScreenShot")),
            "made"
        );

        let copied = tempfile::tempdir().expect("temp dir");
        fs::create_dir(copied.path().join("screenshot")).expect("lower case");
        assert_eq!(
            screenshots_folder(copied.path()),
            Some(copied.path().join("screenshot")),
            "any case"
        );
    }

    const OPEN_METHODS: [Method; 6] = [
        Method::Lan,
        Method::Upnp,
        Method::Frp,
        Method::Playit,
        Method::Tailscale,
        Method::ZeroTier,
    ];

    #[test]
    fn open_to_lan_opens_local_only_and_closes_every_other_method() {
        assert_eq!(lan_toggled(Method::LocalOnly), Method::Lan, "opened");
        for method in OPEN_METHODS {
            assert_eq!(lan_toggled(method), Method::LocalOnly, "{method:?} closed");
        }
    }

    #[test]
    fn open_to_lan_is_ticked_for_every_method_but_local_only() {
        assert!(!lan_open(Method::LocalOnly), "local only");
        for method in OPEN_METHODS {
            assert!(lan_open(method), "{method:?}");
        }
    }

    #[test]
    fn custom_server_rows_follow_the_mode_with_the_gm_ui_only_where_the_panel_fits() {
        use ServerMode::{Hosted, LocalServer, Official, Offline};
        use ServerRow::{Address, GmUi, OpenToLan};

        let version = |text: &str| Some(text.parse::<Version>().expect("version"));
        let (global, cn) = (Some(&Region::Global), Some(&Region::Cn));
        let (fits, older) = (version("7.2.0"), version("7.1.0"));
        let cases: [(ServerMode, Option<&Region>, _, &[ServerRow], &str); 8] = [
            (Official, global, fits, &[], "official"),
            (Offline, global, fits, &[GmUi], "offline"),
            (Offline, cn, fits, &[], "offline, cn"),
            (Hosted, global, fits, &[GmUi, Address], "hosted"),
            (Hosted, cn, fits, &[Address], "hosted, cn"),
            (LocalServer, global, fits, &[GmUi, OpenToLan], "local"),
            (LocalServer, global, older, &[OpenToLan], "local, 7.1"),
            (
                LocalServer,
                None,
                fits,
                &[OpenToLan],
                "local, unknown region",
            ),
        ];

        for (mode, region, version, rows, case) in cases {
            assert_eq!(
                custom_server_rows(mode, region, version, Panel::Release),
                rows,
                "{case}"
            );
        }

        assert_eq!(
            custom_server_rows(LocalServer, global, version("7.3.0"), Panel::Manual),
            [GmUi, OpenToLan],
            "a manual panel on 7.3"
        );
        assert_eq!(
            custom_server_rows(LocalServer, global, version("7.3.0"), Panel::Release),
            [GmUi, OpenToLan],
            "a released panel on 7.3"
        );
        assert_eq!(
            custom_server_rows(LocalServer, global, version("7.3.0"), Panel::Legacy),
            [OpenToLan],
            "a legacy panel on 7.3"
        );
    }
}
