//! The Server page: download, start, watch and stop the Local server in its terminal.

use std::collections::HashMap;
use std::fmt;
use std::fs;
use std::io;
use std::ops::ControlFlow;
#[cfg(windows)]
use std::path::Path;
use std::slice;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use anyhow::Context as _;
use compass_core::network::{Method, Ports};
use compass_core::openshen::ServerSettings;
use compass_core::openshen::config::{self, ADMIN_TOKEN_ENV, ConfigError, Listener, WriteOutcome};
use compass_core::openshen::local::{self, DownloadFailure, LocalError, ServerFile, ServerPaths};
use compass_core::openshen::readiness::{self, NotReady};
use compass_core::openshen::stop::{Os, StopPlan};
use compass_core::settings::InstallId;
use gpui_kit::component::button::{Button, ButtonVariant, ButtonVariants as _};
use gpui_kit::component::empty::{Empty, EmptyContent, EmptyDescription, EmptyHeader, EmptyTitle};
use gpui_kit::component::live_region::LiveRegion;
use gpui_kit::component::progress::Progress;
use gpui_kit::component::{ActiveTheme as _, IconName, WindowExt as _, h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, AnyWindowHandle, App, AsyncApp, Entity, Focusable as _, FontWeight, Hsla, Role,
    Subscription, Task, WeakEntity, Window, div, text,
};
use tokio::sync::{oneshot, watch};
use tracing::{info, warn};

use super::{network, theme};
use crate::i18n::{t, tf};
use crate::runtime::{self, RuntimeTask};
use crate::store::SettingsStore;
use crate::terminal::{Command, Spawned, Terminal, TerminalEvent};

/// Loading the resource pack takes a while on a slow disk, and `/healthz` waits for all of it.
const READY_TIMEOUT: Duration = Duration::from_secs(300);
const TICK: Duration = Duration::from_millis(500);
const KEYS_DIR: &str = "resources/keys";
const BYTES_PER_MB: f64 = 1_000_000.;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Exit {
    Clean,
    Failed,
    BadConfig,
    Forced,
    Killed,
    Code(i32),
}

impl Exit {
    /// Open Shen's exit codes, or `Killed` when a signal ended it.
    fn from_code(code: Option<i32>) -> Self {
        match code {
            Some(0) => Self::Clean,
            Some(1) => Self::Failed,
            Some(2) => Self::BadConfig,
            Some(130) => Self::Forced,
            Some(code) => Self::Code(code),
            None => Self::Killed,
        }
    }

