//! Compass's own updates: the checks, Collapse's update dialog and App Settings' block.

use std::io;
use std::ops::ControlFlow;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use compass_core::self_update::{
    self, Check, RELEASES_URL, Running, Swap, Update, UpdateError, Version,
};
use gpui_kit::component::progress::ProgressCircle;
use gpui_kit::component::{WindowExt as _, h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, Div, Entity, EventEmitter, FontWeight, Hsla, Role, Stateful, Subscription,
    Task, Window, div, text,
};
use tokio::sync::watch;
use tokio::task::JoinError;
use tracing::{info, warn};

use super::components::{DialogTheme, Glyph, PillButton, ProgressBar, dialog_shell, heading};
use super::server::{ServerPage, megabytes};
use super::{network, play, tokens};
use crate::games::Games;
use crate::i18n::{self, t, tf};
use crate::restart;
use crate::runtime;
use crate::store::SettingsStore;

/// After the art and news fetches, and after an updated-from Compass has exited and freed `.old`.
const FIRST_CHECK: Duration = Duration::from_secs(30);
const CHECK_EVERY: Duration = Duration::from_hours(6);
/// How long "Version has been updated" shows before Compass exits.
const UPDATED_PAUSE: Duration = Duration::from_millis(1500);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Trigger {
    Automatic,
    Manual,
}

#[derive(Clone, Debug)]
pub(crate) enum Offer {
    Install(Update),
    /// Autopatch has no asset for this package, so Download Update opens the release page.
    ReleasePage(Version),
}

impl Offer {
    fn version(&self) -> &Version {
        match self {
            Self::Install(update) => &update.version,
            Self::ReleasePage(version) => version,
        }
    }
}

#[derive(Clone, Debug)]
pub(crate) enum Status {
    Idle,
    Checking,
    UpToDate,
    CheckFailed(String),
    Available {
        offer: Offer,
        /// Why the last Update Now didn't finish.
        failure: Option<String>,
    },
    Downloading {
        update: Update,
        done: u64,
        total: u64,
    },
    Updated(Version),
}

/// A check found a version the user hasn't been asked about, or one they asked for.
#[derive(Clone, Debug)]
pub(crate) struct Found {
    pub(crate) version: Version,
    pub(crate) automatic: bool,
}

/// Why Compass can't exit into an update right now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Blocker {
    Game,
    Job,
    Server,
}

impl Blocker {
    fn text(self) -> String {
        match self {
            Self::Game => t("job.error_game_running"),
            Self::Job => t("update.busy_job"),
            Self::Server => t("update.busy_server"),
        }
    }
}

pub(crate) struct AppUpdate {
    store: Entity<SettingsStore>,
    games: Entity<Games>,
    server: Entity<ServerPage>,
    /// `None` where autopatch has no stream for this OS and arch.
    running: Option<Running>,
    status: Status,
    /// The newest version this session already asked about.
    announced: Option<Version>,
    /// Set to stop the download at its next chunk.
    stop: Arc<AtomicBool>,
    /// The check, download or swap under way.
    work: Option<Task<()>>,
    _schedule: Option<Task<()>>,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<Found> for AppUpdate {}

impl AppUpdate {
    pub(crate) fn new(
        store: Entity<SettingsStore>,
        games: Entity<Games>,
        server: Entity<ServerPage>,
        cx: &mut Context<'_, Self>,
    ) -> Self {
        let running = self_update::running();
        // A debug build would replace the binary cargo just built.
        let scheduled = running.is_some() && !cfg!(debug_assertions);

        let schedule = scheduled.then(|| {
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(FIRST_CHECK).await;
                loop {
                    let checked = this.update(cx, |this, cx| this.check(Trigger::Automatic, cx));
                    if checked.is_err() {
                        return;
                    }

                    cx.background_executor().timer(CHECK_EVERY).await;
                }
            })
        });

        // Quitting waits on the download's thread, so it stops at its next chunk.
        let mut subscriptions = vec![cx.on_app_quit(|this, _| {
            this.cancel();
            async {}
        })];

