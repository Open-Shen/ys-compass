//! Install, update, preload and repair jobs over fischl, one at a time per install.

use std::collections::HashSet;
use std::error::Error;
use std::io;
use std::iter;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use fischl::FischlError;
use fischl::engine::{Phase, Progress};
use fischl::games::sophon::Sophon;
use fischl::games::{FailedChunk, GameDownloadOptions, GameDownloader, Operation};
use tokio::sync::watch;

use crate::game::{
    DriveShare, FollowedLink, GameError, Hold, Install, LinkedFiles, OtherInstalls, PatchRecord,
    Shown, UpdatePlan, Version, VoicePack, astrolabe_relative, check_space, is_linked,
    refuse_linked_folder, remove_entry, select_manifests, update_plan,
};
use crate::hyp::{Branch, BuildManifest, HypClient, HypError, PatchManifest, SophonBuild};

/// Where fischl stages a patch, and where a preload waits.
const PATCHING: &str = ".patching";

#[derive(Debug, thiserror::Error)]
pub enum JobError {
    #[error("another job is already running on this install")]
    Busy,
    #[error("the game is running")]
    GameRunning,
    #[error("there's no preload to download")]
    NoPreload,
    #[error("update to {live} before preloading")]
    UpdateFirst { live: Version },
    #[error("no finished preload of {version}")]
    NotPreloaded { version: Version },
    #[error("{installed:?} can't patch to {target}")]
    NotPatchable {
        installed: Option<Version>,
        target: Version,
    },
    #[error("cancelled")]
    Cancelled,
    #[error("{} chunks failed, first {first:?}", .failed.len())]
    ChunksFailed {
        first: Option<String>,
        failed: Vec<FailedChunk>,
    },
    #[error(transparent)]
    Game(#[from] GameError),
    #[error(transparent)]
    Hyp(#[from] HypError),
    #[error("download engine: {0}")]
    Fischl(#[source] FischlError),
    #[error("background task: {0}")]
    Task(#[from] tokio::task::JoinError),
}

impl From<FischlError> for JobError {
    fn from(error: FischlError) -> Self {
        match error {
            FischlError::Cancelled => Self::Cancelled,
            other => Self::Fischl(other),
        }
    }
}

impl JobError {
    /// Formats the error with each cause its message doesn't already show.
    pub fn chain(&self) -> String {
        let mut text = self.to_string();
        for cause in iter::successors(self.source(), |&cause| cause.source()) {
            let cause = cause.to_string();
            if !text.contains(&cause) {
                text = format!("{text}: {cause}");
            }
        }

        text
    }
}

impl From<io::Error> for JobError {
    fn from(error: io::Error) -> Self {
        Self::Game(error.into())
    }
}

#[derive(Clone, Debug)]
pub enum Job {
    Install {
        voice_packs: Vec<VoicePack>,
    },
    /// Patches when it can, repairs against the live build when it can't.
    Update,
    Preload,
    /// Installs a finished preload before its version is live.
    ApplyPreload,
    Repair,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum JobPhase {
    #[default]
    Preparing,
    Idle,
    Verifying,
    Downloading,
    Installing,
    Validating,
    Moving,
    Finishing,
}

/// The latest state of a job.
///
/// Bytes and speeds are for the current manifest.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct JobProgress {
    pub phase: JobPhase,
    pub download_current: u64,
    pub download_total: u64,
    pub install_current: u64,
    pub install_total: u64,
    pub net_bytes_per_second: u64,
    pub disk_bytes_per_second: u64,
    /// 1-based, out of `manifests`.
    pub manifest: usize,
    pub manifests: usize,
}

type Busy = Arc<Mutex<HashSet<PathBuf>>>;

/// Hands out one job slot per install folder.
#[derive(Clone, Debug, Default)]
pub struct Jobs {
    busy: Busy,
}

/// The right to run one job on an install.
///
/// Dropping it frees the install.
#[derive(Debug)]
pub struct JobSlot {
    install: Install,
    busy: Busy,
}

/// Where a job's files go on their way in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Writes {
    /// Into fischl's staging, then renamed over the game's.
    Staged,
    /// Straight into the game's files, since a followed link sits on their path.
    InPlace,
}

/// What an update runs.
#[derive(Clone, Debug, PartialEq, Eq)]
enum UpdateStep {
    Nothing,
    Patch(PatchRecord),
    Repair,
}

/// How a repair's space check treats the files already in the folder.
#[derive(Clone, Copy, Debug)]
enum OnDisk {
    Reused,
    /// An older version's files, which a repair mostly rewrites.
    Ignored,
}

impl Jobs {
    pub fn claim(&self, install: &Install) -> Result<JobSlot, JobError> {
        if !lock(&self.busy).insert(install.folder().to_path_buf()) {
            return Err(JobError::Busy);
        }

        Ok(JobSlot {
            install: install.clone(),
            busy: Arc::clone(&self.busy),
        })
    }

    /// Deletes an install's game files, holding its slot while it does.
    ///
    /// Refuses a folder that isn't a game and a running game.
    /// `others` are the other listed installs' folders, which a delete never reaches.
    /// A delete through links stops when they or the folder changed since they were `shown`.
    /// Returns the entries that weren't the game's and stayed.
    pub async fn delete(
        &self,
        folder: PathBuf,
        linked: LinkedFiles,
        others: Vec<PathBuf>,
        shown: Shown,
    ) -> Result<Vec<PathBuf>, JobError> {
        let opened = folder.clone();
        let install = tokio::task::spawn_blocking(move || Install::open(&opened)).await??;

        let slot = self.claim(&install)?;
        refuse_running(&install).await?;

        let deleted = tokio::task::spawn_blocking(move || {
            let others = OtherInstalls::new(others);
            let folder: PathBuf = folder.components().collect();
            let linked_folder = is_linked(&folder);
            let followed = match linked {
                LinkedFiles::Keep if linked_folder => {
                    remove_entry(&folder)?;
                    return Ok(Vec::new());
                }
                LinkedFiles::Keep => {
                    refuse_linked_folder(&folder)?;
                    Vec::new()
                }
                LinkedFiles::Delete => slot.install.delete_links(&others)?,
            };

            let moved = slot.install.folder() != shown.folder;
            if linked == LinkedFiles::Delete && (moved || followed != shown.links) {
                return Err(GameError::LinksChanged);
            }

            let kept = slot.install.delete(&followed, &others)?;
            if linked_folder && !folder.exists() {
                remove_entry(&folder)?;
            }

            Ok::<_, GameError>(kept)
        });

        Ok(deleted.await??)
    }

    /// Is a job running on this install? Play waits until it isn't.
    pub fn is_busy(&self, install: &Install) -> bool {
        lock(&self.busy).contains(install.folder())
    }
}

impl Drop for JobSlot {
    fn drop(&mut self) {
        lock(&self.busy).remove(self.install.folder());
    }
}

/// Stops a job between its steps, before fischl's own cancel check is running.
fn stop_if_cancelled(cancel: &AtomicBool) -> Result<(), JobError> {
    if cancel.load(Ordering::Relaxed) {
        return Err(JobError::Cancelled);
    }

    Ok(())
}

async fn refuse_running(install: &Install) -> Result<(), JobError> {
    let probed = install.clone();
    if tokio::task::spawn_blocking(move || probed.is_running()).await? {
        return Err(JobError::GameRunning);
    }

    Ok(())
}

fn lock(busy: &Busy) -> MutexGuard<'_, HashSet<PathBuf>> {
    busy.lock().unwrap_or_else(PoisonError::into_inner)
}

impl JobSlot {
    /// Runs `job`, reporting on `progress` and stopping once `cancel` is set.
    ///
    /// Frees the install when it returns.
    pub async fn run(
        self,
        client: &HypClient,
        job: Job,
        progress: &watch::Sender<JobProgress>,
        cancel: Arc<AtomicBool>,
        others: Vec<PathBuf>,
    ) -> Result<(), JobError> {
        let install = &self.install;
        refuse_running(install).await?;
        stop_if_cancelled(&cancel)?;

        progress.send_replace(JobProgress::default());
        let fresh = matches!(job, Job::Install { .. });
        let checked = install.clone();
        let links = tokio::task::spawn_blocking(move || {
            let others = OtherInstalls::new(others);
            let links = if fresh {
                checked.check_fresh(&others)?
            } else {
                checked.check(&others)?
            };

            // Only a job writing in place goes through a hard link; a staged one renames over it.
            if !links.is_empty() {
                checked.refuse_hard_links(&links)?;
            }

            Ok::<_, GameError>(links)
        })
        .await??;

        let writes = if links.is_empty() {
            Writes::Staged
        } else {
            Writes::InPlace
        };

        let run = Run { install, client, progress, cancel, links, writes };

        let branches = client.branches(install.region()).await?;
        stop_if_cancelled(&run.cancel)?;

        let (live, preload) = (&branches.main, branches.pre_download.as_ref());
        match job {
            Job::Install { voice_packs } => run.install(live, &voice_packs).await,
            Job::Update => run.update(live, preload).await,
            Job::Preload => run.preload(live, preload).await,
            Job::ApplyPreload => run.apply_preload(live, preload).await,
            Job::Repair => run.repair(live, OnDisk::Reused).await,
        }
    }
}

struct Run<'a> {
    install: &'a Install,
    client: &'a HypClient,
    progress: &'a watch::Sender<JobProgress>,
    cancel: Arc<AtomicBool>,
    links: Vec<FollowedLink>,
    writes: Writes,
}

impl Run<'_> {
    async fn install(&self, live: &Branch, packs: &[VoicePack]) -> Result<(), JobError> {
        let build = self.client.build(self.install.region(), live, None).await?;
        stop_if_cancelled(&self.cancel)?;
        let manifests = select_manifests(&build.manifests, packs)?;
        let (uncompressed, compressed) = build_sizes(&manifests);
        let share = self.drive_share().await?;
        check_space(
            self.install.folder(),
            build_space(self.writes, uncompressed, compressed, None, share),
        )?;

        let (options, operation) = match self.writes {
            Writes::Staged => (self.options(), Operation::Download),
            Writes::InPlace => (self.repair_options(), Operation::Repair),
        };

        let runs = manifests
            .iter()
            .map(|manifest| (build_sophon(manifest, build.tag), options.clone()))
            .collect();

        // The exe lands with the first manifest, so a stop before the last mustn't read as done.
        self.blocking(|install| Ok(install.mark_patching()?))
            .await?;
        self.run_manifests(runs, operation).await?;

        self.finish(JobPhase::Finishing);
        let (packs, tag) = (packs.to_vec(), build.tag);
        self.blocking(move |install| {
            install.write_voice_packs(&packs)?;
            install.write_version(&tag)?;
            Ok(install.clear_patching_mark()?)
        })
        .await
    }

