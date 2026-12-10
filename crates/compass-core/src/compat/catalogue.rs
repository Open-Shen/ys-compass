use std::io;
use std::path::{Path, PathBuf};

use fischl::packages::compat;
use fischl::utils::get_github_release;
use fischl::utils::github::{Asset, GithubRelease};
use tracing::warn;

use super::CompatError;
use super::runners::{PARTIAL_SUFFIX, ProtonFamily};

/// Pinned, so a Valve layout change lands only with a code change.
pub const STEAMRT_VERSION: &str = "3.0.20261110.268881";

/// Sniper, the runtime Proton 9 and later target.
const STEAMRT_EDITION: &str = "steamrt3";

const ARCHIVE_SUFFIXES: [&str; 2] = [".tar.gz", ".tar.xz"];
const CHECKSUM_SUFFIXES: [&str; 2] = [".sha512sum", ".sha256sum"];
const ARCH_MARKERS: [&str; 3] = ["x86_64", "aarch64", "arm64"];

/// A release's `x86_64` archive and the checksum file published with it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RunnerRelease {
    pub family: ProtonFamily,
    pub tag: String,
    pub archive_name: String,
    pub archive_url: String,
    pub checksum_url: String,
}

/// GitHub leaves drafts and prereleases out of `latest`.
pub async fn latest_release(family: ProtonFamily) -> Result<RunnerRelease, CompatError> {
    let release = get_github_release(family.repository()).await?;

    release_from(family, &release)
}

fn release_from(
    family: ProtonFamily,
    release: &GithubRelease,
) -> Result<RunnerRelease, CompatError> {
    let tag = release.tag_name.clone().unwrap_or_default();
    if tag.is_empty() || tag.contains(['/', '\\']) || tag.contains("..") {
        return Err(CompatError::UnsafeTag(tag));
    }

    let Some((archive, stem)) = pick_archive(&release.assets) else {
        return Err(CompatError::NoArchive(tag));
    };

    let checksum_names = CHECKSUM_SUFFIXES.map(|suffix| format!("{stem}{suffix}"));
    let Some(checksum) = release.assets.iter().find(|asset| {
        asset
            .name
            .as_ref()
            .is_some_and(|name| checksum_names.contains(name))
    }) else {
        return Err(CompatError::NoArchive(tag));
    };

    Ok(RunnerRelease {
        family,
        archive_name: archive.name.clone().unwrap_or_default(),
        archive_url: archive.browser_download_url.clone(),
        checksum_url: checksum.browser_download_url.clone(),
        tag,
    })
}

fn archive_stem(name: &str) -> Option<&str> {
    ARCHIVE_SUFFIXES
        .iter()
        .find_map(|suffix| name.strip_suffix(suffix))
}

/// The `x86_64` archive, or the only one naming no architecture.
///
/// Proton-CachyOS's `_v3` and `-llvm` builds never match.
fn pick_archive(assets: &[Asset]) -> Option<(&Asset, &str)> {
    let archives: Vec<(&Asset, &str)> = assets
        .iter()
        .filter_map(|asset| Some((asset, archive_stem(asset.name.as_deref()?)?)))
        .collect();

    if let Some(x86) = archives
        .iter()
        .find(|(_, stem)| stem.ends_with("x86_64") && !stem.contains("-llvm"))
    {
        return Some(*x86);
    }

    let unmarked: Vec<&(&Asset, &str)> = archives
        .iter()
        .filter(|(_, stem)| !ARCH_MARKERS.iter().any(|marker| stem.contains(marker)))
        .collect();

    match unmarked.as_slice() {
        [only] => Some(**only),
        _ => None,
    }
}

/// The hash for `file` in a `sha*sum` file: `<hex>  <name>` lines, `*` for binary mode.
fn parse_checksum<'a>(text: &'a str, file: &str) -> Option<&'a str> {
    text.lines().find_map(|line| {
        let (hash, name) = line.trim().split_once(char::is_whitespace)?;
        (name.trim().trim_start_matches('*') == file).then_some(hash)
    })
}

/// Downloads, checks and extracts a release into `<runners dir>/<tag>/`.
///
/// Extracts into `<tag>.partial` first, so a cut-short download is never listed.
pub async fn download_runner(
    release: &RunnerRelease,
    runners_dir: &Path,
    progress: impl FnMut(u64, u64, u64, u64) + Send + Sync + 'static,
    extract_progress: impl Fn(u64, u64) + Send + Sync + 'static,
) -> Result<PathBuf, CompatError> {
    let checksums = reqwest::get(&release.checksum_url)
        .await?
        .error_for_status()?
        .text()
        .await?;
    let Some(checksum) = parse_checksum(&checksums, &release.archive_name) else {
        return Err(CompatError::NoChecksum(release.archive_name.clone()));
    };

    let dest = runners_dir.join(&release.tag);
    let partial = runners_dir.join(format!("{}{PARTIAL_SUFFIX}", release.tag));
    remove_dir_if_present(&partial).await?;

    let downloaded = compat::download_runner(
        release.archive_url.clone(),
        partial.to_string_lossy().into_owned(),
        checksum.to_owned(),
        true,
        progress,
        extract_progress,
    )
    .await;
    if let Err(error) = downloaded {
        if let Err(cleanup) = remove_dir_if_present(&partial).await {
            warn!("can't remove {}: {cleanup}", partial.display());
        }

        return Err(error.into());
    }

    remove_dir_if_present(&dest).await?;
    tokio::fs::rename(&partial, &dest).await?;

    Ok(dest)
}

