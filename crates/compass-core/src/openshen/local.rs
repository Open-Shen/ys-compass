//! Where the Local server's files live, and fetching the ones that aren't there yet.

use std::io;
use std::ops::ControlFlow;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

use open_shen_install::{keys, locations, paths};
use tracing::{info, warn};

use super::autopatch::{self, AutopatchError};
use super::update::{self, Match, Part};
use crate::game::Version;
use crate::settings;

const CONFIG_FILE: &str = "open-shen.toml";
const RESOURCES_FILE: &str = "resources.zip";
const SERVER_DIR: &str = "server";

/// The installer's `keys::place` names its temp file by process id, so two calls clobber it.
static PLACING: Mutex<()> = Mutex::new(());

#[derive(Debug, thiserror::Error)]
pub enum LocalError {
    #[error(transparent)]
    Autopatch(#[from] AutopatchError),
    #[error("couldn't make {path} executable: {source}")]
    Executable { path: PathBuf, source: io::Error },
}

#[derive(Debug, thiserror::Error)]
pub enum KeysError {
    #[error("the server's user folder {:?} isn't an absolute path", .0)]
    UserDir(PathBuf),
    #[error("couldn't place the server's keys in {}: {source}", .dir.display())]
    Place {
        dir: PathBuf,
        source: Box<open_shen_install::Error>,
    },
    #[error("the server won't start with {:?} in its client keys", .0)]
    Rejected(Vec<PathBuf>),
}

/// What went wrong with a download, in the terms the UI explains it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DownloadFailure {
    /// The autopatch server couldn't be reached or answered garbage.
    Network,
    /// The file arrived but didn't match the manifest, so it was deleted.
    Damaged,
    /// The binary landed but couldn't be made executable.
    NotExecutable,
    Other,
}

impl LocalError {
    pub fn server_reason(&self) -> Option<&str> {
        match self {
            Self::Autopatch(error) => error.server_reason(),
            Self::Executable { .. } => None,
        }
    }

    pub fn failure(&self) -> DownloadFailure {
        use open_shen_install::Error;

        match self {
            Self::Executable { .. } => DownloadFailure::NotExecutable,
            Self::Autopatch(AutopatchError::Install(error)) => match &**error {
                Error::Request { .. }
                | Error::Status { .. }
                | Error::Parse { .. }
                | Error::Schema { .. } => DownloadFailure::Network,
                Error::Size { .. } | Error::Checksum { .. } | Error::Empty { .. } => {
                    DownloadFailure::Damaged
                }
                _ => DownloadFailure::Other,
            },
            Self::Autopatch(_) => DownloadFailure::Other,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ServerFile {
    Binary,
    Resources,
}

impl ServerFile {
    pub const fn part(self) -> Part {
        match self {
            Self::Binary => Part::Server,
            Self::Resources => Part::Resources,
        }
    }
}

/// How far a `download_all` has come: the file under way, none while the manifest loads.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DownloadProgress {
    pub file: Option<ServerFile>,
    pub done: u64,
    pub total: Option<u64>,
}

/// The server binary, its resource pack and the folder it runs in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ServerPaths {
    pub binary: PathBuf,
    pub resources: PathBuf,
    /// Holds `open-shen.toml`, `data/` and `resources/keys/`, which the server finds from here.
    pub working_dir: PathBuf,
}

impl ServerPaths {
    /// The installer's shared locations, or everything inside `data_dir` when it's portable.
    pub fn locate(data_dir: &Path) -> Self {
        if settings::is_portable(data_dir) {
            return Self::from_dirs(data_dir, data_dir);
        }

        match locations::read() {
            Some(found) => Self::from_dirs(&found.install_dir, &found.user_dir),
            None => Self::from_dirs(&paths::default_install_dir(), &paths::default_user_dir()),
        }
    }