    async fn update(&self, live: &Branch, preload: Option<&Branch>) -> Result<(), JobError> {
        let (installed, written, unfinished) = self
            .blocking(|install| {
                let installed = install.installed_version()?;
                Ok((
                    installed,
                    install.written_version()?,
                    install.unfinished_patch(),
                ))
            })
            .await?;

        let plan = update_plan(installed.as_ref(), live, Hold::Off);
        let resumed = resumable(unfinished, written, live, preload);
        let target = resumed.as_ref().map_or(live, |(target, _)| *target);
        let resumed = resumed.map(|(_, record)| record);
        match update_step(plan, resumed, live.tag, self.writes) {
            UpdateStep::Nothing => Ok(()),
            UpdateStep::Patch(record) => self.patch(target, record).await,
            UpdateStep::Repair => self.repair(live, OnDisk::Ignored).await,
        }
    }

    /// Patches every manifest `record` hasn't finished, recording each as it finishes.
    async fn patch(&self, target: &Branch, mut record: PatchRecord) -> Result<(), JobError> {
        let from = record.from;
        let patch = self
            .client
            .patch_build(self.install.region(), target)
            .await?;
        let (packs, staged) = self
            .blocking(|install| Ok((install.voice_packs()?, install.staged_preload())))
            .await?;
        let mut manifests = select_manifests(&patch.manifests, &packs)?;
        manifests.retain(|manifest| !record.manifests.contains(&manifest.manifest.id));
        let preloaded =
            |manifest: &PatchManifest| is_preloaded(staged.as_ref(), patch.tag, from, manifest);

        // Preloaded first: fischl deletes `.patching` after any patch that isn't `preloaded`.
        manifests.sort_by_key(|manifest| !preloaded(manifest));

        let full = if manifests
            .iter()
            .any(|manifest| !manifest.stats.contains_key(&from))
        {
            Some(
                self.client
                    .build(self.install.region(), target, None)
                    .await?,
            )
        } else {
            None
        };

        let needed = patch_space(&manifests, from, preloaded, |manifest| {
            full_size(full.as_ref(), manifest)
        });
        check_space(self.install.folder(), needed)?;

        record.tag = patch.tag;
        self.record(&record).await?;

        let total = manifests.len();
        for (index, manifest) in manifests.into_iter().enumerate() {
            let options = GameDownloadOptions { preloaded: preloaded(manifest), ..self.options() };
            let sophon = patch_sophon(manifest, from);
            let ran = self
                .run_manifest(sophon, options, Operation::Patch, index + 1, total)
                .await;
            if let Err(error) = ran {
                // fischl stops a cancel before moving files, so only a cancel can resume.
                if !matches!(error, JobError::Cancelled)
                    && let Err(mark) = self.blocking(|install| Ok(install.mark_patching()?)).await
                {
                    tracing::warn!("couldn't leave the failed patch to a repair: {mark}");
                }

                return Err(error);
            }

            record.manifests.push(manifest.manifest.id.clone());
            self.record(&record).await?;
        }

        self.finish(JobPhase::Finishing);
        if staged.is_some() {
            remove_dir_if_present(self.install.folder().join(PATCHING)).await?;
        }

        let tag = patch.tag;
        self.blocking(move |install| {
            install.write_version(&tag)?;
            Ok(install.clear_patching_mark()?)
        })
        .await
    }

