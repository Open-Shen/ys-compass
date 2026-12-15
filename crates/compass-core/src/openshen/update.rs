//! Keeping the Open Shen files Compass holds on the newest release that fits the game.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant, SystemTime};

use open_shen_install::astrolabe::sha256_file;
use open_shen_install::config::{DEFAULT_AUTOPATCH, LATEST};
use open_shen_install::net::{Manifest, Release, Stream};
use open_shen_install::paths;
use serde::Deserialize;
use tracing::warn;

use super::Edition;
use super::autopatch::{self, AutopatchError};
use super::local::ServerPaths;
use super::swap;
use crate::game::Version;

/// How long a refocused window waits after the last check before checking again.
pub const REFOCUS_GAP: Duration = Duration::from_mins(15);

/// Each kept file's sha256, by path, while its size and mtime stay the same.
static HASHES: Mutex<Option<HashMap<PathBuf, (Stamp, String)>>> = Mutex::new(None);

type Stamp = (u64, SystemTime);

/// A file Compass keeps current from autopatch.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    Server,
    Resources,
    Client(Edition),
}

impl Part {
    pub const ALL: [Self; 4] = [
        Self::Server,
        Self::Resources,
        Self::Client(Edition::Patch),
        Self::Client(Edition::Offline),
    ];

    pub const fn stream(self) -> Stream {
        match self {
            Self::Server => Stream::Bin,
            Self::Resources => Stream::Resources,
            Self::Client(edition) => Stream::Client(edition),
        }
    }

    /// Resources stay readable by every older server, so they never wait on the game.
    pub const fn fit(self) -> Fit {
        match self {
            Self::Resources => Fit::Any,
            Self::Server | Self::Client(_) => Fit::Game,
        }
    }

    pub fn kept_file(self, data_dir: &Path) -> PathBuf {
        match self {
            Self::Server => ServerPaths::locate(data_dir).binary,
            Self::Resources => ServerPaths::locate(data_dir).resources,
            Self::Client(edition) => swap::client_file(data_dir, edition),
        }
    }