    fn describe(self) -> String {
        match self {
            Self::Clean => t("server.exit_clean"),
            Self::Failed => t("server.exit_failed"),
            Self::BadConfig => t("server.exit_bad_config"),
            Self::Forced => t("server.exit_forced"),
            Self::Killed => t("server.exit_killed"),
            Self::Code(code) => tf("server.exit_code", &[("code", &code)]),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Phase {
    Idle,
    Starting,
    Ready,
    Stopping {
        sent_at: Instant,
        line: ShutdownLine,
    },
    Exited(Exit),
    Failed(String),
}

impl Phase {
    fn is_running(&self) -> bool {
        matches!(self, Self::Starting | Self::Ready | Self::Stopping { .. })
    }

    /// The phase once Stop, Restart or quitting asks, or `None` when no keys may go out.
    fn stop(&self, now: Instant) -> Option<Self> {
        matches!(self, Self::Starting | Self::Ready)
            .then_some(Self::Stopping { sent_at: now, line: ShutdownLine::Missing })
    }

    /// The phase once the server logs `shutdown requested`, whoever sent the Ctrl+C.
    fn shutdown_line(&self, now: Instant) -> Self {
        let sent_at = match self {
            Self::Starting | Self::Ready => now,
            Self::Stopping { sent_at, .. } => *sent_at,
            Self::Idle | Self::Exited(_) | Self::Failed(_) => return self.clone(),
        };

        Self::Stopping { sent_at, line: ShutdownLine::Seen }
    }
}

/// What happens once the running server exits.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum AfterStop {
    #[default]
    Nothing,
    Restart,
    Quit,
}

impl AfterStop {
    /// Quitting wins over a restart, whichever was asked first.
    fn and_then(self, wanted: Self) -> Self {
        if self == Self::Quit { self } else { wanted }
    }
}

/// Has the log shown `shutdown requested` yet?
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ShutdownLine {
    Missing,
    Seen,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct StopOffers {
    another_ctrl_c: bool,
    force_stop: bool,
}

/// What the page offers while a stop is under way, `elapsed` after the plan's bytes went out.
fn stop_offers(plan: &StopPlan, elapsed: Duration, line: ShutdownLine) -> StopOffers {
    StopOffers {
        another_ctrl_c: line == ShutdownLine::Missing && elapsed >= plan.confirm_wait,
        force_stop: elapsed >= plan.wait,
    }
}

fn listener_name(listener: Listener) -> String {
    match listener {
        Listener::Http => t("server.listener_http"),
        Listener::Game => t("server.listener_game"),
        Listener::Admin => t("server.listener_admin"),
    }
}

/// `1:02:03` past an hour, `02:03` before.
fn uptime(elapsed: Duration) -> String {
    let seconds = elapsed.as_secs();
    let (hours, minutes, seconds) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
    if hours > 0 {
        return format!("{hours}:{minutes:02}:{seconds:02}");
    }

    format!("{minutes:02}:{seconds:02}")
}

#[expect(
    clippy::cast_precision_loss,
    reason = "a download is far below 2^52 bytes"
)]
fn megabytes(bytes: u64) -> String {
    format!("{:.1}", bytes as f64 / BYTES_PER_MB)
}

/// One run of the server, kept after it exits so its last log lines stay on screen.
struct Session {
    /// The install that started it, which Restart starts again whichever is shown.
    install: InstallId,
    terminal: Entity<Terminal>,
    plan: StopPlan,
    ports: Ports,
    hand_edited: bool,
    started_at: Instant,
    forced_at: Option<Instant>,
    killed: bool,
    not_answering: bool,
    exited: watch::Sender<bool>,
    _ready: Task<()>,
    _readiness: RuntimeTask<()>,
    _events: Subscription,
}

#[derive(Clone, Copy, Debug, Default)]
struct DownloadProgress {
    file: Option<ServerFile>,
    done: u64,
    total: Option<u64>,
}

struct Download {
    progress: DownloadProgress,
    cancel: Arc<AtomicBool>,
    _task: RuntimeTask<()>,
    _progress: Task<()>,
}

pub(crate) struct ServerPage {
    store: Entity<SettingsStore>,
    install: Option<InstallId>,
    paths: ServerPaths,
    missing: Vec<ServerFile>,
    keys_missing: bool,
    download: Option<Download>,
    download_error: Option<String>,
    phase: Phase,
    session: Option<Session>,
    launching: Option<Task<()>>,
    /// The window to focus the new console in, when a click started it.
    focus_after_start: Option<AnyWindowHandle>,
    after_stop: AfterStop,
    ticker: Option<Task<()>>,
}

impl ServerPage {
    pub(crate) fn new(store: Entity<SettingsStore>, install: Option<InstallId>, cx: &App) -> Self {
        let data_dir = store.read(cx).data_dir();
        let paths = ServerPaths::locate(data_dir);
        info!("Local server files: {paths:?}");

        let mut page = Self {
            store,
            install,
            paths,
            missing: Vec::new(),
            keys_missing: false,
            download: None,
            download_error: None,
            phase: Phase::Idle,
            session: None,
            launching: None,
            focus_after_start: None,
            after_stop: AfterStop::Nothing,
            ticker: None,
        };
        page.check_files();

        page
    }

    pub(crate) fn select_install(&mut self, install: Option<InstallId>) {
        self.install = install;
    }

    pub(crate) fn install(&self) -> Option<&InstallId> {
        self.install.as_ref()
    }

    fn is_running(&self) -> bool {
        self.phase.is_running()
    }

    /// From the press of Start until the server has fully stopped.
    pub(crate) fn busy(&self) -> bool {
        self.launching.is_some() || self.is_running()
    }

    #[cfg(windows)]
    pub(crate) fn binary(&self) -> &Path {
        &self.paths.binary
    }

    pub(crate) fn running_install(&self) -> Option<&InstallId> {
        let session = self.session.as_ref().filter(|_| self.is_running())?;
        Some(&session.install)
    }

    /// The running install and its bound ports, once `/healthz` answers and until a stop.
    pub(crate) fn ready(&self) -> Option<(&InstallId, Ports)> {
        let session = self
            .session
            .as_ref()
            .filter(|_| self.phase == Phase::Ready)?;
        Some((&session.install, session.ports))
    }

    pub(crate) fn focus(&self, window: &mut Window, cx: &mut App) {
        if let Some(session) = &self.session {
            session.terminal.focus_handle(cx).focus(window, cx);
        }
    }

    /// Asks before quitting while the server runs, since quitting hangs it up unsaved.
    ///
    /// True when the app may quit now.
    pub(crate) fn request_quit(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) -> bool {
        if !self.is_running() {
            return true;
        }

        // Quit from inside the settings dialog lands here, so the prompt replaces it.
        window.close_all_dialogs(cx);

        let page = cx.entity().downgrade();
        window.open_alert_dialog(cx, move |alert, _, _| {
            let page = page.clone();
            alert
                .title(t("server.quit_title"))
                .description(t("server.quit_description"))
                .ok_text(t("server.quit_confirm"))
                .show_cancel(true)
                .on_ok(move |_, _, cx| {
                    page.update(cx, Self::stop_then_quit).ok();
                    true
                })
        });

        false
    }

    /// Stops the server as Stop does, and quits the app once it has exited.
    pub(crate) fn stop_then_quit(&mut self, cx: &mut Context<'_, Self>) {
        self.after_stop = self.after_stop.and_then(AfterStop::Quit);
        self.stop(cx);
    }