    pub fn from_dirs(install_dir: &Path, user_dir: &Path) -> Self {
        Self {
            binary: paths::server_exe(install_dir),
            resources: user_dir.join(RESOURCES_FILE),
            working_dir: user_dir.join(SERVER_DIR),
        }
    }

    pub fn config(&self) -> PathBuf {
        self.working_dir.join(CONFIG_FILE)
    }

    pub fn keys_dir(&self) -> PathBuf {
        keys::dir(self.user_dir())
    }

    /// The installer's `install_dir`, where `Server::hash` finds the binary.
    pub fn install_dir(&self) -> &Path {
        self.binary
            .parent()
            .expect("`server_exe` joins a file name")
    }

    /// The installer's `user_dir`, the patch's `UserDir`.
    pub fn user_dir(&self) -> &Path {
        self.working_dir
            .parent()
            .expect("`from_dirs` joins the server folder")
    }

    /// The files not on disk, counting a binary without its execute bit on Unix.
    pub fn missing(&self) -> Vec<ServerFile> {
        [ServerFile::Binary, ServerFile::Resources]
            .into_iter()
            .filter(|file| {
                let path = self.path(*file);
                !path.is_file() || (*file == ServerFile::Binary && !is_executable(path))
            })
            .collect()
    }

    fn path(&self, file: ServerFile) -> &Path {
        match file {
            ServerFile::Binary => &self.binary,
            ServerFile::Resources => &self.resources,
        }
    }
}

#[cfg(unix)]
fn is_executable(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt as _;

    path.metadata()
        .is_ok_and(|metadata| metadata.permissions().mode() & 0o111 != 0)
}

#[cfg(not(unix))]
fn is_executable(_: &Path) -> bool {
    true
}

/// Downloads the release of `file` that `game` takes to its place in `paths`.
///
/// `progress` gets the bytes so far and the total when known, and can cancel.
pub async fn download(
    file: ServerFile,
    game: Option<Version>,
    paths: &ServerPaths,
    progress: impl FnMut(u64, Option<u64>) -> ControlFlow<()> + Send + 'static,
) -> Result<(), LocalError> {
    let part = file.part();
    let dest = paths.path(file).to_owned();

    let listing = update::listing(part).await?;
    let picked = update::pick(&listing, game, part.fit());
    if picked.matched == Match::Latest {
        warn!("no {part:?} release names game {game:?}, so its latest stands in");
    }

    let version = picked.release.version.clone();
    autopatch::download(
        part.stream(),
        version,
        listing.manifest,
        dest.clone(),
        progress,
    )
    .await?;

    // Autopatch serves the bare binary, without the execute bit a release archive keeps.
    #[cfg(unix)]
    if file == ServerFile::Binary {
        use std::fs::{self, Permissions};
        use std::os::unix::fs::PermissionsExt as _;

        fs::set_permissions(&dest, Permissions::from_mode(0o755))
            .map_err(|source| LocalError::Executable { path: dest, source })?;
    }

    Ok(())
}

/// Downloads each of `files` in turn, until `progress` breaks.
///
/// A failed file doesn't stop the rest. Each failure is logged and the first is returned.
pub async fn download_all(
    files: Vec<ServerFile>,
    game: Option<Version>,
    paths: &ServerPaths,
    progress: impl Fn(DownloadProgress) -> ControlFlow<()> + Clone + Send + 'static,
) -> Result<(), LocalError> {
    let mut first_failure = None;
    for file in files {
        let report = progress.clone();
        let downloaded = download(file, game, paths, move |done, total| {
            report(DownloadProgress { file: Some(file), done, total })
        })
        .await;
        let Err(error) = downloaded else {
            continue;
        };

        warn!("couldn't download the server's {file:?}: {error}");
        first_failure.get_or_insert(error);
        // Stop on a cancel, which fails the file too.
        if progress(DownloadProgress::default()).is_break() {
            break;
        }
    }

    first_failure.map_or(Ok(()), Err)
}

/// The folder `place_keys` writes to.
///
/// Refused unless `UserDir` is absolute: a relative one lands under Compass's working folder.
fn keys_target(paths: &ServerPaths) -> Result<PathBuf, KeysError> {
    if paths.user_dir().is_absolute() {
        Ok(paths.keys_dir())
    } else {
        Err(KeysError::UserDir(paths.user_dir().to_owned()))
    }
}

/// Places the server keys `paths` lacks as the installer does, never replacing one.
///
/// Refuses, writing nothing, while a client key file would stop the server from starting.
pub fn place_keys(paths: &ServerPaths) -> Result<(), KeysError> {
    let dir = keys_target(paths)?;
    // `place` never adds a file `rejected` lists, so one check up front covers both.
    let rejected = keys::rejected(&dir);
    if !rejected.is_empty() {
        return Err(KeysError::Rejected(rejected));
    }

    let _one_at_a_time = PLACING.lock().unwrap_or_else(PoisonError::into_inner);
    let written = keys::place(&dir)
        .map_err(|source| KeysError::Place { dir: dir.clone(), source: Box::new(source) })?;
    if !written.is_empty() {
        info!("placed the server keys {written:?}");
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    #[test]
    fn portable_keeps_every_server_file_in_the_data_folder() {
        let data = Path::new("/portable/ys-compass-data");

        let paths = ServerPaths::locate(data);

        assert_eq!(paths.binary, paths::server_exe(data), "binary");
        assert_eq!(paths.resources, data.join("resources.zip"), "resources");
        assert_eq!(paths.working_dir, data.join("server"), "working folder");
        assert_eq!(paths.config(), data.join("server/open-shen.toml"), "config");
        assert_eq!(paths.install_dir(), data, "install folder");
        assert_eq!(paths.user_dir(), data, "user folder");
    }

    #[test]
    fn the_installer_layout_splits_the_binary_from_the_user_folder() {
        let paths = ServerPaths::from_dirs(Path::new("/opt/os"), Path::new("/home/me/os"));

        assert_eq!(
            paths.binary,
            paths::server_exe(Path::new("/opt/os")),
            "binary"
        );
        assert_eq!(
            paths.resources,
            Path::new("/home/me/os/resources.zip"),
            "resources"
        );
        assert_eq!(
            paths.working_dir,
            Path::new("/home/me/os/server"),
            "working folder"
        );
        assert_eq!(paths.install_dir(), Path::new("/opt/os"), "install folder");
        assert_eq!(paths.user_dir(), Path::new("/home/me/os"), "user folder");
    }

    #[test]
    fn only_the_files_not_on_disk_are_missing() {
        let dir = tempfile::tempdir().unwrap();
        let paths = ServerPaths::from_dirs(dir.path(), dir.path());

        let none = paths.missing();
        fs::write(&paths.resources, "zip").unwrap();
        let binary_only = paths.missing();

        assert_eq!(
            none,
            [ServerFile::Binary, ServerFile::Resources],
            "both missing"
        );
        assert_eq!(binary_only, [ServerFile::Binary], "resources present");
    }

    #[cfg(unix)]
    #[test]
    fn a_binary_without_the_execute_bit_is_missing_so_download_repairs_it() {
        use std::os::unix::fs::PermissionsExt as _;

        let dir = tempfile::tempdir().unwrap();
        let paths = ServerPaths::from_dirs(dir.path(), dir.path());
        fs::create_dir_all(paths.binary.parent().unwrap()).unwrap();
        fs::write(&paths.binary, "elf").unwrap();
        fs::write(&paths.resources, "zip").unwrap();

        fs::set_permissions(&paths.binary, fs::Permissions::from_mode(0o644)).unwrap();
        let plain = paths.missing();
        fs::set_permissions(&paths.binary, fs::Permissions::from_mode(0o755)).unwrap();
        let executable = paths.missing();

        assert_eq!(plain, [ServerFile::Binary], "no execute bit");
        assert_eq!(executable, [], "executable");
    }

    #[test]
    fn only_a_refusal_with_a_body_carries_the_servers_reason() {
        let install = |error: open_shen_install::Error| LocalError::Autopatch(error.into());
        let status = |reason: Option<&str>| open_shen_install::Error::Status {
            url: "https://autopatch.example/client".to_owned(),
            status: 404,
            reason: reason.map(str::to_owned),
        };

        let refused = install(status(Some("No release yet.")));
        assert_eq!(refused.server_reason(), Some("No release yet."), "reason");
        assert_eq!(install(status(None)).server_reason(), None, "empty body");
        let page = status(Some(
            "<?xml version=\"1.0\"?><Error><Code>NoSuchKey</Code></Error>",
        ));
        assert_eq!(install(page).server_reason(), None, "error page");
        let lines = status(Some("Forbidden\nby the proxy"));
        assert_eq!(install(lines).server_reason(), None, "several lines");
        assert_eq!(
            install(open_shen_install::Error::Cancelled).server_reason(),
            None,
            "not a refusal"
        );
    }

    #[test]
    fn download_failures_sort_into_what_the_page_can_explain() {
        let install = |error: open_shen_install::Error| LocalError::Autopatch(error.into());
        let url = || "https://autopatch.example/bin".to_owned();

        assert_eq!(
            install(open_shen_install::Error::Checksum { url: url() }).failure(),
            DownloadFailure::Damaged,
            "checksum"
        );
        assert_eq!(
            install(open_shen_install::Error::Size { url: url(), got: 1, want: 2 }).failure(),
            DownloadFailure::Damaged,
            "size"
        );
        assert_eq!(
            install(open_shen_install::Error::Cancelled).failure(),
            DownloadFailure::Other,
            "cancelled"
        );
        let executable = LocalError::Executable {
            path: PathBuf::from("open-shen"),
            source: io::Error::other("read-only"),
        };
        assert_eq!(
            executable.failure(),
            DownloadFailure::NotExecutable,
            "chmod"
        );
    }

    #[test]
    fn keys_go_only_into_an_absolute_user_folder() {
        let root = tempfile::tempdir().unwrap();
        let in_user_dir = |user_dir: &Path| ServerPaths::from_dirs(root.path(), user_dir);

        for user_dir in ["", "os"] {
            let target = keys_target(&in_user_dir(Path::new(user_dir)));

            assert!(
                matches!(&target, Err(KeysError::UserDir(dir)) if dir == Path::new(user_dir)),
                "{user_dir:?}: {target:?}"
            );
        }
        assert_eq!(
            keys_target(&in_user_dir(root.path())).unwrap(),
            root.path().join("server").join("resources").join("keys")
        );
    }

    #[test]
    fn keys_placed_from_many_threads_at_once_all_land() {
        for _ in 0..5 {
            let dir = tempfile::tempdir().unwrap();
            let paths = ServerPaths::from_dirs(dir.path(), dir.path());

            let failures = std::thread::scope(|scope| {
                let racers: Vec<_> = (0..8)
                    .map(|_| scope.spawn(|| place_keys(&paths).is_err()))
                    .collect();

                racers
                    .into_iter()
                    .filter_map(|racer| racer.join().unwrap().then_some(()))
                    .count()
            });

            assert_eq!(failures, 0);
        }
    }

    #[test]
    fn a_client_key_the_server_refuses_stops_placing_before_any_write() {
        let dir = tempfile::tempdir().unwrap();
        let paths = ServerPaths::from_dirs(dir.path(), dir.path());
        let stray = paths.keys_dir().join("client").join("x.der");
        fs::create_dir_all(stray.parent().unwrap()).unwrap();
        fs::write(&stray, "mine").unwrap();

        let placed = place_keys(&paths);

        assert!(
            matches!(&placed, Err(KeysError::Rejected(files)) if *files == [stray]),
            "{placed:?}"
        );
        assert!(
            !paths.keys_dir().join("server.der").exists(),
            "nothing written"
        );
    }
}