    /// Keep in step with the installer's `Stream::path`, until `net::Release` has `game_version`.
    fn manifest_url(self, base: &str) -> String {
        let base = base.trim_end_matches('/');
        match self {
            Self::Server => format!("{base}/manifest/bin/{}", paths::bin_platform()),
            Self::Resources => format!("{base}/manifest/resources"),
            Self::Client(edition) => format!("{base}/manifest/client?edition={}", edition.as_str()),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fit {
    /// The newest release built for the installed game version.
    Game,
    /// The newest release.
    Any,
}

/// A manifest, and the game version each release names in its notes.
#[derive(Clone, Debug)]
pub struct Listing {
    pub manifest: Manifest,
    game_versions: HashMap<String, String>,
}

impl Listing {
    fn game_version(&self, release: &Release) -> Option<Version> {
        parse_game_version(self.game_versions.get(&release.version)?)
    }
}

/// Did the picked release name the game's version?
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Match {
    /// It did, or the stream names no game versions at all.
    Fits,
    /// None did, or the game's unread, so `latest` stands in.
    Latest,
}

#[derive(Clone, Copy, Debug)]
pub struct Picked<'a> {
    pub release: &'a Release,
    pub matched: Match,
}

/// What a check makes of a kept file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Verdict {
    Current,
    /// The release to download in its place.
    Due(String),
    /// A dev or hand-placed build, which we leave alone.
    Foreign,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Check {
    pub verdict: Verdict,
    pub matched: Match,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Why {
    Opened,
    Refocused,
}

/// When the last check ran, so refocusing the window doesn't check every time.
#[derive(Debug, Default)]
pub struct Throttle {
    last: Option<Instant>,
}

impl Throttle {
    /// Should a check run now? Records it when it should.
    pub fn take(&mut self, now: Instant, why: Why) -> bool {
        let due = why == Why::Opened
            || self
                .last
                .is_none_or(|last| now.saturating_duration_since(last) >= REFOCUS_GAP);
        if due {
            self.last = Some(now);
        }

        due
    }
}

/// The newest stable release of `listing` that `fit` allows for `game`, else its `latest`.
///
/// A stream with no `game_version` on any stable release fits every game.
pub fn pick(listing: &Listing, game: Option<Version>, fit: Fit) -> Picked<'_> {
    let latest = listing
        .manifest
        .release(LATEST)
        .expect("`listing` refuses a manifest without its latest");
    let fallback = |matched| Picked { release: latest, matched };
    if fit == Fit::Any {
        return fallback(Match::Fits);
    }

    // Autopatch lists newest first, and anything above `latest` is a pre-release.
    let stable: Vec<&Release> = listing
        .manifest
        .versions
        .iter()
        .skip_while(|release| release.version != latest.version)
        .filter(|release| !looks_pre_release(&release.version))
        .collect();
    let tagged = stable
        .iter()
        .any(|release| listing.game_versions.contains_key(&release.version));
    if !tagged {
        return fallback(Match::Fits);
    }

    let found = game.and_then(|game| {
        stable
            .into_iter()
            .find(|release| listing.game_version(release) == Some(game))
    });

    match found {
        Some(release) => Picked { release, matched: Match::Fits },
        None => fallback(Match::Latest),
    }
}

/// Is the kept file `picked`, another release, or none at all?
///
/// A newer release `fetched` lacks stays `Foreign`; with no record, only a pre-release does.
pub fn verdict(
    manifest: &Manifest,
    picked: &Release,
    kept_sha256: &str,
    fetched: Option<&[String]>,
) -> Verdict {
    let is_kept = |release: &Release| release.sha256.eq_ignore_ascii_case(kept_sha256);
    if is_kept(picked) {
        return Verdict::Current;
    }

    let due = Verdict::Due(picked.version.clone());
    let ours = fetched.is_some_and(|fetched| {
        fetched
            .iter()
            .any(|sha256| sha256.eq_ignore_ascii_case(kept_sha256))
    });
    if ours {
        return due;
    }

    // Autopatch lists newest first.
    let releases = &manifest.versions;
    let Some(kept_at) = releases.iter().position(is_kept) else {
        return Verdict::Foreign;
    };
    let newer = releases
        .iter()
        .position(|release| release.version == picked.version)
        .is_some_and(|picked_at| kept_at < picked_at);
    let hand_placed = fetched.is_some() || looks_pre_release(&releases[kept_at].version);

    if newer && hand_placed {
        Verdict::Foreign
    } else {
        due
    }
}

/// Autopatch's own rule: a `-` before any `+` build metadata.
fn looks_pre_release(version: &str) -> bool {
    version
        .split('+')
        .next()
        .is_some_and(|core| core.contains('-'))
}

/// `7.3` is `7.3.0`, since release notes don't always name the patch level.
fn parse_game_version(text: &str) -> Option<Version> {
    let text = text.trim();
    match text.matches('.').count() {
        1 => format!("{text}.0").parse().ok(),
        _ => text.parse().ok(),
    }
}

/// Refuses a manifest whose `latest` it doesn't list, so `pick` always has one.
pub async fn listing(part: Part) -> Result<Listing, AutopatchError> {
    let manifest = autopatch::fetch_manifest(part.stream()).await?;
    if manifest.release(LATEST).is_none() {
        let what = part.stream().label();
        let version = LATEST.to_owned();
        return Err(open_shen_install::Error::NotInManifest { what, version }.into());
    }

    let game_versions = match part.fit() {
        Fit::Game => fetch_game_versions(part).await.unwrap_or_else(|error| {
            warn!("couldn't read the game versions of {part:?}, so its latest stands in: {error}");
            HashMap::new()
        }),
        Fit::Any => HashMap::new(),
    };

    Ok(Listing { manifest, game_versions })
}

/// Checks the file `part` keeps in `data_dir` against autopatch, `None` when there's none.
///
/// Hashes only once the manifest came, so an offline check never reads the file.
pub async fn check(
    part: Part,
    data_dir: PathBuf,
    game: Option<Version>,
) -> Result<Option<Check>, AutopatchError> {
    let folder = data_dir.clone();
    let kept = autopatch::blocking(move || {
        let kept = part.kept_file(&folder);
        kept.is_file().then_some(kept)
    })
    .await?;
    let Some(kept) = kept else {
        return Ok(None);
    };

    let listing = listing(part).await?;
    let hashed = autopatch::blocking(move || {
        let fetched = match part {
            Part::Client(_) => Some(swap::fetched(&data_dir)),
            Part::Server | Part::Resources => None,
        };
        kept_sha256(&kept).map(|sha256| (sha256, fetched))
    });
    let Some((kept_sha256, fetched)) = hashed.await? else {
        return Ok(None);
    };

    let picked = pick(&listing, game, part.fit());
    let verdict = verdict(
        &listing.manifest,
        picked.release,
        &kept_sha256,
        fetched.as_deref(),
    );

    Ok(Some(Check { verdict, matched: picked.matched }))
}

/// The sha256 of `path`, from memory while its size and mtime haven't changed.
pub(crate) fn kept_sha256(path: &Path) -> Option<String> {
    let metadata = std::fs::metadata(path).ok()?;
    let stamp = (metadata.len(), metadata.modified().ok()?);
    let hashes = || HASHES.lock().unwrap_or_else(PoisonError::into_inner);
    let cached = hashes()
        .get_or_insert_default()
        .get(path)
        .filter(|(seen, _)| *seen == stamp)
        .map(|(_, sha256)| sha256.clone());
    if cached.is_some() {
        return cached;
    }

    let sha256 = sha256_file(path).ok()?;
    hashes()
        .get_or_insert_default()
        .insert(path.to_owned(), (stamp, sha256.clone()));

    Some(sha256)
}

/// The sha256s listed one per line in `path`, lowercased, or `None` with no file.
pub(crate) fn read_record(path: &Path) -> Option<Vec<String>> {
    let text = std::fs::read_to_string(path).ok()?;

    Some(
        text.lines()
            .map(|line| line.trim().to_ascii_lowercase())
            .filter(|line| !line.is_empty())
            .collect(),
    )
}

#[derive(Deserialize)]
struct Tagged {
    versions: Vec<TaggedRelease>,
}

#[derive(Deserialize)]
struct TaggedRelease {
    version: String,
    #[serde(default)]
    game_version: Option<String>,
}

async fn fetch_game_versions(part: Part) -> Result<HashMap<String, String>, AutopatchError> {
    let url = part.manifest_url(DEFAULT_AUTOPATCH);
    autopatch::blocking(move || {
        let body = autopatch::fetch_body(&url)
            .map_err(|source| open_shen_install::Error::Request { url, source })?;

        Ok(parse_game_versions(&body)?)
    })
    .await?
}

fn parse_game_versions(body: &[u8]) -> Result<HashMap<String, String>, serde_json::Error> {
    let tagged: Tagged = serde_json::from_slice(body)?;

    Ok(tagged
        .versions
        .into_iter()
        .filter_map(|release| Some((release.version, release.game_version?)))
        .collect())
}

#[cfg(test)]
mod tests {
    use open_shen_install::net;

    use super::*;

    /// Captured from autopatch on 12-13-2026.
    const CLIENT: &str = include_str!("../../tests/fixtures/openshen/manifest-client.json");
    const BIN: &str = include_str!("../../tests/fixtures/openshen/manifest-bin.json");

    fn version(text: &str) -> Version {
        text.parse().expect("test versions are well formed")
    }

    fn listing(text: &str) -> Listing {
        Listing {
            manifest: serde_json::from_str(text).expect("manifest"),
            game_versions: parse_game_versions(text.as_bytes()).expect("game versions"),
        }
    }

    /// Newest first, as autopatch lists them: `(version, game_version)`.
    fn tagged(latest: &str, releases: &[(&str, Option<&str>)]) -> Listing {
        let versions: Vec<String> = releases
            .iter()
            .map(|(release, game)| {
                let game = game.map_or(String::new(), |game| {
                    format!(",\"game_version\":\"{game}\"")
                });
                format!("{{\"version\":\"{release}\",\"sha256\":\"{release}\",\"size\":1{game}}}")
            })
            .collect();
        let text = format!(
            "{{\"schema\":1,\"latest\":\"{latest}\",\"versions\":[{}]}}",
            versions.join(",")
        );

        listing(&text)
    }

    fn picked(listing: &Listing, game: Option<Version>, fit: Fit) -> (&str, Match) {
        let picked = pick(listing, game, fit);
        (picked.release.version.as_str(), picked.matched)
    }

    fn verdict_for(listing: &Listing, game: &str, kept_sha256: &str) -> Verdict {
        let picked = pick(listing, Some(version(game)), Fit::Game);
        verdict(&listing.manifest, picked.release, kept_sha256, None)
    }

    fn fetched_verdict(
        listing: &Listing,
        game: &str,
        kept_sha256: &str,
        fetched: &[&str],
    ) -> Verdict {
        let picked = pick(listing, Some(version(game)), Fit::Game);
        let fetched: Vec<String> = fetched.iter().map(|sha| (*sha).to_owned()).collect();
        verdict(
            &listing.manifest,
            picked.release,
            kept_sha256,
            Some(&fetched),
        )
    }

    #[test]
    fn the_captured_client_manifest_names_its_game_version() {
        let client = listing(CLIENT);

        assert_eq!(
            picked(&client, Some(version("7.2.0")), Fit::Game),
            ("0.1.1", Match::Fits),
            "7.2.0"
        );
        assert_eq!(
            picked(&client, Some(version("7.3.0")), Fit::Game),
            ("0.1.1", Match::Latest),
            "7.3.0"
        );
    }

    #[test]
    fn a_stream_with_no_game_versions_takes_its_latest_for_any_game() {
        let bin = listing(BIN);

        assert_eq!(
            picked(&bin, Some(version("7.3.0")), Fit::Game),
            ("0.4.0", Match::Fits),
            "a game"
        );
        assert_eq!(
            picked(&bin, None, Fit::Game),
            ("0.4.0", Match::Fits),
            "an unread game"
        );
    }

    #[test]
    fn the_newest_release_for_the_game_wins_over_a_newer_one_for_another() {
        let client = tagged(
            "0.3.0",
            &[
                ("0.3.0", Some("7.3.0")),
                ("0.2.1", Some("7.2.0")),
                ("0.2.0", Some("7.2.0")),
            ],
        );

        assert_eq!(
            picked(&client, Some(version("7.2.0")), Fit::Game),
            ("0.2.1", Match::Fits),
            "7.2"
        );
        assert_eq!(
            picked(&client, Some(version("7.3.0")), Fit::Game),
            ("0.3.0", Match::Fits),
            "7.3"
        );
    }

    #[test]
    fn the_game_version_must_match_to_the_patch_level() {
        let client = tagged("0.2.0", &[("0.2.0", Some("7.2.0"))]);

        assert_eq!(
            picked(&client, Some(version("7.2.1")), Fit::Game),
            ("0.2.0", Match::Latest)
        );
    }

    #[test]
    fn a_game_version_without_its_patch_level_reads_as_zero() {
        let client = tagged(
            "0.3.0",
            &[("0.3.0", Some("7.3")), ("0.2.0", Some(" 7.2.0 "))],
        );

        assert_eq!(
            picked(&client, Some(version("7.3.0")), Fit::Game),
            ("0.3.0", Match::Fits),
            "7.3"
        );
        assert_eq!(
            picked(&client, Some(version("7.2.0")), Fit::Game),
            ("0.2.0", Match::Fits),
            "padded"
        );
    }

    #[test]
    fn pre_releases_and_anything_above_latest_are_never_picked() {
        let client = tagged(
            "0.2.0",
            &[
                ("0.3.0", Some("7.2.0")),
                ("0.2.1-beta.1", Some("7.2.0")),
                ("0.2.0", Some("7.2.0")),
            ],
        );
        let below = tagged(
            "0.3.0",
            &[
                ("0.3.0", Some("7.3.0")),
                ("0.2.1-rc.1", Some("7.2.0")),
                ("0.2.0", Some("7.2.0")),
            ],
        );

        assert_eq!(
            picked(&client, Some(version("7.2.0")), Fit::Game),
            ("0.2.0", Match::Fits),
            "above"
        );
        assert_eq!(
            picked(&below, Some(version("7.2.0")), Fit::Game),
            ("0.2.0", Match::Fits),
            "below"
        );
    }

    #[test]
    fn a_tagged_pre_release_leaves_the_stable_releases_fitting_every_game() {
        let above = tagged("0.2.0", &[("0.3.0-beta.1", Some("7.3.0")), ("0.2.0", None)]);
        let below = tagged(
            "0.2.0",
            &[
                ("0.2.0", None),
                ("0.2.0-rc.1", Some("7.3.0")),
                ("0.1.0", None),
            ],
        );

        assert_eq!(
            picked(&above, Some(version("7.2.0")), Fit::Game),
            ("0.2.0", Match::Fits),
            "above"
        );
        assert_eq!(
            picked(&below, Some(version("7.3.0")), Fit::Game),
            ("0.2.0", Match::Fits),
            "below"
        );
    }

    #[test]
    fn a_tagged_stream_falls_back_to_latest_for_an_unread_or_unmatched_game() {
        let client = tagged("0.2.0", &[("0.2.0", None), ("0.1.0", Some("7.2.0"))]);

        assert_eq!(
            picked(&client, None, Fit::Game),
            ("0.2.0", Match::Latest),
            "unread game"
        );
        assert_eq!(
            picked(&client, Some(version("7.3.0")), Fit::Game),
            ("0.2.0", Match::Latest),
            "no match"
        );
        assert_eq!(
            picked(&client, Some(version("7.2.0")), Fit::Game),
            ("0.1.0", Match::Fits),
            "tagged one"
        );
    }

    #[test]
    fn resources_take_their_latest_whatever_the_game() {
        let resources = tagged(
            "7.3.0",
            &[("7.3.0", Some("7.3.0")), ("7.2.0", Some("7.2.0"))],
        );

        assert_eq!(
            picked(&resources, Some(version("7.2.0")), Fit::Any),
            ("7.3.0", Match::Fits),
            "older"
        );
        assert_eq!(
            picked(&resources, None, Fit::Any),
            ("7.3.0", Match::Fits),
            "unread"
        );
    }

    #[test]
    fn the_kept_file_is_current_due_or_foreign() {
        let client = tagged(
            "0.3.0",
            &[
                ("0.3.0", Some("7.3.0")),
                ("0.2.0", Some("7.2.0")),
                ("0.1.0", Some("7.2.0")),
            ],
        );

        assert_eq!(
            verdict_for(&client, "7.2.0", "0.2.0"),
            Verdict::Current,
            "current"
        );
        assert_eq!(
            verdict_for(&client, "7.2.0", "0.1.0"),
            Verdict::Due("0.2.0".to_owned()),
            "older"
        );
        assert_eq!(
            verdict_for(&client, "7.2.0", "0.3.0"),
            Verdict::Due("0.2.0".to_owned()),
            "newer"
        );
        assert_eq!(
            verdict_for(&client, "7.2.0", "mine"),
            Verdict::Foreign,
            "unknown file"
        );
    }

    #[test]
    fn a_newer_release_placed_by_hand_stays_and_one_compass_fetched_is_due() {
        let client = tagged(
            "0.2.0",
            &[
                ("0.3.0-beta.1", Some("7.3.0")),
                ("0.2.0", Some("7.2.0")),
                ("0.1.0", Some("7.2.0")),
            ],
        );
        let due = Verdict::Due("0.2.0".to_owned());

        assert_eq!(
            fetched_verdict(&client, "7.3.0", "0.3.0-beta.1", &[]),
            Verdict::Foreign,
            "placed by hand"
        );
        assert_eq!(
            fetched_verdict(&client, "7.3.0", "0.3.0-BETA.1", &["0.2.0"]),
            Verdict::Foreign,
            "another fetched"
        );
        assert_eq!(
            fetched_verdict(&client, "7.2.0", "0.3.0-beta.1", &["0.3.0-BETA.1"]),
            due,
            "fetched"
        );
        assert_eq!(
            fetched_verdict(&client, "7.2.0", "0.1.0", &[]),
            due,
            "an older one placed by hand"
        );
        assert_eq!(
            fetched_verdict(&client, "7.2.0", "gone", &["GONE"]),
            due,
            "a delisted one compass fetched"
        );
    }

    #[test]
    fn with_no_record_only_a_newer_pre_release_stays() {
        let client = tagged(
            "0.3.0",
            &[
                ("0.4.0-beta.1", Some("7.3.0")),
                ("0.3.0", Some("7.3.0")),
                ("0.2.0", Some("7.2.0")),
            ],
        );

        assert_eq!(
            verdict_for(&client, "7.2.0", "0.3.0"),
            Verdict::Due("0.2.0".to_owned()),
            "a newer stable release"
        );
        assert_eq!(
            verdict_for(&client, "7.2.0", "0.4.0-beta.1"),
            Verdict::Foreign,
            "a newer pre-release"
        );
    }

    #[test]
    fn a_record_reads_one_lowercased_hash_per_line_and_none_without_a_file() {
        let folder = tempfile::tempdir().expect("temp dir");
        let path = folder.path().join("fetched.sha256");
        assert_eq!(read_record(&path), None, "no file");

        std::fs::write(&path, "ABC\n\n def \n").expect("record");
        assert_eq!(
            read_record(&path),
            Some(vec!["abc".to_owned(), "def".to_owned()])
        );
    }

    #[test]
    fn a_kept_hash_in_upper_case_is_still_current() {
        let client = listing(CLIENT);
        let kept = "F5FDD4543E15FCEB4F86FB5BBF75397B4BC790A9611D9581AC96AE718C791DB0";

        assert_eq!(verdict_for(&client, "7.2.0", kept), Verdict::Current);
    }

    #[test]
    fn a_kept_hash_is_reused_until_the_file_changes() {
        let folder = tempfile::tempdir().expect("temp dir");
        let path = folder.path().join("server");
        std::fs::write(&path, b"one").expect("write");
        let first = kept_sha256(&path).expect("hash");
        let stamp = std::fs::metadata(&path)
            .and_then(|metadata| metadata.modified())
            .expect("mtime");

        // Same size and mtime, so only the cache can tell this hash.
        std::fs::write(&path, b"two").expect("rewrite");
        let file = std::fs::File::options()
            .write(true)
            .open(&path)
            .expect("open");
        file.set_modified(stamp).expect("set mtime");
        let unchanged = kept_sha256(&path);

        std::fs::write(&path, b"three").expect("grow");
        let changed = kept_sha256(&path);

        assert_eq!(
            unchanged.as_deref(),
            Some(first.as_str()),
            "unchanged stamp"
        );
        assert_eq!(
            changed,
            sha256_file(&path).ok(),
            "a new size is hashed again"
        );
        assert_ne!(changed.as_deref(), Some(first.as_str()), "new contents");
    }

    #[test]
    fn opening_always_checks_and_a_refocus_waits_out_the_gap() {
        let mut throttle = Throttle::default();
        let start = Instant::now();

        assert!(throttle.take(start, Why::Refocused), "first refocus");
        assert!(
            !throttle.take(start + Duration::from_secs(60), Why::Refocused),
            "soon after"
        );
        assert!(
            throttle.take(start + Duration::from_secs(60), Why::Opened),
            "opened"
        );
        assert!(
            !throttle.take(start + REFOCUS_GAP, Why::Refocused),
            "the gap counts from the last check"
        );
        assert!(
            throttle.take(
                start + Duration::from_secs(60) + REFOCUS_GAP,
                Why::Refocused
            ),
            "after the gap"
        );
    }

    #[test]
    fn manifest_urls_match_the_installers_download_urls() {
        let base = "https://autopatch.example";
        for part in Part::ALL {
            let download = net::plan(base, part.stream(), "1.0.0", None).expect("plan");
            let manifest = download
                .url
                .replacen(base, &format!("{base}/manifest"), 1)
                .replacen("/1.0.0", "", 1);

            assert_eq!(part.manifest_url(base), manifest, "{part:?}");
        }

        assert_eq!(
            Part::Client(Edition::Offline).manifest_url(base),
            "https://autopatch.example/manifest/client?edition=offline"
        );
    }
}