    fn check_files(&mut self) {
        self.missing = self.paths.missing();
        self.keys_missing = !self.paths.working_dir.join(KEYS_DIR).is_dir();
    }

    fn server_settings(&self, install: &InstallId, cx: &App) -> Option<ServerSettings> {
        let settings = self.store.read(cx).settings();
        let found = settings
            .installs
            .iter()
            .find(|candidate| &candidate.id == install)?;

        Some(found.server.clone())
    }

    fn start(&mut self, install: Option<InstallId>, cx: &mut Context<'_, Self>) {
        if self.is_running() || self.launching.is_some() {
            return;
        }

        self.check_files();
        let Some((install, server)) = install
            .and_then(|install| Some((install.clone(), self.server_settings(&install, cx)?)))
        else {
            self.phase = Phase::Failed(t("server.error_no_install"));
            cx.notify();
            return;
        };

        let paths = self.paths.clone();
        let settings = self.store.read(cx).settings();
        let last = settings.launcher.server_config_sha256.clone();
        let method = settings.network.get_or_default().method;
        self.phase = Phase::Idle;
        self.launching = Some(cx.spawn(async move |page, cx| {
            let launched = launch(&page, cx, paths, server, method, last).await;
            page.update(cx, |page, cx| page.launched(install, launched, cx))
                .ok();
        }));
        cx.notify();
    }

    fn launched(
        &mut self,
        install: InstallId,
        launched: Result<(Prepared, Spawned), StartFailure>,
        cx: &mut Context<'_, Self>,
    ) {
        self.launching = None;
        match launched {
            Ok((prepared, spawned)) => {
                let session = Self::watch(install, prepared, spawned, cx);
                if let Some(window) = self.focus_after_start.take() {
                    let focus = session.terminal.focus_handle(cx);
                    window
                        .update(cx, |_, window, cx| focus.focus(window, cx))
                        .ok();
                }
                self.session = Some(session);
                self.phase = Phase::Starting;
                self.ticker = Some(Self::tick_while_running(cx));
            }
            Err(failure) => {
                warn!("couldn't start the Local server: {failure}");
                self.focus_after_start = None;
                self.phase = Phase::Failed(failure.describe());
            }
        }

        cx.notify();
    }

    /// Shows the started server in its terminal and starts watching `/healthz`.
    fn watch(
        install: InstallId,
        prepared: Prepared,
        spawned: Spawned,
        cx: &mut Context<'_, Self>,
    ) -> Session {
        let Prepared { config_text, ports, hand_edited, .. } = prepared;
        let terminal = Terminal::open(spawned, theme::font_fallbacks(), cx);
        info!("started the Local server on HTTP port {}", ports.http);

        let events = cx.subscribe(&terminal, |page, _, event, cx| {
            page.terminal_event(*event, cx);
        });

        let (exited, mut exit_watch) = watch::channel(false);
        let (ready_sender, ready_receiver) = oneshot::channel();
        let readiness = runtime::spawn(cx, async move {
            let exit = async move {
                let _ = exit_watch.wait_for(|exited| *exited).await;
            };
            let result = readiness::wait_until_healthy(ports.http, READY_TIMEOUT, exit).await;
            let _ = ready_sender.send(result);
        });
        let ready = cx.spawn(async move |page, cx| {
            if let Ok(result) = ready_receiver.await {
                page.update(cx, |page, cx| page.readiness(result, cx)).ok();
            }
        });

        Session {
            install,
            terminal,
            plan: StopPlan::new(Os::CURRENT, &config_text),
            ports,
            hand_edited,
            started_at: Instant::now(),
            forced_at: None,
            killed: false,
            not_answering: false,
            exited,
            _ready: ready,
            _readiness: readiness,
            _events: events,
        }
    }

    fn readiness(&mut self, result: Result<(), NotReady>, cx: &mut Context<'_, Self>) {
        if self.phase != Phase::Starting {
            return;
        }

        match result {
            Ok(()) => self.phase = Phase::Ready,
            Err(NotReady::Exited) => {}
            Err(error) => {
                warn!("the Local server isn't ready: {error}");
                if let Some(session) = &mut self.session {
                    session.not_answering = true;
                }
            }
        }

        cx.notify();
    }

    fn terminal_event(&mut self, event: TerminalEvent, cx: &mut Context<'_, Self>) {
        match event {
            TerminalEvent::LineSeen => {
                self.phase = self.phase.shutdown_line(Instant::now());
                cx.notify();
            }
            TerminalEvent::Exited(code) => {
                let killed = self.session.as_ref().is_some_and(|session| session.killed);
                let exit = if killed {
                    Exit::Killed
                } else {
                    Exit::from_code(code)
                };
                self.exited(exit, cx);
            }
        }
    }

