//! Keeping the Open Shen files Compass holds on the newest release that fits the game.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use open_shen_install::astrolabe::sha256_file;
use open_shen_install::config::{DEFAULT_AUTOPATCH, LATEST};
use open_shen_install::net::{Manifest, Release, Stream};
use open_shen_install::paths;
use serde::Deserialize;

use super::Edition;
use super::autopatch::{self, AutopatchError};
use super::local::ServerPaths;
use super::swap;
use crate::game::Version;

/// How long a refocused window waits after the last check before checking again.
pub const REFOCUS_GAP: Duration = Duration::from_mins(15);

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
        self.game_versions.get(&release.version)?.parse().ok()
    }
}

/// What a check makes of a kept file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Verdict {
    Current,
    /// The release to download in its place.
    Due(String),
    /// No release fits the game, so the kept file stays.
    NoFit,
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

/// The newest release of `listing` that `fit` allows for `game`, none when none does.
///
/// A stream with no `game_version` on any release fits every game.
pub fn pick(listing: &Listing, game: Option<Version>, fit: Fit) -> Option<&Release> {
    let latest = listing.manifest.release(LATEST)?;
    if fit == Fit::Any || listing.game_versions.is_empty() {
        return Some(latest);
    }

    let game = game?;
    // Autopatch lists newest first, and anything above `latest` is a pre-release.
    listing
        .manifest
        .versions
        .iter()
        .skip_while(|release| release.version != latest.version)
        .filter(|release| !looks_pre_release(&release.version))
        .find(|release| listing.game_version(release) == Some(game))
}

pub fn verdict(listing: &Listing, kept_sha256: &str, game: Option<Version>, fit: Fit) -> Verdict {
    match pick(listing, game, fit) {
        None => Verdict::NoFit,
        Some(release) if release.sha256.eq_ignore_ascii_case(kept_sha256) => Verdict::Current,
        Some(release) => Verdict::Due(release.version.clone()),
    }
}

/// Autopatch's own rule: a `-` before any `+` build metadata.
fn looks_pre_release(version: &str) -> bool {
    version
        .split('+')
        .next()
        .is_some_and(|core| core.contains('-'))
}

pub async fn listing(part: Part) -> Result<Listing, AutopatchError> {
    let manifest = autopatch::fetch_manifest(part.stream()).await?;
    let game_versions = match part.fit() {
        Fit::Game => fetch_game_versions(part).await?,
        Fit::Any => HashMap::new(),
    };

    Ok(Listing { manifest, game_versions })
}

/// Checks the file `part` keeps in `data_dir` against autopatch, `None` when there's none.
pub async fn check(
    part: Part,
    data_dir: PathBuf,
    game: Option<Version>,
) -> Result<Option<Verdict>, AutopatchError> {
    let kept_sha256 =
        autopatch::blocking(move || sha256_file(&part.kept_file(&data_dir)).ok()).await?;
    let Some(kept_sha256) = kept_sha256 else {
        return Ok(None);
    };

    let listing = listing(part).await?;

    Ok(Some(verdict(&listing, &kept_sha256, game, part.fit())))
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

    fn picked(listing: &Listing, game: Option<Version>, fit: Fit) -> Option<&str> {
        pick(listing, game, fit).map(|release| release.version.as_str())
    }

    #[test]
    fn the_captured_client_manifest_names_its_game_version() {
        let client = listing(CLIENT);

        assert_eq!(
            picked(&client, Some(version("7.2.0")), Fit::Game),
            Some("0.1.1"),
            "7.2.0"
        );
        assert_eq!(
            picked(&client, Some(version("7.3.0")), Fit::Game),
            None,
            "7.3.0"
        );
    }

    #[test]
    fn a_stream_with_no_game_versions_takes_its_latest_for_any_game() {
        let bin = listing(BIN);

        assert_eq!(
            picked(&bin, Some(version("7.3.0")), Fit::Game),
            Some("0.4.0"),
            "a game"
        );
        assert_eq!(
            picked(&bin, None, Fit::Game),
            Some("0.4.0"),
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
            Some("0.2.1"),
            "7.2"
        );
        assert_eq!(
            picked(&client, Some(version("7.3.0")), Fit::Game),
            Some("0.3.0"),
            "7.3"
        );
    }

    #[test]
    fn the_game_version_must_match_to_the_patch_level() {
        let client = tagged("0.2.0", &[("0.2.0", Some("7.2.0"))]);

        assert_eq!(picked(&client, Some(version("7.2.1")), Fit::Game), None);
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
            Some("0.2.0"),
            "above"
        );
        assert_eq!(
            picked(&below, Some(version("7.2.0")), Fit::Game),
            Some("0.2.0"),
            "below"
        );
    }

    #[test]
    fn a_tagged_stream_picks_nothing_for_an_unread_game_or_an_untagged_release() {
        let client = tagged("0.2.0", &[("0.2.0", None), ("0.1.0", Some("7.2.0"))]);

        assert_eq!(picked(&client, None, Fit::Game), None, "unread game");
        assert_eq!(
            picked(&client, Some(version("7.3.0")), Fit::Game),
            None,
            "no match"
        );
        assert_eq!(
            picked(&client, Some(version("7.2.0")), Fit::Game),
            Some("0.1.0"),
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
            Some("7.3.0"),
            "older"
        );
        assert_eq!(picked(&resources, None, Fit::Any), Some("7.3.0"), "unread");
    }

    #[test]
    fn the_kept_file_is_current_due_or_kept_for_want_of_a_fit() {
        let client = tagged(
            "0.2.0",
            &[("0.2.0", Some("7.2.0")), ("0.1.0", Some("7.2.0"))],
        );
        let game = Some(version("7.2.0"));

        assert_eq!(
            verdict(&client, "0.2.0", game, Fit::Game),
            Verdict::Current,
            "current"
        );
        assert_eq!(
            verdict(&client, "0.1.0", game, Fit::Game),
            Verdict::Due("0.2.0".to_owned()),
            "older"
        );
        assert_eq!(
            verdict(&client, "mine", game, Fit::Game),
            Verdict::Due("0.2.0".to_owned()),
            "unknown file"
        );
        assert_eq!(
            verdict(&client, "0.1.0", Some(version("7.3.0")), Fit::Game),
            Verdict::NoFit,
            "newer game"
        );
    }

    #[test]
    fn a_kept_hash_in_upper_case_is_still_current() {
        let client = listing(CLIENT);
        let kept = "F5FDD4543E15FCEB4F86FB5BBF75397B4BC790A9611D9581AC96AE718C791DB0";

        assert_eq!(
            verdict(&client, kept, Some(version("7.2.0")), Fit::Game),
            Verdict::Current
        );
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