    async fn record(&self, record: &PatchRecord) -> Result<(), JobError> {
        let record = record.clone();
        self.blocking(move |install| Ok(install.record_patch(&record)?))
            .await
    }

    async fn preload(&self, live: &Branch, preload: Option<&Branch>) -> Result<(), JobError> {
        let preload = preload.ok_or(JobError::NoPreload)?;
        let installed = self.blocking(Install::installed_version).await?;
        let from = preload_source(installed, live, preload)?;

        let patch = self
            .client
            .patch_build(self.install.region(), preload)
            .await?;
        let packs = self.blocking(Install::voice_packs).await?;
        let manifests = select_manifests(&patch.manifests, &packs)?;
        let needed = manifests
            .iter()
            .filter_map(|manifest| manifest.stats.get(&from))
            .map(|stats| stats.compressed_size)
            .fold(0, u64::saturating_add);
        check_space(self.install.folder(), needed)?;

        let options = self.options();
        let runs = manifests
            .iter()
            .map(|manifest| (patch_sophon(manifest, from), options.clone()))
            .collect();

        self.run_manifests(runs, Operation::Preload).await?;

        self.finish(JobPhase::Finishing);
        let ids = manifests
            .iter()
            .map(|manifest| manifest.manifest.id.clone())
            .collect();
        let staged = PatchRecord { tag: patch.tag, from, manifests: ids };

        self.blocking(move |install| Ok(install.write_staged_preload(&staged)?))
            .await
    }

    async fn apply_preload(&self, live: &Branch, preload: Option<&Branch>) -> Result<(), JobError> {
        let preload = preload.ok_or(JobError::NoPreload)?;
        if let Some(followed) = self.links.first() {
            return Err(GameError::Link(followed.link.clone()).into());
        }

        let (installed, staged) = self
            .blocking(|install| Ok((install.installed_version()?, install.staged_preload())))
            .await?;
        let from = early_source(installed, staged.as_ref(), live, preload)?;

        // A rerun preload rehashes its blobs and refetches a broken one, game files untouched.
        self.preload(live, Some(preload)).await?;

        let record = PatchRecord { tag: preload.tag, from, manifests: Vec::new() };
        self.patch(preload, record).await
    }

    async fn repair(&self, live: &Branch, on_disk: OnDisk) -> Result<(), JobError> {
        let build = self.client.build(self.install.region(), live, None).await?;
        stop_if_cancelled(&self.cancel)?;
        let packs = self.blocking(Install::voice_packs).await?;
        let manifests = select_manifests(&build.manifests, &packs)?;

        let present = match on_disk {
            OnDisk::Reused => {
                let links = self.links.clone();
                Some(
                    self.blocking(move |install| install.size_on_disk(&links))
                        .await?,
                )
            }
            OnDisk::Ignored => None,
        };

        let (uncompressed, compressed) = build_sizes(&manifests);
        let share = self.drive_share().await?;
        check_space(
            self.install.folder(),
            build_space(self.writes, uncompressed, compressed, present, share),
        )?;

        let options = self.repair_options();
        let runs = manifests
            .iter()
            .map(|manifest| (build_sophon(manifest, build.tag), options.clone()))
            .collect();

        self.blocking(|install| Ok(install.mark_patching()?))
            .await?;
        self.run_manifests(runs, Operation::Repair).await?;

        self.finish(JobPhase::Finishing);
        let tag = build.tag;
        let stale = self
            .blocking(move |install| {
                install.write_version(&tag)?;
                install.clear_patching_mark()?;
                Ok(install
                    .staged_preload()
                    .is_none_or(|staged| staged.tag <= tag))
            })
            .await?;

        // A preload of the next version keeps `.patching`, anything else left in it is stale.
        if stale {
            remove_dir_if_present(self.install.folder().join(PATCHING)).await?;
        }

        Ok(())
    }