    fn exited(&mut self, exit: Exit, cx: &mut Context<'_, Self>) {
        if !self.is_running() {
            return;
        }

        info!("the Local server exited: {exit:?}");
        self.phase = Phase::Exited(exit);
        self.ticker = None;
        if let Some(session) = &self.session {
            session.exited.send_replace(true);
        }

        match std::mem::take(&mut self.after_stop) {
            AfterStop::Quit => {
                network::quit_after_unmap(cx);
                return;
            }
            AfterStop::Restart => {
                let install = self.session.as_ref().map(|session| session.install.clone());
                self.start(install, cx);
            }
            AfterStop::Nothing => {}
        }

        cx.notify();
    }

    /// Sends the stop plan's bytes once, then waits for the server to save and exit.
    fn stop(&mut self, cx: &mut Context<'_, Self>) {
        let Some(session) = &self.session else {
            return;
        };

        let Some(stopping) = self.phase.stop(Instant::now()) else {
            return;
        };

        let terminal = session.terminal.downgrade();
        let (keys, gap) = (session.plan.graceful, session.plan.key_gap);
        cx.spawn(async move |_, cx| {
            for (index, key) in keys.iter().enumerate() {
                if index > 0 {
                    cx.background_executor().timer(gap).await;
                }
                let sent = terminal.update(cx, |terminal, _| terminal.write(slice::from_ref(key)));
                if sent.is_err() {
                    return;
                }
            }
        })
        .detach();

        self.phase = stopping;
        cx.notify();
    }

    fn send_another_ctrl_c(&mut self, cx: &mut Context<'_, Self>) {
        let (Some(session), Phase::Stopping { sent_at, .. }) = (&self.session, &self.phase) else {
            return;
        };

        session.terminal.read(cx).write(session.plan.force);
        self.phase = Phase::Stopping { sent_at: *sent_at, line: ShutdownLine::Seen };
        cx.notify();
    }

    fn confirm_force_stop(window: &mut Window, cx: &mut Context<'_, Self>) {
        let page = cx.entity().downgrade();
        window.open_alert_dialog(cx, move |alert, _, _| {
            let page = page.clone();
            alert
                .title(t("server.force_title"))
                .description(t("server.data_loss"))
                .ok_text(t("server.force_stop"))
                .ok_variant(ButtonVariant::Danger)
                .show_cancel(true)
                .on_ok(move |_, _, cx| {
                    page.update(cx, Self::force_stop).ok();
                    true
                })
        });
    }

    /// Sends a second Ctrl+C, so the server exits 130 unsaved. A kill follows if it hangs.
    fn force_stop(&mut self, cx: &mut Context<'_, Self>) {
        let Some(session) = &mut self.session else {
            return;
        };
        if !self.phase.is_running() || session.forced_at.is_some() {
            return;
        }

        session.terminal.read(cx).write(session.plan.force);
        session.forced_at = Some(Instant::now());
        cx.notify();
    }

    pub(crate) fn restart(&mut self, cx: &mut Context<'_, Self>) {
        self.after_stop = self.after_stop.and_then(AfterStop::Restart);
        self.stop(cx);
    }

    fn tick_while_running(cx: &mut Context<'_, Self>) -> Task<()> {
        cx.spawn(async move |page, cx| {
            loop {
                cx.background_executor().timer(TICK).await;
                if page.update(cx, Self::tick).is_err() {
                    break;
                }
            }
        })
    }

    /// Kills a force-stopped server that outlived its grace, and redraws the uptime and offers.
    fn tick(&mut self, cx: &mut Context<'_, Self>) {
        if let Some(session) = &mut self.session
            && !session.killed
            && session
                .forced_at
                .is_some_and(|forced| forced.elapsed() >= session.plan.force_wait)
        {
            warn!("the Local server ignored a forced stop, killing it");
            session.killed = true;
            session.terminal.read(cx).kill();
        }

        cx.notify();
    }

    fn start_download(&mut self, cx: &mut Context<'_, Self>) {
        if self.download.is_some() {
            return;
        }

        let files = self.missing.clone();
        let paths = self.paths.clone();
        let cancel = Arc::new(AtomicBool::new(false));
        let (progress, mut progress_watch) = watch::channel(DownloadProgress::default());
        let (done, done_receiver) = oneshot::channel();

        let task = runtime::spawn(cx, {
            let cancel = Arc::clone(&cancel);
            async move {
                let _ = done.send(download_all(files, &paths, &progress, &cancel).await);
            }
        });
        let watch_progress = cx.spawn(async move |page, cx| {
            while progress_watch.changed().await.is_ok() {
                let now = *progress_watch.borrow_and_update();
                let shown = page.update(cx, |page, cx| {
                    if let Some(download) = &mut page.download {
                        download.progress = now;
                    }
                    cx.notify();
                });
                if shown.is_err() {
                    return;
                }
            }

            let result = done_receiver.await;
            page.update(cx, |page, cx| page.download_finished(result.ok(), cx))
                .ok();
        });

        self.download_error = None;
        self.download = Some(Download {
            progress: DownloadProgress::default(),
            cancel,
            _task: task,
            _progress: watch_progress,
        });
        cx.notify();
    }

