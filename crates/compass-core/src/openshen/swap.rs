//! The client patch Compass keeps and swaps into a game folder for one launch.

use std::ops::ControlFlow;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use open_shen_install::astrolabe::sha256_file;
use serde::{Deserialize, Serialize};
use tokio::sync::{Mutex, MutexGuard};
use tracing::{info, warn};

use super::Edition;
use super::autopatch::{self, AutopatchError};
use super::update::{self, Fit, Match, Part, Verdict};
use crate::game::Version;

const CLIENT_DIR: &str = "client";
const BACKUP_DIR: &str = "astrolabe";
const CLIENT_FILE: &str = "Astrolabe.dll";
/// One sha256 per line, of every release `fetch_client` downloaded.
const FETCHED: &str = "fetched.sha256";

/// Two launches downloading at once would write one `.part` file between them.
static FETCHING: Mutex<()> = Mutex::const_new(());
/// Launches waiting on `FETCHING`, which a background update gives way to.
static LAUNCHES_WAITING: AtomicUsize = AtomicUsize::new(0);

/// The patch Compass put in a game folder, saved before any file moves.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PatchSwap {
    pub client_sha256: String,
    /// Names the backup folder the original sits in, under the install's.
    pub game_version: String,
    /// Entries this launch added to the patch's `config.toml`, and no others.
    #[serde(default)]
    pub chainload: Vec<String>,
}

pub fn client_file(data_dir: &Path, edition: Edition) -> PathBuf {
    data_dir
        .join(CLIENT_DIR)
        .join(edition.as_str())
        .join(CLIENT_FILE)
}

/// Per install, since Global and CN ship different originals.
pub fn backup_root(data_dir: &Path, install_id: &str) -> PathBuf {
    data_dir.join(BACKUP_DIR).join(install_id)
}

/// The sha256 of every client patch Compass has fetched, kept or since replaced.
pub fn known_clients(data_dir: &Path) -> Vec<String> {
    let kept = std::fs::read_dir(data_dir.join(CLIENT_DIR))
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|edition| sha256_file(&edition.path().join(CLIENT_FILE)).ok());

    let mut known: Vec<String> = fetched(data_dir).into_iter().chain(kept).collect();
    known.sort();
    known.dedup();
    known
}

/// The sha256 of every client patch Compass downloaded.
pub fn fetched(data_dir: &Path) -> Vec<String> {
    update::read_record(&data_dir.join(CLIENT_DIR).join(FETCHED)).unwrap_or_default()
}

/// Is the kept patch of `edition` one Compass didn't download?
pub fn is_manual(data_dir: &Path, edition: Edition) -> bool {
    update::kept_sha256(&client_file(data_dir, edition))
        .is_some_and(|kept| !fetched(data_dir).contains(&kept))
}

/// The kept patch, which no update replaces while a launch holds this.
#[derive(Debug)]
pub struct KeptClient {
    pub path: PathBuf,
    _held: MutexGuard<'static, ()>,
}

struct Waiting;

impl Waiting {
    fn new() -> Self {
        LAUNCHES_WAITING.fetch_add(1, Ordering::Relaxed);
        Self
    }
}

impl Drop for Waiting {
    fn drop(&mut self) {
        LAUNCHES_WAITING.fetch_sub(1, Ordering::Relaxed);
    }
}

/// Brings the kept patch of `edition` up to the release `game` takes, for a launch.
///
/// With autopatch unreachable, the kept one is used.
pub async fn fetch_client(
    data_dir: &Path,
    edition: Edition,
    game: Option<Version>,
) -> Result<KeptClient, AutopatchError> {
    let held = {
        let _waiting = Waiting::new();
        FETCHING.lock().await
    };
    let path = refresh(data_dir, edition, game, |_, _| ControlFlow::Continue(())).await?;

    Ok(KeptClient { path, _held: held })
}

/// Brings an already kept patch up to date, unless a launch holds or waits for it.
pub async fn update_client(
    data_dir: &Path,
    edition: Edition,
    game: Option<Version>,
) -> Result<(), AutopatchError> {
    let Ok(_held) = FETCHING.try_lock() else {
        info!("a launch holds the kept client patch, so its update waits for the next check");
        return Ok(());
    };
    if !client_file(data_dir, edition).is_file() {
        return Ok(());
    }

    // A launch waiting on the lock would otherwise wait out the whole download.
    let give_way = |_, _| {
        if LAUNCHES_WAITING.load(Ordering::Relaxed) > 0 {
            ControlFlow::Break(())
        } else {
            ControlFlow::Continue(())
        }
    };

    refresh(data_dir, edition, game, give_way).await.map(drop)
}

