//! Offline mode: the registry values the client patch trusts to start the server.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};
#[cfg(any(not(windows), test))]
use std::time::Duration;

use open_shen_install::locations::{self, Server};
use open_shen_install::state;
#[cfg(any(not(windows), test))]
use tokio::time::{self, Instant};

use super::ServerSettings;
use super::config::{self, ConfigError, Listener, WriteOutcome};
use super::local::{LocalError, ServerPaths};
#[cfg(not(windows))]
use crate::game::process::wineserver_running;
#[cfg(not(windows))]
use crate::game::user_reg;
use crate::network::Method;
use crate::settings;

/// How long a launch waits for the prefix's wineserver to save the registry and exit.
#[cfg(any(not(windows), test))]
const WINESERVER_WAIT: Duration = Duration::from_secs(5);
#[cfg(any(not(windows), test))]
const POLL: Duration = Duration::from_millis(250);

/// Keep in sync with the client patch's `REGISTRY_KEY` and value names.
const KEY: &str = r"Software\Open Shen";
const SERVER_PATH: &str = "ServerPath";
const SERVER_SHA256: &str = "ServerSha256";
const USER_DIR: &str = "UserDir";

/// The installer's `edit_reg` writes through one fixed temp file, so two writers clobber it.
static REGISTERING: Mutex<()> = Mutex::new(());

