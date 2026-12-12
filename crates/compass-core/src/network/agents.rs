//! frpc and playit, downloaded from their GitHub releases and checked before use.

use std::io;
use std::ops::ControlFlow;
use std::path::{Path, PathBuf};
use std::time::Duration;

use open_shen_install::net::{self, Download, Release};
use serde::Deserialize;
use tokio::fs;
use tokio::process::Command;
use tokio::task::JoinError;

use crate::openshen::autopatch::{blocking, is_version};

/// frp's checksum asset, `<sha256>  <asset name>` per line.
const FRP_CHECKSUMS: &str = "frp_sha256_checksums.txt";
/// playit 2.x prints its tunnels only in its TUI, so Compass runs the last 0.15 release.
pub const PLAYIT_VERSION: &str = "0.15.26";
/// GitHub's API refuses requests without one.
const API_USER_AGENT: &str = "ys-compass";
const CONNECT_TIMEOUT: Duration = Duration::from_secs(15);
const READ_TIMEOUT: Duration = Duration::from_secs(60);

#[derive(Debug, thiserror::Error)]
pub enum AgentError {
    #[error("GitHub: {0}")]
    Http(#[from] reqwest::Error),
    #[error("download: {0}")]
    Download(#[source] Box<open_shen_install::Error>),
    #[error("download task: {0}")]
    Task(#[from] JoinError),
    #[error("the release has no `{0}`")]
    MissingAsset(String),
    #[error("no published checksum for `{0}`")]
    NoChecksum(String),
    #[error("release tag `{0}` isn't a version")]
    BadVersion(String),
    #[error("unpacking with tar failed: {0}")]
    Extract(String),
    #[error("{0}")]
    Io(#[from] io::Error),
}

impl From<open_shen_install::Error> for AgentError {
    fn from(error: open_shen_install::Error) -> Self {
        Self::Download(Box::new(error))
    }
}

/// The platforms the agents publish builds for, `x86` meaning x86-64.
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
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tool {
    Frpc,
    Playit,
}

impl Tool {
    const fn repository(self) -> &'static str {
        match self {
            Self::Frpc => "fatedier/frp",
            Self::Playit => "playit-cloud/playit-agent",
        }
    }

    const fn folder(self) -> &'static str {
        match self {
            Self::Frpc => "frpc",
            Self::Playit => "playit",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct GithubRelease {
    tag_name: String,
    assets: Vec<GithubAsset>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
struct GithubAsset {
    name: String,
    size: u64,
    browser_download_url: String,
}

impl GithubRelease {
    pub fn version(&self) -> &str {
        self.tag_name.strip_prefix('v').unwrap_or(&self.tag_name)
    }

    fn asset(&self, name: &str) -> Result<&GithubAsset, AgentError> {
        let asset = self.assets.iter().find(|asset| asset.name == name);
        asset.ok_or_else(|| AgentError::MissingAsset(name.to_owned()))
    }
}

fn asset_name(tool: Tool, version: &str, platform: Platform) -> String {
    match (tool, platform) {
        (Tool::Frpc, Platform::WindowsX86) => format!("frp_{version}_windows_amd64.zip"),
        (Tool::Frpc, Platform::LinuxX86) => format!("frp_{version}_linux_amd64.tar.gz"),
        (Tool::Frpc, Platform::LinuxArm64) => format!("frp_{version}_linux_arm64.tar.gz"),
        (Tool::Playit, Platform::WindowsX86) => "playit-windows-x86_64-signed.exe".to_owned(),
        (Tool::Playit, Platform::LinuxX86) => "playit-linux-amd64".to_owned(),
        (Tool::Playit, Platform::LinuxArm64) => "playit-linux-aarch64".to_owned(),
    }
}

/// Where the runnable binary sits inside `<data>/bin/<tool>/<version>/`.
fn binary_path(version_dir: &Path, tool: Tool, version: &str, platform: Platform) -> PathBuf {
    let exe = if platform == Platform::WindowsX86 {
        ".exe"
    } else {
        ""
    };
    match tool {
        Tool::Frpc => {
            let archive = asset_name(tool, version, platform);
            let folder = archive.trim_end_matches(".zip").trim_end_matches(".tar.gz");
            version_dir.join(folder).join(format!("frpc{exe}"))
        }
        Tool::Playit => version_dir.join(format!("playit{exe}")),
    }
}

/// sha256 and size of each pinned playit build, whose release predates GitHub's asset digests.
const fn playit_build(platform: Platform) -> (&'static str, u64) {
    match platform {
        Platform::WindowsX86 => (
            "dd1acb19e47bca4a935f2f72a68390bd2fc3a8ed608af7c9c247d3a69d7fba0a",
            4_591_376,
        ),
        Platform::LinuxX86 => (
            "db7f02937fbfd8a6b3bf74d3dea730825e24196c6b7dcc028aa410d9ead9865d",
            5_520_320,
        ),
        Platform::LinuxArm64 => (
            "db07c541695dd1937c40bf7e99a480bc4513f9a97018dcab485f96d52e692a2f",
            5_959_264,
        ),
    }
}

fn frp_checksum<'a>(checksums: &'a str, asset: &str) -> Option<&'a str> {
    checksums.lines().find_map(
        |line| match line.split_whitespace().collect::<Vec<_>>()[..] {
            [sha256, name] if name == asset => Some(sha256),
            _ => None,
        },
    )
}

/// The latest frp release, or the pinned playit one.
pub async fn release(tool: Tool) -> Result<GithubRelease, AgentError> {
    let repository = tool.repository();
    let url = match tool {
        Tool::Frpc => format!("https://api.github.com/repos/{repository}/releases/latest"),
        Tool::Playit => {
            format!("https://api.github.com/repos/{repository}/releases/tags/v{PLAYIT_VERSION}")
        }
    };
    let response = github()?.get(url).send().await?;

    Ok(response.error_for_status()?.json().await?)
}

fn github() -> Result<reqwest::Client, AgentError> {
    let client = reqwest::Client::builder()
        .user_agent(API_USER_AGENT)
        .connect_timeout(CONNECT_TIMEOUT)
        .read_timeout(READ_TIMEOUT)
        .build()?;

    Ok(client)
}

/// The newest complete install of `tool` in `<data>/bin/<tool>/`, found without GitHub.
pub async fn installed(data_dir: &Path, tool: Tool, platform: Platform) -> Option<PathBuf> {
    let tool_dir = data_dir.join("bin").join(tool.folder());
    let mut versions = Vec::new();
    match tool {
        Tool::Playit => versions.push(PLAYIT_VERSION.to_owned()),
        Tool::Frpc => {
            let mut entries = fs::read_dir(&tool_dir).await.ok()?;
            while let Ok(Some(entry)) = entries.next_entry().await {
                versions.extend(entry.file_name().into_string().ok());
            }
        }
    }

    // Newest first, numerically, so 0.72.0 beats 0.9.0.
    versions.retain(|version| is_version(version) && !version.ends_with(".partial"));
    versions.sort_by_cached_key(|version| std::cmp::Reverse(version_numbers(version)));
    for version in versions {
        let binary = binary_path(&tool_dir.join(&version), tool, &version, platform);
        if fs::try_exists(&binary).await.unwrap_or(false) {
            return Some(binary);
        }
    }

    None
}

fn version_numbers(version: &str) -> Vec<u64> {
    version
        .split('.')
        .map(|part| part.parse().unwrap_or(0))
        .collect()
}

/// Puts `tool` from `release` into `<data>/bin/<tool>/<version>/` and returns its binary.
///
/// An already installed version is returned without a download.
pub async fn install(
    data_dir: &Path,
    tool: Tool,
    release: &GithubRelease,
    platform: Platform,
    progress: impl FnMut(u64, Option<u64>) -> ControlFlow<()> + Send + 'static,
) -> Result<PathBuf, AgentError> {
    let version = release.version();
    if !is_version(version) {
        return Err(AgentError::BadVersion(release.tag_name.clone()));
    }

    let tool_dir = data_dir.join("bin").join(tool.folder());
    let dir = tool_dir.join(version);
    let binary = binary_path(&dir, tool, version, platform);
    if fs::try_exists(&binary).await? {
        return Ok(binary);
    }

    let staging = tool_dir.join(format!("{version}.partial"));
    let staged_binary = binary_path(&staging, tool, version, platform);
    let staged = stage(&staging, tool, release, platform, progress).await;
    settle(staged, &staging, &staged_binary, &dir).await?;

    Ok(binary)
}

/// Downloads and unpacks `tool` into an empty `staging` folder.
async fn stage(
    staging: &Path,
    tool: Tool,
    release: &GithubRelease,
    platform: Platform,
    progress: impl FnMut(u64, Option<u64>) -> ControlFlow<()> + Send + 'static,
) -> Result<(), AgentError> {
    // A crash mid-install leaves this behind.
    if fs::try_exists(staging).await? {
        fs::remove_dir_all(staging).await?;
    }
    fs::create_dir_all(staging).await?;

    let version = release.version();
    let name = asset_name(tool, version, platform);
    let asset = release.asset(&name)?;
    let url = &asset.browser_download_url;
    match tool {
        Tool::Frpc => {
            let checksums = release.asset(FRP_CHECKSUMS)?;
            let checksums = github()?
                .get(&checksums.browser_download_url)
                .send()
                .await?;
            let checksums = checksums.error_for_status()?.text().await?;
            let sha256 = frp_checksum(&checksums, &name)
                .ok_or_else(|| AgentError::NoChecksum(name.clone()))?;

            let archive = staging.join(&name);
            download(url, &archive, sha256, asset.size, progress).await?;
            extract(&archive, staging).await?;
            fs::remove_file(&archive).await?;
        }
        Tool::Playit => {
            let (sha256, size) = playit_build(platform);
            let binary = binary_path(staging, tool, version, platform);
            download(url, &binary, sha256, size, progress).await?;
            #[cfg(unix)]
            make_executable(&binary)?;
        }
    }

    Ok(())
}

/// Moves `staging` into place as `dir` once `staged` is Ok and `staged_binary` exists.
///
/// Anything else removes `staging`, so a half-unpacked tool is never trusted later.
async fn settle(
    staged: Result<(), AgentError>,
    staging: &Path,
    staged_binary: &Path,
    dir: &Path,
) -> Result<(), AgentError> {
    let settled = async {
        staged?;
        if !fs::try_exists(staged_binary).await? {
            return Err(AgentError::MissingAsset(
                staged_binary.display().to_string(),
            ));
        }
        if fs::try_exists(dir).await? {
            fs::remove_dir_all(dir).await?;
        }

        fs::rename(staging, dir).await?;
        Ok(())
    }
    .await;
    if settled.is_err() {
        let _ = fs::remove_dir_all(staging).await;
    }

    settled
}

/// Downloads `url` to `dest` through `open-shen-install`, checked against `sha256` and `size`.
async fn download(
    url: &str,
    dest: &Path,
    sha256: &str,
    size: u64,
    progress: impl FnMut(u64, Option<u64>) -> ControlFlow<()> + Send + 'static,
) -> Result<(), AgentError> {
    let expect = Release {
        version: String::new(),
        sha256: sha256.to_owned(),
        size,
        released: None,
    };
    let (url, dest) = (url.to_owned(), dest.to_owned());
    blocking(move || {
        net::download(&Download { url, expect: Some(&expect) }, &dest, progress)
            .map_err(AgentError::from)
    })
    .await??;

    Ok(())
}

/// Unpacks with the system `tar`.
///
/// Windows 10 1803 and newer ship bsdtar, which reads zip too.
async fn extract(archive: &Path, into: &Path) -> Result<(), AgentError> {
    let mut command = Command::new("tar");
    command
        .arg("-xf")
        .arg(archive)
        .arg("-C")
        .arg(into)
        .kill_on_drop(true);
    #[cfg(windows)]
    command.creation_flags(super::CREATE_NO_WINDOW);

    let output = command.output().await?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(AgentError::Extract(format!(
            "{}: {}",
            output.status,
            stderr.trim()
        )));
    }

    Ok(())
}

#[cfg(unix)]
fn make_executable(path: &Path) -> io::Result<()> {
    use std::os::unix::fs::PermissionsExt;

    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755))
}

#[cfg(test)]
mod tests {
    use super::*;

