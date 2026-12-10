//! The play cluster's state and the job progress figures, free of GPUI so they're testable.

use std::time::Duration;

use compass_core::game::{GameError, Hold, UpdatePlan, Version, update_plan};
use compass_core::hyp::GameBranches;
use compass_core::jobs::{JobError, JobPhase, JobProgress};

use crate::i18n::{t, tf};

const BYTES_PER_TENTH_GB: u64 = 100_000_000;
const BYTES_PER_TENTH_MB: u64 = 100_000;

/// What the install's folder holds, as last read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Disk {
    Checking,
    /// The folder is gone, or it's no longer a game folder.
    Missing,
    /// Nothing installed yet.
    Empty,
    Installed {
        version: Option<Version>,
        /// The target of a finished preload staged in the folder.
        preloaded: Option<Version>,
    },
}

#[derive(Clone, Copy, Debug)]
pub(crate) enum Live<'a> {
    Loading,
    Failed,
    Known(&'a GameBranches),
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct PlayInput<'a> {
    pub(crate) disk: &'a Disk,
    pub(crate) live: Live<'a>,
    pub(crate) activity: Activity,
    pub(crate) hold: Hold,
    /// Linux only: Play needs a runner first.
    pub(crate) runner_missing: bool,
}

/// What the install is busy with, the one that wins when several are true.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Activity {
    Idle,
    /// The game is starting or running.
    Playing,
    Job,
    /// The folder is being deleted.
    Removing,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PlayState {
    Checking,
    Missing,
    /// `available` is false until the live build is known.
    Install {
        available: bool,
    },
    Update,
    Play {
        preload: Option<Version>,
    },
    NeedsRunner,
    Running,
    Job,
    Removing,
}

pub(crate) fn play_state(input: &PlayInput<'_>) -> PlayState {
    match input.activity {
        Activity::Removing => return PlayState::Removing,
        Activity::Job => return PlayState::Job,
        Activity::Playing => return PlayState::Running,
        Activity::Idle => {}
    }

    let (version, preloaded) = match input.disk {
        Disk::Checking => return PlayState::Checking,
        Disk::Missing => return PlayState::Missing,
        Disk::Empty => {
            let available = matches!(input.live, Live::Known(_));
            return PlayState::Install { available };
        }
        Disk::Installed { version, preloaded } => (version.as_ref(), *preloaded),
    };

    let Live::Known(branches) = input.live else {
        return playable(input, None);
    };

    match update_plan(version, &branches.main, input.hold) {
        UpdatePlan::Patch { .. } | UpdatePlan::Repair => PlayState::Update,
        UpdatePlan::Held => playable(input, None),
        UpdatePlan::UpToDate => {
            let offered = branches.pre_download.as_ref().map(|branch| branch.tag);
            let preload = offered.filter(|tag| preloaded != Some(*tag) && version < Some(tag));
            playable(input, preload)
        }
    }
}

fn playable(input: &PlayInput<'_>, preload: Option<Version>) -> PlayState {
    if input.runner_missing {
        return PlayState::NeedsRunner;
    }

    PlayState::Play { preload }
}

/// The byte counts and speed of the phase a job is in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Figures {
    pub(crate) current: u64,
    pub(crate) total: u64,
    pub(crate) bytes_per_second: u64,
}

impl Figures {
    pub(crate) fn of(progress: &JobProgress) -> Self {
        match progress.phase {
            JobPhase::Downloading => Self {
                current: progress.download_current,
                total: progress.download_total,
                bytes_per_second: progress.net_bytes_per_second,
            },
            _ => Self {
                current: progress.install_current,
                total: progress.install_total,
                bytes_per_second: progress.disk_bytes_per_second,
            },
        }
    }

    pub(crate) fn percent(&self) -> f32 {
        percent(self.current, self.total)
    }

    pub(crate) fn remaining(&self) -> Option<Duration> {
        if self.bytes_per_second == 0 || self.total == 0 {
            return None;
        }

        let left = self.total.saturating_sub(self.current);
        Some(Duration::from_secs(left.div_ceil(self.bytes_per_second)))
    }
}

/// 0 to 100 in tenths, for Kit's `Progress`.
pub(crate) fn percent(current: u64, total: u64) -> f32 {
    if total == 0 {
        return 0.;
    }

    let permille = u128::from(current.min(total)) * 1000 / u128::from(total);
    f32::from(u16::try_from(permille).unwrap_or(1000)) / 10.
}

/// Decimal gigabytes with one place: `12.4`.
pub(crate) fn gigabytes(bytes: u64) -> String {
    tenths(bytes, BYTES_PER_TENTH_GB)
}

pub(crate) fn megabytes_per_second(bytes_per_second: u64) -> String {
    tenths(bytes_per_second, BYTES_PER_TENTH_MB)
}

/// `bytes` in units of ten `tenth`s, rounded to one place.
fn tenths(bytes: u64, tenth: u64) -> String {
    let tenths = bytes.saturating_add(tenth / 2) / tenth;

    format!("{}.{}", tenths / 10, tenths % 10)
}