        if scheduled {
            let mut wanted = store.read(cx).settings().launcher.check_for_updates;
            subscriptions.push(cx.observe(&store, move |this, store, cx| {
                let now = store.read(cx).settings().launcher.check_for_updates;
                if now && !wanted {
                    this.check(Trigger::Automatic, cx);
                }
                wanted = now;
            }));
        }

        Self {
            store,
            games,
            server,
            running,
            status: Status::Idle,
            announced: None,
            stop: Arc::default(),
            work: None,
            _schedule: schedule,
            _subscriptions: subscriptions,
        }
    }

    pub(crate) fn can_check(&self) -> bool {
        self.running.is_some()
            && !matches!(
                self.status,
                Status::Checking | Status::Downloading { .. } | Status::Updated(_)
            )
    }

    pub(crate) fn check_now(&mut self, cx: &mut Context<'_, Self>) {
        self.check(Trigger::Manual, cx);
    }

    fn check(&mut self, trigger: Trigger, cx: &mut Context<'_, Self>) {
        let Some(running) = self.running.clone().filter(|_| self.can_check()) else {
            return;
        };
        if trigger == Trigger::Automatic
            && !self.store.read(cx).settings().launcher.check_for_updates
        {
            // The check clears the last update's leftovers, so they go even with checks off.
            let swap = Swap::beside(&running.path);
            cx.background_spawn(async move { swap.clean_up() }).detach();
            return;
        }

        if trigger == Trigger::Manual {
            self.status = Status::Checking;
            cx.notify();
        }

        let run = runtime::spawn(cx, async move { self_update::check(&running).await });
        self.work = Some(cx.spawn(async move |this, cx| {
            let checked = flatten(run.await);
            this.update(cx, |this, cx| this.checked(checked, trigger, cx))
                .ok();
        }));
    }

    fn checked(
        &mut self,
        checked: Result<Check, UpdateError>,
        trigger: Trigger,
        cx: &mut Context<'_, Self>,
    ) {
        let offer = match checked {
            Ok(Check::Available(update)) => Offer::Install(update),
            Ok(Check::ReleasePage(version)) => Offer::ReleasePage(version),
            Ok(Check::UpToDate) => {
                // A quiet check doesn't take back an offer the user may be reading.
                if trigger == Trigger::Manual || !matches!(self.status, Status::Available { .. }) {
                    self.status = Status::UpToDate;
                }
                cx.notify();
                return;
            }
            Err(error) => {
                warn!("Compass update check failed: {error}");
                if trigger == Trigger::Manual {
                    self.status = Status::CheckFailed(check_failure(&error));
                }
                cx.notify();
                return;
            }
        };

        let version = offer.version().clone();
        info!("Compass {version} is available");
        let fresh = self.announced.as_ref() != Some(&version);
        self.announced = Some(version.clone());
        let failure = match &self.status {
            Status::Available { offer, failure }
                if trigger == Trigger::Automatic && *offer.version() == version =>
            {
                failure.clone()
            }
            _ => None,
        };
        self.status = Status::Available { offer, failure };
        if trigger == Trigger::Manual || fresh {
            let automatic = trigger == Trigger::Automatic;
            cx.emit(Found { version, automatic });
        }

        cx.notify();
    }

    /// What keeps an update from exiting Compass, the game first since it matters most.
    fn blocker(&self, cx: &App) -> Option<Blocker> {
        let (games, server) = (self.games.read(cx), self.server.read(cx));

        if games.has_games() {
            Some(Blocker::Game)
        } else if games.has_jobs()
            || games.has_removals()
            || games.has_downloads()
            || server.has_downloads()
        {
            Some(Blocker::Job)
        } else if server.busy() {
            Some(Blocker::Server)
        } else {
            None
        }
    }

    /// Downloads the offered update, or opens the release page when it can't be installed here.
    fn update_now(&mut self, cx: &mut Context<'_, Self>) {
        let Status::Available { offer, .. } = &self.status else {
            return;
        };
        let update = match offer {
            Offer::ReleasePage(_) => {
                cx.open_url(RELEASES_URL);
                return;
            }
            Offer::Install(update) => update.clone(),
        };
        let Some(running) = self.running.clone().filter(|_| self.blocker(cx).is_none()) else {
            return;
        };

        self.stop = Arc::default();
        let stopped = Arc::clone(&self.stop);
        let (progress_sender, mut progress) = watch::channel((0_u64, 0_u64));
        let downloading = update.clone();
        let run = runtime::spawn(cx, async move {
            let report = move |done, total: Option<u64>| {
                progress_sender.send_replace((done, total.unwrap_or(0)));
                if stopped.load(Ordering::Relaxed) {
                    ControlFlow::Break(())
                } else {
                    ControlFlow::Continue(())
                }
            };
            self_update::download(&running, &downloading, report).await
        });

        self.work = Some(cx.spawn(async move |this, cx| {
            while progress.changed().await.is_ok() {
                let (done, total) = *progress.borrow_and_update();
                let shown = this.update(cx, |this, cx| {
                    if let Status::Downloading { done: shown, total: of, .. } = &mut this.status {
                        (*shown, *of) = (done, total);
                        cx.notify();
                    }
                });

                if shown.is_err() {
                    return;
                }
            }

            let downloaded = flatten(run.await);
            this.update(cx, |this, cx| this.downloaded(downloaded, cx))
                .ok();
        }));

        self.status = Status::Downloading { update, done: 0, total: 0 };
        cx.notify();
    }

    fn cancel(&self) {
        self.stop.store(true, Ordering::Relaxed);
    }

    /// Swaps the download in once nothing needs Compass to stay open.
    fn downloaded(&mut self, downloaded: Result<Swap, UpdateError>, cx: &mut Context<'_, Self>) {
        let Status::Downloading { update, .. } = &self.status else {
            return;
        };
        let update = update.clone();

        let swap = match downloaded {
            // Cancel pressed while the finished download was checked or renamed.
            Ok(swap) if self.stop.load(Ordering::Relaxed) => {
                self.discard_and_offer(swap, update, None, cx);
                return;
            }
            Ok(swap) => swap,
            Err(error) if error.is_cancelled() => {
                self.offer_again(update, None, cx);
                return;
            }
            Err(error) => {
                warn!("Compass {} didn't download: {error}", update.version);
                let failure = download_failure(&error, self.running.as_ref());
                self.offer_again(update, Some(failure), cx);
                return;
            }
        };

        // Checked again, since a game may have started while it downloaded.
        if let Some(blocker) = self.blocker(cx) {
            self.discard_and_offer(swap, update, Some(blocker.text()), cx);
            return;
        }

        let applying = swap.clone();
        let applied = cx.background_spawn(async move { applying.apply() });
        self.work = Some(cx.spawn(async move |this, cx| {
            let applied = applied.await;
            this.update(cx, |this, cx| this.applied(applied, swap, update, cx))
                .ok();
        }));
    }

    fn applied(
        &mut self,
        applied: io::Result<()>,
        swap: Swap,
        update: Update,
        cx: &mut Context<'_, Self>,
    ) {
        if let Err(error) = applied {
            warn!("can't put Compass {} in place: {error}", update.version);
            let failure = swap_failure(&error, &swap);
            self.discard_and_offer(swap, update, Some(failure), cx);
            return;
        }

        info!(
            "Compass {} is in place, exiting to start it",
            update.version
        );
        restart::request(swap.clone());
        self.status = Status::Updated(update.version.clone());
        self.work = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(UPDATED_PAUSE).await;
            let blocker = this.update(cx, |this, cx| this.blocker(cx)).ok().flatten();
            let Some(blocker) = blocker else {
                cx.update(network::quit_after_unmap);
                return;
            };

            // A game or job started during the pause, so the old Compass stays.
            restart::cancel();
            let rolled_back = cx.background_spawn(async move { swap.roll_back() }).await;
            if let Err(error) = rolled_back {
                warn!("can't put the old Compass back: {error}");
            }

            this.update(cx, |this, cx| {
                this.offer_again(update, Some(blocker.text()), cx);
            })
            .ok();
        }));
        cx.notify();
    }

    /// Deletes the download before offering `update` again, so a second press can't race it.
    fn discard_and_offer(
        &mut self,
        swap: Swap,
        update: Update,
        failure: Option<String>,
        cx: &mut Context<'_, Self>,
    ) {
        let discarded = cx.background_spawn(async move { swap.discard() });
        self.work = Some(cx.spawn(async move |this, cx| {
            discarded.await;
            this.update(cx, |this, cx| this.offer_again(update, failure, cx))
                .ok();
        }));
    }

    fn offer_again(&mut self, update: Update, failure: Option<String>, cx: &mut Context<'_, Self>) {
        self.status = Status::Available { offer: Offer::Install(update), failure };
        cx.notify();
    }
}