    const CHECKSUMS: &str = include_str!("../../tests/fixtures/network/frp_sha256_checksums.txt");
    const PLATFORMS: [Platform; 3] = [
        Platform::WindowsX86,
        Platform::LinuxX86,
        Platform::LinuxArm64,
    ];

    #[test]
    fn every_frp_asset_name_is_one_the_real_release_publishes_a_checksum_for() {
        for platform in PLATFORMS {
            let name = asset_name(Tool::Frpc, "0.72.0", platform);
            assert!(
                frp_checksum(CHECKSUMS, &name).is_some(),
                "{name} not in the checksum file"
            );
        }
        assert_eq!(
            frp_checksum(CHECKSUMS, "frp_0.72.0_linux_amd64.tar.gz"),
            Some("daf719b32ca2778770bb92955e231a07414d754378b9af328aa2642862479804")
        );
        assert_eq!(frp_checksum(CHECKSUMS, "frp_0.72.0_linux_amd64"), None);
    }

    #[test]
    fn every_playit_asset_is_in_the_pinned_release_at_its_pinned_size() {
        let release: GithubRelease = serde_json::from_str(include_str!(
            "../../tests/fixtures/network/playit-release.json"
        ))
        .expect("release JSON");
        assert_eq!(release.version(), PLAYIT_VERSION);
        for platform in PLATFORMS {
            let asset = release
                .asset(&asset_name(Tool::Playit, PLAYIT_VERSION, platform))
                .expect("listed");
            let (sha256, size) = playit_build(platform);
            assert_eq!(asset.size, size, "{platform:?}");
            assert_eq!(sha256.len(), 64, "{platform:?}");
        }
    }

