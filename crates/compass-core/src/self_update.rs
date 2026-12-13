//! Updates Compass itself from autopatch's `compass` stream.

use std::cmp::Ordering;
use std::ops::ControlFlow;
use std::path::{Path, PathBuf};
use std::time::Duration;
use std::{fs, io};

use open_shen_install::config::{DEFAULT_AUTOPATCH, LATEST};
use open_shen_install::net::{self, Download, Manifest, Release, Stream};
pub use semver::Version;
use tokio::task::JoinError;
use tracing::{debug, warn};

use crate::openshen::autopatch::{self, AutopatchError};

pub const RELEASES_URL: &str = "https://github.com/Open-Shen/ys-compass/releases/latest";
const APPIMAGE_PLATFORM: &str = "linux-x86-appimage";
const MANIFEST_TIMEOUT: Duration = Duration::from_secs(10);
const MANIFEST_LIMIT: u64 = 64 * 1024;

/// How this Compass was shipped, which picks the release asset that replaces it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Package {
    Exe,
    Binary,
    AppImage,
}

/// What runs, and the file an update replaces.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Running {
    pub package: Package,
    pub path: PathBuf,
}

#[derive(Clone, Debug)]
pub enum Check {
    UpToDate,
    Available(Update),
    /// Newer, but autopatch has no asset for this package yet.
    ReleasePage(Version),
}

#[derive(Clone, Debug)]
pub struct Update {
    pub version: Version,
    release: Release,
    fetch: Fetch,
}

#[derive(Clone, Debug)]
enum Fetch {
    Stream(Manifest),
    AppImage,
}

