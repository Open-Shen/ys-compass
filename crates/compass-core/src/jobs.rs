//! Install, update, preload and repair jobs over fischl, one at a time per install.

use std::collections::HashSet;
use std::io;
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use fischl::FischlError;
use fischl::engine::{Phase, Progress};
use fischl::games::sophon::Sophon;
use fischl::games::{FailedChunk, GameDownloadOptions, GameDownloader, Operation};
use tokio::sync::watch;

use crate::game::{
    GameError, Hold, Install, StagedPreload, UpdatePlan, Version, VoicePack, check_space,
    select_manifests, update_plan,
};
use crate::hyp::{Branch, BuildManifest, HypClient, HypError, PatchManifest};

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
    Fischl(FischlError),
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
    Update {
        keep_files: Vec<String>,
    },
    Preload,
    Repair {
        keep_files: Vec<String>,
    },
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

/// The latest state of a job; bytes and speeds are for the current manifest.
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

/// The right to run one job on an install; dropping it frees the install.
#[derive(Debug)]
pub struct JobSlot {
    install: Install,
    busy: Busy,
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
    ) -> Result<(), JobError> {
        let install = &self.install;
        let executable = install.region().executable();
        let running =
            tokio::task::spawn_blocking(move || fischl::utils::is_process_running(executable));
        if running.await? {
            return Err(JobError::GameRunning);
        }

        let checked = install.clone();
        let fresh = matches!(job, Job::Install { .. });
        tokio::task::spawn_blocking(move || {
            if fresh {
                checked.check_target()
            } else {
                checked.check()
            }
        })
        .await??;

        progress.send_replace(JobProgress::default());
        let branches = client.branches(install.region()).await?;
        let run = Run { install, client, progress, cancel };
        match job {
            Job::Install { voice_packs } => run.install(&branches.main, &voice_packs).await,
            Job::Update { keep_files } => run.update(&branches.main, &keep_files).await,
            Job::Preload => run.preload(branches.pre_download.as_ref()).await,
            Job::Repair { keep_files } => run.repair(&branches.main, &keep_files).await,
        }
    }
}

struct Run<'a> {
    install: &'a Install,
    client: &'a HypClient,
    progress: &'a watch::Sender<JobProgress>,
    cancel: Arc<AtomicBool>,
}

