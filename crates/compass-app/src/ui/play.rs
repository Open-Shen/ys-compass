//! The play cluster's state and the job progress figures, free of GPUI so they're testable.

use std::time::Duration;

use compass_core::game::{Hold, PatchRecord, UpdatePlan, Version, update_plan};
use compass_core::hyp::GameBranches;
use compass_core::jobs::{JobPhase, JobProgress, resumable};
use compass_core::openshen::ServerMode;

use crate::games::{Activity, JobKind};
use crate::i18n::{self, t, tf};

const SECS_PER_MINUTE: u64 = 60;
const MINUTES_PER_HOUR: u64 = 60;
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
        /// The patch an interrupted update left behind.
        unfinished: Option<PatchRecord>,
        /// `config.ini`'s version, even mid-patch.
        written: Option<Version>,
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
    /// `None` when a newer launcher saved a mode this one doesn't know.
    pub(crate) server_mode: Option<ServerMode>,
    /// Linux only: Play needs a runner first.
    pub(crate) runner_missing: bool,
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
    /// An update that picks up the patch it was interrupted in.
    Resume,
    Play {
        preload: Option<Version>,
    },
    /// An early install of the preload, which official servers refuse until it's out.
    Unreleased {
        version: Version,
    },
    NeedsRunner,
    Running,
    /// What the last launch left in the folder is being put back.
    Settling,
    Job,
    Removing,
}

pub(crate) fn play_state(input: &PlayInput<'_>) -> PlayState {
    match input.activity {
        Activity::Removing => return PlayState::Removing,
        Activity::Job => return PlayState::Job,
        Activity::Playing => return PlayState::Running,
        Activity::Settling => return PlayState::Settling,
        Activity::Idle => {}
    }

    let (version, preloaded, unfinished, written) = match input.disk {
        Disk::Checking => return PlayState::Checking,
        Disk::Missing => return PlayState::Missing,
        Disk::Empty => {
            let available = matches!(input.live, Live::Known(_));
            return PlayState::Install { available };
        }
        Disk::Installed { version, preloaded, unfinished, written } => {
            (version.as_ref(), *preloaded, unfinished, *written)
        }
    };

    let Live::Known(branches) = input.live else {
        return playable(input, None);
    };

    let official = input.server_mode == Some(ServerMode::Official);
    if let Some(&version) = version.filter(|version| official && **version > branches.main.tag) {
        return PlayState::Unreleased { version };
    }

    match update_plan(version, &branches.main, input.hold) {
        UpdatePlan::Patch { .. } | UpdatePlan::Repair => {
            let preload = branches.pre_download.as_ref();
            if resumable(unfinished.clone(), written, &branches.main, preload).is_some() {
                PlayState::Resume
            } else {
                PlayState::Update
            }
        }
        UpdatePlan::Held => playable(input, None),
        UpdatePlan::UpToDate => {
            let offered = branches.pre_download.as_ref().map(|branch| branch.tag);
            let preload = offered.filter(|tag| preloaded != Some(*tag) && version < Some(tag));
            playable(input, preload)
        }
    }
}

/// The finished preload Quick Settings offers to install before its version is out.
pub(crate) fn early_preload(input: &PlayInput<'_>) -> Option<Version> {
    if input.hold == Hold::On {
        return None;
    }

    if !matches!(
        play_state(input),
        PlayState::Play { .. } | PlayState::NeedsRunner
    ) {
        return None;
    }

    let (Disk::Installed { version, preloaded, .. }, Live::Known(branches)) =
        (input.disk, input.live)
    else {
        return None;
    };

    let staged = branches
        .pre_download
        .as_ref()
        .map(|preload| preload.tag)
        .filter(|tag| *preloaded == Some(*tag))?;

    (*version == Some(branches.main.tag)).then_some(staged)
}