#[derive(Debug, thiserror::Error)]
pub enum UpdateError {
    #[error(transparent)]
    Autopatch(#[from] AutopatchError),
    #[error("AppImage manifest: {0}")]
    Request(#[from] ureq::Error),
    #[error("AppImage manifest: {0}")]
    Parse(#[from] serde_json::Error),
    #[error("AppImage manifest has schema {0}, not 1")]
    Schema(u32),
    #[error("update task: {0}")]
    Task(#[from] JoinError),
}

impl UpdateError {
    /// Did a progress callback stop the download?
    pub fn is_cancelled(&self) -> bool {
        matches!(
            self,
            Self::Autopatch(AutopatchError::Install(error))
                if matches!(**error, open_shen_install::Error::Cancelled)
        )
    }

    /// Did the bytes fail the manifest's size or sha256?
    pub fn is_damaged(&self) -> bool {
        matches!(
            self,
            Self::Autopatch(AutopatchError::Install(error))
                if matches!(
                    **error,
                    open_shen_install::Error::Checksum { .. } | open_shen_install::Error::Size { .. }
                )
        )
    }

    /// Was writing beside the running file refused?
    pub fn is_permission_denied(&self) -> bool {
        let Self::Autopatch(AutopatchError::Install(error)) = self else {
            return false;
        };
        match &**error {
            open_shen_install::Error::Io(source)
            | open_shen_install::Error::File { source, .. } => matches!(
                source.kind(),
                io::ErrorKind::PermissionDenied | io::ErrorKind::ReadOnlyFilesystem
            ),
            _ => false,
        }
    }

    pub fn server_reason(&self) -> Option<&str> {
        match self {
            Self::Autopatch(error) => error.server_reason(),
            _ => None,
        }
    }
}

/// This Compass, or `None` where autopatch has no stream for the OS and arch.
pub fn running() -> Option<Running> {
    let exe = std::env::current_exe()
        .inspect_err(|error| warn!("can't find the running executable: {error}"))
        .ok()?;
    let appimage = std::env::var_os("APPIMAGE").map(PathBuf::from);
    let appdir = std::env::var_os("APPDIR").map(PathBuf::from);

    running_from(
        std::env::consts::OS,
        std::env::consts::ARCH,
        exe,
        appimage,
        appdir,
    )
}

fn running_from(
    os: &str,
    arch: &str,
    exe: PathBuf,
    appimage: Option<PathBuf>,
    appdir: Option<PathBuf>,
) -> Option<Running> {
    // Another AppImage app (Heroic) passes its own APPIMAGE to what it starts.
    let mounted = appdir.is_some_and(|dir| dir.is_absolute() && exe.starts_with(dir));
    let package = match (os, arch) {
        ("windows", "x86_64") => Package::Exe,
        ("linux", "x86_64")
            if mounted && appimage.as_ref().is_some_and(|path| path.is_absolute()) =>
        {
            Package::AppImage
        }
        ("linux", "x86_64") => Package::Binary,
        _ => return None,
    };
    let path = match package {
        Package::AppImage => appimage?,
        Package::Exe | Package::Binary => exe,
    };

    Some(Running { package, path })
}

pub fn current_version() -> Version {
    Version::parse(env!("CARGO_PKG_VERSION")).expect("Cargo checks the package version is semver")
}

/// The manifest's latest release, when it's a newer version than `current`.
fn newer<'m>(manifest: &'m Manifest, current: &Version) -> Option<(Version, &'m Release)> {
    let release = manifest.release(LATEST)?;
    let latest = Version::parse(&release.version)
        .inspect_err(|error| {
            warn!(
                "Compass release {:?} isn't semver: {error}",
                release.version
            );
        })
        .ok()?;

    (latest.cmp_precedence(current) == Ordering::Greater).then_some((latest, release))
}

fn appimage_manifest_url(base: &str) -> String {
    format!(
        "{}/manifest/compass/{APPIMAGE_PLATFORM}",
        base.trim_end_matches('/')
    )
}

/// `version` must already pass the manifest's version check.
fn appimage_download_url(base: &str, version: &str) -> String {
    format!(
        "{}/compass/{APPIMAGE_PLATFORM}/{version}",
        base.trim_end_matches('/')
    )
}

/// Through ureq, as the installer's own manifests are, so both see the same proxy.
fn fetch_appimage_manifest() -> Result<Manifest, UpdateError> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .https_only(true)
        .timeout_global(Some(MANIFEST_TIMEOUT))
        .user_agent(autopatch::user_agent())
        .build()
        .into();
    let body = agent
        .get(appimage_manifest_url(DEFAULT_AUTOPATCH))
        .call()?
        .body_mut()
        .with_config()
        .limit(MANIFEST_LIMIT)
        .read_to_vec()?;

    let manifest: Manifest = serde_json::from_slice(&body)?;
    if manifest.schema != 1 {
        return Err(UpdateError::Schema(manifest.schema));
    }

    autopatch::check_versions(&manifest)?;

    Ok(manifest)
}

fn offer(manifest: &Manifest, fetch: Fetch) -> Check {
    match newer(manifest, &current_version()) {
        Some((version, release)) => {
            Check::Available(Update { version, release: release.clone(), fetch })
        }
        None => Check::UpToDate,
    }
}

/// Asks autopatch for a newer Compass, after clearing what an earlier update left behind.
pub async fn check(running: &Running) -> Result<Check, UpdateError> {
    let swap = Swap::beside(&running.path);
    autopatch::blocking(move || swap.clean_up()).await?;

    if running.package == Package::AppImage {
        match autopatch::blocking(fetch_appimage_manifest).await? {
            Ok(manifest) => return Ok(offer(&manifest, Fetch::AppImage)),
            Err(UpdateError::Request(ureq::Error::StatusCode(404))) => {
                debug!("autopatch has no AppImage stream, checking the bare binary's");
            }
            Err(error) => return Err(error),
        }

        let manifest = autopatch::fetch_manifest(Stream::Compass).await?;
        return Ok(match newer(&manifest, &current_version()) {
            Some((version, _)) => Check::ReleasePage(version),
            None => Check::UpToDate,
        });
    }

    let manifest = autopatch::fetch_manifest(Stream::Compass).await?;

    Ok(offer(&manifest.clone(), Fetch::Stream(manifest)))
}

/// Downloads `update` beside the running file, checked against its manifest.
///
/// `progress` gets the bytes so far and the total when known, and can cancel.
pub async fn download(
    running: &Running,
    update: &Update,
    progress: impl FnMut(u64, Option<u64>) -> ControlFlow<()> + Send + 'static,
) -> Result<Swap, UpdateError> {
    let swap = Swap::beside(&running.path);
    let (release, staged) = (update.release.clone(), swap.staged.clone());
    match &update.fetch {
        Fetch::Stream(manifest) => {
            let version = release.version;
            autopatch::download(Stream::Compass, version, manifest.clone(), staged, progress)
                .await?;
        }
        Fetch::AppImage => {
            let url = appimage_download_url(DEFAULT_AUTOPATCH, &release.version);
            autopatch::blocking(move || {
                let planned = Download { url, expect: Some(&release) };
                net::download(&planned, &staged, progress).map_err(AutopatchError::from)
            })
            .await??;
        }
    }

    Ok(swap)
}

/// The new file, the replaced file and its backup, side by side so every rename stays on one disk.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Swap {
    pub target: PathBuf,
    staged: PathBuf,
    backup: PathBuf,
}

impl Swap {
    pub fn beside(target: &Path) -> Self {
        Self {
            target: target.to_owned(),
            staged: with_suffix(target, ".new"),
            backup: with_suffix(target, ".old"),
        }
    }