async fn refresh(
    data_dir: &Path,
    edition: Edition,
    game: Option<Version>,
    progress: impl FnMut(u64, Option<u64>) -> ControlFlow<()> + Send + 'static,
) -> Result<PathBuf, AutopatchError> {
    let path = client_file(data_dir, edition);
    let part = Part::Client(edition);
    let listing = match update::listing(part).await {
        Ok(listing) => listing,
        Err(error) if path.is_file() => {
            warn!("using the kept client patch, the manifest didn't come: {error}");
            return Ok(path);
        }
        Err(error) => return Err(error),
    };

    let picked = update::pick(&listing, game, Fit::Game);
    if picked.matched == Match::Latest {
        if let Some(game) = game {
            warn!("no client patch release names game {game}, so its latest stands in");
        } else {
            warn!("the game version is unreadable, so the client patch takes its latest");
        }
    }

    let (kept, folder) = (path.clone(), data_dir.to_owned());
    let hashed = autopatch::blocking(move || (update::kept_sha256(&kept), fetched(&folder)));
    let (kept_sha256, fetched) = hashed.await?;
    let verdict = kept_sha256
        .map(|kept| update::verdict(&listing.manifest, picked.release, &kept, Some(&fetched)));
    match verdict {
        Some(Verdict::Current) => return Ok(path),
        Some(Verdict::Foreign) => {
            info!("the kept client patch isn't one Compass downloaded, so it stays");
            return Ok(path);
        }
        Some(Verdict::Due(_)) | None => {}
    }

    let release = picked.release.clone();
    info!(
        "downloading the {} client patch {}",
        edition.as_str(),
        release.version
    );
    let dest = path.clone();
    autopatch::download(
        part.stream(),
        release.version,
        listing.manifest,
        dest,
        progress,
    )
    .await?;
    remember(data_dir, &release.sha256).await;

    Ok(path)
}

/// Adds a downloaded release to the list Restore Files trusts, after the kept file is replaced.
async fn remember(data_dir: &Path, sha256: &str) {
    use tokio::io::AsyncWriteExt as _;

    let list = data_dir.join(CLIENT_DIR).join(FETCHED);
    let line = format!("{}\n", sha256.to_ascii_lowercase());
    let written = async {
        let mut file = tokio::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&list)
            .await?;
        file.write_all(line.as_bytes()).await
    };
    if let Err(error) = written.await {
        warn!("can't add the client patch to {}: {error}", list.display());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_kept_and_every_fetched_client_is_known() {
        let data = tempfile::tempdir().expect("temp dir");
        let kept = client_file(data.path(), Edition::Patch);
        std::fs::create_dir_all(kept.parent().expect("edition folder")).expect("folder");
        std::fs::write(&kept, b"the kept client").expect("client");
        let fetched = data.path().join(CLIENT_DIR).join(FETCHED);
        std::fs::write(&fetched, "ABC123\n\nabc123\ndef456\n").expect("list");

        let mut known = known_clients(data.path());
        known.sort();

        let kept_sha = sha256_file(&kept).expect("hash");
        let mut expected = vec!["abc123".to_owned(), "def456".to_owned(), kept_sha];
        expected.sort();
        assert_eq!(known, expected);
    }

    #[test]
    fn a_kept_patch_is_manual_until_its_hash_is_recorded() {
        let data = tempfile::tempdir().expect("temp dir");
        assert!(!is_manual(data.path(), Edition::Patch), "none kept");

        let kept = client_file(data.path(), Edition::Patch);
        std::fs::create_dir_all(kept.parent().expect("edition folder")).expect("folder");
        std::fs::write(&kept, b"a hand-placed client").expect("client");
        assert!(is_manual(data.path(), Edition::Patch), "no record");

        let offline = client_file(data.path(), Edition::Offline);
        std::fs::create_dir_all(offline.parent().expect("edition folder")).expect("folder");
        std::fs::write(&offline, b"another hand-placed client").expect("client");

        let sha256 = sha256_file(&kept).expect("hash").to_ascii_uppercase();
        let record = data.path().join(CLIENT_DIR).join(FETCHED);
        std::fs::write(&record, format!("{sha256}\n")).expect("record");
        assert!(!is_manual(data.path(), Edition::Patch), "recorded");
        assert!(is_manual(data.path(), Edition::Offline), "other edition");
    }

    #[test]
    fn nothing_fetched_knows_nothing() {
        let data = tempfile::tempdir().expect("temp dir");
        assert_eq!(known_clients(data.path()), Vec::<String>::new());
    }
}
