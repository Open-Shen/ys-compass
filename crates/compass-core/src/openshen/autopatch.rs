//! autopatch.openshen.net through `open-shen-install`: the server, client patch and resources.

use std::ops::ControlFlow;
use std::path::PathBuf;
use std::time::Duration;

use open_shen_install::config::DEFAULT_AUTOPATCH;
use open_shen_install::net::{self, Manifest, Stream};
use tokio::task::JoinError;

const MANIFEST_TIMEOUT: Duration = Duration::from_secs(10);
const MANIFEST_LIMIT: u64 = 64 * 1024;

#[derive(Debug, thiserror::Error)]
pub enum AutopatchError {
    #[error("{0}")]
    Install(#[source] Box<open_shen_install::Error>),
    #[error("manifest version `{0}` isn't safe to put in a URL")]
    BadVersion(String),
    #[error("download task: {0}")]
    Task(#[from] JoinError),
    #[error("game versions in the manifest: {0}")]
    GameVersions(#[from] serde_json::Error),
    #[error("no release fits the installed game version")]
    NoFit,
}

impl From<open_shen_install::Error> for AutopatchError {
    fn from(error: open_shen_install::Error) -> Self {
        Self::Install(Box::new(error))
    }
}

impl AutopatchError {
    /// The short plain-text reason a server sent with a refusal, such as "No release yet.".
    pub fn server_reason(&self) -> Option<&str> {
        let Self::Install(error) = self else {
            return None;
        };
        let open_shen_install::Error::Status { reason, .. } = &**error else {
            return None;
        };

        // GitHub, its blob store and proxies answer with whole HTML or XML pages.
        reason
            .as_deref()
            .filter(|r| r.len() <= 200 && !r.contains(['\n', '\r']) && !r.starts_with('<'))
    }
}

pub async fn fetch_manifest(stream: Stream) -> Result<Manifest, AutopatchError> {
    let manifest = blocking(move || {
        net::fetch_manifest(DEFAULT_AUTOPATCH, stream).map_err(AutopatchError::from)
    })
    .await??;
    check_versions(&manifest)?;

    Ok(manifest)
}

/// Downloads `version` of `stream`, or its latest, to `dest`, checked against `manifest`.
///
/// `progress` gets the bytes so far and the total when known, and can cancel.
pub async fn download(
    stream: Stream,
    version: String,
    manifest: Manifest,
    dest: PathBuf,
    progress: impl FnMut(u64, Option<u64>) -> ControlFlow<()> + Send + 'static,
) -> Result<(), AutopatchError> {
    blocking(move || {
        let planned = net::plan(DEFAULT_AUTOPATCH, stream, &version, Some(&manifest))?;
        net::download(&planned, &dest, progress)?;
        Ok(())
    })
    .await?
}

/// Runs a blocking `open-shen-install` call off the async threads, under Compass's user agent.
pub(crate) async fn blocking<T: Send + 'static>(
    job: impl FnOnce() -> T + Send + 'static,
) -> Result<T, JoinError> {
    // Refused after the first call, which already set ours.
    let _ = net::set_user_agent(user_agent());

    tokio::task::spawn_blocking(job).await
}

/// Through ureq, as the installer's own manifests are, so both see the same proxy.
pub(crate) fn fetch_body(url: &str) -> Result<Vec<u8>, ureq::Error> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .https_only(true)
        .timeout_global(Some(MANIFEST_TIMEOUT))
        .user_agent(user_agent())
        .build()
        .into();

    agent
        .get(url)
        .call()?
        .body_mut()
        .with_config()
        .limit(MANIFEST_LIMIT)
        .read_to_vec()
}

fn user_agent() -> String {
    format!(
        "ys-compass/{} ({}-{})",
        env!("CARGO_PKG_VERSION"),
        std::env::consts::OS,
        std::env::consts::ARCH
    )
}

/// Refuses a bad version as soon as the manifest arrives, before any download.
pub(crate) fn check_versions(manifest: &Manifest) -> Result<(), AutopatchError> {
    let unsafe_version = manifest
        .versions
        .iter()
        .find(|release| !is_version(&release.version));
    match unsafe_version {
        Some(release) => Err(AutopatchError::BadVersion(release.version.clone())),
        None => Ok(()),
    }
}

/// `^[0-9A-Za-z][0-9A-Za-z.+-]*$`, and never `latest`.
pub(crate) fn is_version(version: &str) -> bool {
    let mut bytes = version.bytes();
    version != "latest"
        && bytes
            .next()
            .is_some_and(|first| first.is_ascii_alphanumeric())
        && bytes.all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'+' | b'-'))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Hand-made from autopatch's documented schema, not captured.
    const MANIFEST: &str = include_str!("../../tests/fixtures/openshen/manifest-bin.json");

    fn manifest(text: &str) -> Manifest {
        serde_json::from_str(text).expect("manifest JSON")
    }

    #[test]
    fn the_hand_made_manifest_fixture_passes_the_version_check() {
        assert!(check_versions(&manifest(MANIFEST)).is_ok());
    }

    #[test]
    fn a_manifest_version_that_could_change_the_url_is_refused() {
        for version in ["../../etc", "0.4.0?edition=x", "latest", ""] {
            let bad = MANIFEST.replace("\"0.3.2\"", &format!("{version:?}"));
            let result = check_versions(&manifest(&bad));
            assert!(
                matches!(result, Err(AutopatchError::BadVersion(_))),
                "{version}: {result:?}"
            );
        }
    }
}