fn flatten<T>(joined: Result<Result<T, UpdateError>, JoinError>) -> Result<T, UpdateError> {
    joined.map_err(UpdateError::from).and_then(|result| result)
}

fn check_failure(error: &UpdateError) -> String {
    match error.server_reason() {
        Some(reason) => tf("update.check_refused", &[("reason", &reason)]),
        None => t("update.check_failed"),
    }
}

fn download_failure(error: &UpdateError, running: Option<&Running>) -> String {
    if let Some(reason) = error.server_reason() {
        tf("update.download_refused", &[("reason", &reason)])
    } else if error.is_damaged() {
        t("server.download_error_damaged")
    } else if let Some(folder) = running
        .and_then(|running| running.path.parent())
        .filter(|_| error.is_permission_denied())
    {
        tf("job.error_not_writable", &[("folder", &folder.display())])
    } else {
        t("update.download_failed")
    }
}

fn swap_failure(error: &io::Error, swap: &Swap) -> String {
    match swap.target.parent() {
        Some(folder) if error.kind() == io::ErrorKind::PermissionDenied => {
            tf("job.error_not_writable", &[("folder", &folder.display())])
        }
        _ => t("update.install_failed"),
    }
}

fn version_line(id: &'static str, label: String, version: &Version, cx: &App) -> Stateful<Div> {
    h_flex()
        .id(id)
        .gap(tokens::STATUS_GAP)
        .child(text!(label))
        .child(
            div()
                .font_weight(FontWeight::BOLD)
                .text_color(tokens::accent(cx))
                .child(text!(version.to_string())),
        )
}