    fn options(&self) -> GameDownloadOptions {
        GameDownloadOptions {
            game_path: self.install.folder().to_path_buf(),
            cancel_token: Arc::clone(&self.cancel),
            ..GameDownloadOptions::default()
        }
    }

    /// What the game's files take on the folder's own drive, read only when writing in place.
    async fn drive_share(&self) -> Result<Option<DriveShare>, JobError> {
        if self.writes == Writes::Staged {
            return Ok(None);
        }

        let links = self.links.clone();
        self.blocking(move |install| install.drive_share(&links))
            .await
    }

    /// Options with an empty keep set, so fischl prunes nothing outside its manifest.
    fn repair_options(&self) -> GameDownloadOptions {
        GameDownloadOptions { keep_files: Some(Arc::default()), ..self.options() }
    }

    async fn run_manifests(
        &self,
        runs: Vec<(Sophon, GameDownloadOptions)>,
        operation: Operation,
    ) -> Result<(), JobError> {
        let total = runs.len();
        for (index, (sophon, options)) in runs.into_iter().enumerate() {
            self.run_manifest(sophon, options, operation, index + 1, total)
                .await?;
        }

        Ok(())
    }

    /// Runs manifest `number` of `total`, 1-based.
    async fn run_manifest(
        &self,
        sophon: Sophon,
        options: GameDownloadOptions,
        operation: Operation,
        number: usize,
        total: usize,
    ) -> Result<(), JobError> {
        let sender = self.progress.clone();
        let downloader = GameDownloader::new(options).on_progress(move |progress| {
            sender.send_replace(job_progress(progress, number, total));
        });

        let failed = downloader.run(operation, &sophon).await?;
        if !failed.is_empty() {
            let first = failed
                .first()
                .map(|chunk| format!("{}: {}", chunk.file_name, chunk.error));
            return Err(JobError::ChunksFailed { first, failed });
        }

        Ok(())
    }

    /// Runs folder work on the blocking pool.
    async fn blocking<T, F>(&self, work: F) -> Result<T, JobError>
    where
        T: Send + 'static,
        F: FnOnce(&Install) -> Result<T, GameError> + Send + 'static,
    {
        let install = self.install.clone();
        Ok(tokio::task::spawn_blocking(move || work(&install)).await??)
    }

    fn finish(&self, phase: JobPhase) {
        self.progress.send_modify(|progress| progress.phase = phase);
    }
}

/// The interrupted patch an update picks up, and the branch it patches to.
///
/// Same source as `config.ini`, and live or the preload as its target.
pub fn resumable<'a>(
    unfinished: Option<PatchRecord>,
    written: Option<Version>,
    live: &'a Branch,
    preload: Option<&'a Branch>,
) -> Option<(&'a Branch, PatchRecord)> {
    let record = unfinished.filter(|record| Some(record.from) == written)?;
    let target = iter::once(live)
        .chain(preload)
        .find(|branch| branch.tag == record.tag)?;

    Some((target, record))
}

/// Did the staged preload cover this manifest of the `from` -> `tag` patch?
fn is_preloaded(
    staged: Option<&PatchRecord>,
    tag: Version,
    from: Version,
    manifest: &PatchManifest,
) -> bool {
    staged.is_some_and(|staged| {
        staged.tag == tag && staged.from == from && staged.manifests.contains(&manifest.manifest.id)
    })
}

/// Bytes a patch needs free: twice the diff, once when preloaded.
///
/// A manifest with no stats for `from` counts at `full_size`.
fn patch_space(
    manifests: &[&PatchManifest],
    from: Version,
    preloaded: impl Fn(&PatchManifest) -> bool,
    full_size: impl Fn(&PatchManifest) -> u64,
) -> u64 {
    let mut needed: u64 = 0;
    for manifest in manifests {
        let size = match manifest.stats.get(&from) {
            None => full_size(manifest),
            Some(stats) if preloaded(manifest) => stats.uncompressed_size,
            Some(stats) => stats.uncompressed_size.saturating_mul(2),
        };
        needed = needed.saturating_add(size);
    }

    needed
}

/// The uncompressed size of `manifest`'s category in the full build, 0 when it isn't there.
fn full_size(build: Option<&SophonBuild>, manifest: &PatchManifest) -> u64 {
    build
        .into_iter()
        .flat_map(|build| &build.manifests)
        .find(|built| built.matching_field == manifest.matching_field)
        .map_or(0, |built| built.stats.uncompressed_size)
}

/// Bytes a repair needs free: the build, less what's on disk when it's reusable.
fn repair_space(total: u64, present: Option<u64>) -> u64 {
    present.map_or(total, |present| total.saturating_sub(present))
}

/// The uncompressed and compressed size of `manifests` together.
fn build_sizes(manifests: &[&BuildManifest]) -> (u64, u64) {
    manifests
        .iter()
        .fold((0, 0), |(uncompressed, compressed), manifest| {
            (
                uncompressed.saturating_add(manifest.stats.uncompressed_size),
                compressed.saturating_add(manifest.stats.compressed_size),
            )
        })
}

/// Bytes the game folder's own drive needs free for a build, `present` of it reusable.
///
/// In place, that's the listed files off the links, any growth, and fischl's chunks.
/// Without per-file sizes it's everything missing.
fn build_space(
    writes: Writes,
    uncompressed: u64,
    compressed: u64,
    present: Option<u64>,
    share: Option<DriveShare>,
) -> u64 {
    let missing = repair_space(uncompressed, present);
    let (Writes::InPlace, Some(share)) = (writes, share) else {
        return missing;
    };

    let growth = uncompressed.saturating_sub(share.listed);
    let on_drive = share
        .on_drive
        .saturating_add(growth)
        .saturating_sub(share.present);

    on_drive.saturating_add(missing.min(compressed))
}