impl Run<'_> {
    async fn install(&self, live: &Branch, packs: &[VoicePack]) -> Result<(), JobError> {
        let build = self.client.build(self.install.region(), live, None).await?;
        let manifests = select_manifests(&build.manifests, packs)?;
        let needed = manifests
            .iter()
            .map(|manifest| manifest.stats.uncompressed_size)
            .fold(0, u64::saturating_add);
        check_space(self.install.folder(), needed)?;

        let options = self.options();
        let runs = manifests
            .iter()
            .map(|manifest| (build_sophon(manifest, build.tag), options.clone()))
            .collect();

        self.run_manifests(runs, Operation::Download).await?;

        self.finish(JobPhase::Finishing);
        self.install.write_voice_packs(packs)?;
        self.install.write_version(&build.tag)?;

        Ok(())
    }

    async fn update(&self, live: &Branch, keep_files: &[String]) -> Result<(), JobError> {
        let installed = self.install.installed_version()?;
        match update_plan(installed.as_ref(), live, Hold::Off) {
            UpdatePlan::UpToDate | UpdatePlan::Held => Ok(()),
            UpdatePlan::Patch { from } => self.patch(live, from).await,
            UpdatePlan::Repair => self.repair(live, keep_files).await,
        }
    }

    async fn patch(&self, live: &Branch, from: Version) -> Result<(), JobError> {
        let patch = self.client.patch_build(self.install.region(), live).await?;
        let packs = self.install.voice_packs()?;
        let mut manifests = select_manifests(&patch.manifests, &packs)?;
        let staged = self
            .install
            .staged_preload()
            .filter(|staged| staged.tag == patch.tag && staged.from == from);
        let preloaded = |manifest: &PatchManifest| {
            staged
                .as_ref()
                .is_some_and(|staged| staged.categories.contains(&manifest.matching_field))
        };

        // Preloaded first: fischl deletes `.patching` after any patch that isn't `preloaded`.
        manifests.sort_by_key(|manifest| !preloaded(manifest));

        // Without a preload, the diff blobs and the patched files sit on disk together.
        let needed = manifests
            .iter()
            .filter_map(|manifest| {
                let size = manifest.stats.get(&from)?.uncompressed_size;
                Some(if preloaded(manifest) {
                    size
                } else {
                    size.saturating_mul(2)
                })
            })
            .fold(0, u64::saturating_add);
        check_space(self.install.folder(), needed)?;

        let runs = manifests
            .iter()
            .map(|manifest| {
                let options =
                    GameDownloadOptions { preloaded: preloaded(manifest), ..self.options() };
                (patch_sophon(manifest, from), options)
            })
            .collect();

        self.install.mark_patching()?;
        self.run_manifests(runs, Operation::Patch).await?;

        self.finish(JobPhase::Finishing);
        if staged.is_some() {
            remove_dir_if_present(self.install.folder().join(PATCHING)).await?;
        }

        self.install.write_version(&patch.tag)?;
        self.install.clear_patching_mark()?;

        Ok(())
    }

    async fn preload(&self, preload: Option<&Branch>) -> Result<(), JobError> {
        let preload = preload.ok_or(JobError::NoPreload)?;
        let installed = self.install.installed_version()?;
        let Some(from) = installed.filter(|version| preload.diff_tags.contains(version)) else {
            return Err(JobError::NotPatchable { installed, target: preload.tag });
        };

        let patch = self
            .client
            .patch_build(self.install.region(), preload)
            .await?;
        let packs = self.install.voice_packs()?;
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
        let categories = manifests
            .iter()
            .map(|manifest| manifest.matching_field.clone())
            .collect();
        self.install
            .write_staged_preload(&StagedPreload { tag: patch.tag, from, categories })?;

        Ok(())
    }

    async fn repair(&self, live: &Branch, extra_keep: &[String]) -> Result<(), JobError> {
        let build = self.client.build(self.install.region(), live, None).await?;
        let packs = self.install.voice_packs()?;
        let manifests = select_manifests(&build.manifests, &packs)?;

        let install = self.install.clone();
        let extra_keep = extra_keep.to_vec();
        let (present, keep) = tokio::task::spawn_blocking(move || {
            Ok::<_, GameError>((install.size_on_disk()?, install.keep_files(&extra_keep)?))
        })
        .await??;

        let total = manifests
            .iter()
            .map(|manifest| manifest.stats.uncompressed_size)
            .fold(0, u64::saturating_add);
        check_space(self.install.folder(), total.saturating_sub(present))?;

        // One set across every manifest, or each repair would prune the others' files.
        let shared = Arc::new(Mutex::new(keep));
        let options = GameDownloadOptions {
            keep_files: Some(Arc::clone(&shared)),
            ..self.options()
        };
        let runs = manifests
            .iter()
            .map(|manifest| (build_sophon(manifest, build.tag), options.clone()))
            .collect();

        self.run_manifests(runs, Operation::Repair).await?;

        self.finish(JobPhase::Finishing);
        let keep = shared
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        let removed = fischl::utils::prune_unlisted(self.install.folder(), &keep).await?;
        tracing::info!(
            "repair pruned {} files outside the manifests",
            removed.len()
        );
        self.install.write_version(&build.tag)?;
        self.install.clear_patching_mark()?;
        if self
            .install
            .staged_preload()
            .is_some_and(|staged| staged.tag <= build.tag)
        {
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

    async fn run_manifests(
        &self,
        runs: Vec<(Sophon, GameDownloadOptions)>,
        operation: Operation,
    ) -> Result<(), JobError> {
        let manifests = runs.len();
        for (index, (sophon, options)) in runs.into_iter().enumerate() {
            let sender = self.progress.clone();
            let manifest = index + 1;
            let downloader = GameDownloader::new(options).on_progress(move |progress| {
                sender.send_replace(job_progress(progress, manifest, manifests));
            });

            let failed = downloader.run(operation, &sophon).await?;
            if !failed.is_empty() {
                let first = failed
                    .first()
                    .map(|chunk| format!("{}: {}", chunk.file_name, chunk.error));
                return Err(JobError::ChunksFailed { first, failed });
            }
        }

        Ok(())
    }

    fn finish(&self, phase: JobPhase) {
        self.progress.send_modify(|progress| progress.phase = phase);
    }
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
    use super::*;
    use crate::hyp::Region;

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
}