    /// Moves the old file aside and the downloaded one in, putting the old one back on failure.
    pub fn apply(&self) -> io::Result<()> {
        let permissions = fs::metadata(&self.target)?.permissions();
        // vfat, exFAT and ntfs3 refuse chmod; the mount options decide there.
        if let Err(error) = fs::set_permissions(&self.staged, permissions) {
            warn!(
                "can't copy the permissions onto {}: {error}",
                self.staged.display()
            );
        }

        fs::rename(&self.target, &self.backup)?;
        if let Err(error) = fs::rename(&self.staged, &self.target) {
            if let Err(back) = fs::rename(&self.backup, &self.target) {
                warn!(
                    "{} is left as {}: {back}",
                    self.target.display(),
                    self.backup.display()
                );
            }
            return Err(error);
        }

        Ok(())
    }

    /// Puts the old file back over the new one.
    pub fn roll_back(&self) -> io::Result<()> {
        fs::rename(&self.backup, &self.target)
    }

    /// Deletes the backup and any download, keeping the file that runs.
    pub fn clean_up(&self) {
        // A swap that failed both ways left the backup as the only copy.
        if self.target.is_file() {
            remove_leftover(&self.backup);
        }
        self.discard();
    }

    /// Deletes the download, finished or not, unless it's the only file left in place.
    pub fn discard(&self) {
        if !self.target.is_file() {
            return;
        }

        remove_leftover(&self.staged);
        remove_leftover(&with_suffix(&self.staged, ".part"));
    }
}

/// Windows refuses while the old Compass is still closing; the next check gets it.
fn remove_leftover(path: &Path) {
    if let Err(error) = fs::remove_file(path)
        && error.kind() != io::ErrorKind::NotFound
    {
        debug!("can't delete {}: {error}", path.display());
    }
}

fn with_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(suffix);
    name.into()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Captured from autopatch's `linux-x86` stream on 12-13-2026.
    const MANIFEST: &str = include_str!("../tests/fixtures/openshen/manifest-compass.json");