/// The dialog's body; its buttons are `open_dialog`'s.
impl Render for AppUpdate {
    fn render(&mut self, _: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let palette = tokens::palette(cx);
        let current = self_update::current_version();
        let body = v_flex().gap(tokens::SECTION_GAP);

        match &self.status {
            Status::Available { offer, failure } => {
                // Download Update only opens the release page, so nothing blocks it.
                let blocker = match offer {
                    Offer::Install(_) => self.blocker(cx),
                    Offer::ReleasePage(_) => None,
                };
                let reason = blocker.map(Blocker::text).or_else(|| failure.clone());
                body.child(
                    v_flex()
                        .child(version_line(
                            "update-current",
                            t("update.current_version"),
                            &current,
                            cx,
                        ))
                        .child(version_line(
                            "update-new",
                            t("update.new_version"),
                            offer.version(),
                            cx,
                        )),
                )
                .children(reason.map(|reason| {
                    div()
                        .id("update-reason")
                        .role(Role::Status)
                        .aria_label(reason.clone())
                        .text_color(palette.critical)
                        .child(text!(reason))
                }))
            }
            Status::Downloading { done, total, .. } => {
                let label = t("update.downloading");
                let fraction = play::percent(*done, *total) / 100.;
                let sizes = (*total > 0).then(|| {
                    tf(
                        "server.download_size",
                        &[("done", &megabytes(*done)), ("total", &megabytes(*total))],
                    )
                });

                body.child(
                    h_flex()
                        .w_full()
                        .justify_between()
                        .gap(tokens::BUTTON_GAP)
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(text!(label.clone()))
                        .children((*total > 0).then(|| text!(i18n::percent(fraction * 100.)))),
                )
                .child(ProgressBar::new("update-progress", label, fraction))
                .children(sizes.map(|sizes| {
                    div()
                        .text_size(tokens::TEXT_CAPTION)
                        .text_color(palette.text_secondary)
                        .child(text!(id = "update-sizes", sizes))
                }))
            }
            Status::Updated(version) => body
                .child(
                    div()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(text!(tf("update.done", &[("version", version)]))),
                )
                .child(text!(t("update.reopen"))),
            Status::Idle | Status::Checking | Status::UpToDate | Status::CheckFailed(_) => body,
        }
    }
}