    #[tokio::test]
    async fn a_failed_or_incomplete_install_leaves_nothing_behind() {
        let data = tempfile::tempdir().expect("temp dir");
        let (staging, dir) = (data.path().join("1.0.partial"), data.path().join("1.0"));
        let staged_binary = staging.join("frpc");

        std::fs::create_dir_all(&staging).expect("staging");
        let failed = Err(AgentError::Extract("truncated".to_owned()));
        let result = settle(failed, &staging, &staged_binary, &dir).await;
        assert!(matches!(result, Err(AgentError::Extract(_))), "{result:?}");
        assert!(
            !staging.exists() && !dir.exists(),
            "failed install left files"
        );

        std::fs::create_dir_all(&staging).expect("staging");
        let result = settle(Ok(()), &staging, &staged_binary, &dir).await;
        assert!(
            matches!(result, Err(AgentError::MissingAsset(_))),
            "{result:?}"
        );
        assert!(
            !staging.exists() && !dir.exists(),
            "binaryless install left files"
        );
    }

    #[tokio::test]
    async fn a_complete_install_replaces_whatever_was_in_its_folder() {
        let data = tempfile::tempdir().expect("temp dir");
        let (staging, dir) = (data.path().join("1.0.partial"), data.path().join("1.0"));
        std::fs::create_dir_all(&staging).expect("staging");
        std::fs::write(staging.join("frpc"), "new").expect("binary");
        std::fs::create_dir_all(&dir).expect("old folder");
        std::fs::write(dir.join("half"), "old").expect("leftover");

        settle(Ok(()), &staging, &staging.join("frpc"), &dir)
            .await
            .expect("settled");
        assert_eq!(
            std::fs::read_to_string(dir.join("frpc")).expect("binary"),
            "new"
        );
        assert!(
            !dir.join("half").exists() && !staging.exists(),
            "leftovers kept"
        );
    }

