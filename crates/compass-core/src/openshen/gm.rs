//! The GM panel, `gm_overlay.dll`, from autopatch's `gm` stream.

use std::ops::ControlFlow;
use std::path::{Path, PathBuf};
use std::time::Duration;

use open_shen_install::astrolabe::sha256_file;
use open_shen_install::config::{DEFAULT_AUTOPATCH, LATEST};
use open_shen_install::net::{self, Download, Manifest, Release};
use tokio::sync::Mutex;
use tracing::{info, warn};

use super::autopatch::{self, AutopatchError};

const GM_DIR: &str = "gm";
const GM_FILE: &str = "gm_overlay.dll";
const MANIFEST_TIMEOUT: Duration = Duration::from_secs(10);
const MANIFEST_LIMIT: u64 = 64 * 1024;

/// Two fetches at once would write one `.part` file between them.
static FETCHING: Mutex<()> = Mutex::const_new(());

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

pub fn gm_file(data_dir: &Path) -> PathBuf {
    data_dir.join(GM_DIR).join(GM_FILE)
}

/// No platform or edition key, like the resources stream.
pub fn manifest_url(base: &str) -> String {
    format!("{}/manifest/gm", base.trim_end_matches('/'))
}

/// Redirects to the release asset; `version` must already pass the manifest's version check.
pub fn download_url(base: &str, version: &str) -> String {
    format!("{}/gm/{version}", base.trim_end_matches('/'))
}

pub fn parse_manifest(body: &[u8]) -> Result<Manifest, GmError> {
    let manifest: Manifest = serde_json::from_slice(body)?;
    if manifest.schema != 1 {
        return Err(GmError::Schema(manifest.schema));
    }

    autopatch::check_versions(&manifest)?;
    Ok(manifest)
}

pub fn needs_download(kept_sha256: Option<&str>, latest: &Release) -> bool {
    kept_sha256.is_none_or(|kept| !kept.eq_ignore_ascii_case(&latest.sha256))
}

/// Downloads the latest panel unless the kept one is it.
///
/// With autopatch unreachable, the kept one is used.
pub async fn fetch(
    data_dir: &Path,
    progress: impl FnMut(u64, Option<u64>) -> ControlFlow<()> + Send + 'static,
) -> Result<PathBuf, GmError> {
    let _one_at_a_time = FETCHING.lock().await;
    let path = gm_file(data_dir);
    let manifest = autopatch::blocking(fetch_manifest)
        .await
        .unwrap_or_else(|error| Err(AutopatchError::from(error).into()));
    let manifest = match manifest {
        Ok(manifest) => manifest,
        Err(error) if path.is_file() => {
            warn!("using the kept GM panel, the manifest didn't come: {error}");
            return Ok(path);
        }
        Err(error) => return Err(error),
    };

    let latest = manifest
        .release(LATEST)
        .cloned()
        .ok_or_else(|| GmError::NoRelease(manifest.latest.clone()))?;
    let kept = path.clone();
    let kept_sha = autopatch::blocking(move || sha256_file(&kept).ok())
        .await
        .map_err(AutopatchError::from)?;
    if !needs_download(kept_sha.as_deref(), &latest) {
        return Ok(path);
    }

    info!("downloading the GM panel {}", latest.version);
    let dest = path.clone();
    autopatch::blocking(move || {
        let planned = Download {
            url: download_url(DEFAULT_AUTOPATCH, &latest.version),
            expect: Some(&latest),
        };
        net::download(&planned, &dest, progress)
    })
    .await
    .map_err(AutopatchError::from)?
    .map_err(AutopatchError::from)?;

    Ok(path)
}

/// Through ureq, as the installer's own manifests are, so both see the same proxy.
fn fetch_manifest() -> Result<Manifest, GmError> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .https_only(true)
        .timeout_global(Some(MANIFEST_TIMEOUT))
        .user_agent(autopatch::user_agent())
        .build()
        .into();
    let body = agent
        .get(manifest_url(DEFAULT_AUTOPATCH))
        .call()?
        .body_mut()
        .with_config()
        .limit(MANIFEST_LIMIT)
        .read_to_vec()?;

    parse_manifest(&body)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Captured from autopatch on 12-11-2026.
    const MANIFEST: &str = include_str!("../../tests/fixtures/openshen/manifest-gm.json");

    const SHA: &str = "519bb1b0e2a87d180093ff740cdbe5adbe8c45404f1d0e684d5809a157789ec9";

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
    fn only_a_missing_or_different_kept_panel_is_downloaded() {
        let latest = Release {
            version: "0.1.0".to_owned(),
            sha256: SHA.to_owned(),
            size: 30_915_584,
            released: None,
        };

        assert!(needs_download(None, &latest), "none kept");
        assert!(!needs_download(Some(SHA), &latest), "the same");
        assert!(
            !needs_download(Some(&SHA.to_ascii_uppercase()), &latest),
            "the same, upper case"
        );
        assert!(needs_download(Some("0a1b2c"), &latest), "another release");
    }
}