async fn remove_dir_if_present(dir: &Path) -> io::Result<()> {
    match tokio::fs::remove_dir_all(dir).await {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        removed => removed,
    }
}

/// Downloads the pinned Steam Linux Runtime into `dest`, unless it's already there.
pub async fn download_steamrt(
    dest: &Path,
    progress: impl FnMut(u64, u64, u64, u64) + Send + Sync + 'static,
    extract_progress: impl Fn(u64, u64) + Send + Sync + 'static,
) -> Result<(), CompatError> {
    tokio::fs::create_dir_all(dest).await?;
    compat::download_steamrt(
        dest.to_path_buf(),
        dest.to_path_buf(),
        STEAMRT_EDITION.to_owned(),
        STEAMRT_VERSION.to_owned(),
        progress,
        extract_progress,
    )
    .await?;

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(family: ProtonFamily, json: &str) -> RunnerRelease {
        let release: GithubRelease = serde_json::from_str(json).expect("fixture parses");

        release_from(family, &release).expect("release has an archive")
    }

    #[test]
    fn ge_proton_picks_the_x86_64_tarball_and_its_sha512sum() {
        let release = fixture(
            ProtonFamily::Ge,
            include_str!("../../tests/fixtures/github-release-ge.json"),
        );

        assert_eq!(release.tag, "GE-Proton11-17", "tag");
        assert_eq!(
            release.archive_name, "GE-Proton11-17-x86_64.tar.gz",
            "archive"
        );
        assert!(
            release
                .checksum_url
                .ends_with("/GE-Proton11-17-x86_64.sha512sum"),
            "checksum file: {}",
            release.checksum_url
        );
    }

    #[test]
    fn proton_cachyos_skips_the_v3_and_llvm_builds() {
        let release = fixture(
            ProtonFamily::CachyOs,
            include_str!("../../tests/fixtures/github-release-cachyos.json"),
        );

        assert_eq!(release.tag, "cachyos-11.0-20261015-slr", "tag");
        assert_eq!(
            release.archive_name, "proton-cachyos-11.0-20261015-slr-x86_64.tar.xz",
            "archive"
        );
        assert!(
            release
                .checksum_url
                .ends_with("/proton-cachyos-11.0-20261015-slr-x86_64.sha512sum"),
            "checksum file: {}",
            release.checksum_url
        );
    }

    #[test]
    fn proton_em_takes_its_only_archive_and_sha256sum() {
        let release = fixture(
            ProtonFamily::Em,
            include_str!("../../tests/fixtures/github-release-em.json"),
        );

        assert_eq!(release.tag, "EM-10.0-37-HDR", "tag");
        assert_eq!(
            release.archive_name, "proton-EM-10.0-37-HDR.tar.xz",
            "archive"
        );
        assert!(
            release
                .checksum_url
                .ends_with("/proton-EM-10.0-37-HDR.sha256sum"),
            "checksum file: {}",
            release.checksum_url
        );
    }

    #[test]
    fn a_release_without_a_checksum_file_is_refused() {
        let json = r#"{"tag_name": "GE-Proton11-17", "assets": [{"name": "GE-Proton11-17-x86_64.tar.gz", "browser_download_url": "https://example.invalid/a.tar.gz"}]}"#;
        let release: GithubRelease = serde_json::from_str(json).expect("parses");

        let refused = release_from(ProtonFamily::Ge, &release);

        assert!(
            matches!(refused, Err(CompatError::NoArchive(_))),
            "refused: {refused:?}"
        );
    }

    #[test]
    fn a_tag_that_could_leave_the_runners_folder_is_refused() {
        let json = r#"{"tag_name": "../../evil", "assets": [{"name": "a-x86_64.tar.gz", "browser_download_url": "u"}, {"name": "a-x86_64.sha512sum", "browser_download_url": "u"}]}"#;
        let release: GithubRelease = serde_json::from_str(json).expect("parses");

        let refused = release_from(ProtonFamily::Ge, &release);

        assert!(
            matches!(refused, Err(CompatError::UnsafeTag(_))),
            "refused: {refused:?}"
        );
    }

    #[test]
    fn two_archives_naming_no_architecture_are_ambiguous() {
        let json = r#"[{"name": "proton-a.tar.xz", "browser_download_url": "u"}, {"name": "proton-b.tar.gz", "browser_download_url": "u"}]"#;
        let assets: Vec<Asset> = serde_json::from_str(json).expect("parses");

        assert!(pick_archive(&assets).is_none(), "no archive picked");
    }

    #[test]
    fn checksum_files_are_matched_by_file_name() {
        let text = "aaaa  other.tar.gz\nbbbb *GE-Proton11-17-x86_64.tar.gz\n";

        assert_eq!(
            parse_checksum(text, "GE-Proton11-17-x86_64.tar.gz"),
            Some("bbbb"),
            "match"
        );
        assert_eq!(parse_checksum(text, "missing.tar.gz"), None, "no match");
    }
}