/// Can a failed job run again from this state?
pub(crate) fn offers_retry(kind: JobKind, state: PlayState) -> bool {
    if kind == JobKind::ApplyPreload {
        return false;
    }

    matches!(
        state,
        PlayState::Install { available: true }
            | PlayState::Update
            | PlayState::Resume
            | PlayState::Play { .. }
            | PlayState::NeedsRunner
            | PlayState::Unreleased { .. }
    )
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
    i18n::tenths(bytes.saturating_add(tenth / 2) / tenth)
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

/// Whole hours and the minutes past them, as the playtime pill shows `{hours}h {minutes}m`.
pub(crate) fn hours_and_minutes(secs: u64) -> (u64, u64) {
    let minutes = secs / SECS_PER_MINUTE;
    (minutes / MINUTES_PER_HOUR, minutes % MINUTES_PER_HOUR)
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

/// What Home's opening focus does with Start in this state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum OpeningFocus {
    Take,
    Wait,
    Drop,
}

/// Only a game start takes it, so a stray Enter can't begin a download.
pub(crate) fn opening_focus(state: PlayState) -> OpeningFocus {
    match state {
        PlayState::Play { .. } => OpeningFocus::Take,
        PlayState::Checking | PlayState::Settling => OpeningFocus::Wait,
        _ => OpeningFocus::Drop,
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
        Disk::Installed {
            version: Some(version(text)),
            preloaded: None,
            unfinished: None,
            written: Some(version(text)),
        }
    }

    /// Mid-patch from 7.1.0 to `tag`, so `config.ini` still says 7.1.0.
    fn interrupted(tag: &str) -> Disk {
        let record = PatchRecord {
            tag: version(tag),
            from: version("7.1.0"),
            manifests: vec!["game".to_owned()],
        };

        Disk::Installed {
            version: None,
            preloaded: None,
            unfinished: Some(record),
            written: Some(version("7.1.0")),
        }
    }

    fn input<'a>(disk: &'a Disk, live: Live<'a>) -> PlayInput<'a> {
        PlayInput {
            disk,
            live,
            activity: Activity::Idle,
            hold: Hold::Off,
            server_mode: Some(ServerMode::Official),
            runner_missing: false,
        }
    }

    /// On the live 7.2.0 with the 7.3.0 preload finished.
    fn preloaded() -> Disk {
        Disk::Installed {
            version: Some(version("7.2.0")),
            preloaded: Some(version("7.3.0")),
            unfinished: None,
            written: Some(version("7.2.0")),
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
        let unknown = Disk::Installed {
            version: None,
            preloaded: None,
            unfinished: None,
            written: None,
        };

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
    fn an_update_interrupted_on_the_way_to_the_live_version_offers_resume() {
        let live = branches(None);

        assert_eq!(
            play_state(&input(&interrupted("7.2.0"), Live::Known(&live))),
            PlayState::Resume,
            "same patch"
        );
        assert_eq!(
            play_state(&input(&interrupted("7.1.5"), Live::Known(&live))),
            PlayState::Update,
            "live moved on"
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
            unfinished: None,
            written: Some(version("7.2.0")),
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
    fn an_early_install_blocks_play_on_official_until_its_version_is_out() {
        let early = installed("7.3.0");
        let before = branches(Some("7.3.0"));
        let out = GameBranches {
            main: branch("7.3.0", &["7.2.0"]),
            ..branches(None)
        };
        let hosted = PlayInput {
            server_mode: Some(ServerMode::Hosted),
            ..input(&early, Live::Known(&before))
        };
        let offline = PlayInput {
            server_mode: Some(ServerMode::Offline),
            ..input(&early, Live::Known(&before))
        };
        let local = PlayInput {
            server_mode: Some(ServerMode::LocalServer),
            ..input(&early, Live::Known(&before))
        };
        let unknown = PlayInput {
            server_mode: None,
            ..input(&early, Live::Known(&before))
        };
        let held = PlayInput {
            hold: Hold::On,
            ..input(&early, Live::Known(&before))
        };

        assert_eq!(
            play_state(&input(&early, Live::Known(&before))),
            PlayState::Unreleased { version: version("7.3.0") },
            "official"
        );
        assert_eq!(
            play_state(&held),
            PlayState::Unreleased { version: version("7.3.0") },
            "held"
        );
        assert_eq!(
            play_state(&hosted),
            PlayState::Play { preload: None },
            "hosted"
        );
        assert_eq!(
            play_state(&offline),
            PlayState::Play { preload: None },
            "offline"
        );
        assert_eq!(
            play_state(&local),
            PlayState::Play { preload: None },
            "local server"
        );
        assert_eq!(
            play_state(&unknown),
            PlayState::Play { preload: None },
            "unknown mode"
        );
        assert_eq!(
            play_state(&input(&early, Live::Known(&out))),
            PlayState::Play { preload: None },
            "out, nothing to download"
        );
        assert_eq!(
            play_state(&input(&early, Live::Failed)),
            PlayState::Play { preload: None },
            "live unknown"
        );
    }

    #[test]
    fn a_cancelled_early_install_offers_resume_while_the_preload_is_up() {
        let record = PatchRecord {
            tag: version("7.3.0"),
            from: version("7.2.0"),
            manifests: vec!["game".to_owned()],
        };
        let cancelled = Disk::Installed {
            version: None,
            preloaded: Some(version("7.3.0")),
            unfinished: Some(record),
            written: Some(version("7.2.0")),
        };
        let (preloading, gone) = (branches(Some("7.3.0")), branches(None));

        assert_eq!(
            play_state(&input(&cancelled, Live::Known(&preloading))),
            PlayState::Resume,
            "preload up"
        );
        assert_eq!(
            play_state(&input(&cancelled, Live::Known(&gone))),
            PlayState::Update,
            "preload gone"
        );
    }

    #[test]
    fn an_early_install_is_offered_only_for_a_finished_preload_on_the_live_version() {
        let live = branches(Some("7.3.0"));
        let staged = preloaded();
        let not_staged = installed("7.2.0");
        let older = Disk::Installed {
            version: Some(version("7.2.0")),
            preloaded: Some(version("7.2.5")),
            unfinished: None,
            written: Some(version("7.2.0")),
        };
        let running = PlayInput {
            activity: Activity::Playing,
            ..input(&staged, Live::Known(&live))
        };
        let no_runner = PlayInput {
            runner_missing: true,
            ..input(&staged, Live::Known(&live))
        };
        let held = PlayInput {
            hold: Hold::On,
            ..input(&staged, Live::Known(&live))
        };

        assert_eq!(
            early_preload(&input(&staged, Live::Known(&live))),
            Some(version("7.3.0")),
            "finished"
        );
        assert_eq!(
            early_preload(&no_runner),
            Some(version("7.3.0")),
            "no runner yet"
        );
        assert_eq!(
            early_preload(&input(&not_staged, Live::Known(&live))),
            None,
            "not preloaded"
        );
        assert_eq!(
            early_preload(&input(&older, Live::Known(&live))),
            None,
            "another version staged"
        );
        assert_eq!(early_preload(&running), None, "game running");
        assert_eq!(early_preload(&held), None, "held");
        assert_eq!(
            early_preload(&input(&staged, Live::Loading)),
            None,
            "live unknown"
        );
        assert_eq!(
            early_preload(&input(&staged, Live::Known(&branches(None)))),
            None,
            "preload gone"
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
        let settling = PlayInput { activity: Activity::Settling, ..running };

        assert_eq!(play_state(&running), PlayState::Running, "game running");
        assert_eq!(play_state(&job), PlayState::Job, "job");
        assert_eq!(
            play_state(&settling),
            PlayState::Settling,
            "files going back"
        );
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
    fn retry_is_offered_only_where_a_job_could_start() {
        let offered = [
            PlayState::Install { available: true },
            PlayState::Update,
            PlayState::Resume,
            PlayState::Play { preload: None },
            PlayState::NeedsRunner,
            PlayState::Unreleased { version: version("7.3.0") },
        ];
        let refused = [
            PlayState::Checking,
            PlayState::Missing,
            PlayState::Install { available: false },
            PlayState::Running,
            PlayState::Settling,
            PlayState::Job,
            PlayState::Removing,
        ];

        for state in offered {
            assert!(offers_retry(JobKind::Update, state), "{state:?}");
        }
        for state in refused {
            assert!(!offers_retry(JobKind::Update, state), "{state:?}");
        }
        assert!(!offers_retry(
            JobKind::ApplyPreload,
            PlayState::Play { preload: None }
        ));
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
    fn playtime_rounds_down_to_whole_minutes() {
        assert_eq!(hours_and_minutes(0), (0, 0), "never played");
        assert_eq!(hours_and_minutes(59), (0, 0), "under a minute");
        assert_eq!(hours_and_minutes(4_920), (1, 22), "1h 22m");
        assert_eq!(hours_and_minutes(360_000), (100, 0), "past a hundred hours");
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

    #[test]
    fn opening_focus_lands_only_on_a_game_start() {
        let play = PlayState::Play { preload: None };
        assert_eq!(opening_focus(play), OpeningFocus::Take);
        for state in [PlayState::Checking, PlayState::Settling] {
            assert_eq!(opening_focus(state), OpeningFocus::Wait, "{state:?}");
        }
        for state in [
            PlayState::Update,
            PlayState::Resume,
            PlayState::Install { available: true },
            PlayState::Missing,
            PlayState::NeedsRunner,
            PlayState::Unreleased { version: version("7.3.0") },
            PlayState::Running,
            PlayState::Job,
            PlayState::Removing,
        ] {
            assert_eq!(opening_focus(state), OpeningFocus::Drop, "{state:?}");
        }
    }
}
