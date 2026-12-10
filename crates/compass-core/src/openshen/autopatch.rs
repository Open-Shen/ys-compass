//! autopatch.openshen.net: the server, client patch, resource and launcher streams.

use std::io;
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::Deserialize;
use sha2::{Digest, Sha256};
use tokio::fs::{self, File};
use tokio::io::AsyncWriteExt;

use super::{Edition, to_hex};

pub const BASE_URL: &str = "https://autopatch.openshen.net";
const SCHEMA: u32 = 1;
const MANIFEST_TIMEOUT: Duration = Duration::from_secs(10);

#[derive(Debug, thiserror::Error)]
pub enum AutopatchError {
    #[error("request: {0}")]
    Http(#[from] reqwest::Error),
    #[error("manifest: {0}")]
    Json(#[from] serde_json::Error),
    #[error("manifest schema {0} is newer than this Compass knows")]
    UnknownSchema(u32),
    #[error("manifest: {0}")]
    BadManifest(String),
    #[error("download is {actual} bytes, expected {expected}")]
    SizeMismatch { expected: u64, actual: u64 },
    #[error("download sha256 is {actual}, expected {expected}")]
    HashMismatch { expected: String, actual: String },
    #[error("download file: {0}")]
    Io(#[from] io::Error),
}

/// Autopatch's platform names, `x86` meaning x86-64.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Platform {
    WindowsX86,
    LinuxX86,
    LinuxArm64,
}

impl Platform {
    pub const CURRENT: Option<Self> = if cfg!(all(windows, target_arch = "x86_64")) {
        Some(Self::WindowsX86)
    } else if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
        Some(Self::LinuxX86)
    } else if cfg!(all(target_os = "linux", target_arch = "aarch64")) {
        Some(Self::LinuxArm64)
    } else {
        None
    };

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::WindowsX86 => "windows-x86",
            Self::LinuxX86 => "linux-x86",
            Self::LinuxArm64 => "linux-arm64",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stream {
    Bin(Platform),
    Client(Edition),
    Resources,
    /// No `linux-arm64` build is published.
    Compass(Platform),
}

impl Stream {
    pub fn manifest_url(self) -> String {
        match self {
            Self::Bin(platform) => format!("{BASE_URL}/manifest/bin/{}", platform.as_str()),
            Self::Client(edition) => {
                format!("{BASE_URL}/manifest/client?edition={}", edition.as_str())
            }
            Self::Resources => format!("{BASE_URL}/manifest/resources"),
            Self::Compass(platform) => format!("{BASE_URL}/manifest/compass/{}", platform.as_str()),
        }
    }

    /// `version` comes from a parsed `Manifest`, which refuses anything that isn't a version.
    pub fn download_url(self, version: &str) -> String {
        match self {
            Self::Bin(platform) => format!("{BASE_URL}/bin/{}/{version}", platform.as_str()),
            Self::Client(edition) => {
                format!("{BASE_URL}/client/{version}?edition={}", edition.as_str())
            }
            Self::Resources => format!("{BASE_URL}/resources/{version}"),
            Self::Compass(platform) => {
                format!("{BASE_URL}/compass/{}/{version}", platform.as_str())
            }
        }
    }
}

/// `{schema: 1, latest, versions}`, newest first.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Manifest {
    pub schema: u32,
    pub latest: String,
    pub versions: Vec<Release>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Release {
    pub version: String,
    /// Lowercase hex.
    pub sha256: String,
    pub size: u64,
    /// RFC 3339, for display only.
    pub released: Option<String>,
}

impl Manifest {
    pub fn latest_release(&self) -> Option<&Release> {
        self.versions
            .iter()
            .find(|release| release.version == self.latest)
    }
}

/// Parses and checks a manifest, so its versions are safe to put in a URL.
pub fn parse_manifest(bytes: &[u8]) -> Result<Manifest, AutopatchError> {
    let manifest: Manifest = serde_json::from_slice(bytes)?;
    if manifest.schema != SCHEMA {
        return Err(AutopatchError::UnknownSchema(manifest.schema));
    }

    for release in &manifest.versions {
        if !is_version(&release.version) {
            return Err(AutopatchError::BadManifest(format!(
                "version `{}`",
                release.version
            )));
        }
        if !is_sha256(&release.sha256) {
            return Err(AutopatchError::BadManifest(format!(
                "sha256 of {}",
                release.version
            )));
        }
    }
    if manifest.latest_release().is_none() {
        return Err(AutopatchError::BadManifest(format!(
            "latest `{}` isn't listed",
            manifest.latest
        )));
    }

    Ok(manifest)
}

pub async fn fetch_manifest(
    client: &reqwest::Client,
    stream: Stream,
) -> Result<Manifest, AutopatchError> {
    let response = client
        .get(stream.manifest_url())
        .timeout(MANIFEST_TIMEOUT)
        .send()
        .await?
        .error_for_status()?;

    parse_manifest(&response.bytes().await?)
}

/// Downloads `release` of `stream` to `dest`, checked against the manifest.
pub async fn download(
    client: &reqwest::Client,
    stream: Stream,
    release: &Release,
    dest: &Path,
    progress: impl FnMut(u64, u64),
) -> Result<(), AutopatchError> {
    let url = stream.download_url(&release.version);
    download_verified(client, &url, dest, &release.sha256, release.size, progress).await
}

/// Streams `url` into `<dest>.part`, checks size and sha256, then renames it to `dest`.
///
/// `progress` gets the bytes so far and `size`. A failed check deletes the part file.
pub async fn download_verified(
    client: &reqwest::Client,
    url: &str,
    dest: &Path,
    sha256: &str,
    size: u64,
    mut progress: impl FnMut(u64, u64),
) -> Result<(), AutopatchError> {
    let mut response = client.get(url).send().await?.error_for_status()?;
    let part = part_path(dest);
    let mut file = VerifiedFile::create(&part, size).await?;

    let written = async {
        while let Some(chunk) = response.chunk().await? {
            file.write(&chunk).await?;
            progress(file.written, size);
        }

        file.finish(sha256).await
    }
    .await;
    if let Err(error) = written {
        let _ = fs::remove_file(&part).await;
        return Err(error);
    }

    fs::rename(&part, dest).await?;

    Ok(())
}

fn part_path(dest: &Path) -> PathBuf {
    let mut name = dest.as_os_str().to_owned();
    name.push(".part");
    PathBuf::from(name)
}

/// A file being written that hashes as it goes and refuses to grow past its expected size.
struct VerifiedFile {
    file: File,
    hasher: Sha256,
    written: u64,
    size: u64,
}

impl VerifiedFile {
    async fn create(path: &Path, size: u64) -> io::Result<Self> {
        Ok(Self {
            file: File::create(path).await?,
            hasher: Sha256::new(),
            written: 0,
            size,
        })
    }

    async fn write(&mut self, chunk: &[u8]) -> Result<(), AutopatchError> {
        self.written += chunk.len() as u64;
        if self.written > self.size {
            return Err(AutopatchError::SizeMismatch { expected: self.size, actual: self.written });
        }

        self.hasher.update(chunk);
        self.file.write_all(chunk).await?;

        Ok(())
    }

    async fn finish(mut self, sha256: &str) -> Result<(), AutopatchError> {
        self.file.flush().await?;
        if self.written != self.size {
            return Err(AutopatchError::SizeMismatch { expected: self.size, actual: self.written });
        }

        let actual = to_hex(&self.hasher.finalize());
        if !actual.eq_ignore_ascii_case(sha256) {
            return Err(AutopatchError::HashMismatch { expected: sha256.to_owned(), actual });
        }

        Ok(())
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

fn is_sha256(hash: &str) -> bool {
    hash.len() == 64
        && hash
            .bytes()
            .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
}

#[cfg(test)]
mod tests {
    use super::*;

    const MANIFEST: &str = include_str!("../../tests/fixtures/openshen/manifest-bin.json");

    #[test]
    fn manifest_and_download_urls_follow_the_autopatch_paths() {
        let bin = Stream::Bin(Platform::LinuxX86);
        let client = Stream::Client(Edition::Offline);
        let compass = Stream::Compass(Platform::WindowsX86);
        assert_eq!(
            bin.manifest_url(),
            "https://autopatch.openshen.net/manifest/bin/linux-x86"
        );
        assert_eq!(
            bin.download_url("0.4.0"),
            "https://autopatch.openshen.net/bin/linux-x86/0.4.0"
        );
        assert_eq!(
            client.manifest_url(),
            "https://autopatch.openshen.net/manifest/client?edition=offline"
        );
        assert_eq!(
            client.download_url("0.4.0"),
            "https://autopatch.openshen.net/client/0.4.0?edition=offline"
        );
        assert_eq!(
            Stream::Resources.download_url("1"),
            "https://autopatch.openshen.net/resources/1"
        );
        assert_eq!(
            compass.manifest_url(),
            "https://autopatch.openshen.net/manifest/compass/windows-x86"
        );
    }

    #[test]
    fn the_documented_manifest_parses_and_names_its_latest_release() {
        let manifest = parse_manifest(MANIFEST.as_bytes()).expect("valid manifest");
        let latest = manifest.latest_release().expect("latest listed");
        assert_eq!(
            (latest.version.as_str(), latest.size),
            ("0.4.0", 18_432_512)
        );
        assert_eq!(manifest.versions.len(), 2);
        assert_eq!(
            manifest.versions[1].released,
            Some("2026-10-12T09:30:00Z".to_owned())
        );
    }

    #[test]
    fn a_manifest_with_an_unknown_schema_or_unsafe_values_is_refused() {
        let bump = MANIFEST.replace("\"schema\": 1", "\"schema\": 2");
        assert!(matches!(
            parse_manifest(bump.as_bytes()),
            Err(AutopatchError::UnknownSchema(2))
        ));

        for (from, to) in [
            ("\"version\": \"0.3.2\"", "\"version\": \"../../etc\""),
            ("\"latest\": \"0.4.0\"", "\"latest\": \"9.9.9\""),
            ("9f2c1c0e", "9F2C1C0E"),
        ] {
            let bad = MANIFEST.replace(from, to);
            let result = parse_manifest(bad.as_bytes());
            assert!(
                matches!(result, Err(AutopatchError::BadManifest(_))),
                "{to}: {result:?}"
            );
        }
    }

    #[tokio::test]
    async fn a_verified_file_accepts_the_right_bytes_and_refuses_a_wrong_hash_or_size() {
        let dir = tempfile::tempdir().expect("temp dir");
        let path = dir.path().join("file");
        let hello_sha256 = "2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824";

        let mut file = VerifiedFile::create(&path, 5).await.expect("created");
        file.write(b"hel").await.expect("within size");
        file.write(b"lo").await.expect("within size");
        file.finish(hello_sha256).await.expect("hash matches");

        let mut file = VerifiedFile::create(&path, 5).await.expect("created");
        file.write(b"hellO").await.expect("within size");
        let result = file.finish(hello_sha256).await;
        assert!(
            matches!(result, Err(AutopatchError::HashMismatch { .. })),
            "{result:?}"
        );

        let mut file = VerifiedFile::create(&path, 5).await.expect("created");
        let result = file.write(b"hello!").await;
        assert!(
            matches!(result, Err(AutopatchError::SizeMismatch { actual: 6, .. })),
            "{result:?}"
        );

        let mut file = VerifiedFile::create(&path, 5).await.expect("created");
        file.write(b"hell").await.expect("within size");
        let result = file.finish(hello_sha256).await;
        assert!(
            matches!(result, Err(AutopatchError::SizeMismatch { actual: 4, .. })),
            "{result:?}"
        );
    }
}