    fn manifest(latest: &str, listed: &[&str]) -> Manifest {
        let versions = listed
            .iter()
            .map(|version| {
                format!(r#"{{"version":"{version}","sha256":"aa","size":2,"released":null}}"#)
            })
            .collect::<Vec<_>>()
            .join(",");
        let json = format!(r#"{{"schema":1,"latest":"{latest}","versions":[{versions}]}}"#);

        serde_json::from_str(&json).expect("manifest JSON")
    }

    fn version(text: &str) -> Version {
        Version::parse(text).expect("version")
    }

    fn offered(manifest: &Manifest, current: &str) -> Option<String> {
        newer(manifest, &version(current)).map(|(version, _)| version.to_string())
    }

    #[test]
    fn each_os_and_arch_runs_as_its_own_package() {
        let exe = PathBuf::from("/opt/ys-compass/ys-compass");
        let appimage = PathBuf::from("/home/me/AppImages/ys_compass.appimage");
        let mount = PathBuf::from("/tmp/.mount_ys_comAbCd");
        let mounted = mount.join("usr/bin/ys-compass");
        let running = |os, arch, appimage: Option<&PathBuf>| {
            running_from(os, arch, exe.clone(), appimage.cloned(), None)
        };
        let from_mount = |appimage: &Path, appdir: &Path, exe: &Path| {
            running_from(
                "linux",
                "x86_64",
                exe.to_owned(),
                Some(appimage.to_owned()),
                Some(appdir.to_owned()),
            )
        };

        assert_eq!(
            running("windows", "x86_64", None),
            Some(Running { package: Package::Exe, path: exe.clone() }),
            "windows"
        );
        assert_eq!(
            running("linux", "x86_64", None),
            Some(Running { package: Package::Binary, path: exe.clone() }),
            "a bare binary"
        );
        assert_eq!(
            from_mount(&appimage, &mount, &mounted),
            Some(Running { package: Package::AppImage, path: appimage.clone() }),
            "an AppImage replaces the file, not the mount"
        );
        assert_eq!(
            from_mount(Path::new("ys_compass.appimage"), &mount, &mounted),
            Some(Running { package: Package::Binary, path: mounted.clone() }),
            "a relative APPIMAGE isn't the runtime's"
        );
        assert_eq!(
            from_mount(Path::new(""), &mount, &mounted),
            Some(Running { package: Package::Binary, path: mounted.clone() }),
            "an empty APPIMAGE"
        );
        assert_eq!(
            running("linux", "x86_64", Some(&appimage)),
            Some(Running { package: Package::Binary, path: exe.clone() }),
            "an APPIMAGE leaked with no APPDIR"
        );
        assert_eq!(
            from_mount(&appimage, Path::new("/tmp/.mount_HeroicXyZ"), &exe),
            Some(Running { package: Package::Binary, path: exe.clone() }),
            "another AppImage's APPIMAGE and APPDIR leaked to a bare binary"
        );
        assert_eq!(
            from_mount(&appimage, Path::new(""), &exe),
            Some(Running { package: Package::Binary, path: exe.clone() }),
            "an empty APPDIR"
        );
        assert_eq!(running("linux", "aarch64", None), None, "no arm64 stream");
        assert_eq!(
            running("windows", "aarch64", None),
            None,
            "no Windows arm64 stream"
        );
        assert_eq!(running("macos", "x86_64", None), None, "no macOS stream");
    }

    #[test]
    fn only_a_newer_latest_is_offered() {
        let listed = manifest("0.2.0", &["0.2.0", "0.1.0"]);

        assert_eq!(offered(&listed, "0.1.0"), Some("0.2.0".to_owned()), "newer");
        assert_eq!(offered(&listed, "0.2.0"), None, "the same");
        assert_eq!(offered(&listed, "0.3.0"), None, "older");
    }

    #[test]
    fn versions_compare_as_numbers_not_text() {
        let listed = manifest("0.10.0", &["0.10.0"]);

        assert_eq!(
            offered(&listed, "0.9.0"),
            Some("0.10.0".to_owned()),
            "0.10 after 0.9"
        );
        assert_eq!(
            offered(&manifest("0.9.0", &["0.9.0"]), "0.10.0"),
            None,
            "0.9 before 0.10"
        );
    }

    #[test]
    fn a_release_follows_its_pre_releases_and_build_metadata_is_ignored() {
        assert_eq!(
            offered(&manifest("0.2.0", &["0.2.0"]), "0.2.0-rc.1"),
            Some("0.2.0".to_owned()),
            "release after its candidate"
        );
        assert_eq!(
            offered(&manifest("0.2.0-rc.1", &["0.2.0-rc.1"]), "0.2.0"),
            None,
            "candidate before its release"
        );
        assert_eq!(
            offered(&manifest("0.2.0+linux", &["0.2.0+linux"]), "0.2.0"),
            None,
            "build metadata"
        );
    }

    #[test]
    fn an_unparsable_or_unlisted_latest_is_no_update() {
        for latest in ["7.2", "v0.2.0", "latest", ""] {
            assert_eq!(
                offered(&manifest(latest, &[latest]), "0.1.0"),
                None,
                "{latest:?}"
            );
        }
        assert_eq!(
            offered(&manifest("0.2.0", &["0.1.0"]), "0.1.0"),
            None,
            "not listed"
        );
    }

    #[test]
    fn the_captured_manifest_offers_nothing_to_its_own_version() {
        let captured: Manifest = serde_json::from_str(MANIFEST).expect("manifest JSON");

        assert_eq!(offered(&captured, "0.1.0"), None, "0.1.0");
        let (latest, release) = newer(&captured, &version("0.0.9")).expect("0.0.9 is behind");
        assert_eq!(latest, version("0.1.0"), "version");
        assert_eq!(release.size, 45_454_000, "the bare binary's size");
    }

    #[test]
    fn the_appimage_urls_take_their_own_platform_key() {
        for base in [
            "https://autopatch.openshen.net",
            "https://autopatch.openshen.net/",
        ] {
            assert_eq!(
                appimage_manifest_url(base),
                "https://autopatch.openshen.net/manifest/compass/linux-x86-appimage",
                "{base}"
            );
            assert_eq!(
                appimage_download_url(base, "0.2.0"),
                "https://autopatch.openshen.net/compass/linux-x86-appimage/0.2.0",
                "{base}"
            );
        }
    }

    #[test]
    fn the_swap_files_sit_beside_the_replaced_file() {
        let swap = Swap::beside(Path::new("/home/me/AppImages/ys_compass.appimage"));

        assert_eq!(
            swap.target,
            Path::new("/home/me/AppImages/ys_compass.appimage")
        );
        assert_eq!(
            swap.staged,
            Path::new("/home/me/AppImages/ys_compass.appimage.new")
        );
        assert_eq!(
            swap.backup,
            Path::new("/home/me/AppImages/ys_compass.appimage.old")
        );

        let exe = Swap::beside(Path::new(r"C:\Games\open-shen\ys-compass.exe"));
        assert_eq!(
            exe.staged,
            Path::new(r"C:\Games\open-shen\ys-compass.exe.new"),
            "exe"
        );
    }

    fn staged_swap(dir: &Path) -> Swap {
        let swap = Swap::beside(&dir.join("ys-compass"));
        fs::write(&swap.target, b"0.1.0").expect("old");
        fs::write(&swap.staged, b"0.2.0").expect("new");
        swap
    }

    #[test]
    fn a_swap_puts_the_new_file_in_and_keeps_the_old_one() {
        let dir = tempfile::tempdir().expect("temp dir");
        let swap = staged_swap(dir.path());

        swap.apply().expect("swap");

        assert_eq!(
            fs::read(&swap.target).expect("target"),
            b"0.2.0",
            "new in place"
        );
        assert_eq!(
            fs::read(&swap.backup).expect("backup"),
            b"0.1.0",
            "old kept"
        );
        assert!(!swap.staged.exists(), "nothing left staged");
    }

    #[cfg(unix)]
    #[test]
    fn the_new_file_takes_the_old_files_permissions() {
        use std::os::unix::fs::PermissionsExt as _;

        let dir = tempfile::tempdir().expect("temp dir");
        let swap = staged_swap(dir.path());
        fs::set_permissions(&swap.target, fs::Permissions::from_mode(0o750)).expect("chmod");
        fs::set_permissions(&swap.staged, fs::Permissions::from_mode(0o644)).expect("chmod");

        swap.apply().expect("swap");

        let mode = fs::metadata(&swap.target)
            .expect("target")
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o750, "executable like the old one");
    }

    #[test]
    fn a_swap_with_nothing_downloaded_leaves_the_old_file_in_place() {
        let dir = tempfile::tempdir().expect("temp dir");
        let swap = staged_swap(dir.path());
        fs::remove_file(&swap.staged).expect("drop the download");

        assert!(swap.apply().is_err(), "nothing to swap in");

        assert_eq!(
            fs::read(&swap.target).expect("target"),
            b"0.1.0",
            "old in place"
        );
        assert!(!swap.backup.exists(), "no backup left behind");
    }

    #[test]
    fn a_roll_back_puts_the_old_file_back() {
        let dir = tempfile::tempdir().expect("temp dir");
        let swap = staged_swap(dir.path());
        swap.apply().expect("swap");

        swap.roll_back().expect("roll back");

        assert_eq!(
            fs::read(&swap.target).expect("target"),
            b"0.1.0",
            "old back"
        );
        assert!(!swap.backup.exists(), "backup used up");
    }

    #[test]
    fn a_clean_up_deletes_the_leftovers_and_keeps_the_running_file() {
        let dir = tempfile::tempdir().expect("temp dir");
        let swap = staged_swap(dir.path());
        fs::write(&swap.backup, b"0.0.9").expect("backup");
        let part = dir.path().join("ys-compass.new.part");
        fs::write(&part, b"0.2").expect("part");

        swap.clean_up();
        swap.clean_up();

        assert_eq!(fs::read(&swap.target).expect("target"), b"0.1.0", "kept");
        assert!(!swap.staged.exists(), "staged");
        assert!(!swap.backup.exists(), "backup");
        assert!(!part.exists(), "part");
    }

    #[test]
    fn a_clean_up_keeps_the_backup_when_it_is_the_only_copy() {
        let dir = tempfile::tempdir().expect("temp dir");
        let swap = Swap::beside(&dir.path().join("ys-compass"));
        fs::write(&swap.backup, b"0.1.0").expect("backup");

        swap.clean_up();

        assert!(swap.backup.exists(), "the only copy stays");
    }

    #[test]
    fn a_discard_drops_the_download_and_nothing_else() {
        let dir = tempfile::tempdir().expect("temp dir");
        let swap = staged_swap(dir.path());
        fs::write(&swap.backup, b"0.0.9").expect("backup");

        swap.discard();

        assert!(!swap.staged.exists(), "download dropped");
        assert!(swap.backup.exists(), "backup kept");
        assert!(swap.target.exists(), "target kept");
    }

    #[test]
    fn a_discard_keeps_the_download_when_the_replaced_file_is_gone() {
        let dir = tempfile::tempdir().expect("temp dir");
        let swap = staged_swap(dir.path());
        fs::remove_file(&swap.target).expect("both renames failed");

        swap.discard();

        assert!(swap.staged.exists(), "the download stays");
    }
}