    fn download_finished(
        &mut self,
        result: Option<Result<(), LocalError>>,
        cx: &mut Context<'_, Self>,
    ) {
        let cancelled = self
            .download
            .take()
            .is_some_and(|download| download.cancel.load(Ordering::Relaxed));
        if let Some(Err(error)) = result.filter(|_| !cancelled) {
            warn!("couldn't download the Local server: {error:?}");
            self.download_error = Some(describe_download_failure(error.failure()));
        }

        self.check_files();
        cx.notify();
    }

    fn cancel_download(&mut self, cx: &mut Context<'_, Self>) {
        if let Some(download) = &self.download {
            download.cancel.store(true, Ordering::Relaxed);
        }

        cx.notify();
    }
}

/// Why a start failed: `describe` for the page, `Display` with the details for the log.
enum StartFailure {
    Config(ConfigError),
    PortBusy(Listener, u16),
    Spawn(io::Error),
    Other(anyhow::Error),
}

impl StartFailure {
    fn describe(&self) -> String {
        match self {
            Self::Config(ConfigError::Region(region)) => {
                tf("server.error_region", &[("region", region)])
            }
            Self::Config(ConfigError::AdvertiseHost(host)) => {
                tf("server.error_advertise_host", &[("host", host)])
            }
            Self::Config(ConfigError::AdvertisePort) => t("server.error_advertise_port"),
            Self::PortBusy(listener, port) => tf(
                "server.port_busy",
                &[("port", port), ("listener", &listener_name(*listener))],
            ),
            Self::Spawn(_) => t("server.error_spawn"),
            Self::Config(ConfigError::Io(_)) | Self::Other(_) => t("server.error_files"),
        }
    }
}

impl fmt::Display for StartFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Config(error) => write!(f, "{error}"),
            Self::PortBusy(listener, port) => write!(f, "{listener:?} port {port} is in use"),
            Self::Spawn(error) => write!(f, "spawn: {error}"),
            Self::Other(error) => write!(f, "{error:#}"),
        }
    }
}

fn describe_download_failure(failure: DownloadFailure) -> String {
    match failure {
        DownloadFailure::Network => t("server.download_error_network"),
        DownloadFailure::Damaged => t("server.download_error_damaged"),
        DownloadFailure::NotExecutable => t("server.download_error_executable"),
        DownloadFailure::Other => t("server.download_error_other"),
    }
}

/// The `open-shen.toml` that will run, and the hash to store when Compass just wrote it.
struct Prepared {
    config_text: String,
    ports: Ports,
    hand_edited: bool,
    written: Option<String>,
}

/// Prepares the config off the UI thread, stores its hash, then spawns the server there too.
async fn launch(
    page: &WeakEntity<ServerPage>,
    cx: &mut AsyncApp,
    paths: ServerPaths,
    server: ServerSettings,
    method: Method,
    last_sha256: Option<String>,
) -> Result<(Prepared, Spawned), StartFailure> {
    let prepared = cx
        .background_spawn({
            let (paths, server) = (paths.clone(), server.clone());
            async move { prepare(&paths, &server, method, last_sha256.as_deref()) }
        })
        .await?;

    // Saved before the spawn, so a crash can't leave Compass's own file looking hand-edited.
    if let Some(sha256) = prepared.written.clone() {
        let saving = page
            .update(cx, |page, cx| {
                page.store.update(cx, |store, cx| {
                    store.update_launcher(
                        |launcher| launcher.server_config_sha256 = Some(sha256),
                        cx,
                    );
                    store.finish_saving(cx)
                })
            })
            .map_err(StartFailure::Other)?;
        saving.await;
    }

    let command = server_command(&paths, server.admin_token);
    let spawned = cx
        .background_spawn(async move { Terminal::spawn(command) })
        .await
        .map_err(StartFailure::Spawn)?;

    Ok((prepared, spawned))
}

/// Writes `open-shen.toml`, or reads the hand-edited one, and checks its ports are free.
fn prepare(
    paths: &ServerPaths,
    server: &ServerSettings,
    method: Method,
    last_sha256: Option<&str>,
) -> Result<Prepared, StartFailure> {
    let config_path = paths.config();
    let generated =
        config::open_shen_toml(server, &paths.resources, method).map_err(StartFailure::Config)?;
    fs::create_dir_all(&paths.working_dir)
        .with_context(|| format!("create {}", paths.working_dir.display()))
        .map_err(StartFailure::Other)?;

    let settings_ports = Ports { http: server.http_port, game: server.game_port };
    let written = config::write_guarded(&config_path, &generated, last_sha256)
        .map_err(StartFailure::Config)?;
    let prepared = match written {
        WriteOutcome::Written { sha256 } => Prepared {
            config_text: generated,
            ports: settings_ports,
            hand_edited: false,
            written: Some(sha256),
        },
        WriteOutcome::HandEdited => {
            let text = fs::read_to_string(&config_path)
                .with_context(|| format!("read {}", config_path.display()))
                .map_err(StartFailure::Other)?;
            Prepared {
                ports: config::bound_ports(&text).unwrap_or(settings_ports),
                config_text: text,
                hand_edited: true,
                written: None,
            }
        }
    };

    if let Some((listener, addr)) = config::busy_listener(&config::listeners(&prepared.config_text))
    {
        return Err(StartFailure::PortBusy(listener, addr.port()));
    }

    Ok(prepared)
}

