//! The client patch Compass keeps and swaps into a game folder for one launch.

use std::ops::ControlFlow;
use std::path::{Path, PathBuf};

use open_shen_install::astrolabe::sha256_file;
use serde::{Deserialize, Serialize};
use tokio::sync::Mutex;
use tracing::{info, warn};

use super::Edition;
use super::autopatch::{self, AutopatchError};
use super::update::{self, Fit, Part};
use crate::game::Version;

const CLIENT_DIR: &str = "client";
const BACKUP_DIR: &str = "astrolabe";
const CLIENT_FILE: &str = "Astrolabe.dll";
/// One sha256 per line, of every release `fetch_client` downloaded.
const FETCHED: &str = "fetched.sha256";

/// Two launches downloading at once would write one `.part` file between them.
static FETCHING: Mutex<()> = Mutex::const_new(());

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
    let clients = data_dir.join(CLIENT_DIR);
    let fetched = std::fs::read_to_string(clients.join(FETCHED)).unwrap_or_default();
    let kept = std::fs::read_dir(&clients)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|edition| sha256_file(&edition.path().join(CLIENT_FILE)).ok());

    let mut known: Vec<String> = fetched
        .lines()
        .map(|line| line.trim().to_ascii_lowercase())
        .filter(|line| !line.is_empty())
        .chain(kept)
        .collect();
    known.sort();
    known.dedup();
    known
}

/// Downloads the newest patch of `edition` that fits `game`, unless the kept one is it.
///
/// With autopatch unreachable or no release fitting, the kept one is used.
pub async fn fetch_client(
    data_dir: &Path,
    edition: Edition,
    game: Option<Version>,
) -> Result<PathBuf, AutopatchError> {
    let _one_at_a_time = FETCHING.lock().await;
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

    let Some(release) = update::pick(&listing, game, Fit::Game).cloned() else {
        if path.is_file() {
            warn!("using the kept client patch, no release fits game {game:?}");
            return Ok(path);
        }
        return Err(AutopatchError::NoFit);
    };

    let kept = path.clone();
    let kept_sha = autopatch::blocking(move || sha256_file(&kept).ok()).await?;
    if kept_sha.is_some_and(|kept| release.sha256.eq_ignore_ascii_case(&kept)) {
        return Ok(path);
    }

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
        |_, _| ControlFlow::Continue(()),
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
    fn nothing_fetched_knows_nothing() {
        let data = tempfile::tempdir().expect("temp dir");
        assert_eq!(known_clients(data.path()), Vec::<String>::new());
    }
}