    #[tokio::test]
    async fn the_newest_complete_install_is_used_without_asking_github() {
        let data = tempfile::tempdir().expect("temp dir");
        let platform = Platform::LinuxX86;
        let tools = data.path().join("bin").join("frpc");
        let place = |version: &str| {
            let binary = binary_path(&tools.join(version), Tool::Frpc, version, platform);
            std::fs::create_dir_all(binary.parent().expect("folder")).expect("folder");
            std::fs::write(&binary, "frpc").expect("binary");
            binary
        };

        assert_eq!(installed(data.path(), Tool::Frpc, platform).await, None);

        place("0.9.0");
        let newest = place("0.72.0");
        std::fs::create_dir_all(tools.join("0.80.0")).expect("empty version");
        std::fs::create_dir_all(tools.join("0.90.0.partial")).expect("staging");
        assert_eq!(
            installed(data.path(), Tool::Frpc, platform).await,
            Some(newest),
            "0.72.0 beats 0.9.0, and folders without a binary don't count"
        );
    }

    #[tokio::test]
    async fn playit_is_installed_only_at_its_pinned_version() {
        let data = tempfile::tempdir().expect("temp dir");
        let platform = Platform::LinuxX86;
        let tools = data.path().join("bin").join("playit");
        let at = |version: &str| binary_path(&tools.join(version), Tool::Playit, version, platform);

        std::fs::create_dir_all(tools.join("0.15.0")).expect("folder");
        std::fs::write(at("0.15.0"), "old").expect("binary");
        assert_eq!(installed(data.path(), Tool::Playit, platform).await, None);

        std::fs::create_dir_all(tools.join(PLAYIT_VERSION)).expect("folder");
        std::fs::write(at(PLAYIT_VERSION), "pinned").expect("binary");
        assert_eq!(
            installed(data.path(), Tool::Playit, platform).await,
            Some(at(PLAYIT_VERSION))
        );
    }

    #[test]
    fn frpc_sits_in_the_archive_folder_and_playit_beside_it() {
        let dir = Path::new("data/bin/frpc/0.72.0");
        assert_eq!(
            binary_path(dir, Tool::Frpc, "0.72.0", Platform::LinuxX86),
            dir.join("frp_0.72.0_linux_amd64").join("frpc")
        );
        assert_eq!(
            binary_path(dir, Tool::Frpc, "0.72.0", Platform::WindowsX86),
            dir.join("frp_0.72.0_windows_amd64").join("frpc.exe")
        );
        assert_eq!(
            binary_path(dir, Tool::Playit, PLAYIT_VERSION, Platform::WindowsX86),
            dir.join("playit.exe")
        );
    }
}