/// Picks what an update runs, picking up an unfinished patch first.
///
/// In place it repairs, since fischl's patch can't move or delete through a link.
fn update_step(
    plan: UpdatePlan,
    resumable: Option<PatchRecord>,
    live: Version,
    writes: Writes,
) -> UpdateStep {
    if writes == Writes::InPlace {
        return match plan {
            UpdatePlan::UpToDate | UpdatePlan::Held => UpdateStep::Nothing,
            UpdatePlan::Patch { .. } | UpdatePlan::Repair => UpdateStep::Repair,
        };
    }

    if let Some(record) = resumable {
        return UpdateStep::Patch(record);
    }

    match plan {
        UpdatePlan::UpToDate | UpdatePlan::Held => UpdateStep::Nothing,
        UpdatePlan::Patch { from } => {
            UpdateStep::Patch(PatchRecord { tag: live, from, manifests: Vec::new() })
        }
        UpdatePlan::Repair => UpdateStep::Repair,
    }
}

/// The version a preload starts from, which has to be the live one.
fn preload_source(
    installed: Option<Version>,
    live: &Branch,
    preload: &Branch,
) -> Result<Version, JobError> {
    if installed != Some(live.tag) {
        return Err(JobError::UpdateFirst { live: live.tag });
    }

    if !preload.diff_tags.contains(&live.tag) {
        return Err(JobError::NotPatchable { installed, target: preload.tag });
    }

    Ok(live.tag)
}

/// The version an early install of the preload patches from.
///
/// The preload has to have finished from the live version the install is on.
fn early_source(
    installed: Option<Version>,
    staged: Option<&PatchRecord>,
    live: &Branch,
    preload: &Branch,
) -> Result<Version, JobError> {
    let from = preload_source(installed, live, preload)?;
    let finished = staged.is_some_and(|staged| staged.tag == preload.tag && staged.from == from);
    if !finished {
        return Err(JobError::NotPreloaded { version: preload.tag });
    }

    Ok(from)
}

/// Downloads the game's own `Plugins/Astrolabe.dll` of `version` into `scratch`.
///
/// fischl checks it against the Sophon manifest's md5.
pub async fn fetch_astrolabe(
    client: &HypClient,
    install: &Install,
    version: Version,
    scratch: &Path,
) -> Result<PathBuf, JobError> {
    let region = install.region();
    let live = client.branches(region).await?.main;
    let build = client
        .build(region, &live, build_tag(&version, &live.tag).as_ref())
        .await?;
    let game = select_manifests(&build.manifests, &[])?[0];

    let relative = astrolabe_relative(region);
    let options = GameDownloadOptions {
        game_path: scratch.to_path_buf(),
        only_files: Some(HashSet::from([relative.clone()])),
        ..GameDownloadOptions::default()
    };
    let failed = GameDownloader::new(options)
        .download(&build_sophon(game, build.tag))
        .await?;
    if !failed.is_empty() {
        let first = failed
            .first()
            .map(|chunk| format!("{}: {}", chunk.file_name, chunk.error));
        return Err(JobError::ChunksFailed { first, failed });
    }

    let fetched = scratch.join(&relative);
    if !fetched.is_file() {
        let missing = format!("the {} build has no {relative}", build.tag);
        return Err(io::Error::new(io::ErrorKind::NotFound, missing).into());
    }

    Ok(fetched)
}

/// No tag asks for the live build, so only an older install names its own.
fn build_tag(installed: &Version, live: &Version) -> Option<Version> {
    (installed != live).then_some(*installed)
}

fn build_sophon(manifest: &BuildManifest, tag: Version) -> Sophon {
    Sophon {
        manifest_url: manifest.manifest_url(),
        chunk_base: manifest.chunk_download.url_prefix.clone(),
        version: tag.to_string(),
    }
}

/// `version` is the source: a patch manifest keys its diffs by the version they start from.
fn patch_sophon(manifest: &PatchManifest, from: Version) -> Sophon {
    Sophon {
        manifest_url: manifest.manifest_url(),
        chunk_base: manifest.diff_download.url_prefix.clone(),
        version: from.to_string(),
    }
}

fn job_progress(progress: &Progress, manifest: usize, manifests: usize) -> JobProgress {
    let phase = match progress.phase {
        Phase::Idle => JobPhase::Idle,
        Phase::Verifying => JobPhase::Verifying,
        Phase::Downloading => JobPhase::Downloading,
        Phase::Installing => JobPhase::Installing,
        Phase::Validating => JobPhase::Validating,
        Phase::Moving => JobPhase::Moving,
    };

    JobProgress {
        phase,
        download_current: progress.download_current,
        download_total: progress.download_total,
        install_current: progress.install_current,
        install_total: progress.install_total,
        net_bytes_per_second: progress.net_speed,
        disk_bytes_per_second: progress.disk_speed,
        manifest,
        manifests,
    }
}

