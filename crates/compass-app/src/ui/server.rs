//! The Server page: download, start, watch and stop the Local server in its terminal.

use std::collections::HashMap;
use std::fmt;
use std::fs;
use std::io;
use std::net::SocketAddr;
use std::ops::ControlFlow;
use std::path::{Path, PathBuf};
use std::slice;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use anyhow::Context as _;
use compass_core::game::Version;
use compass_core::network::{Method, Ports};
use compass_core::openshen::config::{
    self, ADMIN_TOKEN_ENV, ConfigError, Listener, ServerBuild, SettingsError, WriteOutcome,
};
use compass_core::openshen::local::{
    self, DownloadFailure, DownloadProgress, KeysError, LocalError, ServerFile, ServerPaths,
};
use compass_core::openshen::offline::{self, Layout, Target};
use compass_core::openshen::readiness::{self, NotReady};
use compass_core::openshen::stop::{Os, StopPlan};
use compass_core::openshen::{ServerMode, ServerSettings};
use compass_core::settings::{Install, InstallId, Lenient, Settings};
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::component::live_region::LiveRegion;
use gpui_kit::component::{ActiveTheme as _, WindowExt as _, h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, AnyWindowHandle, App, AsyncApp, Entity, Focusable as _, FontWeight, Hsla, Role,
    SharedString, Subscription, Task, Text, WeakEntity, Window, div, text,
};
use tokio::sync::{oneshot, watch};
use tracing::{info, warn};

use super::components::{
    DialogTheme, Glyph, InfoBar, PillButton, ProgressBar, Severity, TextBox, UnderlineTabs,
    dialog_shell, section,
};
use super::errors::keys_error_text;
use super::{network, theme, tokens};
use crate::games;
use crate::i18n::{self, t, tf};
use crate::runtime::{self, RuntimeTask};
use crate::server_use::{self, Claim, ServerUse};
use crate::store::SettingsStore;
use crate::terminal::{Command, Spawned, Terminal, TerminalEvent};

/// Loading the resource pack takes a while on a slow disk, and `/healthz` waits for all of it.
const READY_TIMEOUT: Duration = Duration::from_secs(300);
const TICK: Duration = Duration::from_millis(500);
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

/// What the page shows under its tabs.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum View {
    #[default]
    Console,
    Settings,
}

impl View {
    const ALL: [Self; 2] = [Self::Console, Self::Settings];
}

/// A box on the Settings tab, in the order `Fields::boxes` holds them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Field {
    Region,
    HttpPort,
    GamePort,
    AdminPort,
}

impl Field {
    const ALL: [Self; 4] = [
        Self::Region,
        Self::HttpPort,
        Self::GamePort,
        Self::AdminPort,
    ];
    const PORTS: [Self; 3] = [Self::HttpPort, Self::GamePort, Self::AdminPort];

    fn header(self) -> String {
        match self {
            Self::Region => t("server.region_name"),
            Self::HttpPort => t("server.port_http"),
            Self::GamePort => t("server.port_game"),
            Self::AdminPort => t("server.port_admin"),
        }
    }

    fn shown(self, server: &ServerSettings) -> String {
        match self {
            Self::Region => server.region.clone(),
            Self::HttpPort => server.http_port.to_string(),
            Self::GamePort => server.game_port.to_string(),
            Self::AdminPort => server.admin_port.to_string(),
        }
    }
}

/// Why a typed value wasn't saved.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum FieldError {
    Region,
    Port,
}

/// Writes what was typed into `field` to `server`, unless Open Shen would refuse it.
fn apply_field(field: Field, typed: &str, server: &mut ServerSettings) -> Result<(), FieldError> {
    let typed = typed.trim();
    let taken = [server.http_port, server.game_port, server.admin_port];
    let slot = match field {
        Field::Region if config::is_region_name(typed) => {
            typed.clone_into(&mut server.region);
            return Ok(());
        }
        Field::Region => return Err(FieldError::Region),
        Field::HttpPort => &mut server.http_port,
        Field::GamePort => &mut server.game_port,
        Field::AdminPort => &mut server.admin_port,
    };

    let port = typed
        .parse::<u16>()
        .ok()
        .filter(|port| *port != 0)
        .ok_or(FieldError::Port)?;
    if port != *slot && taken.contains(&port) {
        return Err(FieldError::Port);
    }

    *slot = port;
    Ok(())
}

/// The Settings tab's boxes, filled from the install they were last synced to.
struct Fields {
    install: Option<InstallId>,
    boxes: [Entity<InputState>; 4],
    _subscriptions: Vec<Subscription>,
}

impl Fields {
    fn new(window: &mut Window, cx: &mut Context<'_, ServerPage>) -> Self {
        let mut subscriptions = Vec::new();
        let boxes = Field::ALL.map(|field| {
            let state = cx.new(|cx| InputState::new(window, cx));
            subscriptions.push(cx.subscribe(&state, move |page, _, event, cx| {
                if matches!(event, InputEvent::PressEnter { .. }) {
                    page.save_field(field, cx);
                }
            }));
            state
        });

        Self {
            install: None,
            boxes,
            _subscriptions: subscriptions,
        }
    }

    fn of(&self, field: Field) -> &Entity<InputState> {
        &self.boxes[field as usize]
    }
}