fn server_command(paths: &ServerPaths, admin_token: String) -> Command {
    Command {
        program: paths.binary.clone(),
        args: vec![
            "--config".to_owned(),
            paths.config().to_string_lossy().into_owned(),
        ],
        working_dir: paths.working_dir.clone(),
        env: HashMap::from([
            ("TERM".to_owned(), "xterm-256color".to_owned()),
            ("COLORTERM".to_owned(), "truecolor".to_owned()),
            (ADMIN_TOKEN_ENV.to_owned(), admin_token),
        ]),
        watch: readiness::is_shutdown_requested,
    }
}

/// Downloads each missing file in turn, stopping at the first failure or a cancel.
async fn download_all(
    files: Vec<ServerFile>,
    paths: &ServerPaths,
    progress: &watch::Sender<DownloadProgress>,
    cancel: &Arc<AtomicBool>,
) -> Result<(), LocalError> {
    for file in files {
        let progress = progress.clone();
        let cancel = Arc::clone(cancel);
        local::download(file, paths, move |done, total| {
            progress.send_replace(DownloadProgress { file: Some(file), done, total });
            if cancel.load(Ordering::Relaxed) {
                ControlFlow::Break(())
            } else {
                ControlFlow::Continue(())
            }
        })
        .await?;
    }

    Ok(())
}

impl Render for ServerPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let body = if !self.missing.is_empty() && !self.is_running() {
            self.render_missing(cx)
        } else if let Some(session) = &self.session {
            v_flex()
                .size_full()
                .gap_3()
                .child(self.render_status(session, cx))
                .child(div().flex_1().min_h_0().child(session.terminal.clone()))
                .child(
                    div()
                        .text_xs()
                        .text_color(cx.theme().muted_foreground)
                        .child(text!(t("server.console_hint"))),
                )
                .into_any_element()
        } else {
            self.render_idle(cx)
        };

        div().id("server-page").size_full().child(body)
    }
}

impl ServerPage {
    fn render_missing(&self, cx: &mut Context<'_, Self>) -> AnyElement {
        let theme = cx.theme();
        let mut content = v_flex().items_center().gap_2().w_full();

        if let Some(download) = &self.download {
            let progress = download.progress;
            let label = match progress.file {
                Some(ServerFile::Binary) => t("server.downloading_binary"),
                Some(ServerFile::Resources) => t("server.downloading_resources"),
                None => t("server.download_preparing"),
            };
            let figure = progress.total.filter(|total| *total > 0).map(|total| {
                tf(
                    "server.download_size",
                    &[
                        ("done", &megabytes(progress.done)),
                        ("total", &megabytes(total)),
                    ],
                )
            });
            #[expect(
                clippy::cast_precision_loss,
                reason = "a percentage needs no exact bytes"
            )]
            let percent = progress
                .total
                .filter(|total| *total > 0)
                .map_or(0., |total| progress.done as f32 * 100. / total as f32);