#[derive(Debug, thiserror::Error)]
pub enum OfflineError {
    #[error("the server has no keys in {}", .0.display())]
    MissingKeys(PathBuf),
    #[error("the server's user folder {:?} isn't an absolute path", .0)]
    UserDir(PathBuf),
    #[error("the Local server is running on the ports Offline's server needs")]
    LocalServerRunning,
    #[error("the Server page is downloading the server")]
    ServerDownloading,
    #[error("{0:?} port {1} is in use")]
    PortBusy(Listener, u16),
    #[error("the registry names {}, which a portable Compass won't repoint", .0.display())]
    OtherServer(PathBuf),
    #[cfg(windows)]
    #[error("HKLM can't be written without administrator rights")]
    NotAdmin,
    #[cfg(not(windows))]
    #[error("a wineserver still runs in {}", .0.display())]
    WineserverRunning(PathBuf),
    #[error("server download: {0}")]
    Download(#[from] LocalError),
    #[error("server registration: {0}")]
    Registry(#[from] open_shen_install::Error),
    #[error(transparent)]
    Config(#[from] ConfigError),
}

/// Where Compass keeps its data: a portable copy repoints only its own binary's values.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Layout {
    Installed,
    Portable,
}

impl Layout {
    pub fn of(data_dir: &Path) -> Self {
        if settings::is_portable(data_dir) {
            Self::Portable
        } else {
            Self::Installed
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Registration {
    /// The values already named this binary and its hash.
    Current,
    Written,
}

/// A registry a new binary is registered in after a download.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Target {
    /// One an Offline install launches with: HKLM, or the install's `pfx`.
    Offline(Option<PathBuf>),
    /// The installer's own, rewritten only while it already names this binary.
    Installer(Option<PathBuf>),
}

/// Picks what `register` does when the registry holds `current` and the server is `wanted`.
fn decide(
    current: Option<&Server>,
    wanted: &Server,
    layout: Layout,
) -> Result<Registration, OfflineError> {
    let Some(current) = current else {
        return Ok(Registration::Written);
    };

    if current == wanted {
        return Ok(Registration::Current);
    }

    if layout == Layout::Portable && current.exe != wanted.exe {
        return Err(OfflineError::OtherServer(current.exe.clone()));
    }

    Ok(Registration::Written)
}

/// Refuses an Offline launch whose server has no keys or no usable user folder.
///
/// A missing binary or `resources.zip` is the launch's to download.
pub fn check_files(paths: &ServerPaths) -> Result<(), OfflineError> {
    // An unset `UserDir` reads back as "", and a relative one resolves against the game's folder.
    if !paths.user_dir().is_absolute() {
        return Err(OfflineError::UserDir(paths.user_dir().to_owned()));
    }

    let keys = paths.keys_dir();
    if !keys.is_dir() {
        return Err(OfflineError::MissingKeys(keys));
    }

    Ok(())
}

/// Writes `open-shen.toml` from the install's settings as Local only, unless it was hand-edited.
pub fn write_config(
    paths: &ServerPaths,
    settings: &ServerSettings,
    last_sha256: Option<&str>,
) -> Result<WriteOutcome, OfflineError> {
    let text = config::open_shen_toml(settings, &paths.resources, Method::LocalOnly)?;
    fs::create_dir_all(&paths.working_dir).map_err(ConfigError::Io)?;

    Ok(config::write_guarded(&paths.config(), &text, last_sha256)?)
}

/// Refuses a launch while another program holds a port `open-shen.toml` binds.
///
/// Reads the file on disk, so a hand-edited config's ports count.
pub fn check_ports(paths: &ServerPaths) -> Result<(), OfflineError> {
    let text = fs::read_to_string(paths.config()).map_err(ConfigError::Io)?;
    match config::busy_listener(&config::listeners(&text)) {
        Some((listener, addr)) => Err(OfflineError::PortBusy(listener, addr.port())),
        None => Ok(()),
    }
}

/// Makes the registry name `paths`' binary and its current hash: HKLM, or `pfx`'s `system.reg`.
pub fn register(
    paths: &ServerPaths,
    layout: Layout,
    pfx: Option<&Path>,
) -> Result<Registration, OfflineError> {
    let _one_at_a_time = REGISTERING.lock().unwrap_or_else(PoisonError::into_inner);

    let wanted = Server::hash(paths.install_dir(), paths.user_dir())?;
    let registration = decide(registered(pfx).as_ref(), &wanted, layout)?;
    if registration == Registration::Written {
        refuse_unwritable(paths, &wanted, pfx)?;
        locations::write_server(&wanted, pfx)?;
    }

    Ok(registration)
}

/// Would `register` write anything, so a launch knows whether to wait for the wineserver?
#[cfg(not(windows))]
pub fn needs_register(
    paths: &ServerPaths,
    layout: Layout,
    pfx: Option<&Path>,
) -> Result<bool, OfflineError> {
    let wanted = Server::hash(paths.install_dir(), paths.user_dir())?;
    let registration = decide(registered(pfx).as_ref(), &wanted, layout)?;

    Ok(registration == Registration::Written)
}

#[cfg(windows)]
fn refuse_unwritable(
    paths: &ServerPaths,
    wanted: &Server,
    _pfx: Option<&Path>,
) -> Result<(), OfflineError> {
    if locations::server_needs_admin(Some(wanted), paths.install_dir()) {
        return Err(OfflineError::NotAdmin);
    }

    Ok(())
}

/// Refuses a `pfx` whose wineserver runs: it saves its own copy over our edit as it exits.
#[cfg(not(windows))]
fn refuse_unwritable(
    _paths: &ServerPaths,
    _wanted: &Server,
    pfx: Option<&Path>,
) -> Result<(), OfflineError> {
    match pfx {
        Some(pfx) if wineserver_running(pfx) => {
            Err(OfflineError::WineserverRunning(pfx.to_owned()))
        }
        _ => Ok(()),
    }
}

/// Registers a freshly downloaded binary in `target`, or `None` when that one isn't ours to touch.
///
/// A prefix with no `system.reg` yet is skipped: its first launch registers.
pub fn reregister(
    paths: &ServerPaths,
    layout: Layout,
    target: &Target,
) -> Result<Option<Registration>, OfflineError> {
    let pfx = match target {
        Target::Offline(Some(pfx)) if !pfx.join("system.reg").is_file() => return Ok(None),
        Target::Offline(pfx) => pfx.as_deref(),
        Target::Installer(pfx) => {
            let pfx = pfx.as_deref();
            if registered(pfx).is_none_or(|current| current.exe != paths.binary) {
                return Ok(None);
            }

            pfx
        }
    };

    register(paths, layout, pfx).map(Some)
}

/// Finds the `pfx` the installer registered its server in, if it set one up.
pub fn installer_prefix() -> Option<PathBuf> {
    state::find_installed()?
        .wine_prefix
        .filter(|pfx| !pfx.as_os_str().is_empty())
}

/// Waits up to `WINESERVER_WAIT` for the wineserver serving `pfx` to exit.
///
/// `register` refuses while it still runs.
#[cfg(not(windows))]
pub async fn wait_for_wineserver(pfx: &Path) {
    wait_while(|| wineserver_running(pfx), WINESERVER_WAIT).await;
}

/// Polls `running` until it turns false.
///
/// False when it's still true after `timeout`.
#[cfg(any(not(windows), test))]
async fn wait_while(mut running: impl FnMut() -> bool, timeout: Duration) -> bool {
    let deadline = Instant::now() + timeout;
    while running() {
        if Instant::now() >= deadline {
            return false;
        }
        time::sleep(POLL).await;
    }

    true
}

/// Reads the values the registry holds now, if it names a server at all.
#[cfg(windows)]
fn registered(_pfx: Option<&Path>) -> Option<Server> {
    use winreg::RegKey;
    use winreg::enums::{HKEY_LOCAL_MACHINE, KEY_READ, KEY_WOW64_64KEY};

    let key = RegKey::predef(HKEY_LOCAL_MACHINE)
        .open_subkey_with_flags(KEY, KEY_READ | KEY_WOW64_64KEY)
        .ok()?;
    let value = |name: &str| key.get_value::<String, _>(name).ok();

    Some(Server {
        exe: value(SERVER_PATH)?.into(),
        sha256: value(SERVER_SHA256).unwrap_or_default(),
        user_dir: value(USER_DIR).unwrap_or_default().into(),
    })
}

/// Reads the values the registry holds now, if it names a server at all.
#[cfg(not(windows))]
fn registered(pfx: Option<&Path>) -> Option<Server> {
    let text = fs::read_to_string(pfx?.join("system.reg")).ok()?;
    let value = |name: &str| user_reg::read_string(&text, KEY, name);

    Some(Server {
        exe: unix_path(&value(SERVER_PATH)?),
        sha256: value(SERVER_SHA256).unwrap_or_default(),
        user_dir: value(USER_DIR).map_or_else(PathBuf::new, |dir| unix_path(&dir)),
    })
}

/// `Z:\home\a` -> `/home/a`. Any other drive stays as written, so it never matches ours.
#[cfg(not(windows))]
fn unix_path(wine_path: &str) -> PathBuf {
    let Some(rest) = wine_path
        .strip_prefix("Z:")
        .or_else(|| wine_path.strip_prefix("z:"))
    else {
        return PathBuf::from(wine_path);
    };

    PathBuf::from(rest.replace('\\', "/"))
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::sync::atomic::{AtomicU32, Ordering};

    use open_shen_install::paths;

    use super::*;

    fn server(exe: &str, sha256: &str) -> Server {
        Server {
            exe: PathBuf::from(exe),
            sha256: sha256.to_owned(),
            user_dir: PathBuf::from("/data"),
        }
    }

    #[test]
    fn values_that_already_match_are_left_alone() {
        let wanted = server("/os/open-shen", "aa");

        for layout in [Layout::Installed, Layout::Portable] {
            let decided = decide(Some(&wanted), &wanted, layout);

            assert!(matches!(decided, Ok(Registration::Current)), "{layout:?}");
        }
    }

    #[test]
    fn a_portable_compass_writes_only_over_nothing_or_the_same_binary() {
        let wanted = server("/portable/open-shen", "aa");
        let stale = server("/portable/open-shen", "bb");
        let other = server("/installed/open-shen", "aa");

        let empty = decide(None, &wanted, Layout::Portable);
        let rehash = decide(Some(&stale), &wanted, Layout::Portable);
        let refused = decide(Some(&other), &wanted, Layout::Portable);

        assert!(matches!(empty, Ok(Registration::Written)), "nothing yet");
        assert!(matches!(rehash, Ok(Registration::Written)), "same file");
        assert!(
            matches!(refused, Err(OfflineError::OtherServer(exe)) if exe == other.exe),
            "another binary"
        );
    }

    #[test]
    fn an_installed_compass_repoints_values_naming_another_binary() {
        let wanted = server("/installed/open-shen", "aa");
        let other = server("/portable/open-shen", "aa");

        let decided = decide(Some(&other), &wanted, Layout::Installed);

        assert!(matches!(decided, Ok(Registration::Written)));
    }

    #[test]
    fn the_portable_marker_folder_is_the_portable_layout() {
        assert_eq!(
            Layout::of(Path::new("/games/compass/ys-compass-data")),
            Layout::Portable,
            "portable"
        );
        assert_eq!(
            Layout::of(Path::new("/home/me/.local/share/ys-compass")),
            Layout::Installed,
            "installed"
        );
    }

    /// A server layout in a temp folder, with every file the patch needs.
    fn layout_with_files(root: &Path) -> ServerPaths {
        let paths = ServerPaths {
            binary: paths::server_exe(&root.join("install")),
            resources: root.join("user/resources.zip"),
            working_dir: root.join("user/server"),
        };
        fs::create_dir_all(paths.install_dir()).unwrap();
        fs::create_dir_all(paths.keys_dir()).unwrap();
        fs::write(&paths.binary, b"abc").unwrap();
        fs::write(&paths.resources, b"zip").unwrap();
        make_executable(&paths.binary);

        paths
    }

    #[cfg(unix)]
    fn make_executable(path: &Path) {
        use std::os::unix::fs::PermissionsExt as _;

        fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
    }

    #[cfg(not(unix))]
    fn make_executable(_: &Path) {}

    #[test]
    fn a_launch_needs_the_keys_but_downloads_the_rest() {
        let root = tempfile::tempdir().unwrap();
        let paths = layout_with_files(root.path());
        fs::remove_file(&paths.binary).unwrap();
        fs::remove_file(&paths.resources).unwrap();

        let no_files = check_files(&paths);
        fs::remove_dir(paths.keys_dir()).unwrap();
        let no_keys = check_files(&paths);

        assert!(no_files.is_ok(), "no files: {no_files:?}");
        assert!(
            matches!(&no_keys, Err(OfflineError::MissingKeys(dir)) if *dir == paths.keys_dir()),
            "no keys: {no_keys:?}"
        );
    }

    #[test]
    fn a_missing_or_relative_user_folder_is_refused() {
        let in_user_dir = |user_dir: &str| ServerPaths {
            binary: paths::server_exe(Path::new("/opt/os")),
            resources: Path::new(user_dir).join("resources.zip"),
            working_dir: Path::new(user_dir).join("server"),
        };

        for user_dir in ["", "os"] {
            let checked = check_files(&in_user_dir(user_dir));

            assert!(
                matches!(&checked, Err(OfflineError::UserDir(dir)) if dir == Path::new(user_dir)),
                "{user_dir:?}: {checked:?}"
            );
        }
    }

    #[test]
    fn the_config_is_written_once_and_a_hand_edit_is_kept() {
        let root = tempfile::tempdir().unwrap();
        let paths = layout_with_files(root.path());
        let settings = ServerSettings::default();

        let first = write_config(&paths, &settings, None).unwrap();
        let WriteOutcome::Written { sha256 } = &first else {
            panic!("a missing file is written: {first:?}");
        };
        let text = fs::read_to_string(paths.config()).unwrap();
        fs::write(paths.config(), "# mine\n").unwrap();
        let edited = write_config(&paths, &settings, Some(sha256)).unwrap();

        assert!(text.contains("listen = \"127.0.0.1:8080\""), "{text}");
        assert_eq!(edited, WriteOutcome::HandEdited, "hand-edited");
        assert_eq!(fs::read_to_string(paths.config()).unwrap(), "# mine\n");
    }

    #[test]
    fn a_port_another_program_holds_refuses_the_launch() {
        use std::net::{TcpListener, UdpSocket};

        let root = tempfile::tempdir().unwrap();
        let paths = layout_with_files(root.path());
        let holder = TcpListener::bind("127.0.0.1:0").unwrap();
        let free_tcp = || {
            TcpListener::bind("127.0.0.1:0")
                .unwrap()
                .local_addr()
                .unwrap()
        };
        let free_udp = UdpSocket::bind("0.0.0.0:0").unwrap().local_addr().unwrap();
        let settings = ServerSettings {
            http_port: holder.local_addr().unwrap().port(),
            game_port: free_udp.port(),
            admin_port: free_tcp().port(),
            ..ServerSettings::default()
        };
        write_config(&paths, &settings, None).unwrap();

        let busy = check_ports(&paths);
        drop(holder);
        let free = check_ports(&paths);

        assert!(
            matches!(busy, Err(OfflineError::PortBusy(Listener::Http, port)) if port == settings.http_port),
            "{busy:?}"
        );
        assert!(free.is_ok(), "{free:?}");
    }

    #[tokio::test(start_paused = true)]
    async fn the_wait_ends_once_the_process_is_gone() {
        let polls = AtomicU32::new(0);

        let idle = wait_while(
            || polls.fetch_add(1, Ordering::Relaxed) < 3,
            WINESERVER_WAIT,
        )
        .await;

        assert!(idle, "stopped");
        assert_eq!(polls.load(Ordering::Relaxed), 4, "polled until it stopped");
    }

    #[tokio::test(start_paused = true)]
    async fn the_wait_gives_up_after_its_timeout() {
        let started = tokio::time::Instant::now();

        let idle = wait_while(|| true, WINESERVER_WAIT).await;

        assert!(!idle, "still running");
        assert!(
            started.elapsed() >= WINESERVER_WAIT,
            "waited the whole time"
        );
    }

    #[cfg(not(windows))]
    mod wine {
        use super::*;

        const SYSTEM_REG: &str =
            "WINE REGISTRY Version 2\n\n[Software\\\\Classes] 1\n\"A\"=\"b\"\n";

        fn prefix(root: &Path) -> PathBuf {
            let pfx = root.join("prefix/pfx");
            fs::create_dir_all(&pfx).unwrap();
            fs::write(pfx.join("system.reg"), SYSTEM_REG).unwrap();

            pfx
        }

        #[test]
        fn the_values_land_in_system_reg_and_read_back() {
            let root = tempfile::tempdir().unwrap();
            let paths = layout_with_files(root.path());
            let pfx = prefix(root.path());

            let first = register(&paths, Layout::Installed, Some(&pfx)).unwrap();
            let text = fs::read_to_string(pfx.join("system.reg")).unwrap();
            let second = register(&paths, Layout::Installed, Some(&pfx)).unwrap();

            assert_eq!(first, Registration::Written, "first");
            assert_eq!(second, Registration::Current, "second");
            assert_eq!(
                fs::read_to_string(pfx.join("system.reg")).unwrap(),
                text,
                "second left the file alone"
            );
            let read = registered(Some(&pfx)).expect("values");
            assert_eq!(read.exe, paths.binary, "exe");
            assert_eq!(read.user_dir, paths.user_dir(), "user folder");
            assert_eq!(
                read.sha256, "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad",
                "sha256 of abc"
            );
        }

        #[test]
        fn only_values_that_differ_need_registering() {
            let root = tempfile::tempdir().unwrap();
            let paths = layout_with_files(root.path());
            let pfx = prefix(root.path());

            let empty = needs_register(&paths, Layout::Installed, Some(&pfx)).unwrap();
            register(&paths, Layout::Installed, Some(&pfx)).unwrap();
            let current = needs_register(&paths, Layout::Installed, Some(&pfx)).unwrap();
            fs::write(&paths.binary, b"new bytes").unwrap();
            let rehash = needs_register(&paths, Layout::Installed, Some(&pfx)).unwrap();

            assert!(empty, "nothing registered yet");
            assert!(!current, "already current");
            assert!(rehash, "the binary changed");
        }

        #[test]
        fn a_non_ascii_path_reads_back_as_written() {
            let root = tempfile::tempdir().unwrap();
            let paths = layout_with_files(&root.path().join("données \"x\""));
            let pfx = prefix(root.path());

            register(&paths, Layout::Installed, Some(&pfx)).unwrap();

            let read = registered(Some(&pfx)).expect("values");
            assert_eq!(read.exe, paths.binary);
        }

        #[test]
        fn a_portable_compass_leaves_another_binary_registered() {
            let root = tempfile::tempdir().unwrap();
            let installed = layout_with_files(&root.path().join("installed"));
            let portable = layout_with_files(&root.path().join("portable"));
            let pfx = prefix(root.path());
            register(&installed, Layout::Installed, Some(&pfx)).unwrap();
            let before = fs::read_to_string(pfx.join("system.reg")).unwrap();

            let refused = register(&portable, Layout::Portable, Some(&pfx));

            assert!(
                matches!(&refused, Err(OfflineError::OtherServer(exe)) if *exe == installed.binary),
                "{refused:?}"
            );
            assert_eq!(fs::read_to_string(pfx.join("system.reg")).unwrap(), before);
        }

        #[test]
        fn registers_racing_on_one_prefix_all_land() {
            let root = tempfile::tempdir().unwrap();
            let pfx = prefix(root.path());
            let servers: Vec<ServerPaths> = (0..8)
                .map(|index| layout_with_files(&root.path().join(index.to_string())))
                .collect();

            let failures = std::thread::scope(|scope| {
                let racers: Vec<_> = servers
                    .iter()
                    .map(|paths| {
                        scope.spawn(|| {
                            (0..25)
                                .filter(|_| register(paths, Layout::Installed, Some(&pfx)).is_err())
                                .count()
                        })
                    })
                    .collect();

                racers
                    .into_iter()
                    .map(|racer| racer.join().unwrap())
                    .sum::<usize>()
            });

            assert_eq!(failures, 0);
        }

        #[test]
        fn a_download_skips_an_offline_prefix_not_created_yet() {
            let root = tempfile::tempdir().unwrap();
            let paths = layout_with_files(root.path());
            let pfx = root.path().join("prefixes/new/pfx");

            let skipped = reregister(
                &paths,
                Layout::Installed,
                &Target::Offline(Some(pfx.clone())),
            );

            assert!(matches!(skipped, Ok(None)), "{skipped:?}");
            assert!(!pfx.exists(), "left alone");
        }

        #[test]
        fn a_download_rewrites_the_installer_prefix_only_when_it_names_this_binary() {
            let root = tempfile::tempdir().unwrap();
            let ours = layout_with_files(&root.path().join("ours"));
            let other = layout_with_files(&root.path().join("other"));
            let (named, foreign, empty) = (
                prefix(&root.path().join("named")),
                prefix(&root.path().join("foreign")),
                prefix(&root.path().join("empty")),
            );
            register(&ours, Layout::Installed, Some(&named)).unwrap();
            fs::write(&ours.binary, b"new bytes").unwrap();
            register(&other, Layout::Installed, Some(&foreign)).unwrap();

            let installer = |pfx: &Path| Target::Installer(Some(pfx.to_owned()));
            let rehashed = reregister(&ours, Layout::Installed, &installer(&named)).unwrap();
            let skipped = reregister(&ours, Layout::Installed, &installer(&foreign)).unwrap();
            let offline = Target::Offline(Some(empty));
            let written = reregister(&ours, Layout::Installed, &offline).unwrap();

            assert_eq!(rehashed, Some(Registration::Written), "names this binary");
            assert_eq!(skipped, None, "names another");
            assert_eq!(written, Some(Registration::Written), "an Offline install's");
            let foreign_now = registered(Some(&foreign)).expect("values");
            assert_eq!(foreign_now.exe, other.binary, "foreign untouched");
            let named_now = registered(Some(&named)).expect("values");
            assert_ne!(
                named_now.sha256,
                registered(Some(&foreign)).expect("values").sha256,
                "rehashed"
            );
        }
    }
}
