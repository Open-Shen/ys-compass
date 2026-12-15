//! Jobs and game sessions per install, outliving the view that started them.

use std::collections::{HashMap, HashSet};
use std::io;
use std::net::{Ipv4Addr, SocketAddr};
use std::ops::ControlFlow;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use anyhow::Result;
use compass_core::compat::{
    CompatError, LaunchCommand, ProtonFamily, RunnerId, download_runner, latest_release,
};
use compass_core::game::{
    self, Astrolabe, GameError, GameState, LaunchFiles, LaunchFilesError, LaunchPlan,
    LaunchRefusal, LinkedFiles, Shown, Version, VoicePack, launch_plan, watch_game,
};
use compass_core::hyp::{HypClient, Region};
use compass_core::jobs::{self, Job, JobError, JobProgress, Jobs};
use compass_core::mods::{CompanionStart, ModLibrary, ModsError, Start, start_order};
use compass_core::openshen::autopatch::AutopatchError;
use compass_core::openshen::config::{self, WriteOutcome};
use compass_core::openshen::gm::{self, GmError, Panel};
use compass_core::openshen::local::{self, DownloadProgress, ServerFile, ServerPaths};
use compass_core::openshen::offline::{self, Layout, OfflineError};
use compass_core::openshen::swap::{self, KeptClient, fetch_client};
use compass_core::openshen::{Edition, ServerAddress, ServerMode, hosted};
use compass_core::settings::{Install, InstallId, Launcher, Lenient, Settings};
use gpui_kit::{App, AppContext as _, Context, Entity, EventEmitter, Task};
use tokio::sync::oneshot::error::RecvError;
use tokio::sync::{mpsc, oneshot, watch};
use tokio::task::JoinError;
use tracing::{info, warn};

use crate::i18n::{t, tf};
use crate::runtime::{self, RuntimeTask};
use crate::server_use::{self, Claim, ServerUse};
use crate::store::SettingsStore;

const HTTP_CONNECT_TIMEOUT: Duration = Duration::from_secs(15);
/// How often a settle that found the game running tries again.
const SETTLE_RETRY: Duration = Duration::from_secs(5);
/// How long a waiting settle backs off each time a file is held, before it gives up.
const HELD_FILE_RETRIES: [Duration; 5] = [
    Duration::from_secs(1),
    Duration::from_secs(2),
    Duration::from_secs(4),
    Duration::from_secs(8),
    Duration::from_secs(16),
];
/// Between reads, so a large download isn't cut off but a stalled one is.
const HTTP_READ_TIMEOUT: Duration = Duration::from_secs(30);
const FOREIGN_FILE: &str = "Astrolabe.dll";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum JobKind {
    Install,
    Update,
    Preload,
    /// Installs a finished preload before its version is out.
    ApplyPreload,
    Repair,
}

impl JobKind {
    pub(crate) fn label(self) -> String {
        match self {
            Self::Install => t("job.install"),
            Self::Update | Self::ApplyPreload => t("job.update"),
            Self::Preload => t("job.preload"),
            Self::Repair => t("job.repair"),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Removal {
    ListOnly,
    DeleteFolder(LinkedFiles),
}

/// Should removing an install also delete its Wine prefix?
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PrefixRemoval {
    Keep,
    Delete,
}

/// What the install is busy with, the one that wins when several are true.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Activity {
    Idle,
    /// The game is starting or running.
    Playing,
    /// What the last launch left in the folder is being put back.
    Settling,
    Job,
    /// The folder is being deleted.
    Removing,
}

/// The GE-Proton download Game Settings starts, one for every install at a time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum RunnerDownload {
    Idle,
    /// Bytes done and total.
    Running(u64, u64),
    Failed,
}

/// The GM panel download either switch or a launch starts, one at a time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum GmDownload {
    Missing,
    Kept,
    /// Bytes done and total, 0 while the total is unknown.
    Running(u64, u64),
    /// Only with no panel kept, since a kept one stands in for a failed update.
    Failed,
}

/// Does any install still want the GM panel, by its download's stop flag?
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum GmWanted {
    Still,
    NoLonger,
}

/// The GM panel download, held here so a rebuilt page doesn't drop it.
struct GmTasks {
    _run: RuntimeTask<()>,
    _follow: Task<()>,
    /// Set once no install wants the panel, so the download stops at its next chunk.
    stop: Arc<AtomicBool>,
}

#[derive(Clone, Debug)]
pub(crate) enum Outcome {
    Done,
    Cancelled,
    Failed(JobFailure),
}

/// The last job that failed on an install, kept until the next one starts.
#[derive(Clone, Debug)]
pub(crate) struct FailedJob {
    pub(crate) kind: JobKind,
    pub(crate) failure: JobFailure,
}

#[derive(Clone, Debug)]
pub(crate) enum JobFailure {
    Error(Arc<JobError>),
    /// The job's task ended without a result.
    Stopped,
}

