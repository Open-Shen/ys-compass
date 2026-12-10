//! The client patch Compass keeps and swaps into a game folder for one launch.

use std::ops::ControlFlow;
use std::path::{Path, PathBuf};

use open_shen_install::astrolabe::sha256_file;
use open_shen_install::config::LATEST;
use open_shen_install::net::Stream;
use serde::{Deserialize, Serialize};
use tokio::sync::Mutex;
use tracing::{info, warn};

use super::Edition;
use super::autopatch::{self, AutopatchError};

const CLIENT_DIR: &str = "client";
const BACKUP_DIR: &str = "astrolabe";
const CLIENT_FILE: &str = "Astrolabe.dll";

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

/// Downloads the latest patch of `edition` unless the kept one is it.
///
/// With autopatch unreachable, the kept one is used.
pub async fn fetch_client(data_dir: &Path, edition: Edition) -> Result<PathBuf, AutopatchError> {
    let _one_at_a_time = FETCHING.lock().await;
    let path = client_file(data_dir, edition);
    let stream = Stream::Client(edition);
    let manifest = match autopatch::fetch_manifest(stream).await {
        Ok(manifest) => manifest,
        Err(error) if path.is_file() => {
            warn!("using the kept client patch, the manifest didn't come: {error}");
            return Ok(path);
        }
        Err(error) => return Err(error),
    };

    let latest = manifest
        .release(LATEST)
        .map(|release| release.sha256.clone());
    let kept = path.clone();
    let kept_sha = autopatch::blocking(move || sha256_file(&kept).ok()).await?;
    if let (Some(latest), Some(kept)) = (&latest, &kept_sha)
        && latest.eq_ignore_ascii_case(kept)
    {
        return Ok(path);
    }

    info!("downloading the {} client patch", edition.as_str());
    let dest = path.clone();
    autopatch::download(stream, LATEST.to_owned(), manifest, dest, |_, _| {
        ControlFlow::Continue(())
    })
    .await?;

    Ok(path)
}