async fn remove_dir_if_present(path: PathBuf) -> io::Result<()> {
    match tokio::fs::remove_dir_all(&path).await {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::hyp::Region;

    fn version(text: &str) -> Version {
        text.parse().expect("test versions are well formed")
    }

    fn branch(tag: &str, diff_tags: &[&str]) -> Branch {
        serde_json::from_value(json!({
            "package_id": "p", "branch": "main", "password": "x", "tag": tag,
            "diff_tags": diff_tags, "categories": [],
        }))
        .expect("test branch decodes")
    }

    fn manifest(field: &str, id: &str, stats: &serde_json::Value) -> PatchManifest {
        serde_json::from_value(json!({
            "category_id": "1", "matching_field": field, "manifest": {"id": id},
            "diff_download": {"url_prefix": "d"}, "manifest_download": {"url_prefix": "m"},
            "stats": stats,
        }))
        .expect("test manifest decodes")
    }

    fn diff(from: &str, size: u64) -> serde_json::Value {
        json!({from: {"compressed_size": size.to_string(), "uncompressed_size": size.to_string()}})
    }

    fn record(tag: &str, from: &str, manifests: &[&str]) -> PatchRecord {
        PatchRecord {
            tag: version(tag),
            from: version(from),
            manifests: manifests.iter().map(|id| (*id).to_owned()).collect(),
        }
    }

    fn game_folder(parent: &std::path::Path) -> PathBuf {
        let folder = parent.join("game");
        std::fs::create_dir_all(folder.join("GenshinImpact_Data")).expect("data");
        std::fs::write(folder.join("GenshinImpact.exe"), b"").expect("exe");
        folder
    }

    #[tokio::test]
    async fn delete_removes_the_game_and_keeps_a_file_that_isnt_its() {
        let dir = tempfile::tempdir().expect("temp dir");
        let folder = game_folder(dir.path());
        std::fs::write(folder.join("save.txt"), b"mine").expect("note");

        let kept = Jobs::default()
            .delete(
                folder.clone(),
                LinkedFiles::Keep,
                Vec::new(),
                Shown::default(),
            )
            .await
            .expect("deletes");
        assert_eq!(kept.len(), 1, "{kept:?}");
        assert!(folder.join("save.txt").exists(), "kept");
        assert!(!folder.join("GenshinImpact.exe").exists(), "deleted");
    }

    #[tokio::test]
    async fn delete_refuses_a_folder_that_isnt_a_game() {
        let dir = tempfile::tempdir().expect("temp dir");
        std::fs::write(dir.path().join("photo.png"), b"").expect("file");

        let refused = Jobs::default()
            .delete(
                dir.path().to_owned(),
                LinkedFiles::Keep,
                Vec::new(),
                Shown::default(),
            )
            .await;
        assert!(
            matches!(refused, Err(JobError::Game(GameError::NotAGameFolder(_)))),
            "{refused:?}"
        );
        assert!(dir.path().join("photo.png").exists(), "untouched");
    }

    #[cfg(unix)]
    fn linked_game_folder(parent: &std::path::Path) -> (PathBuf, PathBuf) {
        let folder = game_folder(parent);
        let link = parent.join("link");
        std::os::unix::fs::symlink(&folder, &link).expect("link");
        (folder, link)
    }

    /// What the dialog shows for `folder` with no links in it.
    #[cfg(unix)]
    fn shown(folder: &std::path::Path) -> Shown {
        let folder = std::fs::canonicalize(folder).expect("canonical");
        Shown { folder, links: Vec::new() }
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn delete_of_a_linked_game_folder_keeping_linked_files_removes_only_the_link() {
        let dir = tempfile::tempdir().expect("temp dir");
        let (folder, link) = linked_game_folder(dir.path());
        let trailing = PathBuf::from(format!("{}/", link.display()));

        let kept = Jobs::default()
            .delete(trailing, LinkedFiles::Keep, Vec::new(), Shown::default())
            .await;
        assert!(kept.is_ok_and(|kept| kept.is_empty()), "deleted");
        assert!(link.symlink_metadata().is_err(), "link gone");
        assert!(
            folder.join("GenshinImpact.exe").exists(),
            "real folder kept"
        );
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn delete_of_a_linked_game_folder_deleting_linked_files_removes_both() {
        let dir = tempfile::tempdir().expect("temp dir");
        let (folder, link) = linked_game_folder(dir.path());

        let kept = Jobs::default()
            .delete(
                link.clone(),
                LinkedFiles::Delete,
                Vec::new(),
                shown(&folder),
            )
            .await;
        assert!(kept.is_ok_and(|kept| kept.is_empty()), "deleted");
        assert!(!folder.exists(), "real folder gone");
        assert!(link.symlink_metadata().is_err(), "link gone");
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn delete_through_a_link_keeps_the_link_while_files_stay() {
        let dir = tempfile::tempdir().expect("temp dir");
        let (folder, link) = linked_game_folder(dir.path());
        std::fs::write(folder.join("save.txt"), b"mine").expect("note");

        let kept = Jobs::default()
            .delete(
                link.clone(),
                LinkedFiles::Delete,
                Vec::new(),
                shown(&folder),
            )
            .await;
        assert!(kept.is_ok_and(|kept| kept.len() == 1), "kept the note");
        assert!(
            link.join("save.txt").exists(),
            "link still leads to the note"
        );
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn delete_through_a_link_refuses_another_listed_installs_folder() {
        let dir = tempfile::tempdir().expect("temp dir");
        let (folder, link) = linked_game_folder(dir.path());

        let refused = Jobs::default()
            .delete(
                link.clone(),
                LinkedFiles::Delete,
                vec![folder.clone()],
                shown(&folder),
            )
            .await;
        assert!(
            matches!(refused, Err(JobError::Game(GameError::Shared(_)))),
            "{refused:?}"
        );
        assert!(
            folder.join("GenshinImpact.exe").exists(),
            "other install kept"
        );
        assert!(link.symlink_metadata().is_ok(), "link kept");
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn delete_stops_when_the_links_changed_since_they_were_shown() {
        let dir = tempfile::tempdir().expect("temp dir");
        let folder = game_folder(dir.path());
        let target = dir.path().join("managed");
        std::fs::create_dir(&target).expect("target");
        let link = folder.join("GenshinImpact_Data/Managed");
        std::os::unix::fs::symlink(&target, &link).expect("link");
        let elsewhere = FollowedLink { link, target: dir.path().join("elsewhere") };
        let changed = Shown { links: vec![elsewhere], ..shown(&folder) };

        let refused = Jobs::default()
            .delete(folder.clone(), LinkedFiles::Delete, Vec::new(), changed)
            .await;
        assert!(
            matches!(refused, Err(JobError::Game(GameError::LinksChanged))),
            "{refused:?}"
        );
        assert!(folder.join("GenshinImpact.exe").exists(), "untouched");
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn delete_stops_when_the_linked_folder_leads_elsewhere_since_it_was_shown() {
        let dir = tempfile::tempdir().expect("temp dir");
        let (folder, link) = linked_game_folder(dir.path());
        let other = game_folder(&dir.path().join("other"));
        let was = shown(&other);

        let refused = Jobs::default()
            .delete(link, LinkedFiles::Delete, Vec::new(), was)
            .await;
        assert!(
            matches!(refused, Err(JobError::Game(GameError::LinksChanged))),
            "{refused:?}"
        );
        assert!(folder.join("GenshinImpact.exe").exists(), "untouched");
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn delete_under_a_linked_parent_folder_needs_the_linked_files_box() {
        let dir = tempfile::tempdir().expect("temp dir");
        let folder = game_folder(&dir.path().join("real"));
        let parent = dir.path().join("parent");
        std::os::unix::fs::symlink(dir.path().join("real"), &parent).expect("parent link");
        let listed = parent.join("game");

        let refused = Jobs::default()
            .delete(
                listed.clone(),
                LinkedFiles::Keep,
                Vec::new(),
                Shown::default(),
            )
            .await;
        assert!(
            matches!(refused, Err(JobError::Game(GameError::LinkedFolder(_)))),
            "kept: {refused:?}"
        );
        assert!(folder.join("GenshinImpact.exe").exists(), "untouched");

        let deleted = Jobs::default()
            .delete(listed, LinkedFiles::Delete, Vec::new(), shown(&folder))
            .await;
        assert!(deleted.is_ok(), "{deleted:?}");
        assert!(!folder.exists(), "deleted");
    }

    #[tokio::test]
    async fn a_job_cancelled_before_it_starts_stops_without_touching_the_network() {
        let dir = tempfile::tempdir().expect("temp dir");
        let install = Install::open(&game_folder(dir.path())).expect("opens");
        let slot = Jobs::default().claim(&install).expect("claims");
        let client = HypClient::new(reqwest::Client::new());
        let (progress, _) = watch::channel(JobProgress::default());

        let cancel = Arc::new(AtomicBool::new(true));
        let result = slot
            .run(&client, Job::Repair, &progress, cancel, Vec::new())
            .await;
        assert!(matches!(result, Err(JobError::Cancelled)), "{result:?}");
    }

    #[tokio::test]
    async fn delete_waits_for_no_job_on_the_install() {
        let dir = tempfile::tempdir().expect("temp dir");
        let folder = game_folder(dir.path());
        let jobs = Jobs::default();
        let install = Install::open(&folder).expect("opens");
        let _slot = jobs.claim(&install).expect("claims");

        let refused = jobs
            .delete(
                folder.clone(),
                LinkedFiles::Keep,
                Vec::new(),
                Shown::default(),
            )
            .await;
        assert!(matches!(refused, Err(JobError::Busy)), "{refused:?}");
        assert!(folder.join("GenshinImpact.exe").exists(), "untouched");
    }

    #[test]
    fn only_an_install_behind_live_names_its_build_tag() {
        assert_eq!(
            build_tag(&version("7.2.0"), &version("7.2.0")),
            None,
            "live"
        );
        assert_eq!(
            build_tag(&version("7.1.0"), &version("7.2.0")),
            Some(version("7.1.0")),
            "older"
        );
    }

    #[test]
    fn one_job_per_install_and_the_slot_frees_it_on_drop() {
        let dir = tempfile::tempdir().expect("temp dir");
        let first = Install::prepare(&dir.path().join("a"), Region::Global).expect("a");
        let second = Install::prepare(&dir.path().join("b"), Region::Global).expect("b");
        let jobs = Jobs::default();

        let slot = jobs.claim(&first).expect("first claim");
        assert!(jobs.is_busy(&first), "busy while held");
        assert!(
            matches!(jobs.claim(&first), Err(JobError::Busy)),
            "same install is busy"
        );
        assert!(
            jobs.claim(&second).is_ok(),
            "another install runs in parallel"
        );

        drop(slot);
        assert!(!jobs.is_busy(&first), "idle after drop");
        assert!(jobs.claim(&first).is_ok(), "freed on drop");
    }

    /// `resumable`, naming the branch it patches to by its tag.
    fn resumed(
        unfinished: Option<&PatchRecord>,
        written: &str,
        live: &Branch,
        preload: Option<&Branch>,
    ) -> Option<(Version, PatchRecord)> {
        resumable(unfinished.cloned(), Some(version(written)), live, preload)
            .map(|(target, record)| (target.tag, record))
    }

    #[test]
    fn an_update_picks_up_a_patch_only_from_the_same_version_to_the_live_one() {
        let unfinished = record("7.3.0", "7.2.0", &["game"]);
        let live = branch("7.3.0", &["7.2.0"]);
        let picked = resumed(Some(&unfinished), "7.2.0", &live, None);
        assert_eq!(picked, Some((live.tag, unfinished.clone())), "same patch");

        let older = resumed(Some(&unfinished), "7.1.0", &live, None);
        assert_eq!(older, None, "config.ini disagrees");
        let moved = resumed(Some(&unfinished), "7.2.0", &branch("7.4.0", &[]), None);
        assert_eq!(moved, None, "live moved on");
        assert_eq!(resumed(None, "7.2.0", &live, None), None, "bare mark");
    }

    #[test]
    fn an_update_picks_up_an_early_install_of_the_preload_against_the_preload() {
        let unfinished = record("7.3.0", "7.2.0", &["game"]);
        let (live, preload) = (branch("7.2.0", &[]), branch("7.3.0", &["7.2.0"]));

        let picked = resumed(Some(&unfinished), "7.2.0", &live, Some(&preload));
        assert_eq!(
            picked,
            Some((preload.tag, unfinished.clone())),
            "preload target"
        );
        assert_eq!(
            resumed(Some(&unfinished), "7.2.0", &live, None),
            None,
            "preload gone"
        );
        let stray = record("7.4.0", "7.2.0", &["game"]);
        assert_eq!(
            resumed(Some(&stray), "7.2.0", &live, Some(&preload)),
            None,
            "neither live nor preload"
        );
    }

    #[test]
    fn a_manifest_counts_as_preloaded_only_when_its_id_was_staged() {
        let staged = record("7.3.0", "7.2.0", &["game_a"]);
        let (tag, from) = (version("7.3.0"), version("7.2.0"));
        let game = manifest("game", "game_a", &diff("7.2.0", 1));
        let republished = manifest("game", "game_b", &diff("7.2.0", 1));

        assert!(is_preloaded(Some(&staged), tag, from, &game), "staged id");
        assert!(
            !is_preloaded(Some(&staged), tag, from, &republished),
            "republished"
        );
        assert!(
            !is_preloaded(Some(&staged), tag, version("7.1.0"), &game),
            "other source"
        );
        assert!(!is_preloaded(None, tag, from, &game), "nothing staged");
    }

    #[test]
    fn patch_space_doubles_fresh_diffs_and_counts_a_missing_diff_at_full_size() {
        let game = manifest("game", "game", &diff("7.2.0", 100));
        let english = manifest("en-us", "en", &diff("7.2.0", 10));
        let japanese = manifest("ja-jp", "ja", &diff("7.1.0", 5));
        let needed = patch_space(
            &[&game, &english, &japanese],
            version("7.2.0"),
            |manifest| manifest.matching_field == "game",
            |_| 1000,
        );
        assert_eq!(needed, 100 + 2 * 10 + 1000);
    }

    #[test]
    fn repair_space_subtracts_the_folder_only_when_its_files_are_reusable() {
        assert_eq!(repair_space(100, Some(30)), 70, "reused");
        assert_eq!(repair_space(100, Some(300)), 0, "more on disk");
        assert_eq!(repair_space(100, None), 100, "ignored");
    }

    #[test]
    fn an_update_in_place_repairs_where_it_would_patch() {
        let unfinished = record("7.3.0", "7.2.0", &["game"]);
        let patch = UpdatePlan::Patch { from: version("7.2.0") };
        let live = version("7.3.0");

        let fresh = PatchRecord {
            tag: live,
            from: version("7.2.0"),
            manifests: Vec::new(),
        };
        assert_eq!(
            update_step(patch, None, live, Writes::Staged),
            UpdateStep::Patch(fresh),
            "staged patch"
        );
        assert_eq!(
            update_step(
                UpdatePlan::Repair,
                Some(unfinished.clone()),
                live,
                Writes::Staged
            ),
            UpdateStep::Patch(unfinished.clone()),
            "resumed"
        );
        assert_eq!(
            update_step(patch, Some(unfinished), live, Writes::InPlace),
            UpdateStep::Repair,
            "in place"
        );
        assert_eq!(
            update_step(UpdatePlan::UpToDate, None, live, Writes::InPlace),
            UpdateStep::Nothing,
            "up to date"
        );
        assert_eq!(
            update_step(UpdatePlan::Held, None, live, Writes::Staged),
            UpdateStep::Nothing,
            "held"
        );
        assert_eq!(
            update_step(UpdatePlan::Repair, None, live, Writes::Staged),
            UpdateStep::Repair,
            "repair"
        );
    }

    #[test]
    fn in_place_the_folders_drive_needs_room_for_its_own_files_and_the_chunks() {
        assert_eq!(
            build_space(Writes::Staged, 100, 40, None, None),
            100,
            "staged"
        );
        assert_eq!(
            build_space(Writes::Staged, 100, 40, Some(70), None),
            30,
            "staged, reused"
        );
        assert_eq!(
            build_space(Writes::InPlace, 100, 40, None, None),
            100,
            "in place, no sizes"
        );

        let share = DriveShare { listed: 90, on_drive: 30, present: 25 };
        assert_eq!(
            build_space(Writes::InPlace, 100, 40, None, Some(share)),
            55,
            "in place: its files, the growth and the chunks"
        );
        assert_eq!(
            build_space(Writes::InPlace, 100, 40, Some(95), Some(share)),
            20,
            "in place, reused"
        );
    }

    #[test]
    fn job_error_chain_shows_each_cause_once() {
        #[derive(Debug, thiserror::Error)]
        #[error("error reading a body from connection")]
        struct BodyRead(#[source] io::Error);
        let read = BodyRead(io::Error::from(io::ErrorKind::ConnectionReset));
        let error = JobError::from(FischlError::Other(Box::new(read)));
        assert_eq!(
            error.chain(),
            "download engine: error reading a body from connection: connection reset",
            "the repeated engine message is skipped"
        );
    }

    #[test]
    fn an_early_install_needs_a_preload_finished_from_the_live_version() {
        let (live, preload) = (branch("7.2.0", &[]), branch("7.3.0", &["7.2.0"]));
        let on_live = Some(version("7.2.0"));
        let staged = record("7.3.0", "7.2.0", &["game"]);

        let source = early_source(on_live, Some(&staged), &live, &preload);
        assert_eq!(source.ok(), Some(version("7.2.0")), "finished");

        for staged in [None, Some(record("7.2.5", "7.2.0", &[]))] {
            let refused = early_source(on_live, staged.as_ref(), &live, &preload);
            assert!(
                matches!(refused, Err(JobError::NotPreloaded { version }) if version == preload.tag),
                "{staged:?}: {refused:?}"
            );
        }

        let other_source = record("7.3.0", "7.1.0", &["game"]);
        let refused = early_source(on_live, Some(&other_source), &live, &preload);
        assert!(
            matches!(refused, Err(JobError::NotPreloaded { .. })),
            "{refused:?}"
        );

        let behind = early_source(Some(version("7.1.0")), Some(&staged), &live, &preload);
        assert!(
            matches!(behind, Err(JobError::UpdateFirst { .. })),
            "{behind:?}"
        );
    }

    #[test]
    fn a_preload_starts_only_from_the_live_version() {
        let (live, preload) = (branch("7.2.0", &[]), branch("7.3.0", &["7.2.0"]));
        let source = preload_source(Some(version("7.2.0")), &live, &preload);
        assert_eq!(source.ok(), Some(version("7.2.0")), "on live");

        for installed in [Some(version("7.1.0")), None] {
            let refused = preload_source(installed, &live, &preload);
            assert!(
                matches!(refused, Err(JobError::UpdateFirst { .. })),
                "{refused:?}"
            );
        }

        let unpatchable = preload_source(Some(version("7.2.0")), &live, &branch("7.3.0", &[]));
        assert!(
            matches!(unpatchable, Err(JobError::NotPatchable { .. })),
            "{unpatchable:?}"
        );
    }
}