/// Why a launch never reached the game.
#[cfg_attr(
    windows,
    expect(dead_code, reason = "Windows launches need no runner or prefix")
)]
#[derive(Debug, thiserror::Error)]
pub(crate) enum LaunchError {
    #[error("the launch was cancelled before the game started")]
    Cancelled,
    #[error("the Local server didn't get ready")]
    ServerNotReady,
    #[error("the Local server is running for {0}")]
    ServerInUse(String),
    #[error("the Local server is running without an install")]
    ServerInUseAlone,
    #[error("no origin tried for {0} answered with a server.json")]
    HostedUnreachable(ServerAddress),
    #[error("the game didn't start in time")]
    NeverStarted,
    #[error("no runner is picked")]
    NoRunner,
    #[error("the picked runner is gone")]
    RunnerGone,
    #[error("runtime download: {0}")]
    Runtime(CompatError),
    #[error("prefix first run: {0}")]
    FirstRun(CompatError),
    #[error("spawning the runner: {0}")]
    Spawn(io::Error),
    #[error("companion program {} is missing", .0.display())]
    CompanionMissing(PathBuf),
    #[error("companion program {name}: {source}")]
    Companion {
        name: String,
        source: Box<LaunchError>,
    },
    #[error(transparent)]
    Compat(#[from] CompatError),
    #[error(transparent)]
    Game(#[from] GameError),
    #[error(transparent)]
    Job(#[from] JobError),
    #[error("file access: {0}")]
    Io(#[from] io::Error),
    #[error("background task: {0}")]
    Task(#[from] JoinError),
    #[error(transparent)]
    Refused(#[from] LaunchRefusal),
    #[error("offline: {0}")]
    Offline(#[from] OfflineError),
    #[error("mod library: {0}")]
    Mods(#[from] ModsError),
    #[error("client patch download: {0}")]
    Client(#[from] AutopatchError),
    #[error(transparent)]
    Files(#[from] LaunchFilesError),
    #[error("putting the game's files back: {0}")]
    Restore(LaunchFilesError),
    #[error("downloading the game's own Astrolabe.dll: {}", .0.chain())]
    OfficialDownload(JobError),
    #[cfg(windows)]
    #[error(transparent)]
    Broker(#[from] crate::broker::BrokerError),
}

#[derive(Debug)]
pub(crate) enum RemoveError {
    /// What the last launch left in the folder couldn't be put back.
    Restore(LaunchError),
    Folder(JobError),
    /// The delete's task ended before it finished.
    Interrupted,
    Prefix,
}

pub(crate) enum GamesEvent {
    JobEnded {
        name: String,
        kind: JobKind,
        outcome: Outcome,
    },
    LaunchFailed {
        name: String,
        error: LaunchError,
    },
    Detected {
        added: usize,
    },
    RemoveFailed {
        name: String,
        error: RemoveError,
    },
    RelocateFailed {
        name: String,
        error: LaunchError,
    },
    /// A launch found a patch file no record explains, or a backup an update made stale.
    Leftover {
        id: InstallId,
        leftover: Leftover,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Leftover {
    /// A known client patch or its original is in the game folder on an Official launch.
    Patch,
    StaleBackup,
    /// Someone else's `Astrolabe.dll`, with or without an `original` beside the game.
    Foreign {
        original: bool,
    },
}

/// What an Official launch does with an `Astrolabe.dll` that isn't the game's own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Foreign {
    Refuse,
    LaunchAnyway,
}

/// What a launch puts at `Plugins/Astrolabe.dll`, owned so it can cross to a blocking thread.
enum Wanted {
    Client(PathBuf),
    Official { known: Vec<String> },
    AsFound,
}

impl Wanted {
    fn borrowed(&self) -> Astrolabe<'_> {
        match self {
            Self::Client(client) => Astrolabe::Client(client),
            Self::Official { known } => Astrolabe::Official { known },
            Self::AsFound => Astrolabe::AsFound,
        }
    }
}

/// What a settle does while the game it's putting back runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum WhileRunning {
    Refuse,
    Wait,
}

/// The work that puts the game folder back.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PutBack {
    Settle(WhileRunning),
    RestoreLeftover,
    DiscardStale,
}

struct Settling {
    /// Is it waiting for the game from the folder to close?
    waiting: bool,
    _run: RuntimeTask<()>,
}

pub(crate) struct ActiveJob {
    pub(crate) kind: JobKind,
    pub(crate) progress: JobProgress,
    cancel: Arc<AtomicBool>,
    _run: RuntimeTask<()>,
}

/// What a launch waits on before the game starts, shown with a Cancel button.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum LaunchStep {
    /// Bytes done and total of the runner's runtime.
    #[cfg_attr(
        windows,
        expect(dead_code, reason = "Windows launches need no runtime")
    )]
    Runtime(u64, u64),
    /// The Open Shen server an Offline launch found missing.
    Server(DownloadProgress),
    /// The prefix's wineserver, before an Offline launch edits its `system.reg`.
    #[cfg_attr(windows, expect(dead_code, reason = "Windows has no wineserver"))]
    Wineserver,
}

struct Session {
    /// When the watch first saw the game, for the play time of a session cut short by quitting.
    started: Option<Instant>,
    step: Option<LaunchStep>,
    /// Stops the launch while it waits on a `LaunchStep`.
    cancel: watch::Sender<bool>,
    _run: RuntimeTask<()>,
}

/// What a Linux launch reports its runtime download through.
#[cfg_attr(
    windows,
    expect(dead_code, reason = "Windows launches need no runtime")
)]
struct RuntimeDownload {
    /// One runtime download at a time, so two launches never extract into one folder.
    lock: Arc<tokio::sync::Mutex<()>>,
    progress: watch::Sender<Option<LaunchStep>>,
}

pub(crate) struct Games {
    http: reqwest::Client,
    client: HypClient,
    jobs: Jobs,
    store: Entity<SettingsStore>,
    active: HashMap<InstallId, ActiveJob>,
    sessions: HashMap<InstallId, Session>,
    failures: HashMap<InstallId, FailedJob>,
    /// Installs whose folder is being deleted.
    removing: HashSet<InstallId>,
    /// Installs whose folder is being put back as the last launch found it.
    settling: HashMap<InstallId, Settling>,
    /// Launches waiting for the Local server to get ready or a bare Hosted host to resolve.
    waiting: HashMap<InstallId, Task<()>>,
    steamrt_lock: Arc<tokio::sync::Mutex<()>>,
    runner_download: RunnerDownload,
    /// The download and the task that follows it, held here so a rebuilt page doesn't drop them.
    runner_tasks: Option<(RuntimeTask<()>, Task<()>)>,
    gm_download: GmDownload,
    gm_tasks: Option<GmTasks>,
    /// Where the kept GM panel came from (Compass, by hand, legacy). Read off the UI thread.
    gm_panel: Panel,
    gm_reading: Option<Task<()>>,
}

impl EventEmitter<GamesEvent> for Games {}

impl Games {
    pub(crate) fn new(store: Entity<SettingsStore>, cx: &App) -> Self {
        let http = reqwest::Client::builder()
            .connect_timeout(HTTP_CONNECT_TIMEOUT)
            .read_timeout(HTTP_READ_TIMEOUT)
            .build()
            .unwrap_or_else(|error| {
                warn!("can't set up the HTTP client, using one without timeouts: {error}");
                reqwest::Client::new()
            });

        let gm_download = if gm::gm_file(store.read(cx).data_dir()).is_file() {
            GmDownload::Kept
        } else {
            GmDownload::Missing
        };

        Self {
            client: HypClient::new(http.clone()),
            http,
            jobs: Jobs::default(),
            store,
            active: HashMap::new(),
            sessions: HashMap::new(),
            failures: HashMap::new(),
            removing: HashSet::new(),
            settling: HashMap::new(),
            waiting: HashMap::new(),
            steamrt_lock: Arc::default(),
            runner_download: RunnerDownload::Idle,
            runner_tasks: None,
            gm_download,
            gm_tasks: None,
            gm_panel: Panel::Release,
            gm_reading: None,
        }
    }

    pub(crate) fn data_dir<'a>(&self, cx: &'a App) -> &'a Path {
        self.store.read(cx).data_dir()
    }

    pub(crate) fn http(&self) -> &reqwest::Client {
        &self.http
    }

    pub(crate) fn client(&self) -> &HypClient {
        &self.client
    }

    pub(crate) fn failure(&self, id: &InstallId) -> Option<&FailedJob> {
        self.failures.get(id)
    }

    pub(crate) fn job(&self, id: &InstallId) -> Option<&ActiveJob> {
        self.active.get(id)
    }

    /// Is the game from this install starting or running?
    pub(crate) fn is_playing(&self, id: &InstallId) -> bool {
        self.sessions.contains_key(id) || self.waiting.contains_key(id)
    }

    pub(crate) fn is_running(&self, id: &InstallId) -> bool {
        self.sessions
            .get(id)
            .is_some_and(|session| session.started.is_some())
    }

    pub(crate) fn launch_step(&self, id: &InstallId) -> Option<LaunchStep> {
        self.sessions.get(id).and_then(|session| session.step)
    }

    /// Is the install's settle waiting for its game to close before it moves a file?
    pub(crate) fn waits_for_game(&self, id: &InstallId) -> bool {
        self.settling
            .get(id)
            .is_some_and(|settling| settling.waiting)
    }

    /// Drops a settle still waiting for the game, leaving its record for the next start.
    pub(crate) fn stop_waiting(&mut self, id: &InstallId, cx: &mut Context<'_, Self>) {
        if self.waits_for_game(id) {
            self.settling.remove(id);
            cx.notify();
        }
    }

    /// Stops a launch still waiting on a `LaunchStep`; past those, the game starts anyway.
    pub(crate) fn stop_launch(&self, id: &InstallId) {
        if let Some(session) = self.sessions.get(id)
            && session.started.is_none()
        {
            session.cancel.send_replace(true);
        }
    }

    pub(crate) fn runner_download(&self) -> RunnerDownload {
        self.runner_download
    }

    /// Downloads the newest GE-Proton into the runners folder and picks it for `id`.
    pub(crate) fn download_ge_proton(&mut self, id: InstallId, cx: &mut Context<'_, Self>) {
        if matches!(self.runner_download, RunnerDownload::Running(..)) {
            return;
        }

        let dir = runners_dir(self.data_dir(cx));
        let (progress_sender, mut progress) = watch::channel((0_u64, 0_u64));
        let (done_sender, done) = oneshot::channel();
        let run = runtime::spawn(cx, async move {
            let result = async {
                let release = latest_release(ProtonFamily::Ge).await?;
                let report = move |current, total, _, _| {
                    progress_sender.send_replace((current, total));
                };
                download_runner(&release, &dir, report, |_, _| {}).await?;

                Ok::<_, CompatError>(release.tag)
            }
            .await;
            done_sender.send(result).ok();
        });

        let follow = cx.spawn(async move |this, cx| {
            while progress.changed().await.is_ok() {
                let (current, total) = *progress.borrow_and_update();
                let updated = this.update(cx, |games, cx| {
                    games.runner_download = RunnerDownload::Running(current, total);
                    cx.notify();
                });
                if updated.is_err() {
                    return;
                }
            }

            let done = done.await;
            this.update(cx, |games, cx| {
                games.runner_download = match done {
                    Ok(Ok(tag)) => {
                        games.pick_runner(&id, RunnerId::Downloaded(tag), cx);
                        RunnerDownload::Idle
                    }
                    Ok(Err(error)) => {
                        warn!("GE-Proton download failed: {error}");
                        RunnerDownload::Failed
                    }
                    Err(_) => RunnerDownload::Idle,
                };
                games.runner_tasks = None;
                cx.notify();
            })
            .ok();
        });

        self.runner_download = RunnerDownload::Running(0, 0);
        self.runner_tasks = Some((run, follow));
        cx.notify();
    }

    pub(crate) fn gm_download(&self) -> GmDownload {
        self.gm_download
    }

    pub(crate) fn gm_panel(&self) -> Panel {
        self.gm_panel
    }

    /// Reads again where the kept GM panel came from (by hand, legacy), and whether one is kept.
    pub(crate) fn read_gm_manual(&mut self, cx: &mut Context<'_, Self>) {
        let data_dir = self.data_dir(cx).to_owned();
        let read = runtime::spawn(cx, async move {
            gm::settle_record(&data_dir).await;
            let read = move || (gm::kept_panel(&data_dir), gm::gm_file(&data_dir).is_file());
            tokio::task::spawn_blocking(read).await.unwrap_or_default()
        });

        self.gm_reading = Some(cx.spawn(async move |this, cx| {
            let Ok((panel, kept)) = read.await else {
                return;
            };
            this.update(cx, |games, cx| {
                games.gm_panel = panel;
                if games.gm_tasks.is_none() {
                    games.gm_download = match (kept, games.gm_download) {
                        (true, _) => GmDownload::Kept,
                        (false, GmDownload::Failed) => GmDownload::Failed,
                        (false, _) => GmDownload::Missing,
                    };
                }
                cx.notify();
            })
            .ok();
        }));
    }

    /// Turns the install's GM panel on and fetches it, so the next launch finds it.
    pub(crate) fn enable_gm_overlay(&mut self, id: &InstallId, cx: &mut Context<'_, Self>) {
        self.change_install(id, |install| install.gm_overlay = true, cx);
        self.fetch_gm(cx);
    }

    /// Turns the install's GM panel off, and stops its download once no install wants it.
    pub(crate) fn disable_gm_overlay(&self, id: &InstallId, cx: &mut App) {
        self.change_install(id, |install| install.gm_overlay = false, cx);

        let installs = &self.store.read(cx).settings().installs;
        let wanted = installs.iter().any(|install| install.gm_overlay);
        if let Some(tasks) = &self.gm_tasks
            && !wanted
        {
            tasks.stop.store(true, Ordering::Relaxed);
        }
    }

    fn change_install(&self, id: &InstallId, change: impl FnOnce(&mut Install), cx: &mut App) {
        self.store.update(cx, |store, cx| {
            store.update_installs(
                |installs| {
                    if let Some(install) = installs.iter_mut().find(|install| install.id == *id) {
                        change(install);
                    }
                },
                cx,
            );
        });
    }

    /// Reads as running once the download starts, so finding the kept panel current stays quiet.
    pub(crate) fn fetch_gm(&mut self, cx: &mut Context<'_, Self>) {
        // Turned back on before the stopped download noticed, so it carries on.
        if let Some(tasks) = &self.gm_tasks {
            tasks.stop.store(false, Ordering::Relaxed);
            return;
        }

        let data_dir = self.data_dir(cx).to_owned();
        let stop = Arc::new(AtomicBool::new(false));
        let stopped = Arc::clone(&stop);
        let (progress_sender, mut progress) = watch::channel((0_u64, 0_u64));
        let (done_sender, done) = oneshot::channel();
        let run = runtime::spawn(cx, async move {
            let report = move |current, total: Option<u64>| {
                progress_sender.send_replace((current, total.unwrap_or(0)));
                if stopped.load(Ordering::Relaxed) {
                    ControlFlow::Break(())
                } else {
                    ControlFlow::Continue(())
                }
            };
            done_sender.send(gm::fetch(&data_dir, report).await).ok();
        });

        let follow = cx.spawn(async move |this, cx| {
            while progress.changed().await.is_ok() {
                let (current, total) = *progress.borrow_and_update();
                let updated = this.update(cx, |games, cx| {
                    games.gm_download = GmDownload::Running(current, total);
                    cx.notify();
                });

                if updated.is_err() {
                    return;
                }
            }

            let done = done.await.ok();
            this.update(cx, |games, cx| {
                let stopped = games
                    .gm_tasks
                    .take()
                    .is_some_and(|tasks| tasks.stop.load(Ordering::Relaxed));
                let wanted = if stopped {
                    GmWanted::NoLonger
                } else {
                    GmWanted::Still
                };
                match gm_finished(done, wanted) {
                    Some(download) => games.gm_download = download,
                    None => games.fetch_gm(cx),
                }
                games.read_gm_manual(cx);
                cx.notify();
            })
            .ok();
        });

        if self.gm_download == GmDownload::Failed {
            self.gm_download = GmDownload::Missing;
        }

        self.gm_tasks = Some(GmTasks { _run: run, _follow: follow, stop });
        cx.notify();
    }

    fn pick_runner(&self, id: &InstallId, runner: RunnerId, cx: &mut App) {
        self.store.update(cx, |store, cx| {
            store.update_installs(
                |installs| {
                    let install = installs.iter_mut().find(|install| install.id == *id);
                    // A table a newer version wrote is never replaced.
                    if let Some(Lenient::Known(options)) = install.map(|install| &mut install.linux)
                    {
                        options.runner = Some(runner);
                    }
                },
                cx,
            );
        });
    }

    pub(crate) fn has_jobs(&self) -> bool {
        !self.active.is_empty()
    }

    /// Is any game starting, running or having its folder put back?
    pub(crate) fn has_games(&self) -> bool {
        !self.sessions.is_empty() || !self.settling.is_empty() || !self.waiting.is_empty()
    }

    pub(crate) fn has_removals(&self) -> bool {
        !self.removing.is_empty()
    }

    /// Is GE-Proton or the GM panel downloading?
    pub(crate) fn has_downloads(&self) -> bool {
        self.runner_tasks.is_some() || self.gm_tasks.is_some()
    }

    pub(crate) fn cancel_all(&self) {
        for job in self.active.values() {
            job.cancel.store(true, Ordering::Relaxed);
        }
    }

    /// Adds the time of every game still running to its install, then waits for the save.
    pub(crate) fn save_sessions(&mut self, cx: &mut Context<'_, Self>) -> Task<()> {
        let ended: Vec<_> = self.sessions.drain().collect();
        for (id, session) in ended {
            if let Some(started) = session.started {
                self.add_play_time(&id, started.elapsed().as_secs(), cx);
            }
        }

        self.store.update(cx, SettingsStore::finish_saving)
    }

    pub(crate) fn activity(&self, id: &InstallId) -> Activity {
        if self.is_removing(id) {
            Activity::Removing
        } else if self.active.contains_key(id) {
            Activity::Job
        } else if self.settling.contains_key(id) {
            Activity::Settling
        } else if self.is_playing(id) {
            Activity::Playing
        } else {
            Activity::Idle
        }
    }

    pub(crate) fn is_removing(&self, id: &InstallId) -> bool {
        self.removing.contains(id)
    }

    /// Why the install can't take a job, a launch or a removal right now, if anything.
    pub(crate) fn busy_reason(&self, id: &InstallId) -> Option<String> {
        if self.active.contains_key(id) {
            Some(t("job.error_busy"))
        } else if self.is_playing(id) {
            Some(t("job.error_game_running"))
        } else if self.is_removing(id) {
            Some(t("remove.removing"))
        } else if self.waits_for_game(id) {
            Some(t("job.error_settling_running"))
        } else if self.settling.contains_key(id) {
            Some(t("job.error_settling"))
        } else {
            None
        }
    }

    pub(crate) fn cancel(&self, id: &InstallId) {
        if let Some(job) = self.active.get(id) {
            job.cancel.store(true, Ordering::Relaxed);
        }
    }

    /// Runs `kind` on the install, reporting progress here until it ends.
    pub(crate) fn start_job(
        &mut self,
        install: &Install,
        kind: JobKind,
        cx: &mut Context<'_, Self>,
    ) {
        if self.busy_reason(&install.id).is_some() {
            return;
        }

        let (progress_sender, mut progress) = watch::channel(JobProgress::default());
        let (done_sender, done) = oneshot::channel();
        let cancel = Arc::new(AtomicBool::new(false));

        let run = {
            let (client, jobs, cancel) =
                (self.client.clone(), self.jobs.clone(), Arc::clone(&cancel));
            let (files, persist) = (launch_files(install), self.persister(&install.id, cx));
            let backup_root = swap::backup_root(self.data_dir(cx), &install.id.0);
            let others = self.other_folders(&install.id, cx);
            let folder = install.folder.clone();
            #[cfg(windows)]
            let unlocked = install.folder.clone();
            let fresh = install
                .region
                .known()
                .copied()
                .filter(|_| kind == JobKind::Install);
            let voice_packs = install
                .voice_packs
                .iter()
                .filter_map(Lenient::known)
                .copied()
                .collect();

            runtime::spawn(cx, async move {
                let result = async {
                    let game = open_or_prepare(folder, fresh).await?;
                    settle_files(game.clone(), backup_root, files, persist)
                        .await
                        .map_err(job_error)?;
                    let slot = jobs.claim(&game)?;
                    #[cfg(windows)]
                    let _unlocked = crate::broker::unlock(unlocked).await;
                    let job = match kind {
                        JobKind::Install => Job::Install { voice_packs },
                        JobKind::Update => Job::Update,
                        JobKind::Preload => Job::Preload,
                        JobKind::ApplyPreload => Job::ApplyPreload,
                        JobKind::Repair => Job::Repair,
                    };
                    slot.run(&client, job, &progress_sender, cancel, others)
                        .await
                }
                .await;
                done_sender.send(result).ok();
            })
        };

        self.failures.remove(&install.id);
        self.active.insert(
            install.id.clone(),
            ActiveJob {
                kind,
                progress: JobProgress::default(),
                cancel,
                _run: run,
            },
        );

        cx.notify();

        let (id, name) = (install.id.clone(), install.name.clone());
        let cancel_flag = Arc::clone(&self.active[&install.id].cancel);
        cx.spawn(async move |this, cx| {
            while progress.changed().await.is_ok() {
                let latest = *progress.borrow_and_update();
                let updated = this.update(cx, |games, cx| {
                    if let Some(job) = games.active.get_mut(&id) {
                        job.progress = latest;
                        cx.notify();
                    }
                });
                if updated.is_err() {
                    return;
                }
            }

            let done = done.await;
            match &done {
                Ok(Err(JobError::Cancelled) | Ok(())) => {}
                Ok(Err(error)) => warn!("{} failed on {name}: {}", kind.label(), error.chain()),
                Err(_) => warn!("{} on {name} stopped without a result", kind.label()),
            }
            let outcome = job_outcome(done, &cancel_flag);

            this.update(cx, |games, cx| {
                games.active.remove(&id);
                if let Outcome::Failed(failure) = &outcome {
                    let failure = failure.clone();
                    games.failures.insert(id, FailedJob { kind, failure });
                }

                cx.emit(GamesEvent::JobEnded { name, kind, outcome });
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Plays once `ready` succeeds, showing the install as starting meanwhile.
    pub(crate) fn play_when_ready(
        &mut self,
        install: &Install,
        ready: Task<Result<(), LaunchError>>,
        cx: &mut Context<'_, Self>,
    ) {
        if self.busy_reason(&install.id).is_some() {
            return;
        }

        let (id, name) = (install.id.clone(), install.name.clone());
        let wait = cx.spawn(async move |this, cx| {
            let ready = ready.await;
            this.update(cx, |games, cx| {
                games.waiting.remove(&id);
                cx.notify();
                if let Err(error) = ready {
                    warn!("not launching {name}: {error}");
                    cx.emit(GamesEvent::LaunchFailed { name, error });
                    return;
                }

                // The install may have changed while the server started.
                let install = games.listed(&id, cx);
                if let Some(install) = install {
                    games.play(&install, cx);
                }
            })
            .ok();
        });

        self.waiting.insert(install.id.clone(), wait);
        cx.notify();
    }

    /// Plays once a bare Hosted host resolves, saving the origin that answered first.
    pub(crate) fn play_once_resolved(
        &mut self,
        install: &Install,
        address: ServerAddress,
        cx: &mut Context<'_, Self>,
    ) {
        if self.busy_reason(&install.id).is_some() {
            return;
        }

        let (store, id) = (self.store.clone(), install.id.clone());
        let resolve = runtime::spawn(cx, hosted::resolve(address.clone()));
        let ready = cx.spawn(async move |_, cx| {
            let Some(origin) = resolve.await.ok().flatten().map(|found| found.origin) else {
                return Err(LaunchError::HostedUnreachable(address));
            };

            store.update(cx, |store, cx| {
                store.update_installs(
                    |installs| {
                        if let Some(install) = installs.iter_mut().find(|install| install.id == id)
                        {
                            install.hosted_address = Some(origin.to_string());
                        }
                    },
                    cx,
                );
            });

            Ok(())
        });
        self.play_when_ready(install, ready, cx);
    }

    /// Says a Local launch can't join the server another install, or none, started.
    pub(crate) fn refuse_server_in_use(
        &mut self,
        install: &Install,
        other: Option<&InstallId>,
        cx: &mut Context<'_, Self>,
    ) {
        let error = match other {
            Some(other) => LaunchError::ServerInUse(
                self.listed(other, cx)
                    .map_or_else(|| other.0.clone(), |other| other.name),
            ),
            None => LaunchError::ServerInUseAlone,
        };
        warn!("not launching {}: {error}", install.name);
        let name = install.name.clone();
        cx.emit(GamesEvent::LaunchFailed { name, error });
    }

    /// Says why a launch was refused before anything started.
    pub(crate) fn refuse(install: &Install, error: LaunchError, cx: &mut Context<'_, Self>) {
        warn!("not launching {}: {error}", install.name);
        let name = install.name.clone();
        cx.emit(GamesEvent::LaunchFailed { name, error });
    }

    /// The folders of every listed install but `id`, which no job or launch may reach.
    pub(crate) fn other_folders(&self, id: &InstallId, cx: &App) -> Vec<PathBuf> {
        self.store
            .read(cx)
            .settings()
            .installs
            .iter()
            .filter(|install| install.id != *id)
            .map(|install| install.folder.clone())
            .collect()
    }

    fn listed(&self, id: &InstallId, cx: &App) -> Option<Install> {
        self.store
            .read(cx)
            .settings()
            .installs
            .iter()
            .find(|install| install.id == *id)
            .cloned()
    }

    /// Starts the game, then watches it until it exits and adds the session to the play time.
    pub(crate) fn play(&mut self, install: &Install, cx: &mut Context<'_, Self>) {
        self.launch(install, Foreign::Refuse, cx);
    }

    /// Plays once with the `Astrolabe.dll` the launch refused left in place.
    pub(crate) fn launch_anyway(&mut self, id: &InstallId, cx: &mut Context<'_, Self>) {
        if let Some(install) = self.listed(id, cx) {
            self.launch(&install, Foreign::LaunchAnyway, cx);
        }
    }

    fn launch(&mut self, install: &Install, foreign: Foreign, cx: &mut Context<'_, Self>) {
        if self.busy_reason(&install.id).is_some() {
            return;
        }

        let data_dir = self.store.read(cx).data_dir().to_owned();
        let persist = self.persister(&install.id, cx);
        let (state_sender, mut state) = watch::channel(GameState::Starting);
        let (runtime_sender, mut runtime_progress) = watch::channel(None);
        let download = RuntimeDownload {
            lock: Arc::clone(&self.steamrt_lock),
            progress: runtime_sender,
        };
        let (cancel, cancelled) = watch::channel(false);
        let (gm_sender, gm_wanted) = oneshot::channel();
        let (done_sender, done) = oneshot::channel();
        let launched = install.clone();
        let others = self.other_folders(&install.id, cx);
        let run = runtime::spawn(cx, async move {
            let target = LaunchTarget { launched, data_dir, others, persist, foreign };
            let ended = run_launch(target, download, cancelled, state_sender, gm_sender);
            done_sender.send(ended.await).ok();
        });

        let session = Session { started: None, step: None, cancel, _run: run };
        self.sessions.insert(install.id.clone(), session);
        cx.notify();

        // The launch places the kept panel, so an update it finds lands for the next one.
        cx.spawn(async move |this, cx| {
            if gm_wanted.await.is_ok() {
                this.update(cx, Self::fetch_gm).ok();
            }
        })
        .detach();

        let id = install.id.clone();
        cx.spawn(async move |this, cx| {
            while runtime_progress.changed().await.is_ok() {
                let latest = *runtime_progress.borrow_and_update();
                let updated = this.update(cx, |games, cx| {
                    if let Some(session) = games.sessions.get_mut(&id) {
                        session.step = latest;
                        cx.notify();
                    }
                });
                if updated.is_err() {
                    return;
                }
            }
        })
        .detach();

        let (id, name) = (install.id.clone(), install.name.clone());
        cx.spawn(async move |this, cx| {
            while state.changed().await.is_ok() {
                let running = *state.borrow_and_update() == GameState::Running;
                let updated = this.update(cx, |games, cx| {
                    if let Some(session) = games.sessions.get_mut(&id) {
                        session.started =
                            running.then(|| session.started.unwrap_or_else(Instant::now));
                        cx.notify();
                    }
                });
                if updated.is_err() {
                    return;
                }
            }

            let Ok((ended, restored)) = done.await else {
                this.update(cx, |games, cx| {
                    games.sessions.remove(&id);
                    cx.notify();
                })
                .ok();
                return;
            };

            this.update(cx, |games, cx| {
                games.sessions.remove(&id);
                cx.notify();

                let failed = match ended {
                    Ok(GameState::Exited { session }) => {
                        games.add_play_time(&id, session.as_secs(), cx);
                        None
                    }
                    Ok(_) => Some(LaunchError::NeverStarted),
                    Err(LaunchError::Cancelled) => None,
                    Err(error) => Some(error),
                };
                games.report_launch(&id, &name, failed, restored, cx);
            })
            .ok();
        })
        .detach();
    }

    /// Tells the user what went wrong in a launch, the launch first, then the files left behind.
    fn report_launch(
        &mut self,
        id: &InstallId,
        name: &str,
        failed: Option<LaunchError>,
        restored: Option<LaunchFilesError>,
        cx: &mut Context<'_, Self>,
    ) {
        if let Some(error) = failed {
            warn!("launching {name} failed: {error}");
            let name = name.to_owned();
            match leftover(&error) {
                Some(leftover) => cx.emit(GamesEvent::Leftover { id: id.clone(), leftover }),
                None => cx.emit(GamesEvent::LaunchFailed { name, error }),
            }
        }

        // The stale backup's offer already went out with the launch's own error.
        let Some(error) = restored.filter(|error| !matches!(error, LaunchFilesError::StaleBackup))
        else {
            return;
        };

        warn!("can't put back the files the launch of {name} moved: {error}");
        // A file Windows still holds after the exit goes to the retrying settle without a word.
        let (running, held) = (game_running(&error), error.is_transient());
        if !held {
            let (name, error) = (name.to_owned(), LaunchError::Restore(error));
            cx.emit(GamesEvent::LaunchFailed { name, error });
        }
        if (running || held)
            && let Some(install) = self.listed(id, cx)
        {
            self.settle_leftover(&install, cx);
        }
    }

    fn add_play_time(&self, id: &InstallId, secs: u64, cx: &mut App) {
        self.store.update(cx, |store, cx| {
            store.update_installs(
                |installs| {
                    if let Some(install) = installs.iter_mut().find(|install| install.id == *id) {
                        install.play_time_secs = install.play_time_secs.saturating_add(secs);
                    }
                },
                cx,
            );
        });
    }

    /// Puts back what an earlier session left in each game folder, as after a crash.
    pub(crate) fn settle_leftovers(&mut self, cx: &mut Context<'_, Self>) {
        let installs = self.store.read(cx).settings().installs.clone();
        for install in installs {
            self.settle_leftover(&install, cx);
        }
    }

    /// Puts back what `install`'s last launch left, waiting for its game to exit first.
    fn settle_leftover(&mut self, install: &Install, cx: &mut Context<'_, Self>) {
        if launch_files(install).is_clean() || self.busy_reason(&install.id).is_some() {
            return;
        }

        let (id, name) = (install.id.clone(), install.name.clone());
        let wait = PutBack::Settle(WhileRunning::Wait);
        self.put_back(install, wait, cx, move |_, settled, cx| {
            let Err(error) = settled else {
                return;
            };

            warn!("can't put back what the last launch of {name} left: {error}");
            if matches!(&error, LaunchError::Files(error) if error.is_transient()) {
                cx.emit(GamesEvent::Leftover { id, leftover: Leftover::Patch });
            }
        });
    }

    /// Restores or discards what a launch found in the folder, refusing while the game runs.
    pub(crate) fn fix_leftover(
        &mut self,
        id: &InstallId,
        leftover: Leftover,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(install) = self.listed(id, cx) else {
            return;
        };
        if self.busy_reason(id).is_some() {
            return;
        }

        let work = match leftover {
            Leftover::Patch | Leftover::Foreign { .. } => PutBack::RestoreLeftover,
            Leftover::StaleBackup => PutBack::DiscardStale,
        };
        let name = install.name.clone();
        self.put_back(&install, work, cx, move |_, fixed, cx| {
            if let Err(error) = fixed {
                warn!("can't put back the files of {name}: {error}");
                let error = match error {
                    LaunchError::OfficialDownload(_) => error,
                    error => LaunchError::Restore(restore_failure(error)),
                };
                cx.emit(GamesEvent::LaunchFailed { name, error });
            }
        });
    }

    /// Copies the `Astrolabe.dll` a launch refused out of the game, for Add Mod to save.
    pub(crate) fn copy_foreign_patch(&self, id: &InstallId, cx: &App) -> Task<Option<PathBuf>> {
        let folder = self.listed(id, cx).map(|install| install.folder);
        let copy = foreign_dir(self.data_dir(cx))
            .join("save")
            .join(FOREIGN_FILE);

        cx.background_spawn(async move {
            let copied = folder
                .ok_or_else(|| io::Error::from(io::ErrorKind::NotFound))
                .and_then(|folder| {
                    let game = game::Install::open(&folder).map_err(io::Error::other)?;
                    let found = game.data_dir().join("Plugins").join(FOREIGN_FILE);
                    std::fs::create_dir_all(copy.parent().expect("under the data folder"))?;
                    std::fs::copy(found, &copy)
                });
            match copied {
                Ok(_) => Some(copy),
                Err(error) => {
                    warn!("can't copy the game's Astrolabe.dll out to save it: {error}");
                    None
                }
            }
        })
    }

    /// Runs `work` on the install's folder, keeping the install busy until `then` runs.
    ///
    /// A settle with nothing recorded calls `then` at once.
    fn put_back(
        &mut self,
        install: &Install,
        work: PutBack,
        cx: &mut Context<'_, Self>,
        then: impl FnOnce(&mut Self, Result<(), LaunchError>, &mut Context<'_, Self>) + 'static,
    ) {
        let files = launch_files(install);
        if matches!(work, PutBack::Settle(_)) && files.is_clean() {
            then(self, Ok(()), cx);
            return;
        }

        let persist = self.persister(&install.id, cx);
        let data_dir = self.data_dir(cx).to_owned();
        let backup_root = swap::backup_root(&data_dir, &install.id.0);
        let folder = install.folder.clone();
        let (client, id) = (self.client.clone(), install.id.clone());
        let (done_sender, done) = oneshot::channel();
        let (waiting_sender, mut waiting) = watch::channel(false);
        let run = runtime::spawn(cx, async move {
            let paths = (folder.clone(), data_dir.clone(), backup_root);
            let done = match put_back_files(paths, files, persist, work, &waiting_sender).await {
                Err(LaunchError::Files(LaunchFilesError::NeedsOfficial { version })) => {
                    let scratch = foreign_dir(&data_dir).join("fetch").join(&id.0);
                    put_back_fetched(&client, folder, &scratch, version).await
                }
                done => done,
            };
            done_sender.send(done).ok();
        });

        let id = install.id.clone();
        self.settling
            .insert(id.clone(), Settling { waiting: false, _run: run });
        cx.notify();

        let watched = id.clone();
        cx.spawn(async move |this, cx| {
            while waiting.changed().await.is_ok() {
                let now = *waiting.borrow_and_update();
                let updated = this.update(cx, |games, cx| {
                    if let Some(settling) = games.settling.get_mut(&watched) {
                        settling.waiting = now;
                        cx.notify();
                    }
                });
                if updated.is_err() {
                    return;
                }
            }
        })
        .detach();

        cx.spawn(async move |this, cx| {
            let done = done.await.unwrap_or_else(|_| {
                Err(LaunchError::Io(io::Error::other(
                    "the settle stopped early",
                )))
            });
            this.update(cx, |games, cx| {
                games.settling.remove(&id);
                cx.notify();
                then(games, done, cx);
            })
            .ok();
        })
        .detach();
    }

    /// A `persist` for `stage` and `settle` that saves the record into `id`'s entry.
    fn persister(&self, id: &InstallId, cx: &mut Context<'_, Self>) -> Persister {
        let (sender, mut requests) = mpsc::unbounded_channel::<SaveRequest>();
        let (store, id) = (self.store.clone(), id.clone());
        cx.spawn(async move |_, cx| {
            while let Some(request) = requests.recv().await {
                let (record, landed) = match request {
                    SaveRequest::Save(record, landed) => (record, landed),
                    SaveRequest::ServerConfig(answer) => {
                        let sha256 = store.read_with(cx, |store, _| {
                            store.settings().launcher.server_config_sha256.clone()
                        });
                        answer.send(sha256).ok();
                        continue;
                    }
                };

                let saved = store.update(cx, |store, cx| {
                    match record {
                        Record::Files(files) => store.update_installs(
                            |installs| {
                                if let Some(install) = installs.iter_mut().find(|i| i.id == id) {
                                    write_launch_files(install, &files);
                                }
                            },
                            cx,
                        ),
                        Record::ServerConfig(sha256) => store.update_launcher(
                            |launcher| launcher.server_config_sha256 = Some(sha256),
                            cx,
                        ),
                    }
                    store.saved(cx)
                });
                landed.send(saved.await).ok();
            }
        })
        .detach();

        Persister(sender)
    }

    /// Lists the installs other launchers left in other empty regions, and hands back `region`'s.
    ///
    /// `region`'s own is left for the caller to confirm: its folder and the Wine prefix it ran in.
    pub(crate) fn detect(
        &self,
        region: Region,
        cx: &mut Context<'_, Self>,
    ) -> Task<Option<(PathBuf, Option<PathBuf>)>> {
        let listed: Vec<_> = self
            .store
            .read(cx)
            .settings()
            .installs
            .iter()
            .map(|install| install.folder.clone())
            .collect();
        let found = cx.background_spawn(async move { unlisted_games(&listed) });

        cx.spawn(async move |this, cx| {
            let mut found = found.await;
            let own = found
                .iter()
                .position(|(_, found, _)| *found == region)
                .map(|index| found.remove(index));
            this.update(cx, |games, cx| {
                let mut added = Vec::new();
                games.store.update(cx, |store, cx| {
                    store.update_settings(|settings| added = add_found(settings, found), cx);
                });
                if !added.is_empty() {
                    cx.emit(GamesEvent::Detected { added: added.len() });
                    #[cfg(windows)]
                    lock_listed(added, cx);
                }
            })
            .ok();

            own.map(|(folder, _, prefix)| (folder, prefix))
        })
    }

    /// Takes the install off the list, deleting the game's files first when asked.
    ///
    /// What the last launch left is put back first, and the install stays when that fails.
    /// The caller checks `busy_reason` first, so it can say why nothing happened.
    /// `shown` is what the user was shown, which a delete of the linked files checks.
    pub(crate) fn remove(
        &mut self,
        install: &Install,
        removal: Removal,
        prefix: Option<PathBuf>,
        shown: Shown,
        cx: &mut Context<'_, Self>,
    ) {
        if self.busy_reason(&install.id).is_some() {
            return;
        }

        // The record may have changed since the dialog read the install.
        let removed = self
            .listed(&install.id, cx)
            .unwrap_or_else(|| install.clone());
        let refuse = PutBack::Settle(WhileRunning::Refuse);
        self.put_back(
            &removed.clone(),
            refuse,
            cx,
            move |games, settled, cx| match settled {
                Err(error) if !folder_gone(&removed.folder, &error) => {
                    warn!("not removing {}: {error}", removed.name);
                    if let Some(leftover) = leftover(&error) {
                        cx.emit(GamesEvent::Leftover { id: removed.id, leftover });
                        return;
                    }
                    let (name, error) = (removed.name, RemoveError::Restore(error));
                    cx.emit(GamesEvent::RemoveFailed { name, error });
                }
                _ => games.remove_settled(&removed, removal, prefix, shown, cx),
            },
        );
    }

    fn remove_settled(
        &mut self,
        install: &Install,
        removal: Removal,
        prefix: Option<PathBuf>,
        shown: Shown,
        cx: &mut Context<'_, Self>,
    ) {
        let (id, name, folder) = (
            install.id.clone(),
            install.name.clone(),
            install.folder.clone(),
        );
        let Removal::DeleteFolder(linked) = removal else {
            #[cfg(windows)]
            on_broker(crate::broker::leave(folder), cx);
            self.forget(&id, cx);
            Self::delete_prefix(prefix, name, cx);
            return;
        };

        let (done_sender, done) = oneshot::channel();
        let (jobs, others) = (self.jobs.clone(), self.other_folders(&id, cx));
        #[cfg(windows)]
        let unlocked = folder.clone();
        let run = runtime::spawn(cx, async move {
            #[cfg(windows)]
            let _unlocked = crate::broker::unlock(unlocked).await;
            let deleted = jobs.delete(folder, linked, others, shown).await;
            done_sender.send(deleted).ok();
        });

        self.removing.insert(id.clone());
        cx.notify();

        cx.spawn(async move |this, cx| {
            let deleted = done.await;
            drop(run);
            this.update(cx, |games, cx| {
                games.removing.remove(&id);
                cx.notify();
                match deleted {
                    Ok(Ok(_)) => {
                        games.forget(&id, cx);
                        Self::delete_prefix(prefix, name, cx);
                    }
                    Ok(Err(error)) => {
                        warn!("can't delete the folder of {name}: {error}");
                        let error = RemoveError::Folder(error);
                        cx.emit(GamesEvent::RemoveFailed { name, error });
                    }
                    Err(_) => {
                        warn!("deleting the folder of {name} stopped before it finished");
                        let error = RemoveError::Interrupted;
                        cx.emit(GamesEvent::RemoveFailed { name, error });
                    }
                }
            })
            .ok();
        })
        .detach();
    }

    /// Deletes a removed install's Wine prefix, which the caller found inside the data folder.
    fn delete_prefix(prefix: Option<PathBuf>, name: String, cx: &mut Context<'_, Self>) {
        let Some(prefix) = prefix else {
            return;
        };

        let deleted = cx.background_spawn(async move {
            game::refuse_linked_folder(&prefix)?;
            std::fs::remove_dir_all(&prefix)?;
            anyhow::Ok(())
        });
        cx.spawn(async move |this, cx| {
            let Err(error) = deleted.await else {
                return;
            };

            warn!("can't delete the Wine prefix of {name}: {error:#}");
            this.update(cx, |_, cx| {
                let error = RemoveError::Prefix;
                cx.emit(GamesEvent::RemoveFailed { name, error });
            })
            .ok();
        })
        .detach();
    }

    /// Points the install at `folder` once what its last launch left in the old one is put back.
    pub(crate) fn relocate(
        &mut self,
        id: &InstallId,
        folder: PathBuf,
        region: Region,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(install) = self.listed(id, cx) else {
            return;
        };
        if self.busy_reason(id).is_some() {
            return;
        }

        let (id, name, old) = (id.clone(), install.name.clone(), install.folder.clone());
        let refuse = PutBack::Settle(WhileRunning::Refuse);
        self.put_back(
            &install,
            refuse,
            cx,
            move |games, settled, cx| match settled {
                Err(error) if !folder_gone(&old, &error) => {
                    warn!("not moving {name}: {error}");
                    match leftover(&error) {
                        Some(leftover) => cx.emit(GamesEvent::Leftover { id, leftover }),
                        None => cx.emit(GamesEvent::RelocateFailed { name, error }),
                    }
                }
                _ => {
                    #[cfg(windows)]
                    on_broker(crate::broker::relocate(old, folder.clone()), cx);
                    games.store.update(cx, |store, cx| {
                        store.update_settings(
                            |settings| {
                                locate_install(settings, Some(&id), folder, region, None);
                            },
                            cx,
                        );
                    });
                }
            },
        );
    }

    fn forget(&self, id: &InstallId, cx: &mut App) {
        self.store.update(cx, |store, cx| {
            store.update_settings(|settings| drop_install(settings, id), cx);
        });
    }
}

/// Has the broker lock the games in `folders`, which installs were just listed in.
#[cfg(windows)]
pub(crate) fn lock_listed(folders: Vec<PathBuf>, cx: &App) {
    let work = async move {
        for folder in folders {
            crate::broker::list(folder).await;
        }
    };

    on_broker(work, cx);
}

/// Runs `work` on the broker's lock to its end, though the install it serves moves on.
#[cfg(windows)]
fn on_broker(work: impl Future<Output = ()> + Send + 'static, cx: &App) {
    let task = runtime::spawn(cx, work);
    // Detached, since the broker's calls log their own failures.
    cx.background_spawn(async move {
        if let Err(error) = task.await {
            warn!("a change to the broker's lock stopped early: {error}");
        }
    })
    .detach();
}

/// What a launch saves through the settings store.
enum Record {
    Files(LaunchFiles),
    /// The hash of the `open-shen.toml` an Offline launch wrote.
    ServerConfig(String),
}

enum SaveRequest {
    /// A record, and the answer to send once its save lands or fails.
    Save(Record, oneshot::Sender<bool>),
    /// Asks for the hash of the last `open-shen.toml` Compass wrote.
    ServerConfig(oneshot::Sender<Option<String>>),
}

/// Saves launch records from a blocking thread through the settings store, and reads one back.
#[derive(Clone)]
struct Persister(mpsc::UnboundedSender<SaveRequest>);

impl Persister {
    /// Blocks until the save lands, so only call it off the async threads.
    fn save(&self, files: &LaunchFiles) -> bool {
        self.send(Record::Files(files.clone()))
    }

    /// Blocks like `save`, storing the hash as the last `open-shen.toml` Compass wrote.
    fn save_server_config(&self, sha256: String) -> bool {
        self.send(Record::ServerConfig(sha256))
    }

    /// Blocks like `save`, reading the hash `save_server_config` stored last.
    fn server_config_sha256(&self) -> Option<String> {
        let (answer, sha256) = oneshot::channel();
        self.0.send(SaveRequest::ServerConfig(answer)).ok()?;

        sha256.blocking_recv().ok().flatten()
    }

    fn send(&self, record: Record) -> bool {
        let (landed, saved) = oneshot::channel();
        self.0.send(SaveRequest::Save(record, landed)).is_ok()
            && saved.blocking_recv().unwrap_or(false)
    }
}

fn launch_files(install: &Install) -> LaunchFiles {
    LaunchFiles {
        placement: install.mods.known().and_then(|mods| mods.placement.clone()),
        swap: install.patch_swap.clone(),
    }
}

fn write_launch_files(install: &mut Install, files: &LaunchFiles) {
    install.patch_swap.clone_from(&files.swap);
    // A table a newer version wrote never held a placement of ours.
    if let Lenient::Known(mods) = &mut install.mods {
        mods.placement.clone_from(&files.placement);
    }
}

/// The install a launch starts, with where its data lives and the folders it must not touch.
struct LaunchTarget {
    launched: Install,
    data_dir: PathBuf,
    others: Vec<PathBuf>,
    persist: Persister,
    foreign: Foreign,
}

/// Launches the game and watches it, then puts back what the launch moved.
///
/// Gives the launch's end and, apart from it, why the folder couldn't be put back.
async fn run_launch(
    target: LaunchTarget,
    download: RuntimeDownload,
    mut cancelled: watch::Receiver<bool>,
    state: watch::Sender<GameState>,
    gm_wanted: oneshot::Sender<()>,
) -> (Result<GameState, LaunchError>, Option<LaunchFilesError>) {
    let LaunchTarget { launched, data_dir, others, persist, foreign } = target;
    let game = match open_or_prepare(launched.folder.clone(), None).await {
        Ok(game) => game,
        Err(error) => return (Err(error.into()), None),
    };

    let backup_root = swap::backup_root(&data_dir, &launched.id.0);
    let mut files = launch_files(&launched);
    let launch_step = download.progress.clone();
    let result = async {
        let fetch_cancelled = cancelled.clone();
        let ready = async {
            let (plan, client) =
                plan_and_fetch(&launched, &game, &data_dir, fetch_cancelled, gm_wanted).await?;
            let prepared = prepare(&launched, &data_dir, download).await?;
            Ok::<_, LaunchError>((plan, client, prepared))
        };
        // Nothing has moved yet, so a cancel here leaves the folder as it was.
        let (plan, client, prepared) = tokio::select! {
            ready = ready => ready?,
            _ = cancelled.wait_for(|stop| *stop) => return Err(LaunchError::Cancelled),
        };

        // Held until the game exits, so the Server page can't start or replace the server.
        let offline = match plan.edition {
            Some(Edition::Offline) => Some(
                prepare_offline(
                    &launched,
                    &others,
                    &data_dir,
                    &persist,
                    &launch_step,
                    &cancelled,
                )
                .await?,
            ),
            _ => None,
        };

        let wanted = match (&client, foreign) {
            (Some(client), _) => Wanted::Client(client.path.clone()),
            (None, Foreign::LaunchAnyway) => Wanted::AsFound,
            (None, Foreign::Refuse) => {
                let data_dir = data_dir.clone();
                let known = tokio::task::spawn_blocking(move || swap::known_clients(&data_dir));
                Wanted::Official { known: known.await? }
            }
        };
        stage_files(
            &game,
            &backup_root,
            &plan,
            wanted,
            &mut files,
            &persist,
            &others,
        )
        .await?;
        // Copied into the game, so a background update may replace the kept patch now.
        drop(client);

        let stop = launch(
            &launched,
            &game,
            &data_dir,
            &plan,
            prepared,
            &launch_step,
            &cancelled,
        )
        .await?;
        info!("started the game from {}", game.folder().display());

        let ended = watch_game(&game, &state).await;
        if offline.is_some() {
            server_use::offline_game_ended();
        }

        if let Some(stop) = stop
            && let Err(error) = stop.run().await
        {
            warn!("couldn't stop the programs left in the prefix: {error}");
        }

        Ok(ended)
    }
    .await;

    let restored = settle_files(game, backup_root, files, persist).await.err();
    gm::remove_launch_copy(&data_dir, &launched.id.0).await;

    (result, restored)
}

/// What a finished GM panel download leaves, or `None` when it should run again.
///
/// A download stopped by a switch that's since back on runs again.
fn gm_finished(fetched: Option<Result<PathBuf, GmError>>, wanted: GmWanted) -> Option<GmDownload> {
    match (fetched, wanted) {
        (Some(Ok(_)), _) => Some(GmDownload::Kept),
        (Some(Err(error)), GmWanted::Still) if error.is_cancelled() => None,
        (Some(Err(error)), GmWanted::Still) => {
            warn!("GM panel download failed: {error}");
            Some(GmDownload::Failed)
        }
        (Some(Err(_)), GmWanted::NoLonger) | (None, _) => Some(GmDownload::Missing),
    }
}

/// Plans the launch and fetches the client patch and GM panel it needs.
///
/// The client patch comes held, so no update replaces it before it's copied.
/// A GM panel it can't have leaves it out; the game starts without it.
async fn plan_and_fetch(
    install: &Install,
    game: &game::Install,
    data_dir: &Path,
    cancelled: watch::Receiver<bool>,
    gm_wanted: oneshot::Sender<()>,
) -> Result<(LaunchPlan, Option<KeptClient>), LaunchError> {
    let mut plan = {
        let (install, data_dir) = (install.clone(), data_dir.to_owned());
        tokio::task::spawn_blocking(move || plan_launch(&install, &data_dir)).await??
    };

    let version = if plan.edition.is_some() || plan.gm_overlay {
        let game = game.clone();
        let version = tokio::task::spawn_blocking(move || game.installed_version()).await;
        version.ok().and_then(Result::ok).flatten()
    } else {
        None
    };

    let client = match plan.edition {
        Some(edition) => Some(fetch_client(data_dir, edition, version).await?),
        None => None,
    };

    plan.mods.kept_gm_overlay = Some(gm::gm_file(data_dir));

    let gm_panel = if plan.gm_overlay {
        let data_dir = data_dir.to_owned();
        tokio::task::spawn_blocking(move || gm::kept_panel(&data_dir))
            .await
            .unwrap_or_default()
    } else {
        Panel::Release
    };
    let gm_fits = plan.gm_overlay && gm::fits(install.region.known(), version, gm_panel);
    if gm_fits {
        gm_wanted.send(()).ok();
        if let Some(panel) = gm::for_launch(data_dir, &install.id.0, cancelled).await {
            // Judge the copy: `for_launch` may have fetched it, or a fetch replaced the kept one.
            let (data_dir, copy) = (data_dir.to_owned(), panel.clone());
            let loaded = tokio::task::spawn_blocking(move || gm::panel_at(&data_dir, &copy))
                .await
                .unwrap_or(Panel::Legacy);
            if gm::fits(install.region.known(), version, loaded) {
                plan.mods.add_gm_overlay(panel);
            } else {
                warn!(
                    "starting without the GM panel, autopatch's doesn't load on this game version"
                );
            }
        }
    }

    Ok((plan, client))
}

/// Readies the server the offline patch starts: its files, its config and, on Windows, HKLM.
async fn prepare_offline(
    install: &Install,
    others: &[PathBuf],
    data_dir: &Path,
    persist: &Persister,
    step: &watch::Sender<Option<LaunchStep>>,
    cancelled: &watch::Receiver<bool>,
) -> Result<Claim, LaunchError> {
    let claim = server_use::claim(ServerUse::Offline).map_err(|clash| match clash {
        ServerUse::Download | ServerUse::Update => OfflineError::ServerDownloading,
        ServerUse::Local => OfflineError::LocalServerRunning,
        ServerUse::Offline => OfflineError::OfflineRunning,
    })?;

    let (paths, missing) = {
        let data_dir = data_dir.to_owned();
        tokio::task::spawn_blocking(move || {
            let paths = ServerPaths::locate(&data_dir);
            offline::check_files(&paths).map(|()| {
                let missing = paths.missing();
                (paths, missing)
            })
        })
        .await??
    };

    if !missing.is_empty() {
        let folder = install.folder.clone();
        let game = tokio::task::spawn_blocking(move || game_version(&folder)).await?;
        let downloaded = download_server(&paths, missing.clone(), game, step, cancelled).await;
        reregister_installer(install, data_dir, &paths, missing).await;
        downloaded?;
    }

    #[cfg(not(windows))]
    if server_use::offline_server_lingers() {
        offline::wait_for_ports(&paths).await;
    }

    #[cfg(windows)]
    reregister(&paths, Layout::of(data_dir), offline::Target::Offline(None)).await?;

    let (settings, persist) = (install.server.clone(), persist.clone());
    let mut folders = others.to_vec();
    folders.push(install.folder.clone());
    tokio::task::spawn_blocking(move || -> Result<(), OfflineError> {
        local::place_keys(&paths)?;

        // Read just now, so a write since Play (another launch, the Local server) counts.
        let last_sha256 = persist.server_config_sha256();
        let games: Vec<Version> = folders
            .iter()
            .filter_map(|folder| game_version(folder))
            .collect();
        match offline::write_config(&paths, &settings, last_sha256.as_deref(), &games)? {
            WriteOutcome::Written { sha256 } => {
                if !persist.save_server_config(sha256) {
                    warn!("couldn't save the hash of {}", paths.config().display());
                }
            }
            WriteOutcome::HandEdited => warn!(
                "{} was edited by hand, so Offline's server runs it as it is",
                paths.config().display()
            ),
        }

        Ok(())
    })
    .await??;

    Ok(claim)
}

/// Downloads the server's missing `files`, as the Server page does.
async fn download_server(
    paths: &ServerPaths,
    files: Vec<ServerFile>,
    game: Option<Version>,
    step: &watch::Sender<Option<LaunchStep>>,
    cancelled: &watch::Receiver<bool>,
) -> Result<(), LaunchError> {
    info!("downloading the Open Shen server's {files:?} for Offline");

    let report = {
        let (step, cancelled) = (step.clone(), cancelled.clone());
        move |now| {
            step.send_replace(Some(LaunchStep::Server(now)));
            if *cancelled.borrow() {
                ControlFlow::Break(())
            } else {
                ControlFlow::Continue(())
            }
        }
    };

    step.send_replace(Some(LaunchStep::Server(DownloadProgress::default())));
    let downloaded = local::download_all(files, game, paths, report).await;
    step.send_replace(None);

    if *cancelled.borrow() {
        return Err(LaunchError::Cancelled);
    }

    downloaded.map_err(|error| LaunchError::Offline(error.into()))
}

/// Did a download of `files` land the binary, whatever `still_missing` after it?
fn binary_landed(files: &[ServerFile], still_missing: &[ServerFile]) -> bool {
    files.contains(&ServerFile::Binary) && !still_missing.contains(&ServerFile::Binary)
}

/// Rehashes the installer's registry once a launch's download of `files` landed the binary.
///
/// Runs even when the rest of the download failed. A failure only logs.
async fn reregister_installer(
    install: &Install,
    data_dir: &Path,
    paths: &ServerPaths,
    files: Vec<ServerFile>,
) {
    let layout = Layout::of(data_dir);
    let target = {
        let (install, data_dir, paths) = (install.clone(), data_dir.to_owned(), paths.clone());
        tokio::task::spawn_blocking(move || {
            binary_landed(&files, &paths.missing())
                .then(|| installer_target(&install, &data_dir))
                .flatten()
        })
        .await
    };

    let reregistered = match target {
        Ok(Some(target)) => reregister(paths, layout, target).await,
        Ok(None) => return,
        Err(error) => Err(error.into()),
    };

    if let Err(error) = reregistered {
        warn!("couldn't register the new server in the installer's registry: {error}");
    }
}

/// Points `target` at `paths`' binary: HKLM through the elevated broker, a prefix in place.
pub(crate) async fn reregister(
    paths: &ServerPaths,
    layout: Layout,
    target: offline::Target,
) -> Result<(), LaunchError> {
    #[cfg(windows)]
    crate::broker::register(paths, layout, &target).await?;

    #[cfg(not(windows))]
    {
        let paths = paths.clone();
        tokio::task::spawn_blocking(move || offline::reregister(&paths, layout, &target)).await??;
    }

    Ok(())
}

#[cfg(windows)]
#[expect(
    clippy::unnecessary_wraps,
    reason = "Linux may find no installer prefix"
)]
fn installer_target(_install: &Install, _data_dir: &Path) -> Option<offline::Target> {
    Some(offline::Target::Installer(None))
}

/// The installer state's prefix, skipped when it's this install's own: the launch registers that.
#[cfg(not(windows))]
fn installer_target(install: &Install, data_dir: &Path) -> Option<offline::Target> {
    let linux = install.linux.get_or_default();
    let own = linux
        .prefix_dir(&prefixes_dir(data_dir), &install.id.0)
        .join("pfx");

    offline::installer_prefix()
        .filter(|pfx| *pfx != own)
        .map(|pfx| offline::Target::Installer(Some(pfx)))
}

/// Puts the plan's patch and mods in the game folder.
async fn stage_files(
    game: &game::Install,
    backup_root: &Path,
    plan: &LaunchPlan,
    wanted: Wanted,
    files: &mut LaunchFiles,
    persist: &Persister,
    others: &[PathBuf],
) -> Result<(), LaunchError> {
    let (game, mods) = (game.clone(), plan.mods.clone());
    let (backup_root, others) = (backup_root.to_owned(), others.to_vec());
    let (mut staged, persist) = (files.clone(), persist.clone());
    let (staged, result) = tokio::task::spawn_blocking(move || {
        let result = game::stage(
            &game,
            &others,
            &mods,
            wanted.borrowed(),
            &backup_root,
            &mut staged,
            &mut |record| persist.save(record),
        );
        (staged, result)
    })
    .await?;
    *files = staged;

    Ok(result?)
}

/// Reads the mod library only when a mod is on, so a vanilla launch never depends on it.
fn plan_launch(install: &Install, data_dir: &Path) -> Result<LaunchPlan, LaunchError> {
    let any_enabled = install
        .mods
        .known()
        .is_some_and(|mods| !mods.loaded().is_empty());
    let library = if any_enabled {
        ModLibrary::new(data_dir).list()?
    } else {
        Vec::new()
    };

    let local = if install.server_mode == Lenient::Known(ServerMode::LocalServer) {
        local_http_address(install.server.http_port, data_dir)
    } else {
        SocketAddr::from((Ipv4Addr::LOCALHOST, install.server.http_port))
    };

    let plan = launch_plan(install, &library, local)?;
    if let Some(step) = plan.mods.companions.iter().find(|step| !step.exe.is_file()) {
        return Err(LaunchError::CompanionMissing(step.exe.clone()));
    }

    Ok(plan)
}

/// Where the Local server's config file binds its HTTP listener, else loopback on the set port.
pub(crate) fn local_http_address(port: u16, data_dir: &Path) -> SocketAddr {
    let loopback = SocketAddr::from((Ipv4Addr::LOCALHOST, port));

    local_address(data_dir).unwrap_or(loopback)
}

/// Where the server's config file binds its HTTP listener, hand-edited or not.
fn local_address(data_dir: &Path) -> Option<SocketAddr> {
    let config = ServerPaths::locate(data_dir).config();
    let text = std::fs::read_to_string(config).ok()?;

    config::local_address(&text)
}

/// Undoes what `files` records in the game folder.
async fn settle_files(
    game: game::Install,
    backup_root: PathBuf,
    mut files: LaunchFiles,
    persist: Persister,
) -> Result<(), LaunchFilesError> {
    if files.is_clean() {
        return Ok(());
    }

    tokio::task::spawn_blocking(move || {
        game::settle(&game, &backup_root, &mut files, &mut |record| {
            persist.save(record)
        })
    })
    .await
    .map_err(|error| LaunchFilesError::Io(io::Error::other(error)))?
}

/// Runs `work` on blocking threads; a waiting settle retries while the game runs or holds a file.
///
/// `paths` is the game folder, the data folder and the install's backup folder.
async fn put_back_files(
    paths: (PathBuf, PathBuf, PathBuf),
    files: LaunchFiles,
    persist: Persister,
    work: PutBack,
    waiting: &watch::Sender<bool>,
) -> Result<(), LaunchError> {
    let (folder, data_dir, backup_root) = paths;
    let game = open_or_prepare(folder, None).await?;
    let mut held = HELD_FILE_RETRIES.into_iter();
    loop {
        let (game, data_dir, backup_root) = (game.clone(), data_dir.clone(), backup_root.clone());
        let (mut files, persist) = (files.clone(), persist.clone());
        let done = tokio::task::spawn_blocking(move || {
            let mut persist = |record: &LaunchFiles| persist.save(record);
            match work {
                PutBack::Settle(_) => game::settle(&game, &backup_root, &mut files, &mut persist),
                PutBack::RestoreLeftover => {
                    let known = swap::known_clients(&data_dir);
                    game::restore_leftover_patch(
                        &game,
                        &backup_root,
                        &known,
                        &mut files,
                        &mut persist,
                    )
                }
                PutBack::DiscardStale => {
                    game::discard_stale_backup(&game, &backup_root, &mut files, &mut persist)
                }
            }
        })
        .await?;

        let wait = work == PutBack::Settle(WhileRunning::Wait);
        waiting.send_replace(wait && matches!(&done, Err(error) if game_running(error)));
        let delay = match &done {
            // The refusal comes before any file moves, so the same record goes again.
            Err(error) if wait && game_running(error) => SETTLE_RETRY,
            Err(error) if wait && error.is_transient() => match held.next() {
                Some(delay) => delay,
                None => return Ok(done?),
            },
            _ => return Ok(done?),
        };
        tokio::time::sleep(delay).await;
    }
}

/// Downloads the game's own `Astrolabe.dll` of `version` into `scratch` and puts it in place.
///
/// `scratch` goes either way.
async fn put_back_fetched(
    client: &HypClient,
    folder: PathBuf,
    scratch: &Path,
    version: Version,
) -> Result<(), LaunchError> {
    let game = open_or_prepare(folder, None).await?;
    let kept_game = game.clone();
    let fetched = jobs::fetch_astrolabe(client, &game, version, scratch).await;
    let placed = match fetched {
        Ok(fetched) => {
            let placed =
                tokio::task::spawn_blocking(move || game::put_back_official(&game, &fetched));
            placed.await?.map_err(LaunchError::Files)
        }
        Err(error) => Err(LaunchError::OfficialDownload(error)),
    };
    if placed.is_err() {
        let kept = tokio::task::spawn_blocking(move || game::copy_foreign_aside(&kept_game));
        if let Ok(Err(error)) = kept.await {
            warn!("can't copy the foreign Astrolabe.dll aside: {error}");
        }
    }

    match tokio::fs::remove_dir_all(scratch).await {
        Err(error) if error.kind() != io::ErrorKind::NotFound => {
            warn!("can't delete {}: {error}", scratch.display());
        }
        _ => {}
    }

    placed
}

/// Where a foreign `Astrolabe.dll` waits for Add Mod, and the official one downloads.
fn foreign_dir(data_dir: &Path) -> PathBuf {
    data_dir.join("foreign")
}

fn game_running(error: &LaunchFilesError) -> bool {
    matches!(error, LaunchFilesError::Game(GameError::GameRunning))
}

/// What a launch error says the user can fix with one press.
fn leftover(error: &LaunchError) -> Option<Leftover> {
    match error {
        LaunchError::Files(LaunchFilesError::LeftoverPatch) => Some(Leftover::Patch),
        LaunchError::Files(LaunchFilesError::StaleBackup) => Some(Leftover::StaleBackup),
        LaunchError::Files(LaunchFilesError::ForeignPatch { original }) => {
            Some(Leftover::Foreign { original: *original })
        }
        _ => None,
    }
}

/// The files error behind a failed put-back, so the notice can say why.
fn restore_failure(error: LaunchError) -> LaunchFilesError {
    match error {
        LaunchError::Files(error) => error,
        error => LaunchFilesError::Io(io::Error::other(error)),
    }
}

/// A deleted folder has nothing to put back; an unplugged drive or an emptied folder may.
fn folder_gone(folder: &Path, error: &LaunchError) -> bool {
    let LaunchError::Job(JobError::Game(GameError::Io(error))) = error else {
        return false;
    };

    error.kind() == io::ErrorKind::NotFound && folder.parent().is_some_and(Path::is_dir)
}

/// A job refuses to start on a folder the last launch didn't fully put back.
fn job_error(error: LaunchFilesError) -> JobError {
    match error {
        LaunchFilesError::Game(error) => JobError::Game(error),
        error => JobError::Game(GameError::Io(io::Error::other(error))),
    }
}

/// A finished job's outcome.
///
/// A task that died is a failure unless the user cancelled it.
fn job_outcome(done: Result<Result<(), JobError>, RecvError>, cancel: &AtomicBool) -> Outcome {
    match done {
        Ok(Ok(())) => Outcome::Done,
        Ok(Err(JobError::Cancelled)) => Outcome::Cancelled,
        Ok(Err(error)) => Outcome::Failed(JobFailure::Error(Arc::new(error))),
        Err(_) if cancel.load(Ordering::Relaxed) => Outcome::Cancelled,
        Err(_) => Outcome::Failed(JobFailure::Stopped),
    }
}

/// Opens an install's folder, or prepares it for a fresh install of `fresh`.
async fn open_or_prepare(
    folder: PathBuf,
    fresh: Option<Region>,
) -> Result<game::Install, JobError> {
    let opened = tokio::task::spawn_blocking(move || match fresh {
        Some(region) => game::Install::prepare(&folder, region),
        None => game::Install::open(&folder),
    })
    .await?;

    Ok(opened?)
}

/// Lists the games detection found in regions with no install and gives the folders it added.
///
/// The install on show stays on show, since detection runs inside its Locate flow.
fn add_found(
    settings: &mut Settings,
    found: Vec<(PathBuf, Region, Option<PathBuf>)>,
) -> Vec<PathBuf> {
    let mut added = Vec::new();
    let shown = (
        settings.launcher.region.clone(),
        settings.launcher.install.clone(),
    );
    for (folder, region, prefix) in found {
        if region_install(&settings.installs, region).is_some() {
            continue;
        }

        let install = add_install(settings, folder, region, Vec::new());
        if let Some(prefix) = prefix {
            take_prefix(settings, &install.id, prefix);
        }
        added.push(install.folder);
    }

    (settings.launcher.region, settings.launcher.install) = shown;
    added
}

/// Points `target` at a located game folder, or lists a new install of `region` there.
///
/// The prefix the game ran in is only taken when the install hasn't picked one.
pub(crate) fn locate_install(
    settings: &mut Settings,
    target: Option<&InstallId>,
    folder: PathBuf,
    region: Region,
    prefix: Option<PathBuf>,
) -> Install {
    let listed = target.filter(|id| settings.installs.iter().any(|install| install.id == **id));
    let id = match listed {
        Some(id) => id.clone(),
        None => add_install(settings, folder.clone(), region, Vec::new()).id,
    };
    if let Some(prefix) = prefix {
        take_prefix(settings, &id, prefix);
    }

    let install = settings
        .installs
        .iter_mut()
        .find(|install| install.id == id)
        .expect("listed or just added");
    install.folder = folder;

    install.clone()
}

/// Gives the install the Wine prefix the game ran in, unless it picked one already.
fn take_prefix(settings: &mut Settings, id: &InstallId, prefix: PathBuf) {
    let Some(install) = settings
        .installs
        .iter_mut()
        .find(|install| install.id == *id)
    else {
        return;
    };

    let mut linux = install.linux.get_or_default();
    if linux.prefix.is_none() {
        linux.prefix = Some(prefix);
        install.linux = Lenient::Known(linux);
    }
}

/// The games `find_games` sees that aren't listed yet, by canonical folder.
///
/// Each comes with the Wine prefix the launcher that installed it used, when it says.
pub(crate) fn unlisted_games(listed: &[PathBuf]) -> Vec<(PathBuf, Region, Option<PathBuf>)> {
    let mut found: Vec<(PathBuf, Region, Option<PathBuf>)> = Vec::new();
    for candidate in open_shen_install::detect::find_games() {
        let install = match game::Install::open(&candidate.game_dir) {
            Ok(install) => install,
            Err(error) => {
                warn!("skipping {}: {error}", candidate.game_dir.display());
                continue;
            }
        };

        let folder = install.folder();
        if !is_listed(listed, folder) && !found.iter().any(|(seen, ..)| seen == folder) {
            found.push((folder.to_owned(), install.region(), candidate.wine_prefix));
        }
    }

    found
}

/// Is `canonical` already listed, under any spelling of its path?
pub(crate) fn is_listed(listed: &[PathBuf], canonical: &Path) -> bool {
    listed
        .iter()
        .any(|folder| dunce::canonicalize(folder).as_deref().unwrap_or(folder) == canonical)
}

/// `<region>-<n>` with an `n` no install ever had, since the prefix folder takes the id's name.
pub(crate) fn next_install_id(settings: &mut Settings, region: Region) -> InstallId {
    let highest_listed = settings
        .installs
        .iter()
        .filter_map(|install| install.id.0.rsplit_once('-')?.1.parse::<u32>().ok())
        .max()
        .unwrap_or(0);
    let number = settings
        .launcher
        .next_install_number
        .max(highest_listed.saturating_add(1));
    settings.launcher.next_install_number = number.saturating_add(1);

    InstallId(format!("{}-{number}", region_code(region)))
}

/// The region the launcher shows, Global when the saved one is unreadable.
pub(crate) fn selected_region(launcher: &Launcher) -> Region {
    launcher.region.known().copied().unwrap_or(Region::Global)
}

/// Shows Global when the saved region is missing or unreadable, unless only another region has an install.
pub(crate) fn settle_region(settings: &mut Settings) {
    if settings.launcher.region.known().is_some() {
        return;
    }

    let first = settings
        .installs
        .iter()
        .find_map(|install| install.region.known().copied());
    let region = match first {
        Some(region) if region_install(&settings.installs, Region::Global).is_none() => region,
        _ => Region::Global,
    };
    settings.launcher.region = Lenient::Known(region);
}

/// The first install listed for the region.
pub(crate) fn region_install(installs: &[Install], region: Region) -> Option<&Install> {
    installs
        .iter()
        .find(|install| install.region.known() == Some(&region))
}

/// The game version of the install in `folder`, none when it can't be read.
pub(crate) fn game_version(folder: &Path) -> Option<Version> {
    game::Install::open(folder)
        .ok()?
        .installed_version()
        .ok()
        .flatten()
}

/// The install on show: the picked one while it's listed, the region's first once it's removed.
pub(crate) fn shown_install(settings: &Settings) -> Option<&Install> {
    let picked = settings.launcher.install.as_ref()?;
    let listed = settings
        .installs
        .iter()
        .find(|install| install.id == *picked);

    listed.or_else(|| region_install(&settings.installs, selected_region(&settings.launcher)))
}

/// Shows the install and its region.
pub(crate) fn show_install(settings: &mut Settings, id: &InstallId) {
    let Some(install) = settings.installs.iter().find(|install| install.id == *id) else {
        return;
    };

    if let Some(region) = install.region.known() {
        settings.launcher.region = Lenient::Known(*region);
    }
    settings.launcher.install = Some(id.clone());
}

/// Shows the region's first install when the file picks none, or one that's no longer listed.
pub(crate) fn settle_install(settings: &mut Settings) {
    let picked = settings.launcher.install.as_ref();
    if picked.is_some_and(|id| settings.installs.iter().any(|install| install.id == *id)) {
        return;
    }

    let region = selected_region(&settings.launcher);
    settings.launcher.install =
        region_install(&settings.installs, region).map(|install| install.id.clone());
}

/// Takes the install off the list.
///
/// The last one, on Local Server, leaves the launcher its server settings.
pub(crate) fn drop_install(settings: &mut Settings, id: &InstallId) {
    let Some(index) = settings
        .installs
        .iter()
        .position(|install| install.id == *id)
    else {
        return;
    };

    let removed = settings.installs.remove(index);
    if settings.installs.is_empty()
        && removed.server_mode == Lenient::Known(ServerMode::LocalServer)
    {
        settings.server = removed.server;
    }
}

/// Lists a new install of `region` in `folder` and shows it.
pub(crate) fn add_install(
    settings: &mut Settings,
    folder: PathBuf,
    region: Region,
    voice_packs: Vec<VoicePack>,
) -> Install {
    let install = Install {
        id: next_install_id(settings, region),
        name: tf("installs.default_name", &[("region", &region_name(region))]),
        folder,
        region: Lenient::Known(region),
        hosted_address: Some(hosted::DEFAULT_ADDRESS.to_owned()),
        voice_packs: voice_packs.into_iter().map(Lenient::Known).collect(),
        ..Install::default()
    };
    settings.installs.push(install.clone());
    show_install(settings, &install.id);

    install
}

/// The region's settings name, which also names its cached background.
pub(crate) fn region_code(region: Region) -> &'static str {
    match region {
        Region::Global => "global",
        Region::Cn => "cn",
        Region::Bilibili => "bilibili",
    }
}

pub(crate) fn region_name(region: Region) -> String {
    match region {
        Region::Global => t("region.global"),
        Region::Cn => t("region.cn"),
        Region::Bilibili => t("region.bilibili"),
    }
}

pub(crate) fn runners_dir(data_dir: &Path) -> PathBuf {
    data_dir.join("runners")
}

pub(crate) fn prefixes_dir(data_dir: &Path) -> PathBuf {
    data_dir.join("prefixes")
}

/// What a launch readies before any file moves: on Linux the runner, its runtime downloaded.
#[cfg(windows)]
struct Prepared;

#[cfg(not(windows))]
struct Prepared(compass_core::compat::Runner);

#[cfg(windows)]
fn prepare(
    _install: &Install,
    _data_dir: &Path,
    _download: RuntimeDownload,
) -> std::future::Ready<Result<Prepared, LaunchError>> {
    std::future::ready(Ok(Prepared))
}

/// Finds the install's runner and downloads the runtime it runs in.
#[cfg(not(windows))]
async fn prepare(
    install: &Install,
    data_dir: &Path,
    download: RuntimeDownload,
) -> Result<Prepared, LaunchError> {
    use compass_core::compat::{download_steamrt, list_runners};

    let Some(runner_id) = install.linux.get_or_default().runner else {
        return Err(LaunchError::NoRunner);
    };

    let runners = runners_dir(data_dir);
    let runner = tokio::task::spawn_blocking(move || list_runners(&runners))
        .await?
        .into_iter()
        .find(|runner| runner.id() == runner_id)
        .ok_or(LaunchError::RunnerGone)?;

    if let Some(runtime) = runner.runtime {
        let _one_at_a_time = download.lock.lock().await;
        let progress = download.progress.clone();
        let report = move |current, total, _, _| {
            progress.send_replace(Some(LaunchStep::Runtime(current, total)));
        };
        let downloaded = download_steamrt(runtime, &steamrt_dir(data_dir), report, |_, _| {}).await;
        download.progress.send_replace(None);
        downloaded.map_err(LaunchError::Runtime)?;
    }

    Ok(Prepared(runner))
}

#[cfg(not(windows))]
fn steamrt_dir(data_dir: &Path) -> PathBuf {
    data_dir.join("steamrt")
}

/// Starts each program in order, naming the companion behind a failure.
///
/// Once the game has started, a companion that fails only warns.
fn start_each<T>(
    programs: &[(Start<'_>, T)],
    mut start: impl FnMut(&T) -> Result<(), LaunchError>,
) -> Result<(), LaunchError> {
    for (which, program) in programs {
        let Err(error) = start(program) else {
            continue;
        };

        let Start::Companion(step) = which else {
            return Err(error);
        };

        let error = LaunchError::Companion { name: step.name.clone(), source: Box::new(error) };
        if step.start != CompanionStart::After {
            return Err(error);
        }

        warn!("{error}, the game already started without it");
    }

    Ok(())
}

fn wraps_the_game(plan: &LaunchPlan) -> bool {
    plan.mods
        .companions
        .iter()
        .any(|step| step.start == CompanionStart::Wrapping)
}

#[cfg(windows)]
async fn launch(
    install: &Install,
    game: &game::Install,
    _data_dir: &Path,
    plan: &LaunchPlan,
    Prepared: Prepared,
    _step: &watch::Sender<Option<LaunchStep>>,
    _cancelled: &watch::Receiver<bool>,
) -> Result<Option<LaunchCommand>, LaunchError> {
    use crate::broker;

    let wrapped = wraps_the_game(plan);
    if wrapped && !plan.args.is_empty() {
        warn!("the companion that starts the game can't pass it the install's launch arguments");
    }

    // Asked first, so a declined prompt fails before any companion starts.
    if !wrapped {
        broker::ready().await?;
    }

    let companions = plan.mods.companions.clone();
    let mut game_spec = game.launch_spec(plan.args.clone());
    game_spec.env = install.env.clone().into_iter().collect();
    let runtime = tokio::runtime::Handle::current();
    tokio::task::spawn_blocking(move || {
        let starts: Vec<_> = start_order(&companions)
            .into_iter()
            .map(|start| (start, start))
            .collect();

        // The game goes through the broker; each companion gets its own prompt.
        start_each(&starts, |start| match start {
            Start::Game => {
                let shown = game_spec.program.display();
                let outcome = runtime.block_on(broker::launch(&game_spec));
                if let Some(pid) = broker::launched(outcome)? {
                    info!("started {shown} as pid {pid}");
                } else {
                    warn!("no reply from the elevated helper, watching for {shown} anyway");
                }

                Ok(())
            }
            Start::Companion(step) => Ok(game::launch_elevated(&companion_spec(step))?),
        })
    })
    .await??;

    Ok(None)
}

#[cfg(windows)]
fn companion_spec(step: &compass_core::mods::CompanionStep) -> game::LaunchSpec {
    game::LaunchSpec {
        program: step.exe.clone(),
        args: step.args.clone(),
        env: Vec::new(),
        cwd: step.exe.parent().map_or_default(Path::to_path_buf),
    }
}

/// Starts the game and its companions, setting up the prefix first.
///
/// Gives the command that stops the companions once the game is gone.
#[cfg(not(windows))]
async fn launch(
    install: &Install,
    game: &game::Install,
    data_dir: &Path,
    plan: &LaunchPlan,
    Prepared(runner): Prepared,
    step: &watch::Sender<Option<LaunchStep>>,
    cancelled: &watch::Receiver<bool>,
) -> Result<Option<LaunchCommand>, LaunchError> {
    use compass_core::compat::{
        Companion, LaunchInput, companion_command, first_run_command, launch_command,
        needs_first_run, stop_prefix_command,
    };

    let linux = install.linux.get_or_default();
    let steamrt_root = steamrt_dir(data_dir);
    let prefix = linux.prefix_dir(&prefixes_dir(data_dir), &install.id.0);
    tokio::fs::create_dir_all(&prefix).await?;

    let wrappers = &linux.wrappers;
    let wrapped = wrappers.gamemode
        || wrappers.mangohud
        || wrappers.gamescope
        || !wrappers.command_template.trim().is_empty();
    if wraps_the_game(plan) && (!plan.args.is_empty() || wrapped) {
        warn!(
            "the companion that starts the game can't pass it the install's launch arguments, \
             wrappers or command template"
        );
    }

    let companion = if plan.mods.companions.is_empty() {
        Companion::Off
    } else {
        Companion::On
    };
    let input = LaunchInput {
        install_dir: game.folder(),
        exe: game.region().executable(),
        args: &plan.args,
        runner: &runner,
        prefix: &prefix,
        steamrt_root: &steamrt_root,
        wrappers: &linux.wrappers,
        dll_overrides: &plan.mods.dll_overrides,
        companion,
        env: &install.env,
    };

    if needs_first_run(&prefix) {
        info!("first run of the prefix {}", prefix.display());
        first_run_command(&input)?
            .run()
            .await
            .map_err(LaunchError::FirstRun)?;
    }

    // After the first run, which creates `system.reg`.
    if plan.edition == Some(Edition::Offline) {
        register_offline(data_dir, &prefix.join("pfx"), step, cancelled).await?;
    }

    // Every command is built before any spawns, so a build error leaves nothing running.
    let mut commands = Vec::new();
    for start in start_order(&plan.mods.companions) {
        let command = match start {
            Start::Game => launch_command(&input)?,
            Start::Companion(step) => companion_command(&input, &step.exe, &step.args)?,
        };
        commands.push((start, command));
    }

    start_each(&commands, |command| {
        command.command().spawn().map_err(LaunchError::Spawn)?;
        Ok(())
    })?;

    Ok((!plan.mods.companions.is_empty()).then(|| stop_prefix_command(&input)))
}

/// Registers the server in the prefix's `system.reg`, once its wineserver has exited if it must.
#[cfg(not(windows))]
async fn register_offline(
    data_dir: &Path,
    pfx: &Path,
    step: &watch::Sender<Option<LaunchStep>>,
    cancelled: &watch::Receiver<bool>,
) -> Result<(), LaunchError> {
    let layout = Layout::of(data_dir);
    let (paths, needed) = {
        let (data_dir, pfx) = (data_dir.to_owned(), pfx.to_owned());
        tokio::task::spawn_blocking(move || {
            let paths = ServerPaths::locate(&data_dir);
            let needed = offline::needs_register(&paths, layout, Some(&pfx));
            needed.map(|needed| (paths, needed))
        })
        .await??
    };

    if !needed {
        return Ok(());
    }

    step.send_replace(Some(LaunchStep::Wineserver));
    let mut cancelled = cancelled.clone();
    let stopped = tokio::select! {
        () = offline::wait_for_wineserver(pfx) => false,
        _ = cancelled.wait_for(|stop| *stop) => true,
    };

    step.send_replace(None);

    if stopped {
        return Err(LaunchError::Cancelled);
    }

    let pfx = pfx.to_owned();
    tokio::task::spawn_blocking(move || offline::register(&paths, layout, Some(&pfx))).await??;

    Ok(())
}

#[cfg(test)]
mod tests {
    use compass_core::mods::{CompanionStep, ModId};

    use super::*;

    fn companion(name: &str, start: CompanionStart) -> CompanionStep {
        CompanionStep {
            id: ModId::try_from(name.to_owned()).expect("id"),
            name: name.to_owned(),
            exe: PathBuf::from(format!("/data/mods/{name}/{name}.exe")),
            args: Vec::new(),
            start,
        }
    }

    #[test]
    fn the_installer_is_rehashed_whenever_the_binary_landed() {
        use ServerFile::{Binary, Resources};

        assert!(binary_landed(&[Binary, Resources], &[]), "both landed");
        assert!(
            binary_landed(&[Binary, Resources], &[Resources]),
            "the pack failed or was cancelled"
        );
        assert!(
            !binary_landed(&[Binary, Resources], &[Binary, Resources]),
            "nothing landed"
        );
        assert!(
            !binary_landed(&[Resources], &[]),
            "only the pack was missing"
        );
    }

    #[test]
    fn a_companion_that_doesnt_start_is_named_and_a_game_failure_is_not() {
        let unlocker = companion("unlocker", CompanionStart::Wrapping);
        let wrapped = [(Start::Companion(&unlocker), ())];
        let game = [(Start::Game, ())];

        let failed = start_each(&wrapped, |()| Err(LaunchError::NoRunner));
        let game_failed = start_each(&game, |()| Err(LaunchError::NoRunner));

        assert!(
            matches!(failed, Err(LaunchError::Companion { ref name, .. }) if name == "unlocker"),
            "companion: {failed:?}"
        );
        assert!(
            matches!(game_failed, Err(LaunchError::NoRunner)),
            "game: {game_failed:?}"
        );
    }

    #[test]
    fn only_a_companion_started_after_the_game_may_fail_without_ending_the_launch() {
        let (loader, overlay, other) = (
            companion("loader", CompanionStart::Before),
            companion("overlay", CompanionStart::After),
            companion("other", CompanionStart::After),
        );
        let programs = [
            (Start::Companion(&loader), "loader"),
            (Start::Game, "game"),
            (Start::Companion(&overlay), "overlay"),
            (Start::Companion(&other), "other"),
        ];
        let failing = |broken: &'static str| {
            let mut started = Vec::new();
            let result = start_each(&programs, |name| {
                started.push(*name);
                if *name == broken {
                    return Err(LaunchError::NoRunner);
                }

                Ok(())
            });
            (result.is_ok(), started)
        };

        assert_eq!(
            failing("overlay"),
            (true, vec!["loader", "game", "overlay", "other"]),
            "after"
        );
        assert_eq!(failing("loader"), (false, vec!["loader"]), "before");
        assert_eq!(failing("game"), (false, vec!["loader", "game"]), "game");
    }

    fn listed(id: &str) -> Install {
        Install { id: InstallId(id.to_owned()), ..Install::default() }
    }

    #[test]
    fn a_folder_listed_under_another_spelling_counts_as_listed() {
        let dir = tempfile::tempdir().expect("temp dir");
        std::fs::create_dir_all(dir.path().join("game")).expect("game");
        std::fs::create_dir_all(dir.path().join("other")).expect("other");
        let canonical = dunce::canonicalize(dir.path().join("game")).expect("canonical");
        let spelled = dir.path().join("other").join("..").join("game");

        assert!(is_listed(&[spelled], &canonical), "same folder");
        assert!(
            !is_listed(&[dir.path().join("other")], &canonical),
            "other folder"
        );
    }

    fn opened(folder: &Path) -> LaunchError {
        let error = game::Install::open(folder).expect_err("not a game");
        LaunchError::Job(JobError::Game(error))
    }

    #[test]
    fn only_a_deleted_folder_counts_as_gone() {
        let dir = tempfile::tempdir().expect("temp dir");
        let deleted = dir.path().join("deleted");
        let unplugged = dir.path().join("drive").join("Genshin Impact game");
        let emptied = dir.path().join("emptied");
        std::fs::create_dir(&emptied).expect("empty mount point");

        assert!(folder_gone(&deleted, &opened(&deleted)), "deleted");
        assert!(!folder_gone(&unplugged, &opened(&unplugged)), "unplugged");
        assert!(!folder_gone(&emptied, &opened(&emptied)), "emptied");
        let other = LaunchError::Files(LaunchFilesError::LeftoverPatch);
        assert!(!folder_gone(&deleted, &other), "another error");
    }

    #[test]
    fn a_job_task_that_died_failed_unless_the_user_cancelled() {
        let dead = || {
            let (sender, receiver) = oneshot::channel::<Result<(), JobError>>();
            drop(sender);
            receiver.blocking_recv()
        };

        let (running, cancelled) = (AtomicBool::new(false), AtomicBool::new(true));
        assert!(
            matches!(
                job_outcome(dead(), &running),
                Outcome::Failed(JobFailure::Stopped)
            ),
            "died"
        );
        assert!(
            matches!(job_outcome(dead(), &cancelled), Outcome::Cancelled),
            "cancelled"
        );
        assert!(
            matches!(
                job_outcome(Ok(Err(JobError::Cancelled)), &running),
                Outcome::Cancelled
            ),
            "engine cancel"
        );
        assert!(
            matches!(job_outcome(Ok(Ok(())), &cancelled), Outcome::Done),
            "done"
        );
    }

    #[test]
    fn an_install_id_is_never_reused_after_a_removal() {
        let mut settings = Settings::default();
        let first = next_install_id(&mut settings, Region::Global);
        assert_eq!(first.0, "global-1", "first");

        settings.installs.push(listed(&first.0));
        settings.installs.clear();
        let second = next_install_id(&mut settings, Region::Global);
        assert_eq!(second.0, "global-2", "after removing global-1");
        assert_eq!(
            next_install_id(&mut settings, Region::Cn).0,
            "cn-3",
            "shared count"
        );
    }

    fn listed_in(id: &str, region: Region) -> Install {
        Install {
            id: InstallId(id.to_owned()),
            region: Lenient::Known(region),
            ..Install::default()
        }
    }

    #[test]
    fn a_region_shows_the_first_install_listed_for_it() {
        let installs = [
            listed_in("cn-2", Region::Cn),
            listed_in("global-3", Region::Global),
            listed_in("global-4", Region::Global),
        ];

        let shown = |region| region_install(&installs, region).map(|install| install.id.0.as_str());

        assert_eq!(shown(Region::Global), Some("global-3"), "first of two");
        assert_eq!(shown(Region::Cn), Some("cn-2"), "only one");
        assert_eq!(shown(Region::Bilibili), None, "none");
    }

    #[test]
    fn a_second_install_for_a_region_is_listed_and_shown() {
        let mut settings = Settings {
            installs: vec![listed_in("global-1", Region::Global)],
            ..Settings::default()
        };
        settings.launcher.next_install_number = 2;

        let added = add_install(
            &mut settings,
            PathBuf::from("/b"),
            Region::Global,
            Vec::new(),
        );

        assert_eq!(added.id.0, "global-2", "next id");
        assert_eq!(settings.installs.len(), 2, "both listed");
        assert_eq!(
            shown_install(&settings).map(|install| &install.id),
            Some(&added.id),
            "the new one shows"
        );
    }

    #[test]
    fn a_new_install_starts_on_open_shens_server() {
        let mut settings = Settings::default();

        add_install(
            &mut settings,
            PathBuf::from("/a"),
            Region::Global,
            Vec::new(),
        );

        assert_eq!(
            settings.installs[0].hosted_address.as_deref(),
            Some("https://openshen.net")
        );
    }

    #[test]
    fn extra_installs_of_a_region_stay_listed_when_another_region_is_added() {
        let extra = vec![
            listed_in("global-1", Region::Global),
            listed_in("global-2", Region::Global),
        ];
        let mut settings = Settings { installs: extra.clone(), ..Settings::default() };

        let added = add_install(&mut settings, PathBuf::from("/cn"), Region::Cn, Vec::new());

        assert_eq!(added.region, Lenient::Known(Region::Cn), "added");
        assert_eq!(
            settings.installs[..2],
            extra[..],
            "both Global installs kept"
        );
        assert_eq!(settings.installs.len(), 3, "one more");
        assert_eq!(
            selected_region(&settings.launcher),
            Region::Cn,
            "the new install's region shows"
        );
    }

    #[test]
    fn the_picked_install_shows_until_it_is_removed() {
        let mut settings = Settings {
            installs: vec![
                listed_in("global-1", Region::Global),
                listed_in("cn-2", Region::Cn),
                listed_in("cn-3", Region::Cn),
            ],
            ..Settings::default()
        };
        let shown =
            |settings: &Settings| shown_install(settings).map(|install| install.id.0.clone());

        assert_eq!(shown(&settings), None, "nothing picked");

        show_install(&mut settings, &InstallId("cn-3".to_owned()));
        assert_eq!(shown(&settings).as_deref(), Some("cn-3"), "picked");
        assert_eq!(
            selected_region(&settings.launcher),
            Region::Cn,
            "its region"
        );

        settings.installs.retain(|install| install.id.0 != "cn-3");
        assert_eq!(
            shown(&settings).as_deref(),
            Some("cn-2"),
            "the region's first once removed"
        );

        settings.installs.retain(|install| install.id.0 != "cn-2");
        assert_eq!(shown(&settings), None, "the region has none left");
    }

    #[test]
    fn the_last_local_server_install_leaves_the_launcher_its_server_settings() {
        let local = |id: &str, http_port: u16| {
            let mut install = listed_in(id, Region::Global);
            install.server_mode = Lenient::Known(ServerMode::LocalServer);
            install.server.http_port = http_port;
            install
        };
        let mut settings = Settings {
            installs: vec![local("global-1", 1), local("global-2", 2)],
            ..Settings::default()
        };
        let launcher = settings.server.clone();

        drop_install(&mut settings, &InstallId("global-1".to_owned()));
        assert_eq!(settings.installs.len(), 1, "removed");
        assert_eq!(settings.server, launcher, "one left keeps the launcher's");

        drop_install(&mut settings, &InstallId("global-2".to_owned()));
        assert!(settings.installs.is_empty(), "the last removed");
        assert_eq!(settings.server.http_port, 2, "the last one's carried over");

        let mut official = Settings {
            installs: vec![listed_in("cn-3", Region::Cn)],
            ..Settings::default()
        };
        let launcher = official.server.clone();
        drop_install(&mut official, &InstallId("cn-3".to_owned()));
        assert_eq!(official.server, launcher, "an Official one leaves it alone");
    }

    #[test]
    fn showing_an_unlisted_install_changes_nothing() {
        let mut settings = Settings {
            installs: vec![listed_in("global-1", Region::Global)],
            ..Settings::default()
        };
        let before = settings.clone();

        show_install(&mut settings, &InstallId("cn-9".to_owned()));

        assert_eq!(settings, before);
    }

    #[test]
    fn a_file_with_no_install_picked_settles_on_the_regions_first() {
        let installs = vec![
            listed_in("cn-1", Region::Cn),
            listed_in("global-2", Region::Global),
            listed_in("global-3", Region::Global),
        ];
        let settled = |install: Option<&str>| {
            let mut settings = Settings { installs: installs.clone(), ..Settings::default() };
            settings.launcher.install = install.map(|id| InstallId(id.to_owned()));
            settle_install(&mut settings);
            settings.launcher.install.map(|id| id.0)
        };

        assert_eq!(settled(None).as_deref(), Some("global-2"), "missing");
        assert_eq!(
            settled(Some("gone-7")).as_deref(),
            Some("global-2"),
            "unlisted"
        );
        assert_eq!(
            settled(Some("global-3")).as_deref(),
            Some("global-3"),
            "kept"
        );
    }

    fn found(regions: &[Region]) -> Vec<(PathBuf, Region, Option<PathBuf>)> {
        regions
            .iter()
            .map(|region| (PathBuf::from(region_code(*region)), *region, None))
            .collect()
    }

    #[test]
    fn detection_lists_empty_regions_but_keeps_the_shown_one() {
        let mut settings = Settings::default();
        settings.launcher.region = Lenient::Known(Region::Global);

        let added = add_found(&mut settings, found(&[Region::Cn, Region::Bilibili]));

        assert_eq!(added.len(), 2, "both listed");
        assert_eq!(
            selected_region(&settings.launcher),
            Region::Global,
            "still on show"
        );
        assert_eq!(settings.launcher.install, None, "still adding one");
    }

    #[test]
    fn detection_skips_regions_that_have_an_install() {
        let mut settings = Settings {
            installs: vec![listed_in("cn-1", Region::Cn)],
            ..Settings::default()
        };
        show_install(&mut settings, &InstallId("cn-1".to_owned()));

        let added = add_found(&mut settings, found(&[Region::Cn, Region::Global]));

        assert_eq!(
            added,
            [PathBuf::from(region_code(Region::Global))],
            "only Global"
        );
        assert_eq!(
            settings.launcher.install,
            Some(InstallId("cn-1".to_owned())),
            "the install on show stays"
        );
    }

    #[test]
    fn locating_repoints_the_target_and_keeps_its_own_prefix() {
        let mut listed = listed_in("global-1", Region::Global);
        listed.folder = PathBuf::from("/empty");
        let mut settings = Settings { installs: vec![listed], ..Settings::default() };
        let target = InstallId("global-1".to_owned());

        let located = locate_install(
            &mut settings,
            Some(&target),
            PathBuf::from("/game"),
            Region::Global,
            Some(PathBuf::from("/other-prefix")),
        );

        assert_eq!(located.id, target, "same install");
        assert_eq!(settings.installs.len(), 1, "nothing added");
        assert_eq!(
            settings.installs[0].folder,
            PathBuf::from("/game"),
            "re-pointed"
        );
        assert_eq!(
            settings.installs[0].linux.get_or_default().prefix,
            Some(PathBuf::from("/other-prefix")),
            "prefix taken when none was set"
        );

        locate_install(
            &mut settings,
            Some(&target),
            PathBuf::from("/game2"),
            Region::Global,
            Some(PathBuf::from("/third-prefix")),
        );

        assert_eq!(
            settings.installs[0].linux.get_or_default().prefix,
            Some(PathBuf::from("/other-prefix")),
            "an existing prefix kept"
        );
    }

    #[test]
    fn locating_with_no_target_lists_a_new_install_beside_the_regions_own() {
        let mut settings = Settings {
            installs: vec![listed_in("cn-1", Region::Cn)],
            ..Settings::default()
        };

        let located = locate_install(
            &mut settings,
            None,
            PathBuf::from("/cn"),
            Region::Cn,
            Some(PathBuf::from("/prefix")),
        );

        assert_eq!(located.region, Lenient::Known(Region::Cn), "region");
        assert_eq!(settings.installs.len(), 2, "added");
        assert!(located.voice_packs.is_empty(), "no packs to download");
        assert_eq!(
            located.linux.get_or_default().prefix,
            Some(PathBuf::from("/prefix")),
            "its prefix"
        );
        assert_eq!(
            shown_install(&settings).map(|install| &install.id),
            Some(&located.id),
            "shown"
        );
    }

    #[test]
    fn an_unreadable_shown_region_settles_on_a_region_with_an_install() {
        let settled = |installs: Vec<Install>| {
            let mut settings = Settings { installs, ..Settings::default() };
            settings.launcher.region = serde_json::from_str("\"atlantis\"").expect("any string");
            settle_region(&mut settings);
            settings.launcher.region
        };

        assert_eq!(
            settled(vec![
                listed_in("cn-1", Region::Cn),
                listed_in("b-2", Region::Bilibili)
            ]),
            Lenient::Known(Region::Cn),
            "first install's region"
        );
        assert_eq!(
            settled(vec![
                listed_in("cn-1", Region::Cn),
                listed_in("global-2", Region::Global)
            ]),
            Lenient::Known(Region::Global),
            "Global has one"
        );
        assert_eq!(settled(Vec::new()), Lenient::Known(Region::Global), "none");
    }

    #[test]
    fn a_saved_shown_region_is_kept_even_without_an_install() {
        let mut settings = Settings {
            installs: vec![listed_in("cn-1", Region::Cn)],
            ..Settings::default()
        };
        settings.launcher.region = Lenient::Known(Region::Bilibili);

        settle_region(&mut settings);

        assert_eq!(settings.launcher.region, Lenient::Known(Region::Bilibili));
    }

    #[test]
    fn region_codes_are_the_names_settings_save_regions_under() {
        for region in Region::ALL {
            let saved = serde_json::to_string(&region).expect("regions serialize");
            assert_eq!(saved, format!("\"{}\"", region_code(region)), "{region:?}");
        }
    }

    #[test]
    fn an_install_id_skips_every_number_already_listed() {
        let mut settings = Settings {
            installs: vec![listed("global-5"), listed("cn-2")],
            ..Settings::default()
        };

        assert_eq!(
            next_install_id(&mut settings, Region::Bilibili).0,
            "bilibili-6"
        );
    }

    #[test]
    fn a_gm_download_stopped_then_turned_back_on_runs_again() {
        use GmWanted::{NoLonger, Still};

        let cancelled = || {
            Some(Err(GmError::Autopatch(
                open_shen_install::Error::Cancelled.into(),
            )))
        };
        let failed = || Some(Err(GmError::Schema(2)));
        let kept = || Some(Ok(PathBuf::from("gm/gm_overlay.dll")));
        let cases = [
            (cancelled(), Still, None, "back on"),
            (
                cancelled(),
                NoLonger,
                Some(GmDownload::Missing),
                "still off",
            ),
            (failed(), Still, Some(GmDownload::Failed), "failed"),
            (failed(), NoLonger, Some(GmDownload::Missing), "off"),
            (kept(), Still, Some(GmDownload::Kept), "kept"),
            (None, Still, Some(GmDownload::Missing), "dropped"),
        ];

        for (fetched, wanted, left, case) in cases {
            assert_eq!(gm_finished(fetched, wanted), left, "{case}");
        }
    }
}