/// `1 h 4 min left`, `3 min left` or `under a minute left`.
pub(crate) fn remaining_text(remaining: Duration) -> String {
    if remaining.as_secs() < 60 {
        return t("job.eta_under_minute");
    }

    let minutes = remaining.as_secs().div_ceil(60);
    match (minutes / 60, minutes % 60) {
        (0, minutes) => tf("job.eta_minutes", &[("minutes", &minutes)]),
        (hours, minutes) => tf("job.eta_hours", &[("hours", &hours), ("minutes", &minutes)]),
    }
}

pub(crate) fn phase_text(phase: JobPhase) -> String {
    match phase {
        JobPhase::Preparing | JobPhase::Idle => t("job.phase_preparing"),
        JobPhase::Verifying => t("job.phase_verifying"),
        JobPhase::Downloading => t("job.phase_downloading"),
        JobPhase::Installing => t("job.phase_installing"),
        JobPhase::Validating => t("job.phase_validating"),
        JobPhase::Moving => t("job.phase_moving"),
        JobPhase::Finishing => t("job.phase_finishing"),
    }
}

/// A failed job as a sentence that says what to do next.
pub(crate) fn job_error_text(error: &JobError) -> String {
    match error {
        JobError::Busy => t("job.error_busy"),
        JobError::GameRunning => t("job.error_game_running"),
        JobError::NoPreload => t("job.error_no_preload"),
        JobError::UpdateFirst { live } => tf("job.error_update_first", &[("version", live)]),
        JobError::Cancelled => t("job.cancelled"),
        JobError::Game(error) => game_error_text(error),
        other => tf("job.error_other", &[("error", other)]),
    }
}

/// A refused or failed folder operation as a sentence that says what to do next.
pub(crate) fn game_error_text(error: &GameError) -> String {
    match error {
        GameError::NotWritable(folder) => {
            tf("job.error_not_writable", &[("folder", &folder.display())])
        }
        GameError::NoSpace { needed, available } => tf(
            "job.error_no_space",
            &[
                ("needed", &gigabytes(*needed)),
                ("available", &gigabytes(*available)),
            ],
        ),
        GameError::Link(path) => tf("job.error_link", &[("path", &path.display())]),
        GameError::LinkedFolder(path) => {
            tf("job.error_linked_folder", &[("path", &path.display())])
        }
        GameError::NotEmpty(folder) => tf("job.error_not_empty", &[("folder", &folder.display())]),
        GameError::NotAGameFolder(folder) => {
            tf("job.error_not_a_game", &[("folder", &folder.display())])
        }
        other => tf("job.error_other", &[("error", other)]),
    }
}

#[cfg(test)]
mod tests {
    use compass_core::hyp::{Branch, GameRef};

    use super::*;

    fn version(text: &str) -> Version {
        text.parse().expect("test versions are well formed")
    }

    fn branch(tag: &str, diff_tags: &[&str]) -> Branch {
        Branch {
            package_id: String::new(),
            branch: "main".to_owned(),
            password: String::new(),
            tag: version(tag),
            diff_tags: diff_tags.iter().map(|tag| version(tag)).collect(),
            categories: Vec::new(),
        }
    }

    fn branches(preload: Option<&str>) -> GameBranches {
        GameBranches {
            game: GameRef { id: String::new() },
            main: branch("7.2.0", &["7.1.0"]),
            pre_download: preload.map(|tag| branch(tag, &["7.2.0"])),
        }
    }

    fn installed(text: &str) -> Disk {
        Disk::Installed { version: Some(version(text)), preloaded: None }
    }

    fn input<'a>(disk: &'a Disk, live: Live<'a>) -> PlayInput<'a> {
        PlayInput {
            disk,
            live,
            activity: Activity::Idle,
            hold: Hold::Off,
            runner_missing: false,
        }
    }

    #[test]
    fn an_empty_folder_offers_install_once_the_live_build_is_known() {
        let live = branches(None);

        assert_eq!(
            play_state(&input(&Disk::Empty, Live::Known(&live))),
            PlayState::Install { available: true },
            "online"
        );
        assert_eq!(
            play_state(&input(&Disk::Empty, Live::Failed)),
            PlayState::Install { available: false },
            "offline"
        );
    }

    #[test]
    fn an_older_or_unknown_version_offers_update_and_a_live_one_plays() {
        let live = branches(None);
        let unknown = Disk::Installed { version: None, preloaded: None };

        assert_eq!(
            play_state(&input(&installed("7.1.0"), Live::Known(&live))),
            PlayState::Update,
            "patchable"
        );
        assert_eq!(
            play_state(&input(&installed("6.0.0"), Live::Known(&live))),
            PlayState::Update,
            "too old, repairs"
        );
        assert_eq!(
            play_state(&input(&unknown, Live::Known(&live))),
            PlayState::Update,
            "unknown version"
        );
        assert_eq!(
            play_state(&input(&installed("7.2.0"), Live::Known(&live))),
            PlayState::Play { preload: None },
            "current"
        );
    }