pub(crate) fn listener_name(listener: Listener) -> String {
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
pub(crate) fn megabytes(bytes: u64) -> String {
    format!("{:.1}", bytes as f64 / BYTES_PER_MB)
}

/// One run of the server, kept after it exits so its last log lines stay on screen.
struct Session {
    /// The install that started it, none for the launcher's, which Restart starts again.
    install: Option<InstallId>,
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

/// Why the Server page downloads its files.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Fetch {
    /// Download pressed for the files that aren't there, for the shown install's game.
    Missing,
    /// A background update for this game version, which Start or a launch cancels.
    Update(Option<Version>),
}

struct Download {
    progress: DownloadProgress,
    cancel: Arc<AtomicBool>,
    _claim: Claim,
    _task: RuntimeTask<()>,
    _progress: Task<()>,
}

pub(crate) struct ServerPage {
    store: Entity<SettingsStore>,
    install: Option<InstallId>,
    paths: ServerPaths,
    missing: Vec<ServerFile>,
    download: Option<Download>,
    download_error: Option<String>,
    /// Places keys and points the registries at a downloaded binary.
    reregistering: Option<RuntimeTask<()>>,
    phase: Phase,
    session: Option<Session>,
    /// The install a start is under way for, from the press of Start until it spawns or fails.
    launching: Option<(Option<InstallId>, Task<()>)>,
    /// Held from the press of Start until the server exits, so no Offline game starts beside it.
    claim: Option<Claim>,
    /// The window to focus the new console in, when a click started it.
    focus_after_start: Option<AnyWindowHandle>,
    after_stop: AfterStop,
    /// Boxes that lost focus while the server was busy, saved once it stops.
    queued: Vec<Field>,
    ticker: Option<Task<()>>,
    view: View,
    /// Made on the first render, which has the window their inputs need.
    fields: Option<Fields>,
    field_error: Option<(Field, FieldError)>,
    config_exists: bool,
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
            download: None,
            download_error: None,
            reregistering: None,
            phase: Phase::Idle,
            session: None,
            launching: None,
            claim: None,
            focus_after_start: None,
            after_stop: AfterStop::Nothing,
            queued: Vec::new(),
            ticker: None,
            view: View::Console,
            fields: None,
            field_error: None,
            config_exists: false,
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

    pub(crate) fn is_running(&self) -> bool {
        self.phase.is_running()
    }

    /// From the press of Start until the server has fully stopped.
    pub(crate) fn busy(&self) -> bool {
        self.launching.is_some() || self.is_running()
    }

    /// A port another program holds that Start would bind, or the `open-shen.toml` on disk binds.
    pub(crate) fn port_taken(&self, cx: &App) -> Option<(Listener, SocketAddr)> {
        let settings = self.store.read(cx).settings();
        let server = settings.server_of(self.install.as_ref())?;
        let method = settings.network.get_or_default().method;
        // Ports only, so the build doesn't matter, and hashing the binary would block the UI.
        let build = ServerBuild::Legacy;
        let text =
            config::open_shen_toml(server, &self.paths.resources, method, build, &[]).ok()?;

        config::busy_port(&self.paths.config(), &text)
    }

    /// Is the Local server downloading, or still placing its keys after one?
    pub(crate) fn has_downloads(&self) -> bool {
        self.download.is_some()
            || self
                .reregistering
                .as_ref()
                .is_some_and(|task| !task.is_finished())
    }

    #[cfg(windows)]
    pub(crate) fn binary(&self) -> &Path {
        &self.paths.binary
    }

    /// The install the server starts or runs for, from the press of Start until it stops.
    ///
    /// None while it runs on the launcher's own settings too, so ask `busy` for "is it in use".
    pub(crate) fn serving(&self) -> Option<&InstallId> {
        match &self.launching {
            Some((install, _)) => install.as_ref(),
            None => self
                .session
                .as_ref()
                .filter(|_| self.is_running())?
                .install
                .as_ref(),
        }
    }

    /// Did the server's own wait for `/healthz` run out while it still runs?
    pub(crate) fn gave_up(&self) -> bool {
        self.phase == Phase::Starting
            && self
                .session
                .as_ref()
                .is_some_and(|session| session.not_answering)
    }

    /// The running install (none for the launcher's) and its ports, once `/healthz` answers.
    pub(crate) fn ready(&self) -> Option<(Option<&InstallId>, Ports)> {
        let session = self
            .session
            .as_ref()
            .filter(|_| self.phase == Phase::Ready)?;
        Some((session.install.as_ref(), session.ports))
    }

    pub(crate) fn focus(&self, window: &mut Window, cx: &mut App) {
        if let Some(session) = self.session.as_ref().filter(|_| self.view == View::Console) {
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
        window.open_dialog(cx, move |dialog, _, cx| {
            let page = page.clone();
            let quit = PillButton::accent("server-quit", t("server.quit_confirm"))
                .compact()
                .on_click(move |_, window, cx| {
                    page.update(cx, Self::stop_then_quit).ok();
                    window.close_dialog(cx);
                });
            let cancel = PillButton::standard("server-quit-cancel", t("server.cancel"))
                .on_click(|_, window, cx| window.close_dialog(cx));

            dialog_shell(
                dialog,
                DialogTheme::Informational,
                t("server.quit_title"),
                text!(t("server.quit_description")),
                h_flex().gap(tokens::BUTTON_GAP).child(quit).child(cancel),
                cx,
            )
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
        self.config_exists = self.paths.config().is_file();
    }

    fn install_folder(&self, cx: &App) -> Option<PathBuf> {
        let install = self.install.as_ref()?;
        let settings = self.store.read(cx).settings();
        let found = settings
            .installs
            .iter()
            .find(|found| &found.id == install)?;

        Some(found.folder.clone())
    }

    fn server_settings(&self, install: Option<&InstallId>, cx: &App) -> Option<ServerSettings> {
        self.store.read(cx).settings().server_of(install).cloned()
    }

    pub(crate) fn start(&mut self, install: Option<InstallId>, cx: &mut Context<'_, Self>) {
        if self.is_running() || self.launching.is_some() {
            return;
        }

        let Ok(claim) = server_use::claim(ServerUse::Local) else {
            self.phase = Phase::Failed(t("server.offline_running"));
            cx.notify();
            return;
        };

        self.check_files();
        let Some(server) = self.server_settings(install.as_ref(), cx) else {
            self.phase = Phase::Failed(t("server.error_no_install"));
            cx.notify();
            return;
        };

        let paths = self.paths.clone();
        let settings = self.store.read(cx).settings();
        let last = settings.launcher.server_config_sha256.clone();
        let method = settings.network.get_or_default().method;
        let folders = settings
            .installs
            .iter()
            .map(|listed| listed.folder.clone())
            .collect();
        self.phase = Phase::Idle;
        let started = install.clone();
        let task = cx.spawn(async move |page, cx| {
            let launched = launch(&page, cx, paths, server, method, last, folders).await;
            page.update(cx, |page, cx| page.launched(install, launched, cx))
                .ok();
        });
        self.launching = Some((started, task));
        self.claim = Some(claim);
        cx.notify();
    }

    fn launched(
        &mut self,
        install: Option<InstallId>,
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
                self.config_exists = true;
                self.phase = Phase::Starting;
                self.ticker = Some(Self::tick_while_running(cx));
            }
            Err(failure) => {
                warn!("couldn't start the Local server: {failure}");
                self.claim = None;
                self.focus_after_start = None;
                self.phase = Phase::Failed(failure.describe());
                self.save_queued(cx);
            }
        }

        cx.notify();
    }

    /// Shows the started server in its terminal and starts watching `/healthz`.
    fn watch(
        install: Option<InstallId>,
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

        let http = config::local_address(&config_text)
            .unwrap_or_else(|| SocketAddr::from(([127, 0, 0, 1], ports.http)));
        let (exited, mut exit_watch) = watch::channel(false);
        let (ready_sender, ready_receiver) = oneshot::channel();
        let readiness = runtime::spawn(cx, async move {
            let exit = async move {
                let _ = exit_watch.wait_for(|exited| *exited).await;
            };
            let result = readiness::wait_until_healthy(http, READY_TIMEOUT, exit).await;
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
        self.claim = None;
        if let Some(session) = &self.session {
            session.exited.send_replace(true);
        }
        self.save_queued(cx);

        match std::mem::take(&mut self.after_stop) {
            AfterStop::Quit => {
                network::quit_after_unmap(cx);
                return;
            }
            AfterStop::Restart => {
                let session = self
                    .session
                    .as_ref()
                    .and_then(|session| session.install.clone());
                let settings = self.store.read(cx).settings();
                let install = restart_target(settings, session, self.install.clone());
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
        window.open_dialog(cx, move |dialog, _, cx| {
            let page = page.clone();
            let force = PillButton::standard("server-force-confirm", t("server.force_stop"))
                .on_click(move |_, window, cx| {
                    page.update(cx, Self::force_stop).ok();
                    window.close_dialog(cx);
                });
            let cancel = PillButton::accent("server-force-cancel", t("server.cancel"))
                .compact()
                .on_click(|_, window, cx| window.close_dialog(cx));

            dialog_shell(
                dialog,
                DialogTheme::Error,
                t("server.force_title"),
                text!(t("server.data_loss")),
                h_flex().gap(tokens::BUTTON_GAP).child(force).child(cancel),
                cx,
            )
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

    fn select_view(&mut self, view: View, window: &mut Window, cx: &mut Context<'_, Self>) {
        self.view = view;
        self.focus(window, cx);
        cx.notify();
    }

    /// Fills the boxes from the install on show, once per install it switches to.
    fn sync_fields(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let fields = match self.fields.take() {
            Some(fields) if fields.install == self.install => {
                self.fields = Some(fields);
                return;
            }
            Some(fields) => fields,
            None => Fields::new(window, cx),
        };

        let server = self.server_settings(self.install.as_ref(), cx);
        for field in Field::ALL {
            let shown = server
                .as_ref()
                .map_or_else(String::new, |server| field.shown(server));
            fields
                .of(field)
                .update(cx, |state, cx| state.set_value(shown, window, cx));
        }

        self.fields = Some(Fields { install: self.install.clone(), ..fields });
        self.field_error = None;
    }

    /// Saves one box once it parses, or keeps the typed text and says why it can't.
    fn save_field(&mut self, field: Field, cx: &mut Context<'_, Self>) {
        let Some(fields) = &self.fields else {
            return;
        };
        if self.busy() {
            if !self.queued.contains(&field) {
                self.queued.push(field);
            }
            return;
        }

        let typed = fields.of(field).read(cx).value();
        let install = self.install.clone();
        let Some(saved) = self.server_settings(install.as_ref(), cx) else {
            return;
        };
        let mut server = saved.clone();
        if let Err(error) = apply_field(field, &typed, &mut server) {
            self.field_error = Some((field, error));
            cx.notify();
            return;
        }

        self.field_error = None;
        cx.notify();
        if server == saved {
            return;
        }

        self.store.update(cx, |store, cx| {
            store.update_settings(
                |settings| {
                    if let Some(found) = settings.server_of_mut(install.as_ref()) {
                        *found = server;
                    }
                },
                cx,
            );
        });
    }

    fn save_queued(&mut self, cx: &mut Context<'_, Self>) {
        for field in std::mem::take(&mut self.queued) {
            self.save_field(field, cx);
        }
    }

    fn start_download(&mut self, cx: &mut Context<'_, Self>) {
        // An Offline launch may have downloaded them since the page last looked.
        self.check_files();
        self.download_files(self.missing.clone(), Fetch::Missing, cx);
    }

    /// Downloads `files`, replacing any already there.
    pub(crate) fn download_files(
        &mut self,
        files: Vec<ServerFile>,
        fetch: Fetch,
        cx: &mut Context<'_, Self>,
    ) {
        if self.download.is_some() || files.is_empty() {
            return;
        }

        // A relative one would land the files under Compass's own working folder.
        if !self.paths.user_dir().is_absolute() {
            self.download_error = Some(t("launch.offline_user_dir"));
            cx.notify();
            return;
        }

        let claimed = match fetch {
            Fetch::Missing => server_use::claim(ServerUse::Download)
                .ok()
                .map(|claim| (claim, Arc::new(AtomicBool::new(false)))),
            Fetch::Update(_) => server_use::claim_update(),
        };
        let Some((claim, cancel)) = claimed else {
            if fetch == Fetch::Missing {
                self.download_error = Some(t("server.offline_running"));
                cx.notify();
            }
            return;
        };

        let folder = self.install_folder(cx);
        let paths = self.paths.clone();
        let (progress, mut progress_watch) = watch::channel(DownloadProgress::default());
        let (done, done_receiver) = oneshot::channel();

        let task = runtime::spawn(cx, {
            let cancel = Arc::clone(&cancel);
            async move {
                let report = move |now| {
                    progress.send_replace(now);
                    if cancel.load(Ordering::Relaxed) {
                        ControlFlow::Break(())
                    } else {
                        ControlFlow::Continue(())
                    }
                };
                let game = match (fetch, folder) {
                    (Fetch::Update(game), _) => game,
                    (Fetch::Missing, Some(folder)) => {
                        let read =
                            tokio::task::spawn_blocking(move || games::game_version(&folder));
                        read.await.ok().flatten()
                    }
                    (Fetch::Missing, None) => None,
                };
                let _ = done.send(local::download_all(files, game, &paths, report).await);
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
            _claim: claim,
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
        match result.filter(|_| !cancelled) {
            Some(Err(error)) => {
                warn!("couldn't download the Local server: {error:?}");
                self.download_error = Some(describe_download_failure(&error));
            }
            Some(Ok(())) => self.after_download(cx),
            None => {}
        }

        self.check_files();
        cx.notify();
    }

    /// Places missing keys and points every registry that trusts the server at the new binary.
    ///
    /// A failure only logs: the next start or Offline launch tries again and says why.
    fn after_download(&mut self, cx: &mut Context<'_, Self>) {
        let paths = self.paths.clone();
        let store = self.store.read(cx);
        let data_dir = store.data_dir().to_owned();
        let offline_installs: Vec<Install> = store
            .settings()
            .installs
            .iter()
            .filter(|install| install.server_mode == Lenient::Known(ServerMode::Offline))
            .cloned()
            .collect();

        self.reregistering = Some(runtime::spawn(cx, async move {
            let targets = {
                let (paths, data_dir) = (paths.clone(), data_dir.clone());
                tokio::task::spawn_blocking(move || {
                    if let Err(error) = local::place_keys(&paths) {
                        warn!("couldn't place the keys after a download: {error}");
                    }

                    let installer = offline::installer_prefix();
                    registry_targets(&offline_installs, &data_dir, installer)
                })
                .await
                .unwrap_or_else(|error| {
                    warn!("couldn't list the registries to point at the new server: {error}");
                    Vec::new()
                })
            };

            // A background task never raises a UAC prompt: the next Offline launch writes it.
            #[cfg(windows)]
            if !crate::broker::running().await {
                info!("no elevated helper is up, so the next Offline launch registers the server");
                return;
            }

            let layout = Layout::of(&data_dir);
            for target in targets {
                let shown = format!("{target:?}");
                if let Err(error) = games::reregister(&paths, layout, target).await {
                    warn!("couldn't register the new server in {shown}: {error}");
                }
            }
        }));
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
    Keys(KeysError),
    PortBusy(Listener, u16),
    Spawn(io::Error),
    Other(anyhow::Error),
}

impl StartFailure {
    fn describe(&self) -> String {
        match self {
            Self::Config(ConfigError::Settings(SettingsError::Region(region))) => {
                tf("server.error_region", &[("region", region)])
            }
            Self::Config(ConfigError::Settings(SettingsError::AdvertiseHost(host))) => {
                tf("server.error_advertise_host", &[("host", host)])
            }
            Self::Config(ConfigError::Settings(SettingsError::AdvertisePort)) => {
                t("server.error_advertise_port")
            }
            Self::Keys(error) => keys_error_text(error),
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
            Self::Keys(error) => write!(f, "{error}"),
            Self::PortBusy(listener, port) => write!(f, "{listener:?} port {port} is in use"),
            Self::Spawn(error) => write!(f, "spawn: {error}"),
            Self::Other(error) => write!(f, "{error:#}"),
        }
    }
}

pub(crate) fn describe_download_failure(error: &LocalError) -> String {
    if let Some(reason) = error.server_reason() {
        return tf("server.download_refused", &[("reason", &reason)]);
    }

    match error.failure() {
        DownloadFailure::Network => t("server.download_error_network"),
        DownloadFailure::Damaged => t("server.download_error_damaged"),
        DownloadFailure::NotExecutable => t("server.download_error_executable"),
        DownloadFailure::Other => t("server.download_error_other"),
    }
}

/// What Restart starts on: the session's install, or what the pages show once it's removed.
fn restart_target(
    settings: &Settings,
    session: Option<InstallId>,
    shown: Option<InstallId>,
) -> Option<InstallId> {
    if settings.server_of(session.as_ref()).is_some() {
        session
    } else {
        shown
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
    folders: Vec<PathBuf>,
) -> Result<(Prepared, Spawned), StartFailure> {
    let prepared = cx
        .background_spawn({
            let (paths, server) = (paths.clone(), server.clone());
            async move {
                let games: Vec<Version> = folders
                    .iter()
                    .filter_map(|folder| games::game_version(folder))
                    .collect();
                prepare(&paths, &server, method, last_sha256.as_deref(), &games)
            }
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

/// Checks ports, places missing keys, then writes `open-shen.toml` or reads the hand-edited one.
fn prepare(
    paths: &ServerPaths,
    server: &ServerSettings,
    method: Method,
    last_sha256: Option<&str>,
    games: &[Version],
) -> Result<Prepared, StartFailure> {
    let config_path = paths.config();
    let build = ServerBuild::of(&paths.binary);
    let generated = config::open_shen_toml(server, &paths.resources, method, build, games)
        .map_err(StartFailure::Config)?;
    let kept =
        config::hand_edited(&config_path, &generated, last_sha256).map_err(StartFailure::Config)?;

    // Before any write, so a server already running on its own keeps its file.
    let runs = kept.as_deref().unwrap_or(&generated);
    if let Some((listener, addr)) = config::busy_port(&config_path, runs) {
        return Err(StartFailure::PortBusy(listener, addr.port()));
    }

    // Ahead of `create_dir_all`, since it refuses a relative user folder.
    local::place_keys(paths).map_err(StartFailure::Keys)?;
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

    Ok(prepared)
}

/// Picks HKLM as an Offline install's target while one exists, else as the installer's.
#[cfg(windows)]
fn registry_targets(
    offline_installs: &[Install],
    _data_dir: &Path,
    _installer: Option<PathBuf>,
) -> Vec<Target> {
    if offline_installs.is_empty() {
        vec![Target::Installer(None)]
    } else {
        vec![Target::Offline(None)]
    }
}

/// Lists each Offline install's `pfx`, then the installer's when no Offline install shares it.
#[cfg(not(windows))]
fn registry_targets(
    offline_installs: &[Install],
    data_dir: &Path,
    installer: Option<PathBuf>,
) -> Vec<Target> {
    let prefixes = crate::games::prefixes_dir(data_dir);
    let pfxs: Vec<PathBuf> = offline_installs
        .iter()
        .map(|install| {
            let linux = install.linux.get_or_default();
            linux.prefix_dir(&prefixes, &install.id.0).join("pfx")
        })
        .collect();

    let installer = installer.filter(|pfx| !pfxs.contains(pfx));

    let mut targets: Vec<Target> = pfxs
        .into_iter()
        .map(|pfx| Target::Offline(Some(pfx)))
        .collect();
    targets.extend(installer.map(|pfx| Target::Installer(Some(pfx))));

    targets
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

impl Render for ServerPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        self.sync_fields(window, cx);
        let title = t("nav.server");
        let body = match self.view {
            View::Console => self.render_console(cx),
            View::Settings => self.render_settings(cx),
        };

        v_flex()
            .id("server-page")
            .size_full()
            .gap(tokens::SECTION_GAP)
            .child(
                div()
                    .id("server-title")
                    .role(Role::Heading)
                    .aria_level(1)
                    .aria_label(title.clone())
                    .flex_shrink_0()
                    .text_size(tokens::TEXT_TITLE_LARGE)
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(Text::new_inaccessible(title.into())),
            )
            .child(self.render_status(cx))
            .children(self.notes())
            .child(self.render_tabs(cx))
            .child(div().flex_1().min_h_0().child(body))
    }
}

impl ServerPage {
    /// The ports the running config bound, or the install's settings while nothing runs.
    fn shown_ports(&self, cx: &App) -> Option<Ports> {
        if let Some(session) = &self.session {
            return Some(session.ports);
        }

        let server = self.server_settings(self.install.as_ref(), cx)?;
        Some(Ports { http: server.http_port, game: server.game_port })
    }

    /// What `stop_offers` allows now, once the server is stopping and not being forced.
    fn offers(&self) -> StopOffers {
        let (Some(session), Phase::Stopping { sent_at, line }) = (&self.session, &self.phase)
        else {
            return StopOffers::default();
        };
        if session.forced_at.is_some() {
            return StopOffers::default();
        }

        stop_offers(&session.plan, sent_at.elapsed(), *line)
    }

    fn render_status(&self, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let palette = tokens::palette(cx);
        let (state, colour) = self.state_label(palette.success, palette.critical, palette.text);
        let ports = self.shown_ports(cx).map(|ports| {
            tf(
                "server.ports",
                &[("http", &ports.http), ("game", &ports.game)],
            )
        });
        let offers = self.offers();

        let summary = v_flex()
            .id("server-state")
            .role(Role::Status)
            .flex_1()
            .min_w_0()
            .gap(tokens::STATUS_GAP)
            .child(
                LiveRegion::new("server-state-label", state)
                    .text_size(tokens::TEXT_BODY_LARGE)
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(colour),
            )
            .children(ports.map(|ports| {
                div()
                    .text_size(tokens::TEXT_CAPTION)
                    .text_color(palette.text_secondary)
                    .child(text!(id = "server-ports", ports))
            }))
            .when(offers.another_ctrl_c, |el| {
                el.child(
                    div()
                        .text_size(tokens::TEXT_CAPTION)
                        .text_color(palette.text_secondary)
                        .child(text!(id = "server-data-loss", t("server.data_loss"))),
                )
            });

        let uptime = self
            .session
            .as_ref()
            .filter(|_| self.is_running())
            .map(|session| {
                let shown = uptime(session.started_at.elapsed());
                v_flex()
                    .id("server-uptime")
                    .role(Role::Status)
                    .aria_label(tf("server.uptime_label", &[("time", &shown)]))
                    .flex_shrink_0()
                    .items_end()
                    .child(
                        div()
                            .text_size(tokens::TEXT_SUBTITLE)
                            .font_weight(FontWeight::SEMIBOLD)
                            .font_family(cx.theme().mono_font_family.clone())
                            .child(Text::new_inaccessible(shown.into())),
                    )
                    .child(
                        div()
                            .text_size(tokens::TEXT_CAPTION)
                            .text_color(palette.text_secondary)
                            .child(Text::new_inaccessible(t("server.uptime").into())),
                    )
            });

        h_flex()
            .flex_shrink_0()
            .items_center()
            .gap(tokens::PAGE_MARGIN_X)
            .child(summary)
            .children(uptime)
            .child(self.render_actions(offers, cx))
    }

    fn state_label(&self, success: Hsla, critical: Hsla, plain: Hsla) -> (String, Hsla) {
        if self.launching.is_some() {
            return (t("server.state_starting"), plain);
        }

        match &self.phase {
            Phase::Idle | Phase::Exited(Exit::Clean) => (t("server.state_stopped"), plain),
            Phase::Starting => (t("server.state_starting"), plain),
            Phase::Ready => (t("server.state_ready"), success),
            Phase::Stopping { .. } => (t("server.state_stopping"), plain),
            Phase::Exited(_) | Phase::Failed(_) => (t("server.state_error"), critical),
        }
    }

    /// Start, Stop and Restart always, as Game Repair keeps its buttons, plus the stop offers.
    fn render_actions(&self, offers: StopOffers, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let can_start = !self.busy() && self.missing.is_empty();
        let can_stop = matches!(self.phase, Phase::Starting | Phase::Ready);

        let start = PillButton::accent("server-start", t("server.start")).compact();
        let start = if can_start {
            start.on_click(cx.listener(|page, _, window, cx| {
                page.focus_after_start = Some(window.window_handle());
                page.start(page.install.clone(), cx);
            }))
        } else {
            start.disabled()
        };
        let stop = PillButton::standard("server-stop", t("server.stop"));
        let stop = if can_stop {
            stop.on_click(cx.listener(|page, _, _, cx| page.stop(cx)))
        } else {
            stop.disabled()
        };
        let restart = PillButton::standard("server-restart", t("server.restart"));
        let restart = if can_stop {
            restart.on_click(cx.listener(|page, _, _, cx| page.restart(cx)))
        } else {
            restart.disabled()
        };

        h_flex()
            .flex_shrink_0()
            .gap(tokens::BUTTON_GAP)
            .when(offers.another_ctrl_c, |el| {
                el.child(
                    PillButton::standard("server-ctrl-c", t("server.another_ctrl_c"))
                        .on_click(cx.listener(|page, _, _, cx| page.send_another_ctrl_c(cx))),
                )
            })
            .when(offers.force_stop, |el| {
                el.child(
                    PillButton::standard("server-force-stop", t("server.force_stop_ellipsis"))
                        .on_click(cx.listener(|_, _, window, cx| {
                            Self::confirm_force_stop(window, cx);
                        })),
                )
            })
            .child(start)
            .child(stop)
            .child(restart)
    }

    /// The info bars under the status row, most urgent first.
    fn notes(&self) -> Vec<AnyElement> {
        let mut notes = Vec::new();
        let bar = |id: &'static str, title: String, message: String, severity| {
            InfoBar::new(id, title, message)
                .severity(severity)
                .wrap()
                .into_any_element()
        };

        if let Phase::Failed(reason) = &self.phase {
            notes.push(bar(
                "server-start-error",
                t("server.start_failed"),
                reason.clone(),
                Severity::Error,
            ));
        }
        if let Phase::Exited(exit) = self.phase {
            let (title, severity) = if exit == Exit::Clean {
                (t("server.state_stopped"), Severity::Informational)
            } else {
                (t("server.state_error"), Severity::Error)
            };
            notes.push(bar("server-exit", title, exit.describe(), severity));
        }
        if let Some(error) = &self.download_error {
            notes.push(bar(
                "server-download-error",
                t("server.download_failed"),
                error.clone(),
                Severity::Error,
            ));
        }

        let session = self.session.as_ref();
        if session.is_some_and(|session| session.not_answering) && self.phase == Phase::Starting {
            notes.push(bar(
                "server-not-answering",
                t("server.state_starting"),
                t("server.not_answering"),
                Severity::Error,
            ));
        }
        if session.is_some_and(|session| session.hand_edited) {
            notes.push(bar(
                "server-hand-edited",
                t("server.section_config"),
                t("server.hand_edited"),
                Severity::Informational,
            ));
        }

        notes
    }

    fn render_tabs(&self, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let page = cx.entity().downgrade();
        let tabs = vec![
            (
                SharedString::from(t("server.tab_console")),
                Some(Glyph::Code),
            ),
            (
                SharedString::from(t("server.tab_settings")),
                Some(Glyph::AppSettings),
            ),
        ];
        let selected = View::ALL
            .iter()
            .position(|view| *view == self.view)
            .unwrap_or_default();

        UnderlineTabs::new(
            "server-tabs",
            t("server.views"),
            tabs,
            selected,
            move |index, window, cx| {
                let view = View::ALL[index];
                page.update(cx, |page, cx| page.select_view(view, window, cx))
                    .ok();
            },
        )
    }

    fn render_console(&self, cx: &mut Context<'_, Self>) -> AnyElement {
        if (!self.missing.is_empty() || self.download.is_some()) && !self.is_running() {
            return self.render_download(cx);
        }

        let palette = tokens::palette(cx);
        let Some(session) = &self.session else {
            return v_flex()
                .id("server-idle")
                .role(Role::Status)
                .size_full()
                .items_center()
                .justify_center()
                .gap(tokens::BUTTON_GAP)
                .rounded(tokens::RADIUS_PANEL)
                .border_1()
                .border_color(palette.stroke)
                .child(
                    div()
                        .text_size(tokens::TEXT_SUBTITLE)
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(text!(t("server.idle_title"))),
                )
                .child(
                    div()
                        .text_size(tokens::TEXT_BODY)
                        .text_color(palette.text_secondary)
                        .child(text!(t("server.idle_description"))),
                )
                .into_any_element();
        };

        v_flex()
            .size_full()
            .gap(tokens::BUTTON_GAP)
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .rounded(tokens::RADIUS_PANEL)
                    .shadow(tokens::shadow_z16())
                    .child(session.terminal.clone()),
            )
            .child(
                div()
                    .flex_shrink_0()
                    .text_size(tokens::TEXT_CAPTION)
                    .text_color(palette.text_secondary)
                    .child(text!(t("server.console_hint"))),
            )
            .into_any_element()
    }

    fn render_download(&self, cx: &mut Context<'_, Self>) -> AnyElement {
        let palette = tokens::palette(cx);
        let updating = self.missing.is_empty();
        let title = if updating {
            t("server.updating_title")
        } else {
            t("server.missing_title")
        };
        let column = v_flex()
            .id("server-missing")
            .role(Role::Group)
            .aria_label(title.clone())
            .w_full()
            .max_w(tokens::DIALOG_MAX)
            .items_start()
            .gap(tokens::BUTTON_GAP)
            .child(
                div()
                    .text_size(tokens::TEXT_SUBTITLE)
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(text!(title)),
            )
            .children((!updating).then(|| {
                div()
                    .text_size(tokens::TEXT_BODY)
                    .text_color(palette.text_secondary)
                    .child(text!(t("server.missing_description")))
            }));

        let Some(download) = &self.download else {
            let start = PillButton::accent("server-download", t("server.download"))
                .glyph(Glyph::Download)
                .on_click(cx.listener(|page, _, _, cx| page.start_download(cx)));
            return column
                .child(div().pt(tokens::BUTTON_GAP).child(start))
                .into_any_element();
        };

        let progress = download.progress;
        let label = match progress.file {
            Some(ServerFile::Binary) => t("server.downloading_binary"),
            Some(ServerFile::Resources) => t("server.downloading_resources"),
            None => t("server.download_preparing"),
        };
        let total = progress.total.filter(|total| *total > 0);
        let sizes = total.map(|total| {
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
        let fraction = total.map_or(0., |total| progress.done as f32 / total as f32);

        column
            .child(
                h_flex()
                    .w_full()
                    .pt(tokens::BUTTON_GAP)
                    .justify_between()
                    .gap(tokens::BUTTON_GAP)
                    .text_size(tokens::TEXT_BODY)
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(div().min_w_0().truncate().child(text!(label.clone())))
                    .children(total.map(|_| text!(i18n::percent(fraction * 100.)))),
            )
            .child(ProgressBar::new("server-download-bar", label, fraction))
            .children(sizes.map(|sizes| {
                div()
                    .text_size(tokens::TEXT_CAPTION)
                    .text_color(palette.text_secondary)
                    .child(text!(sizes))
            }))
            .child(
                div().pt(tokens::BUTTON_GAP).child(
                    PillButton::standard("server-download-cancel", t("server.cancel"))
                        .on_click(cx.listener(|page, _, _, cx| page.cancel_download(cx))),
                ),
            )
            .into_any_element()
    }

    fn render_settings(&self, cx: &mut Context<'_, Self>) -> AnyElement {
        let Some(fields) = &self.fields else {
            return div().into_any_element();
        };

        let palette = tokens::palette(cx);
        let locked = self.busy();
        let error = |shown_for: &[Field]| {
            let (field, error) = self
                .field_error
                .filter(|(field, _)| shown_for.contains(field))?;
            let message = match error {
                FieldError::Region => tf(
                    "server.error_region",
                    &[("region", &field_text(fields, field, cx))],
                ),
                FieldError::Port => t("server.error_port"),
            };

            Some(
                div()
                    .id("server-field-error")
                    .role(Role::Alert)
                    .text_size(tokens::TEXT_BODY)
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(palette.critical)
                    .child(text!(message)),
            )
        };

        let page = cx.entity().downgrade();
        let text_box = |field: Field| {
            let page = page.clone();
            TextBox::new(fields.of(field), field.header())
                .when(locked, TextBox::disabled)
                .on_commit(move |_, cx| {
                    page.update(cx, |page, cx| page.save_field(field, cx)).ok();
                })
        };
        let region = text_box(Field::Region).width(tokens::COMBO_MIN_WIDTH);
        let ports = Field::PORTS.map(|field| text_box(field).width(tokens::PORT_BOX_WIDTH));
        let config = self.paths.config();
        let open = PillButton::standard("server-open-config", t("server.open_config"));
        let open = if self.config_exists {
            open.on_click(move |_, _, cx| cx.open_with_system(&config))
        } else {
            open.disabled()
        };

        v_flex()
            .id("server-settings")
            .size_full()
            .overflow_y_scroll()
            .gap(tokens::SECTION_GAP + tokens::BUTTON_GAP)
            .when(self.busy(), |el| {
                el.child(
                    div()
                        .text_size(tokens::TEXT_BODY)
                        .text_color(palette.text_secondary)
                        .child(text!(
                            id = "server-settings-locked",
                            t("server.settings_locked")
                        )),
                )
            })
            .child(
                section("server-region", t("server.section_region"))
                    .child(region)
                    .children(error(&[Field::Region])),
            )
            .child(
                section("server-ports", t("server.section_ports"))
                    .child(h_flex().gap(tokens::CARD_PAD).children(ports))
                    .children(error(&Field::PORTS)),
            )
            .child(
                section("server-config", t("server.section_config"))
                    .child(
                        div()
                            .max_w(tokens::DIALOG_MAX)
                            .truncate()
                            .text_size(tokens::TEXT_CAPTION)
                            .font_family(cx.theme().mono_font_family.clone())
                            .text_color(palette.text_secondary)
                            .child(text!(self.paths.config().display().to_string())),
                    )
                    .child(open),
            )
            .into_any_element()
    }
}

fn field_text(fields: &Fields, field: Field, cx: &App) -> String {
    fields.of(field).read(cx).value().trim().to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_relative_user_folder_is_refused_before_anything_is_created() {
        let user_dir = Path::new("compass-test-relative-user-folder");
        let paths = ServerPaths {
            binary: PathBuf::from("/opt/os/open-shen"),
            resources: user_dir.join("resources.zip"),
            working_dir: user_dir.join("server"),
        };
        // Port 0 always binds, so a server running on this machine can't refuse first.
        let server = ServerSettings {
            http_port: 0,
            game_port: 0,
            admin_port: 0,
            ..ServerSettings::default()
        };

        let prepared = prepare(&paths, &server, Method::LocalOnly, None, &[]);

        assert!(matches!(
            prepared,
            Err(StartFailure::Keys(KeysError::UserDir(_)))
        ));
        assert!(!user_dir.exists(), "nothing created");
    }

    #[test]
    fn a_taken_port_refuses_start_before_anything_is_written() {
        let held = std::net::TcpListener::bind("127.0.0.1:0").expect("bind");
        let http_port = held.local_addr().expect("address").port();
        let user_dir = tempfile::tempdir().expect("temp dir");
        let paths = ServerPaths::from_dirs(user_dir.path(), user_dir.path());
        let server = ServerSettings {
            http_port,
            game_port: 0,
            admin_port: 0,
            ..ServerSettings::default()
        };

        let prepared = prepare(&paths, &server, Method::LocalOnly, None, &[]);

        assert!(
            matches!(prepared, Err(StartFailure::PortBusy(Listener::Http, port)) if port == http_port),
            "refused"
        );
        assert!(!paths.working_dir.exists(), "nothing written");
    }

    #[test]
    fn restart_follows_the_pages_once_the_session_install_is_removed() {
        let listed = InstallId("global-1".to_owned());
        let gone = InstallId("cn-2".to_owned());
        let mut settings = Settings::default();
        settings
            .installs
            .push(Install { id: listed.clone(), ..Install::default() });
        let shown = Some(listed.clone());

        assert_eq!(
            restart_target(&settings, Some(listed.clone()), None),
            Some(listed),
            "listed"
        );
        assert_eq!(
            restart_target(&settings, None, shown.clone()),
            None,
            "launcher table"
        );
        assert_eq!(
            restart_target(&settings, Some(gone.clone()), shown.clone()),
            shown,
            "removed, an install on show"
        );
        assert_eq!(
            restart_target(&settings, Some(gone), None),
            None,
            "removed, nothing on show"
        );
    }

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
    fn a_typed_port_saves_only_from_1_to_65535_and_unused_by_the_other_two() {
        let mut server = ServerSettings::default();

        assert_eq!(
            apply_field(Field::HttpPort, " 8081 ", &mut server),
            Ok(()),
            "trimmed"
        );
        assert_eq!(server.http_port, 8081, "saved");
        assert_eq!(
            apply_field(Field::HttpPort, "8081", &mut server),
            Ok(()),
            "its own port"
        );

        for refused in ["0", "65536", "80a", "", "-1"] {
            assert_eq!(
                apply_field(Field::GamePort, refused, &mut server),
                Err(FieldError::Port),
                "{refused:?}"
            );
        }
        assert_eq!(
            apply_field(Field::AdminPort, "8081", &mut server),
            Err(FieldError::Port),
            "the HTTP port's"
        );
        assert_eq!(
            server.admin_port,
            ServerSettings::default().admin_port,
            "unchanged"
        );
    }

    #[test]
    fn a_typed_region_saves_only_when_open_shen_takes_it() {
        let mut server = ServerSettings::default();

        assert_eq!(apply_field(Field::Region, " eu_2 ", &mut server), Ok(()));
        assert_eq!(server.region, "eu_2", "trimmed");
        assert_eq!(
            apply_field(Field::Region, "Europe", &mut server),
            Err(FieldError::Region),
            "uppercase"
        );
        assert_eq!(
            apply_field(Field::Region, "global", &mut server),
            Err(FieldError::Region),
            "reserved"
        );
        assert_eq!(server.region, "eu_2", "unchanged");
    }

    #[test]
    fn uptime_shows_hours_only_once_there_are_some() {
        assert_eq!(uptime(Duration::from_secs(65)), "01:05", "minutes");
        assert_eq!(uptime(Duration::from_secs(3723)), "1:02:03", "hours");
    }

    fn offline(id: &str) -> Install {
        Install {
            id: InstallId(id.to_owned()),
            server_mode: Lenient::Known(ServerMode::Offline),
            ..Install::default()
        }
    }

    #[cfg(not(windows))]
    #[test]
    fn a_new_binary_goes_to_each_offline_prefix_and_the_installers_once() {
        let data = Path::new("/data");
        let installs = [offline("a"), offline("b")];
        let pfx = |id: &str| PathBuf::from(format!("/data/prefixes/{id}/pfx"));

        let shared = registry_targets(&installs, data, Some(pfx("a")));
        let own = registry_targets(&installs, data, Some(PathBuf::from("/home/me/.wine")));
        let none = registry_targets(&[], data, None);

        let offline_targets = [
            Target::Offline(Some(pfx("a"))),
            Target::Offline(Some(pfx("b"))),
        ];
        assert_eq!(shared, offline_targets, "shares an Offline prefix");
        assert_eq!(own[..2], offline_targets, "offline first");
        assert_eq!(
            own[2..],
            [Target::Installer(Some(PathBuf::from("/home/me/.wine")))],
            "its own prefix"
        );
        assert_eq!(none, [], "nothing to register");
    }

    #[cfg(windows)]
    #[test]
    fn hklm_is_registered_for_offline_while_an_install_uses_it() {
        let data = Path::new(r"C:\data");

        let used = registry_targets(&[offline("a")], data, None);
        let unused = registry_targets(&[], data, None);

        assert_eq!(used, [Target::Offline(None)], "an Offline install");
        assert_eq!(unused, [Target::Installer(None)], "only the installer's");
    }
}