/// Opens Collapse's "Update is Available!" dialog over the window.
pub(crate) fn open_dialog(update: Entity<AppUpdate>, window: &mut Window, cx: &mut App) {
    window.open_dialog(cx, move |dialog, _, cx| {
        let (status, blocked) = {
            let shown = update.read(cx);
            (shown.status.clone(), shown.blocker(cx).is_some())
        };
        let later = PillButton::standard("update-later", t("update.later"))
            .on_click(|_, window, cx| window.close_dialog(cx));
        let buttons = h_flex().gap(tokens::BUTTON_GAP);
        let (buttons, closable) = match &status {
            Status::Available { offer, .. } => {
                let label = match offer {
                    Offer::Install(_) => t("update.now"),
                    Offer::ReleasePage(_) => t("update.download"),
                };
                let installing = matches!(offer, Offer::Install(_));
                let starting = update.clone();
                let now = PillButton::accent("update-now", label)
                    .compact()
                    .when(installing && blocked, PillButton::disabled)
                    .on_click(move |_, window, cx| {
                        starting.update(cx, AppUpdate::update_now);
                        if !installing {
                            window.close_dialog(cx);
                        }
                    });
                (buttons.child(now).child(later), true)
            }
            Status::Downloading { .. } => {
                let cancelling = update.clone();
                let cancel = PillButton::standard("update-cancel", t("update.cancel"))
                    .on_click(move |_, _, cx| cancelling.read(cx).cancel());
                (buttons.child(cancel), false)
            }
            Status::Updated(_) => (buttons, false),
            Status::Idle | Status::Checking | Status::UpToDate | Status::CheckFailed(_) => {
                (buttons.child(later), true)
            }
        };

        // Escape or a press outside would hide a download that keeps going.
        dialog_shell(
            dialog,
            DialogTheme::Informational,
            t("update.title"),
            update.clone(),
            buttons,
            cx,
        )
        .keyboard(closable)
        .overlay_closable(closable)
    });
}

/// Collapse's Check for Updates block for App Settings' About column.
pub(crate) fn about_block(update: &Entity<AppUpdate>, cx: &App) -> Div {
    let palette = tokens::palette(cx);
    let shown = update.read(cx);
    let checking = update.clone();
    let check = PillButton::accent("update-check", t("settings.update_check"))
        .width(tokens::ABOUT_COLUMN)
        .glyph(Glyph::ChevronRight)
        .when(!shown.can_check(), PillButton::disabled)
        .on_click(move |_, _, cx| checking.update(cx, AppUpdate::check_now));

    let result = match &shown.status {
        Status::Idle => None,
        Status::Checking => Some(
            ProgressCircle::new("update-checking")
                .loading(true)
                .color(palette.text)
                .accessibility_label(t("settings.update_check"))
                .size(tokens::LOADING_RING)
                .into_any_element(),
        ),
        Status::UpToDate => Some(status_text(t("settings.update_latest"), palette.success)),
        Status::CheckFailed(failure) => Some(status_text(failure.clone(), palette.critical)),
        Status::Available { offer, .. } => Some(status_text(
            tf("settings.update_available", &[("version", offer.version())]),
            tokens::accent(cx),
        )),
        Status::Downloading { update, .. } => Some(status_text(
            tf("settings.update_available", &[("version", &update.version)]),
            tokens::accent(cx),
        )),
        Status::Updated(version) => Some(status_text(
            tf("update.done", &[("version", version)]),
            tokens::accent(cx),
        )),
    };

    v_flex()
        .gap(tokens::SECTION_GAP)
        .child(heading("updates", t("settings.updates")))
        .child(version_line(
            "update-current-version",
            t("update.current_version"),
            &self_update::current_version(),
            cx,
        ))
        .child(check)
        .children(result)
}

fn status_text(text: String, colour: Hsla) -> AnyElement {
    div()
        .id("update-status")
        .role(Role::Status)
        .aria_label(text.clone())
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(colour)
        .child(text!(text))
        .into_any_element()
}
