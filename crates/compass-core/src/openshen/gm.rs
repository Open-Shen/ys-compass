//! The GM panel, `gm_overlay.dll`, from autopatch's `gm` stream.

use std::ops::ControlFlow;
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock};
use std::time::{Duration, Instant};
use std::{fs, io};

use open_shen_install::config::{DEFAULT_AUTOPATCH, LATEST};
use open_shen_install::net::{self, Download, Manifest, Release};
use tokio::sync::{Mutex, watch};
use tokio::task::JoinError;
use tracing::{info, warn};

use super::autopatch::{self, AutopatchError};
use super::update::{self, Verdict};
use crate::game::Version;
use crate::hyp::Region;

const GM_DIR: &str = "gm";
const GM_FILE: &str = "gm_overlay.dll";
/// One sha256 per line, of every panel `fetch` downloaded.
const FETCHED: &str = "fetched.sha256";
const LAUNCH_DIR: &str = "launch";
/// How long a launch with no kept panel waits for one before starting without it.
const LAUNCH_WAIT: Duration = Duration::from_secs(15);

/// Two fetches at once would write one `.part` file between them.
static FETCHING: LazyLock<Arc<Mutex<()>>> = LazyLock::new(Arc::default);

#[derive(Debug, thiserror::Error)]
pub enum GmError {
    #[error("GM panel manifest: {0}")]
    Request(#[from] ureq::Error),
    #[error("GM panel manifest: {0}")]
    Parse(#[from] serde_json::Error),
    #[error("GM panel manifest has schema {0}, not 1")]
    Schema(u32),
    #[error("GM panel manifest lists no release {0}")]
    NoRelease(String),
    #[error(transparent)]
    Autopatch(#[from] AutopatchError),
}

impl GmError {
    /// Did a progress callback stop the download?
    pub fn is_cancelled(&self) -> bool {
        matches!(
            self,
            Self::Autopatch(AutopatchError::Install(error))
                if matches!(**error, open_shen_install::Error::Cancelled)
        )
    }
}

pub fn gm_file(data_dir: &Path) -> PathBuf {
    data_dir.join(GM_DIR).join(GM_FILE)
}

/// Where the kept panel came from, which decides the game versions `fits` trusts it on.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Panel {
    /// Downloaded by Compass after 0.1.2, or none kept.
    #[default]
    Release,
    /// Placed by hand.
    Manual,
    /// Downloaded by Compass, from 0.1.2 or older: built for the 7.2 client alone.
    Legacy,
}

/// The sha256 of autopatch's 0.1.0, 0.1.1 and 0.1.2 panels, the ones 7.3 can't load.
const LEGACY: [&str; 3] = [
    "519bb1b0e2a87d180093ff740cdbe5adbe8c45404f1d0e684d5809a157789ec9",
    "c0f2dd27795276ace4a3afc66d95f07c88fa87a4176dbe4802b63b4fdf5fc908",
    "204b018c46f1dc77ff9b6e015c2f072edff83a3b1b66612277645b7af9caa2bf",
];

/// Autopatch's panels load on the Global 7.2 and 7.3 clients, its legacy ones on 7.2 alone.
pub fn fits(region: Option<&Region>, version: Option<Version>, panel: Panel) -> bool {
    let minor = version
        .filter(|version| version.major == 7)
        .map(|version| version.minor);
    let loads = match panel {
        Panel::Manual => true,
        Panel::Release => matches!(minor, Some(2 | 3)),
        Panel::Legacy => minor == Some(2),
    };

    region == Some(&Region::Global) && loads
}

pub fn kept_panel(data_dir: &Path) -> Panel {
    panel_at(data_dir, &gm_file(data_dir))
}

/// Where the panel at `file` came from: never `Manual` with no record, `Legacy` if unhashable.
pub fn panel_at(data_dir: &Path, file: &Path) -> Panel {
    if matches!(file.try_exists(), Ok(false)) {
        return Panel::Release;
    }
    let Some(sha256) = update::kept_sha256(file) else {
        return Panel::Legacy;
    };

    panel_of(
        &sha256,
        update::read_record(&record_file(data_dir)).as_deref(),
    )
}

fn panel_of(sha256: &str, recorded: Option<&[String]>) -> Panel {
    if LEGACY.contains(&sha256) {
        Panel::Legacy
    } else if recorded.is_some_and(|recorded| !recorded.iter().any(|sha| sha == sha256)) {
        Panel::Manual
    } else {
        Panel::Release
    }
}

/// Starts the GM record if there's none, reading the manifest only when a panel is kept.
pub async fn settle_record(data_dir: &Path) {
    let data = data_dir.to_owned();
    let unsettled = autopatch::blocking(move || {
        let record = record_file(&data);
        if record.exists() {
            return false;
        }
        if gm_file(&data).is_file() {
            return true;
        }

        remember(&record, None);
        false
    });
    if !unsettled.await.unwrap_or(false) {
        return;
    }

    let data = data_dir.to_owned();
    let settled = one_at_a_time(&FETCHING, move || -> Result<(), GmError> {
        // A fetch may have started it while we waited on the lock.
        if record_file(&data).exists() {
            return Ok(());
        }

        let (manifest, latest) = fetch_manifest()?;
        settle(&data, &manifest, &latest);
        Ok(())
    })
    .await
    .unwrap_or_else(|error| Err(AutopatchError::from(error).into()));
    if let Err(error) = settled {
        warn!("can't tell yet whether the kept GM panel was placed by hand: {error}");
    }
}

fn record_file(data_dir: &Path) -> PathBuf {
    data_dir.join(GM_DIR).join(FETCHED)
}

/// No platform or edition key, like the resources stream.
fn manifest_url(base: &str) -> String {
    format!("{}/manifest/gm", base.trim_end_matches('/'))
}

/// Redirects to the release asset; `version` must already pass the manifest's version check.
fn download_url(base: &str, version: &str) -> String {
    format!("{}/gm/{version}", base.trim_end_matches('/'))
}

fn parse_manifest(body: &[u8]) -> Result<Manifest, GmError> {
    let manifest: Manifest = serde_json::from_slice(body)?;
    if manifest.schema != 1 {
        return Err(GmError::Schema(manifest.schema));
    }

    autopatch::check_versions(&manifest)?;

    Ok(manifest)
}

/// What a fetch does with the kept panel.
#[derive(Debug, PartialEq, Eq)]
struct Steps {
    /// Record the kept panel as Compass's, since it predates the record.
    seed: bool,
    /// None with no panel kept.
    verdict: Option<Verdict>,
}

fn steps(
    manifest: &Manifest,
    latest: &Release,
    kept_sha256: Option<&str>,
    recorded: Option<&[String]>,
) -> Steps {
    let Some(kept) = kept_sha256 else {
        return Steps { seed: false, verdict: None };
    };

    // Newest first, so this skips the pre-releases above latest.
    let listed = manifest
        .versions
        .iter()
        .skip_while(|release| release.version != latest.version)
        .any(|release| release.sha256.eq_ignore_ascii_case(kept));
    let seed = recorded.is_none() && listed;
    let seeded = [kept.to_owned()];
    let fetched = if seed {
        &seeded[..]
    } else {
        recorded.unwrap_or_default()
    };

    Steps {
        seed,
        verdict: Some(update::verdict(manifest, latest, kept, Some(fetched))),
    }
}

/// Downloads the latest panel when the kept one isn't it, falling back on a kept one on failure.
pub async fn fetch(
    data_dir: &Path,
    progress: impl FnMut(u64, Option<u64>) -> ControlFlow<()> + Send + 'static,
) -> Result<PathBuf, GmError> {
    let path = gm_file(data_dir);
    let data = data_dir.to_owned();
    let fetched = one_at_a_time(&FETCHING, move || download_latest(&data, progress))
        .await
        .unwrap_or_else(|error| Err(AutopatchError::from(error).into()));

    or_kept(fetched, path)
}

/// Runs `job` off the async threads, holding `lock` until it ends even if the caller gives up.
async fn one_at_a_time<T: Send + 'static>(
    lock: &Arc<Mutex<()>>,
    job: impl FnOnce() -> T + Send + 'static,
) -> Result<T, JoinError> {
    let held = Arc::clone(lock).lock_owned().await;
    autopatch::blocking(move || {
        let _held = held;
        job()
    })
    .await
}

/// Copies the kept panel for one launch, so an update landing mid-launch can't change it.
///
/// With none kept, it waits up to `LAUNCH_WAIT` for one, then gives up.
pub async fn for_launch(
    data_dir: &Path,
    install: &str,
    cancelled: watch::Receiver<bool>,
) -> Option<PathBuf> {
    let (kept, copy) = (gm_file(data_dir), launch_file(data_dir, install));
    if !kept.is_file() {
        let deadline = Instant::now() + LAUNCH_WAIT;
        let stop = move |_, _| {
            if *cancelled.borrow() || Instant::now() >= deadline {
                ControlFlow::Break(())
            } else {
                ControlFlow::Continue(())
            }
        };

        let waited = tokio::time::timeout(LAUNCH_WAIT, fetch(data_dir, stop)).await;
        // Another launch may have finished the download while we waited on the lock.
        if !kept.is_file() {
            match waited {
                Ok(Err(error)) => warn!("starting without the GM panel: {error}"),
                Ok(Ok(_)) | Err(_) => {
                    warn!("starting without the GM panel, it took over {LAUNCH_WAIT:?}");
                }
            }
            return None;
        }
    }

    tokio::task::spawn_blocking(move || copy_for_launch(&kept, &copy))
        .await
        .unwrap_or_else(|error| Err(io::Error::other(error)))
        .inspect_err(|error| warn!("starting without the GM panel, it wasn't copied: {error}"))
        .ok()
}

/// Deletes a launch's copy of the panel, which nothing reads once the launch is over.
pub async fn remove_launch_copy(data_dir: &Path, install: &str) {
    let copy = launch_file(data_dir, install);
    if let Err(error) = tokio::fs::remove_file(&copy).await
        && error.kind() != io::ErrorKind::NotFound
    {
        warn!("couldn't delete {}: {error}", copy.display());
    }
}

fn launch_file(data_dir: &Path, install: &str) -> PathBuf {
    data_dir
        .join(GM_DIR)
        .join(LAUNCH_DIR)
        .join(format!("{install}.dll"))
}

fn copy_for_launch(kept: &Path, copy: &Path) -> io::Result<PathBuf> {
    if let Some(dir) = copy.parent() {
        fs::create_dir_all(dir)?;
    }
    fs::copy(kept, copy)?;

    Ok(copy.to_owned())
}

fn or_kept(fetched: Result<(), GmError>, kept: PathBuf) -> Result<PathBuf, GmError> {
    match fetched {
        Ok(()) => Ok(kept),
        Err(error) if kept.is_file() => {
            warn!("using the kept GM panel, its update failed: {error}");
            Ok(kept)
        }
        Err(error) => Err(error),
    }
}

fn download_latest(
    data_dir: &Path,
    progress: impl FnMut(u64, Option<u64>) -> ControlFlow<()>,
) -> Result<(), GmError> {
    let (manifest, latest) = fetch_manifest()?;
    match settle(data_dir, &manifest, &latest) {
        Some(Verdict::Current) => return Ok(()),
        Some(Verdict::Foreign) => {
            info!("the kept GM panel isn't one Compass downloaded, so it stays");
            return Ok(());
        }
        Some(Verdict::Due(_)) | None => {}
    }

    info!("downloading the GM panel {}", latest.version);
    let planned = Download {
        url: download_url(DEFAULT_AUTOPATCH, &latest.version),
        expect: Some(&latest),
    };
    net::download(&planned, &gm_file(data_dir), progress).map_err(AutopatchError::from)?;
    remember(&record_file(data_dir), Some(&latest.sha256));

    Ok(())
}

/// The manifest's verdict on the kept panel, after starting the record if there's none.
fn settle(data_dir: &Path, manifest: &Manifest, latest: &Release) -> Option<Verdict> {
    let record = record_file(data_dir);
    let kept_sha = update::kept_sha256(&gm_file(data_dir));
    let recorded = update::read_record(&record);
    let steps = steps(manifest, latest, kept_sha.as_deref(), recorded.as_deref());
    if recorded.is_none() {
        remember(&record, kept_sha.as_deref().filter(|_| steps.seed));
    }

    steps.verdict
}

/// Adds a panel to the record once it's in place, or with `None` only creates the record.
fn remember(record: &Path, sha256: Option<&str>) {
    use io::Write as _;

    let appended = record
        .parent()
        .map_or(Ok(()), fs::create_dir_all)
        .and_then(|()| {
            fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(record)
        })
        .and_then(|mut file| match sha256 {
            Some(sha256) => writeln!(file, "{}", sha256.to_ascii_lowercase()),
            None => Ok(()),
        });
    if let Err(error) = appended {
        warn!(
            "can't write the GM panel record {}: {error}",
            record.display()
        );
    }
}

fn fetch_manifest() -> Result<(Manifest, Release), GmError> {
    let body = autopatch::fetch_body(&manifest_url(DEFAULT_AUTOPATCH))?;
    let manifest = parse_manifest(&body)?;
    let latest = manifest
        .release(LATEST)
        .cloned()
        .ok_or_else(|| GmError::NoRelease(manifest.latest.clone()))?;

    Ok((manifest, latest))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Captured from autopatch on 12-11-2026.
    const MANIFEST: &str = include_str!("../../tests/fixtures/openshen/manifest-gm.json");

    const SHA: &str = "519bb1b0e2a87d180093ff740cdbe5adbe8c45404f1d0e684d5809a157789ec9";

    const LATEST_SHA: &str = "bb";
    const OLDER: &str = "cc";
    const PRE_RELEASE: &str = "aa";
    /// Newest first, a pre-release above `latest`.
    const TWO_RELEASES: &str = r#"{"schema":1,"latest":"0.2.0","versions":[
        {"version":"0.3.0-beta.1","sha256":"aa","size":1},
        {"version":"0.2.0","sha256":"bb","size":1},
        {"version":"0.1.0","sha256":"cc","size":1}]}"#;

    #[test]
    fn the_captured_manifest_parses() {
        let manifest = parse_manifest(MANIFEST.as_bytes()).expect("manifest");

        let latest = manifest.release(LATEST).expect("latest");
        assert_eq!(latest.version, "0.1.0", "version");
        assert_eq!(latest.sha256, SHA, "sha256");
        assert_eq!(latest.size, 30_915_584, "size");
    }

    #[test]
    fn a_manifest_of_another_schema_or_with_an_unsafe_version_is_refused() {
        let schema = MANIFEST.replace("\"schema\":1", "\"schema\":2");
        assert!(
            matches!(parse_manifest(schema.as_bytes()), Err(GmError::Schema(2))),
            "schema"
        );

        let unsafe_version = MANIFEST.replace("\"0.1.0\"", "\"../0.1.0\"");
        let result = parse_manifest(unsafe_version.as_bytes());
        assert!(
            matches!(
                result,
                Err(GmError::Autopatch(AutopatchError::BadVersion(_)))
            ),
            "{result:?}"
        );
    }

    #[test]
    fn urls_follow_the_gm_stream_with_or_without_a_trailing_slash() {
        for base in [
            "https://autopatch.openshen.net",
            "https://autopatch.openshen.net/",
        ] {
            assert_eq!(
                manifest_url(base),
                "https://autopatch.openshen.net/manifest/gm",
                "{base}"
            );
            assert_eq!(
                download_url(base, "0.1.0"),
                "https://autopatch.openshen.net/gm/0.1.0",
                "{base}"
            );
        }
    }

    #[test]
    fn only_a_missing_panel_or_an_older_release_is_downloaded_over() {
        let manifest = parse_manifest(TWO_RELEASES.as_bytes()).expect("manifest");
        let latest = manifest.release(LATEST).expect("latest");
        let ours = [OLDER.to_owned()];
        let steps = |kept, recorded: Option<&[String]>| steps(&manifest, latest, kept, recorded);
        let due = Some(Verdict::Due("0.2.0".to_owned()));
        let upper = LATEST_SHA.to_ascii_uppercase();

        assert_eq!(steps(None, Some(&ours)).verdict, None, "none kept");
        assert_eq!(
            steps(Some(&upper), Some(&ours)).verdict,
            Some(Verdict::Current),
            "the latest, upper case"
        );
        assert_eq!(steps(Some(OLDER), Some(&ours)).verdict, due, "an older one");
        assert_eq!(
            steps(Some("0a1b2c"), Some(&ours)).verdict,
            Some(Verdict::Foreign),
            "placed by hand"
        );
        assert_eq!(
            steps(Some(PRE_RELEASE), Some(&ours)).verdict,
            Some(Verdict::Foreign),
            "a pre-release placed by hand"
        );
    }

    #[test]
    fn a_panel_listed_up_to_latest_kept_from_before_the_record_is_recorded_as_compasss() {
        let manifest = parse_manifest(TWO_RELEASES.as_bytes()).expect("manifest");
        let latest = manifest.release(LATEST).expect("latest");
        let steps = |kept, recorded: Option<&[String]>| steps(&manifest, latest, kept, recorded);
        let due = Some(Verdict::Due("0.2.0".to_owned()));

        assert_eq!(
            steps(Some(OLDER), None),
            Steps { seed: true, verdict: due.clone() },
            "an older release"
        );
        assert_eq!(
            steps(Some(LATEST_SHA), None),
            Steps { seed: true, verdict: Some(Verdict::Current) },
            "the latest"
        );
        assert_eq!(
            steps(Some(PRE_RELEASE), None),
            Steps { seed: false, verdict: Some(Verdict::Foreign) },
            "a pre-release above latest"
        );
        assert_eq!(
            steps(Some("0a1b2c"), None),
            Steps { seed: false, verdict: Some(Verdict::Foreign) },
            "unlisted"
        );
        assert_eq!(
            steps(Some(OLDER), Some(&[])),
            Steps { seed: false, verdict: due },
            "recorded nothing yet"
        );
        assert_eq!(
            steps(None, None),
            Steps { seed: false, verdict: None },
            "none kept"
        );
    }

    #[test]
    fn a_read_manifest_always_leaves_a_record_behind() {
        let manifest = parse_manifest(TWO_RELEASES.as_bytes()).expect("manifest");
        let latest = manifest.release(LATEST).expect("latest");
        let keep = |dir: &Path, panel: &[u8]| {
            let kept = gm_file(dir);
            fs::create_dir_all(kept.parent().expect("gm dir")).expect("gm dir");
            fs::write(&kept, panel).expect("kept");
            update::kept_sha256(&kept).expect("hash")
        };

        let none = tempfile::tempdir().expect("temp dir");
        assert_eq!(settle(none.path(), &manifest, latest), None, "none kept");
        assert_eq!(
            update::read_record(&record_file(none.path())),
            Some(Vec::new()),
            "an empty record"
        );

        let hand = tempfile::tempdir().expect("temp dir");
        keep(hand.path(), b"a hand-placed panel");
        assert_eq!(
            settle(hand.path(), &manifest, latest),
            Some(Verdict::Foreign),
            "placed by hand"
        );
        assert_eq!(kept_panel(hand.path()), Panel::Manual, "manual");

        let listed = tempfile::tempdir().expect("temp dir");
        let sha256 = keep(listed.path(), b"0.1.0");
        let manifest = TWO_RELEASES.replace("\"cc\"", &format!("\"{sha256}\""));
        let manifest = parse_manifest(manifest.as_bytes()).expect("manifest");
        let latest = manifest.release(LATEST).expect("latest");
        assert_eq!(
            settle(listed.path(), &manifest, latest),
            Some(Verdict::Due("0.2.0".to_owned())),
            "an older release"
        );
        settle(listed.path(), &manifest, latest);
        assert_eq!(
            update::read_record(&record_file(listed.path())),
            Some(vec![sha256]),
            "seeded once"
        );
        assert_eq!(kept_panel(listed.path()), Panel::Release, "seeded");
    }

    #[tokio::test]
    async fn with_no_panel_kept_the_record_starts_empty_without_the_manifest() {
        let dir = tempfile::tempdir().expect("temp dir");
        settle_record(dir.path()).await;

        assert_eq!(
            update::read_record(&record_file(dir.path())),
            Some(Vec::new())
        );
    }

    #[test]
    fn a_kept_panel_is_manual_once_a_record_lacks_it() {
        let dir = tempfile::tempdir().expect("temp dir");
        assert_eq!(kept_panel(dir.path()), Panel::Release, "none kept");

        let kept = gm_file(dir.path());
        fs::create_dir_all(kept.parent().expect("gm dir")).expect("gm dir");
        fs::write(&kept, b"a hand-placed panel").expect("kept");
        assert_eq!(kept_panel(dir.path()), Panel::Release, "no record");

        let record = record_file(dir.path());
        remember(&record, Some("0a1b2c"));
        assert_eq!(
            kept_panel(dir.path()),
            Panel::Manual,
            "another panel recorded"
        );

        let sha256 = update::kept_sha256(&kept).expect("hash");
        remember(&record, Some(&sha256.to_ascii_uppercase()));
        assert_eq!(kept_panel(dir.path()), Panel::Release, "recorded");
    }

    #[test]
    fn a_released_panel_fits_global_7_2_and_7_3_a_legacy_one_7_2_and_a_manual_one_any() {
        let version = |text: &str| Some(text.parse::<Version>().expect("version"));
        let global = Some(&Region::Global);
        let cases = [
            (global, version("7.2.0"), true, true, "7.2.0"),
            (global, version("7.2.5"), true, true, "a 7.2 patch"),
            (global, version("7.3.0"), true, false, "7.3.0"),
            (global, version("7.3.5"), true, false, "a 7.3 patch"),
            (global, version("7.1.0"), false, false, "7.1.0"),
            (global, version("7.4.0"), false, false, "7.4.0"),
            (global, version("8.3.0"), false, false, "8.3.0"),
            (global, None, false, false, "an unread version"),
            (Some(&Region::Cn), version("7.3.0"), false, false, "cn"),
            (None, version("7.2.0"), false, false, "an unread region"),
        ];

        for (region, version, release, legacy, case) in cases {
            assert_eq!(
                fits(region, version, Panel::Release),
                release,
                "release, {case}"
            );
            assert_eq!(
                fits(region, version, Panel::Legacy),
                legacy,
                "legacy, {case}"
            );
            assert_eq!(
                fits(region, version, Panel::Manual),
                region == global,
                "manual, {case}"
            );
        }
    }

    #[test]
    fn a_panel_from_0_1_2_or_older_is_always_legacy_and_an_unrecorded_newer_one_manual() {
        let recorded = |shas: &[&str]| shas.iter().map(|sha| (*sha).to_owned()).collect::<Vec<_>>();
        let new = "ab".repeat(32);

        for old in LEGACY {
            assert_eq!(panel_of(old, None), Panel::Legacy, "{old}, no record");
            assert_eq!(
                panel_of(old, Some(&recorded(&[old]))),
                Panel::Legacy,
                "{old}, recorded"
            );
            assert_eq!(
                panel_of(old, Some(&recorded(&[]))),
                Panel::Legacy,
                "{old}, missing from the record"
            );
            assert_eq!(
                panel_of(&new, Some(&recorded(&[old]))),
                Panel::Manual,
                "newer, by hand beside {old}"
            );
        }
        assert_eq!(panel_of(&new, None), Panel::Release, "newer, no record");
        assert_eq!(
            panel_of(&new, Some(&recorded(&[&new]))),
            Panel::Release,
            "newer, recorded"
        );
    }

    #[test]
    fn a_kept_panel_that_cant_be_hashed_is_legacy_and_none_kept_is_release() {
        let dir = tempfile::tempdir().expect("temp dir");
        let file = gm_file(dir.path());

        assert_eq!(panel_at(dir.path(), &file), Panel::Release, "none kept");

        fs::create_dir_all(&file).expect("a folder in the panel's place");
        assert_eq!(panel_at(dir.path(), &file), Panel::Legacy, "unhashable");
    }

    #[test]
    fn a_failed_fetch_falls_back_on_the_kept_panel_only_when_there_is_one() {
        let dir = tempfile::tempdir().expect("temp dir");
        let kept = dir.path().join(GM_FILE);
        let failed = || Err(GmError::NoRelease("0.2.0".to_owned()));

        assert!(
            matches!(or_kept(failed(), kept.clone()), Err(GmError::NoRelease(_))),
            "none kept"
        );

        fs::write(&kept, b"the kept panel").expect("kept");
        assert_eq!(or_kept(failed(), kept.clone()).expect("kept"), kept, "kept");
        assert_eq!(
            or_kept(Ok(()), kept.clone()).expect("fetched"),
            kept,
            "fetched"
        );
    }

    #[tokio::test]
    async fn a_launch_places_its_own_copy_of_the_kept_panel() {
        let dir = tempfile::tempdir().expect("temp dir");
        let kept = gm_file(dir.path());
        fs::create_dir_all(kept.parent().expect("gm dir")).expect("gm dir");
        fs::write(&kept, b"0.1.0").expect("kept");
        let (_cancel, cancelled) = watch::channel(false);

        let copy = for_launch(dir.path(), "global-1", cancelled)
            .await
            .expect("a copy");
        fs::write(&kept, b"0.2.0").expect("updated");

        assert_ne!(copy, kept, "a copy, not the kept file");
        assert_eq!(
            fs::read(&copy).expect("copy"),
            b"0.1.0",
            "unchanged by the update"
        );
    }

    #[tokio::test]
    async fn a_fetch_given_up_on_holds_the_lock_until_its_job_ends() {
        let lock = Arc::new(Mutex::new(()));
        let (started, running) = tokio::sync::oneshot::channel();
        let (release, released) = std::sync::mpsc::channel::<()>();
        let waiting = tokio::spawn({
            let lock = Arc::clone(&lock);
            async move {
                let job = move || {
                    started.send(()).ok();
                    released.recv().ok()
                };
                one_at_a_time(&lock, job).await
            }
        });

        running.await.expect("the job starts");
        waiting.abort();

        assert!(waiting.await.is_err(), "given up on");
        assert!(lock.try_lock().is_err(), "the job still holds the lock");
        release.send(()).expect("the job waits");
        drop(lock.lock().await);
    }
}