    #[test]
    fn an_installed_game_still_plays_without_the_live_build() {
        for live in [Live::Loading, Live::Failed] {
            assert_eq!(
                play_state(&input(&installed("7.1.0"), live)),
                PlayState::Play { preload: None },
                "{live:?}"
            );
        }
    }

    #[test]
    fn a_preload_is_offered_only_on_the_live_version_until_it_is_staged() {
        let live = branches(Some("7.3.0"));
        let staged = Disk::Installed {
            version: Some(version("7.2.0")),
            preloaded: Some(version("7.3.0")),
        };

        assert_eq!(
            play_state(&input(&installed("7.2.0"), Live::Known(&live))),
            PlayState::Play { preload: Some(version("7.3.0")) },
            "offered"
        );
        assert_eq!(
            play_state(&input(&staged, Live::Known(&live))),
            PlayState::Play { preload: None },
            "already staged"
        );
        assert_eq!(
            play_state(&input(&installed("7.1.0"), Live::Known(&live))),
            PlayState::Update,
            "behind live, update first"
        );
    }

    #[test]
    fn a_hold_plays_instead_of_updating() {
        let live = branches(Some("7.3.0"));
        let disk = installed("7.1.0");
        let held = PlayInput { hold: Hold::On, ..input(&disk, Live::Known(&live)) };

        assert_eq!(play_state(&held), PlayState::Play { preload: None }, "held");
    }

    #[test]
    fn a_job_or_a_running_game_takes_the_play_button() {
        let live = branches(None);
        let disk = installed("7.1.0");
        let running = PlayInput {
            activity: Activity::Playing,
            ..input(&disk, Live::Known(&live))
        };
        let job = PlayInput { activity: Activity::Job, ..running };

        assert_eq!(play_state(&running), PlayState::Running, "game running");
        assert_eq!(play_state(&job), PlayState::Job, "job");
    }

    #[test]
    fn a_missing_runner_blocks_play_but_not_update() {
        let live = branches(None);
        let current = installed("7.2.0");
        let behind = installed("7.1.0");
        let no_runner = |disk| PlayInput {
            runner_missing: true,
            ..input(disk, Live::Known(&live))
        };

        assert_eq!(
            play_state(&no_runner(&current)),
            PlayState::NeedsRunner,
            "play"
        );
        assert_eq!(play_state(&no_runner(&behind)), PlayState::Update, "update");
    }

    #[test]
    fn a_folder_being_deleted_offers_nothing_else() {
        let live = branches(None);
        let current = installed("7.2.0");
        let removing = PlayInput {
            activity: Activity::Removing,
            ..input(&current, Live::Known(&live))
        };

        assert_eq!(play_state(&removing), PlayState::Removing);
    }

    #[test]
    fn a_missing_or_unread_folder_never_offers_play() {
        let live = branches(None);

        assert_eq!(
            play_state(&input(&Disk::Missing, Live::Known(&live))),
            PlayState::Missing,
            "missing"
        );
        assert_eq!(
            play_state(&input(&Disk::Checking, Live::Known(&live))),
            PlayState::Checking,
            "checking"
        );
    }

    #[test]
    fn figures_follow_the_phase_and_estimate_the_time_left() {
        let progress = JobProgress {
            phase: JobPhase::Downloading,
            download_current: 25_000_000_000,
            download_total: 100_000_000_000,
            install_current: 1,
            install_total: 2,
            net_bytes_per_second: 50_000_000,
            disk_bytes_per_second: 1,
            manifest: 1,
            manifests: 2,
        };
        let installing = JobProgress { phase: JobPhase::Installing, ..progress };

        let figures = Figures::of(&progress);

        assert!((figures.percent() - 25.).abs() < 0.01, "25%");
        assert_eq!(
            figures.remaining(),
            Some(Duration::from_mins(25)),
            "75 GB at 50 MB/s"
        );
        assert_eq!(Figures::of(&installing).total, 2, "install bytes");
        assert_eq!(
            Figures { current: 0, total: 0, bytes_per_second: 0 }.percent(),
            0.,
            "no total yet"
        );
    }

    #[test]
    fn sizes_and_times_read_the_way_the_play_cluster_shows_them() {
        assert_eq!(gigabytes(12_449_000_000), "12.4", "one decimal");
        assert_eq!(gigabytes(78_000_000_000), "78.0", "keeps the zero");
        assert_eq!(megabytes_per_second(12_345_678), "12.3", "speed");
        assert_eq!(
            remaining_text(Duration::from_mins(64)),
            "1 h 4 min left",
            "hours"
        );
        assert_eq!(
            remaining_text(Duration::from_secs(170)),
            "3 min left",
            "minutes"
        );
        assert_eq!(
            remaining_text(Duration::from_secs(20)),
            "Under a minute left",
            "seconds"
        );
    }
}
