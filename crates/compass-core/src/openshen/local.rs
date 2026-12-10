//! Where the Local server's files live, and fetching the ones that aren't there yet.

use std::io;
use std::ops::ControlFlow;
use std::path::{Path, PathBuf};

use open_shen_install::config::LATEST;
use open_shen_install::locations;
use open_shen_install::net::Stream;
use open_shen_install::paths;

use super::autopatch::{self, AutopatchError};
use crate::settings;

const CONFIG_FILE: &str = "open-shen.toml";
const RESOURCES_FILE: &str = "resources.zip";
const SERVER_DIR: &str = "server";

#[derive(Debug, thiserror::Error)]
pub enum LocalError {
    #[error("{0}")]
    Autopatch(#[from] AutopatchError),
    #[error("couldn't make {path} executable: {source}")]
    Executable { path: PathBuf, source: io::Error },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ServerFile {
    Binary,
    Resources,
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

    fn from_dirs(install_dir: &Path, user_dir: &Path) -> Self {
        Self {
            binary: paths::server_exe(install_dir),
            resources: user_dir.join(RESOURCES_FILE),
            working_dir: user_dir.join(SERVER_DIR),
        }
    }

    pub fn config(&self) -> PathBuf {
        self.working_dir.join(CONFIG_FILE)
    }

    /// The files not on disk, counting a binary without its execute bit on Unix.
    pub fn missing(&self) -> Vec<ServerFile> {
        [ServerFile::Binary, ServerFile::Resources]
            .into_iter()
            .filter(|file| !self.path(*file).is_file() || !self.runnable(*file))
            .collect()
    }

    #[cfg(unix)]
    fn runnable(&self, file: ServerFile) -> bool {
        use std::os::unix::fs::PermissionsExt as _;

        let executable = |path: &Path| {
            path.metadata()
                .is_ok_and(|metadata| metadata.permissions().mode() & 0o111 != 0)
        };
        file != ServerFile::Binary || executable(&self.binary)
    }

    #[cfg(not(unix))]
    fn runnable(&self, _: ServerFile) -> bool {
        true
    }

    fn path(&self, file: ServerFile) -> &Path {
        match file {
            ServerFile::Binary => &self.binary,
            ServerFile::Resources => &self.resources,
        }
    }
}

/// Downloads the latest release of `file` to its place in `paths`.
///
/// `progress` gets the bytes so far and the total when known, and can cancel.
pub async fn download(
    file: ServerFile,
    paths: &ServerPaths,
    progress: impl FnMut(u64, Option<u64>) -> ControlFlow<()> + Send + 'static,
) -> Result<(), LocalError> {
    let stream = match file {
        ServerFile::Binary => Stream::Bin,
        ServerFile::Resources => Stream::Resources,
    };
    let dest = paths.path(file).to_owned();

    let manifest = autopatch::fetch_manifest(stream).await?;
    autopatch::download(stream, LATEST.to_owned(), manifest, dest.clone(), progress).await?;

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
}