            content = content
                .child(
                    Progress::new("server-download")
                        .value(percent)
                        .loading(progress.total.is_none())
                        .accessibility_label(label.clone()),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(theme.muted_foreground)
                        .child(text!(figure.map_or_else(
                            || label.clone(),
                            |figure| format!("{label}, {figure}")
                        ))),
                )
                .child(
                    Button::new("server-download-cancel")
                        .label(t("server.cancel"))
                        .on_click(cx.listener(|page, _, _, cx| page.cancel_download(cx))),
                );
        } else {
            content = content.child(
                Button::new("server-download")
                    .primary()
                    .icon(IconName::ArrowDown)
                    .label(t("server.download"))
                    .on_click(cx.listener(|page, _, _, cx| page.start_download(cx))),
            );
        }

        if let Some(error) = &self.download_error {
            content = content.child(
                div()
                    .id("server-download-error")
                    .role(Role::Alert)
                    .text_sm()
                    .text_color(theme.danger)
                    .child(text!(error.clone())),
            );
        }

        empty_state(
            "server-missing",
            t("server.missing_title"),
            t("server.missing_description"),
            content.into_any_element(),
        )
    }

    fn render_idle(&self, cx: &mut Context<'_, Self>) -> AnyElement {
        let theme = cx.theme();
        let mut content = v_flex().items_center().gap_2().child(
            Button::new("server-start")
                .primary()
                .icon(IconName::Play)
                .label(t("server.start"))
                .loading(self.launching.is_some())
                .on_click(cx.listener(|page, _, window, cx| {
                    page.focus_after_start = Some(window.window_handle());
                    page.start(page.install.clone(), cx);
                })),
        );

        if let Phase::Failed(reason) = &self.phase {
            content = content.child(
                div()
                    .id("server-start-error")
                    .role(Role::Alert)
                    .text_sm()
                    .text_color(theme.danger)
                    .child(text!(reason.clone())),
            );
        }

        if self.keys_missing {
            let folder = self.paths.working_dir.join(KEYS_DIR);
            content = content.child(div().text_xs().text_color(theme.muted_foreground).child(
                text!(tf("server.keys_missing", &[("folder", &folder.display())])),
            ));
        }

        empty_state(
            "server-idle",
            t("server.idle_title"),
            t("server.idle_description"),
            content.into_any_element(),
        )
    }

    fn render_status(&self, session: &Session, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let theme = cx.theme();
        let mono = theme.mono_font_family.clone();
        let running = self.is_running();
        let (state, color) =
            self.state_label(theme.success, theme.warning, theme.danger, theme.foreground);

        let ports = tf(
            "server.ports",
            &[("http", &session.ports.http), ("game", &session.ports.game)],
        );
        let mut notes = Vec::new();
        if session.hand_edited {
            notes.push((t("server.hand_edited"), theme.foreground));
        }
        if session.not_answering && self.phase == Phase::Starting {
            notes.push((t("server.not_answering"), theme.danger));
        }
        if let Phase::Exited(exit) = self.phase {
            let tone = if exit == Exit::Clean {
                theme.foreground
            } else {
                theme.danger
            };
            notes.push((exit.describe(), tone));
        }
        if let Phase::Failed(reason) = &self.phase {
            notes.push((reason.clone(), theme.danger));
        }

        let summary = v_flex()
            .id("server-state")
            .role(Role::Status)
            .gap_1()
            .min_w_0()
            .flex_1()
            .child(
                LiveRegion::new("server-state-label", state)
                    .text_base()
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(color),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .font_family(mono.clone())
                    .child(text!(id = "server-ports", ports)),
            )
            .children(notes.into_iter().enumerate().map(|(index, (note, tone))| {
                div()
                    .text_sm()
                    .text_color(tone)
                    .child(text!(id = ("server-note", index), note))
            }));

        let figure = running.then(|| {
            v_flex()
                .items_end()
                .child(
                    div()
                        .id("server-uptime")
                        .role(Role::Status)
                        .aria_label(tf(
                            "server.uptime_label",
                            &[("time", &uptime(session.started_at.elapsed()))],
                        ))
                        // taste: allow display-type
                        .text_3xl()
                        .font_family(mono.clone())
                        .child(uptime(session.started_at.elapsed())),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(theme.muted_foreground)
                        .child(text!(t("server.uptime"))),
                )
        });

        h_flex()
            .items_center()
            .gap_4()
            .p_4()
            .bg(theme.secondary)
            .border_1()
            .border_color(theme.border)
            .rounded(theme.radius)
            .child(summary)
            .child(self.render_actions(session, cx))
            .children(figure)
    }

    fn state_label(
        &self,
        success: Hsla,
        warning: Hsla,
        danger: Hsla,
        plain: Hsla,
    ) -> (String, Hsla) {
        match &self.phase {
            Phase::Idle | Phase::Exited(Exit::Clean) => (t("server.state_stopped"), plain),
            Phase::Starting => (t("server.state_starting"), plain),
            Phase::Ready => (t("server.state_ready"), success),
            Phase::Stopping { .. } => (t("server.state_stopping"), warning),
            Phase::Exited(_) | Phase::Failed(_) => (t("server.state_error"), danger),
        }
    }

    fn render_actions(&self, session: &Session, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let theme = cx.theme();
        let mut actions = h_flex().gap_2().items_center();

        match &self.phase {
            Phase::Starting | Phase::Ready => {
                actions = actions
                    .child(
                        Button::new("server-restart")
                            .icon(IconName::RefreshCw)
                            .label(t("server.restart"))
                            .on_click(cx.listener(|page, _, _, cx| page.restart(cx))),
                    )
                    .child(
                        Button::new("server-stop")
                            .icon(IconName::Square)
                            .label(t("server.stop"))
                            .on_click(cx.listener(|page, _, _, cx| page.stop(cx))),
                    );
            }
            Phase::Stopping { sent_at, line } => {
                let offers = stop_offers(&session.plan, sent_at.elapsed(), *line);
                let forcing = session.forced_at.is_some();
                if offers.another_ctrl_c && !forcing {
                    actions = actions.child(
                        Button::new("server-ctrl-c")
                            .label(t("server.another_ctrl_c"))
                            .tooltip(t("server.data_loss"))
                            .on_click(cx.listener(|page, _, _, cx| page.send_another_ctrl_c(cx))),
                    );
                }
                if offers.force_stop && !forcing {
                    actions = actions.child(
                        Button::new("server-force-stop")
                            .danger()
                            .label(t("server.force_stop_ellipsis"))
                            .on_click(cx.listener(|_, _, window, cx| {
                                Self::confirm_force_stop(window, cx);
                            })),
                    );
                }
                if offers.another_ctrl_c && !forcing {
                    actions = actions.child(
                        div()
                            .max_w(gpui_kit::rems(16.))
                            .text_xs()
                            .text_color(theme.muted_foreground)
                            .child(text!(t("server.data_loss"))),
                    );
                }
            }
            Phase::Idle | Phase::Exited(_) | Phase::Failed(_) => {
                actions = actions.child(
                    Button::new("server-start")
                        .primary()
                        .icon(IconName::Play)
                        .label(t("server.start"))
                        .loading(self.launching.is_some())
                        .on_click(cx.listener(|page, _, window, cx| {
                            page.focus_after_start = Some(window.window_handle());
                            page.start(page.install.clone(), cx);
                        })),
                );
            }
        }

        actions
    }
}

fn empty_state(
    id: &'static str,
    title: String,
    description: String,
    content: AnyElement,
) -> AnyElement {
    div()
        .id(id)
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
                .content(EmptyContent::new().child(content)),
        )
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exit_codes_take_open_shen_meanings() {
        assert_eq!(Exit::from_code(Some(0)), Exit::Clean, "0");
        assert_eq!(Exit::from_code(Some(1)), Exit::Failed, "1");
        assert_eq!(Exit::from_code(Some(2)), Exit::BadConfig, "2");
        assert_eq!(Exit::from_code(Some(130)), Exit::Forced, "130");
        assert_eq!(Exit::from_code(Some(101)), Exit::Code(101), "a panic");
        assert_eq!(Exit::from_code(None), Exit::Killed, "a signal");
    }

    #[test]
    fn another_ctrl_c_is_offered_only_without_the_shutdown_line_and_force_only_after_the_wait() {
        let plan = StopPlan::new(Os::Unix, "[server]\nshutdown_timeout_ms = 10000\n");
        let at = |seconds| Duration::from_secs(seconds);

        assert_eq!(
            stop_offers(&plan, at(1), ShutdownLine::Missing),
            StopOffers::default(),
            "too early"
        );
        assert_eq!(
            stop_offers(&plan, at(2), ShutdownLine::Missing),
            StopOffers { another_ctrl_c: true, force_stop: false },
            "no shutdown line after 2 s"
        );
        assert_eq!(
            stop_offers(&plan, at(5), ShutdownLine::Seen),
            StopOffers::default(),
            "the line showed, so only waiting"
        );
        assert_eq!(
            stop_offers(&plan, at(15), ShutdownLine::Seen),
            StopOffers { another_ctrl_c: false, force_stop: true },
            "past the timeout and the margin"
        );
    }

    #[test]
    fn stop_sends_the_keys_only_from_starting_or_ready() {
        let now = Instant::now();
        let stopping = Phase::Stopping { sent_at: now, line: ShutdownLine::Missing };

        assert_eq!(
            Phase::Starting.stop(now),
            Some(stopping.clone()),
            "starting"
        );
        assert_eq!(Phase::Ready.stop(now), Some(stopping.clone()), "ready");
        assert_eq!(stopping.stop(now), None, "already stopping");
        assert_eq!(Phase::Idle.stop(now), None, "idle");
        assert_eq!(Phase::Exited(Exit::Clean).stop(now), None, "exited");
    }

    #[test]
    fn a_shutdown_line_in_any_running_phase_means_a_stop_is_under_way() {
        let (earlier, now) = (Instant::now(), Instant::now() + Duration::from_secs(3));
        let seen = |sent_at| Phase::Stopping { sent_at, line: ShutdownLine::Seen };

        assert_eq!(
            Phase::Ready.shutdown_line(now),
            seen(now),
            "Ctrl+C typed while ready"
        );
        assert_eq!(
            Phase::Starting.shutdown_line(now),
            seen(now),
            "typed while starting"
        );
        let sent = Phase::Stopping { sent_at: earlier, line: ShutdownLine::Missing };
        assert_eq!(sent.shutdown_line(now), seen(earlier), "after our Stop");
        assert_eq!(
            Phase::Ready.shutdown_line(now).stop(now),
            None,
            "no second signal"
        );
        assert_eq!(Phase::Idle.shutdown_line(now), Phase::Idle, "not running");
    }

    #[test]
    fn quitting_overrides_a_pending_restart_either_way_round() {
        assert_eq!(
            AfterStop::Restart.and_then(AfterStop::Quit),
            AfterStop::Quit
        );
        assert_eq!(
            AfterStop::Quit.and_then(AfterStop::Restart),
            AfterStop::Quit
        );
        assert_eq!(
            AfterStop::Nothing.and_then(AfterStop::Restart),
            AfterStop::Restart
        );
    }

    #[test]
    fn uptime_shows_hours_only_once_there_are_some() {
        assert_eq!(uptime(Duration::from_secs(65)), "01:05", "minutes");
        assert_eq!(uptime(Duration::from_secs(3723)), "1:02:03", "hours");
    }
}
