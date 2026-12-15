//! The Local server's `open-shen.toml`, written from `ServerSettings`.

use std::fs::{self, File};
use std::io::{self, Write as _};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, TcpListener, UdpSocket};
use std::path::{Path, PathBuf};

use open_shen_install::server_config::{self, AdminToken, GRANT_ALL};
pub use open_shen_install::server_config::{
    ADMIN_TOKEN_ENV, ConfigError as SettingsError, DEFAULT_SHUTDOWN_TIMEOUT_MS, is_region_name,
};
use open_shen_install::state;
use sha2::{Digest, Sha256};

use super::stop::Os;
use super::{DEFAULT_GAME_PORT, ServerSettings, to_hex, update};
use crate::game::Version;
use crate::network::{Method, Ports};
#[cfg(unix)]
use crate::settings::OWNER_ONLY;

/// The installer's line for its `ACCEPT_VERSION`, which a newer server's list replaces.
const INSTALLER_ACCEPT: &str = "accept_versions = [\"7.2\"]";

/// The games a server newer than 0.1.5 speaks, whatever the installs run.
const NEWER_SERVER_ACCEPTS: [(u32, u32); 2] = [(7, 2), (7, 3)];

/// The released servers 0.1.0 to 0.1.5, Linux then Windows: none has a 7.3 codec.
const LEGACY_SERVERS: [&str; 12] = [
    "7f9fb627c50829187d3e4a6c7e2acabb839745acd23754b381cb6a65b36b52b4",
    "75d5be05ef1c0922f49140609436bc37b8227ec77cd73370e32db439330aa471",
    "79d8e6257c3bfe8e05ea2655a3f5e4c38d5a6c431323c5c6dd012b29700a3955",
    "7d81fec71c8e2148ba4b0183924d3f1228681ddf877cdf5196ea617d9254e249",
    "19dc06b150ecd2fd6ceeb24708e741daede57100f5e57baab331fdaee1b7f90a",
    "a236ceefb8d3514e25aaabaa08b1f469fa43e3032f105fafbb3000d25c23488a",
    "b10e2dcbbfdc94e7650373c128a1e4b7cc53b6ed9aff57a9fa5ee9abe39a1af0",
    "a04503f3af06ff8e62a795c8f2fbdf6876841035efa65c0b587db3bba44f08d5",
    "fbcae3ed8a554cae7725f8a87b7622dd3e531d909674d7d77a1d28113ac0a61c",
    "7d496385e9078cfd9bd6f40ed8a35341382f7bced7b666bb7368157aefad3dea",
    "45f37e8e0f9a4cb6aceb22137800ea2e3c1da9a3ea8b95a96cb4378093a59476",
    "0d2a4b9e34067a87752652be5abb513237f64a8a294ed889cdec51276fc92b12",
];

/// The kept server binary, which decides whether the region accepts 7.3.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ServerBuild {
    /// A release up to 0.1.5, or a binary that's missing or can't be hashed.
    Legacy,
    /// A newer release, or a server placed by hand.
    Newer,
}

impl ServerBuild {
    pub fn of(binary: &Path) -> Self {
        Self::from_sha256(update::kept_sha256(binary).as_deref())
    }

    fn from_sha256(sha256: Option<&str>) -> Self {
        match sha256 {
            Some(sha256) if !LEGACY_SERVERS.contains(&sha256) => Self::Newer,
            _ => Self::Legacy,
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    #[error(transparent)]
    Settings(#[from] SettingsError),
    #[error("config file: {0}")]
    Io(#[from] io::Error),
}

/// The sockets a server binds, as named in `open-shen.toml`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Listener {
    Http,
    Game,
    Admin,
}

#[derive(Debug, PartialEq, Eq)]
pub enum WriteOutcome {
    /// Store this sha256 as the last version Compass wrote.
    Written { sha256: String },
    /// The file changed since Compass last wrote it, so it was left alone.
    HandEdited,
}

/// The installer's `open-shen.toml`, with the admin token inline so it runs without Compass.
///
/// A legacy server's region accepts the installer's 7.2 alone.
/// A newer one's accepts 7.2, 7.3 and every `major.minor` of `games`.
pub fn open_shen_toml(
    settings: &ServerSettings,
    resources: &Path,
    method: Method,
    build: ServerBuild,
    games: &[Version],
) -> Result<String, ConfigError> {
    let text = server_config::open_shen_toml(settings, resources, method, AdminToken::Inline)?;
    if build == ServerBuild::Legacy {
        return Ok(text);
    }

    let mut accepted: Vec<(u32, u32)> = NEWER_SERVER_ACCEPTS
        .into_iter()
        .chain(games.iter().map(|game| (game.major, game.minor)))
        .collect();
    accepted.sort_unstable();
    accepted.dedup();

    let quoted: Vec<String> = accepted
        .iter()
        .map(|(major, minor)| format!("\"{major}.{minor}\""))
        .collect();
    let accept = format!("accept_versions = [{}]", quoted.join(", "));

    Ok(text.replacen(INSTALLER_ACCEPT, &accept, 1))
}

/// Writes `contents` unless the file holds edits neither Compass nor the installer made.
///
/// `last_sha256` is the hash a previous call returned.
/// Store the new hash right away, or the next call takes Compass's own file as hand-edited.
pub fn write_guarded(
    path: &Path,
    contents: &str,
    last_sha256: Option<&str>,
) -> Result<WriteOutcome, ConfigError> {
    if hand_edited(path, contents, last_sha256)?.is_some() {
        return Ok(WriteOutcome::HandEdited);
    }

    replace(path, contents.as_bytes())?;

    Ok(WriteOutcome::Written { sha256: sha256_hex(contents.as_bytes()) })
}

/// The file at `path` when `write_guarded` would keep it as hand-edited, else None.
pub fn hand_edited(
    path: &Path,
    contents: &str,
    last_sha256: Option<&str>,
) -> Result<Option<String>, ConfigError> {
    let current = match fs::read(path) {
        Ok(current) => current,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error.into()),
    };

    let sha256 = sha256_hex(&current);
    let installer_sha256 = state::find_installed().and_then(|state| state.server_config_sha256);
    if is_own(&sha256, contents, last_sha256, installer_sha256.as_deref()) {
        return Ok(None);
    }

    Ok(Some(String::from_utf8_lossy(&current).into_owned()))
}

/// Did Compass or the installer write the file hashed `sha256`, so Compass may rewrite it?
fn is_own(
    sha256: &str,
    contents: &str,
    last_sha256: Option<&str>,
    installer_sha256: Option<&str>,
) -> bool {
    let accepting_7_2 = with_installer_accept(contents);
    let written = [contents, accepting_7_2.as_str()].into_iter().any(|text| {
        sha256 == sha256_hex(text.as_bytes())
            || sha256 == sha256_hex(text.replacen(GRANT_ALL, "", 1).as_bytes())
    });

    written || [last_sha256, installer_sha256].contains(&Some(sha256))
}

/// `contents` with the installer's accept line put back, as an older Compass wrote it.
fn with_installer_accept(contents: &str) -> String {
    let mut text = contents.to_owned();
    if let Some(start) = text.find("accept_versions = [")
        && let Some(length) = text[start..].find(']')
    {
        text.replace_range(start..=start + length, INSTALLER_ACCEPT);
    }

    text
}

/// Writes a temp file beside `path` and renames it over, so a crash never leaves half a file.
fn replace(path: &Path, contents: &[u8]) -> io::Result<()> {
    let mut temp = path.as_os_str().to_owned();
    temp.push(".tmp");
    let temp = PathBuf::from(temp);

    let written = File::create(&temp)
        .and_then(|mut file| {
            // It holds the admin token.
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt as _;
                file.set_permissions(fs::Permissions::from_mode(OWNER_ONLY))?;
            }
            file.write_all(contents)?;
            file.sync_all()
        })
        .and_then(|()| fs::rename(&temp, path));
    if written.is_err() {
        let _ = fs::remove_file(&temp);
    }

    written
}

/// Where a client on this machine reaches the HTTP listener `config_text` binds.
///
/// An unspecified address answers on IPv4 loopback.
/// None for a scope id or port 0, which the patch's `--server` refuses.
pub fn local_address(config_text: &str) -> Option<SocketAddr> {
    let table: toml::Table = config_text.parse().ok()?;
    let listen = table.get("sdk")?.get("http")?.get("listen")?.as_str()?;
    let address: SocketAddr = listen.parse().ok()?;

    let scoped = matches!(address, SocketAddr::V6(v6) if v6.scope_id() != 0);
    if scoped || address.port() == 0 {
        return None;
    }

    if address.ip().is_unspecified() {
        return Some(SocketAddr::from((Ipv4Addr::LOCALHOST, address.port())));
    }

    Some(address)
}

/// The HTTP and game ports `config_text` binds, for `/healthz` and `--server` once hand-edited.
pub fn bound_ports(config_text: &str) -> Option<Ports> {
    let table: toml::Table = config_text.parse().ok()?;
    let port = |listen: &toml::Value| Some(listen.as_str()?.parse::<SocketAddr>().ok()?.port());
    let http = port(table.get("sdk")?.get("http")?.get("listen")?)?;
    let game = match table.get("gate").and_then(|gate| gate.get("listen")) {
        Some(listen) => port(listen)?,
        None => DEFAULT_GAME_PORT,
    };

    Some(Ports { http, game })
}

/// Every listener `config_text` binds, with the game's port defaulting as in `bound_ports`.
pub fn listeners(config_text: &str) -> Vec<(Listener, SocketAddr)> {
    let Ok(table) = config_text.parse::<toml::Table>() else {
        return Vec::new();
    };
    let listen = |section: Option<&toml::Value>| {
        section?.get("listen")?.as_str()?.parse::<SocketAddr>().ok()
    };
    let http = listen(table.get("sdk").and_then(|sdk| sdk.get("http")));
    let game = table.get("gate").map(|gate| {
        listen(Some(gate)).unwrap_or_else(|| SocketAddr::from(([0, 0, 0, 0], DEFAULT_GAME_PORT)))
    });
    let admin = listen(table.get("admin"));

    [
        (Listener::Http, http),
        (Listener::Game, game),
        (Listener::Admin, admin),
    ]
    .into_iter()
    .filter_map(|(listener, addr)| Some((listener, addr?)))
    .collect()
}

/// The first of `listeners` another program already holds.
pub fn busy_listener(listeners: &[(Listener, SocketAddr)]) -> Option<(Listener, SocketAddr)> {
    listeners.iter().copied().find(|(listener, addr)| {
        probes(*addr, Os::CURRENT)
            .into_iter()
            .any(|probe| match listener {
                Listener::Http | Listener::Admin => TcpListener::bind(probe).is_err(),
                Listener::Game => UdpSocket::bind(probe).is_err(),
            })
    })
}

/// The first port another program holds, of those `runs` or the `open-shen.toml` at `path` binds.
///
/// A server the installer started may be running from the file on disk with other ports.
pub fn busy_port(path: &Path, runs: &str) -> Option<(Listener, SocketAddr)> {
    let mut all = listeners(runs);
    if let Ok(on_disk) = fs::read_to_string(path) {
        all.extend(listeners(&on_disk));
    }

    busy_listener(&all)
}

/// The addresses a probe binds for a listener on `addr`.
///
/// Windows lets loopback and wildcard binds share a port, so it tries the other one too.
fn probes(addr: SocketAddr, os: Os) -> Vec<SocketAddr> {
    if os != Os::Windows {
        return vec![addr];
    }

    let (unspecified, loopback) = match addr.ip() {
        IpAddr::V4(_) => (Ipv4Addr::UNSPECIFIED.into(), Ipv4Addr::LOCALHOST.into()),
        IpAddr::V6(_) => (Ipv6Addr::UNSPECIFIED.into(), Ipv6Addr::LOCALHOST.into()),
    };
    let other = if addr.ip().is_unspecified() {
        loopback
    } else {
        unspecified
    };

    vec![addr, SocketAddr::new(other, addr.port())]
}

pub(crate) fn sha256_hex(bytes: &[u8]) -> String {
    to_hex(&Sha256::digest(bytes))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn settings() -> ServerSettings {
        ServerSettings {
            admin_token: "unused".to_owned(),
            ..ServerSettings::default()
        }
    }

    fn generate(settings: &ServerSettings, resources: &str) -> String {
        let (resources, method) = (Path::new(resources), Method::LocalOnly);
        open_shen_toml(settings, resources, method, ServerBuild::Legacy, &[])
            .expect("valid settings")
    }

    fn for_games(build: ServerBuild, games: &[&str]) -> String {
        let games: Vec<Version> = games
            .iter()
            .map(|text| text.parse().expect("version"))
            .collect();

        open_shen_toml(
            &settings(),
            Path::new("res.zip"),
            Method::LocalOnly,
            build,
            &games,
        )
        .expect("valid settings")
    }

    fn accepted(build: ServerBuild, games: &[&str]) -> Vec<String> {
        let text = for_games(build, games);
        let table: toml::Table = text.parse().expect("valid TOML");

        table["dispatch"]["regions"]["local"]["accept_versions"]
            .as_array()
            .expect("a list")
            .iter()
            .map(|version| version.as_str().expect("text").to_owned())
            .collect()
    }

    #[test]
    fn a_newer_server_accepts_7_2_7_3_and_every_games_major_minor_a_legacy_one_7_2_alone() {
        use ServerBuild::{Legacy, Newer};

        assert_eq!(accepted(Newer, &[]), ["7.2", "7.3"], "none read");
        assert_eq!(
            accepted(Newer, &["7.4.0", "7.2.5", "7.3.1", "7.3.0"]),
            ["7.2", "7.3", "7.4"],
            "7.2, 7.3 and 7.4 installs"
        );
        assert_eq!(
            accepted(Newer, &["8.10.1", "8.9.0"]),
            ["7.2", "7.3", "8.9", "8.10"],
            "by number"
        );
        assert_eq!(
            accepted(Legacy, &["7.3.0"]),
            ["7.2"],
            "legacy, a 7.3 install"
        );
        assert_eq!(accepted(Legacy, &[]), ["7.2"], "legacy, none read");
    }

    #[test]
    fn a_server_binary_is_legacy_when_released_up_to_0_1_5_or_unhashed() {
        let unknown = "ab".repeat(32);

        for sha256 in LEGACY_SERVERS {
            assert_eq!(
                ServerBuild::from_sha256(Some(sha256)),
                ServerBuild::Legacy,
                "{sha256}"
            );
        }
        assert_eq!(ServerBuild::from_sha256(Some(&unknown)), ServerBuild::Newer);
        assert_eq!(ServerBuild::from_sha256(None), ServerBuild::Legacy);
    }

    #[test]
    fn a_file_compass_wrote_for_either_server_build_is_its_own_to_rewrite() {
        let generated = for_games(ServerBuild::Newer, &["7.3.0"]);
        let older = generate(&settings(), "res.zip");
        let own = |text: &str| is_own(&sha256_hex(text.as_bytes()), &generated, None, None);
        let own_legacy = |text: &str| is_own(&sha256_hex(text.as_bytes()), &older, None, None);
        let newer_sha256 = sha256_hex(generated.as_bytes());

        assert!(own(&generated), "newer");
        assert!(
            own(&generated.replacen(GRANT_ALL, "", 1)),
            "newer, before the grant"
        );
        assert!(
            own_legacy(&older.replacen(GRANT_ALL, "", 1)),
            "legacy, before the grant"
        );
        assert!(
            !own_legacy(&generated),
            "newer, judged for a legacy server with no stored hash"
        );
        assert!(
            is_own(&newer_sha256, &older, Some(&newer_sha256), None),
            "newer, judged for a legacy server by its stored hash"
        );
        assert!(own(&older), "7.2");
        assert!(
            own(&older.replacen(GRANT_ALL, "", 1)),
            "7.2, before the grant"
        );
        assert!(
            !own(&older.replacen("[node]", "[node]\n# mine", 1)),
            "7.2, edited"
        );
    }

    #[test]
    fn the_installer_still_writes_the_accept_line_compass_replaces() {
        let text = generate(&settings(), "res.zip");
        assert_eq!(text.matches(INSTALLER_ACCEPT).count(), 1, "{text}");
    }

    #[test]
    fn the_default_settings_match_the_golden_file() {
        let text = generate(
            &settings(),
            "/home/user/.local/share/open-shen/resources.zip",
        );
        assert_eq!(
            text,
            include_str!("../../tests/fixtures/openshen/open-shen.default.toml")
        );
    }

    #[test]
    fn advertised_values_and_custom_ports_match_the_golden_file() {
        let settings = ServerSettings {
            region: "friends_1".to_owned(),
            http_port: 18080,
            game_port: 22202,
            advertise_host: Some("play.example.org".to_owned()),
            advertise_port: Some(41022),
            ..settings()
        };
        let resources = r"C:\Users\Player\AppData\Roaming\Open Shen\resources.zip";
        let text = open_shen_toml(
            &settings,
            Path::new(resources),
            Method::Frp,
            ServerBuild::Legacy,
            &[],
        )
        .expect("valid");
        assert_eq!(
            text,
            include_str!("../../tests/fixtures/openshen/open-shen.advertised.toml")
        );
    }

    #[test]
    fn the_generated_file_is_valid_toml_with_every_section_the_all_in_one_starts() {
        let text = generate(&settings(), "res.zip");
        let table: toml::Table = text.parse().expect("valid TOML");
        for section in [
            "server", "broker", "sdk", "dispatch", "gate", "node", "multi", "admin",
        ] {
            assert!(table.contains_key(section), "missing [{section}]");
        }
        assert!(
            table.contains_key("dbgate") && table.contains_key("game"),
            "dbgate and game"
        );
        let token = &table["admin"]["tokens"][0];
        assert_eq!(token["token"].as_str(), Some("unused"), "the admin token");
        assert!(token.get("token_env").is_none(), "set exactly one");
    }

    #[test]
    fn a_local_only_server_binds_loopback_and_creates_accounts() {
        let text = generate(&settings(), "res.zip");
        let table: toml::Table = text.parse().expect("valid TOML");
        assert_eq!(table["sdk"]["auto_create"].as_bool(), Some(true));
        assert_eq!(
            table["sdk"]["default_permissions"].as_array().map(Vec::len),
            Some(1)
        );
        assert_eq!(table["sdk"]["default_permissions"][0].as_str(), Some("*"));
        assert_eq!(
            table["sdk"]["http"]["listen"].as_str(),
            Some("127.0.0.1:8080")
        );
        assert_eq!(table["gate"]["listen"].as_str(), Some("127.0.0.1:22102"));
    }

    #[test]
    fn write_guarded_rewrites_its_own_file_and_keeps_a_hand_edited_one() {
        let dir = tempfile::tempdir().expect("temp dir");
        let path = dir.path().join("open-shen.toml");

        let first = write_guarded(&path, "a = 1\n", None).expect("first write");
        let WriteOutcome::Written { sha256 } = first else {
            panic!("missing file not written")
        };

        let second = write_guarded(&path, "a = 2\n", Some(&sha256)).expect("second write");
        let WriteOutcome::Written { sha256 } = second else {
            panic!("own file not rewritten")
        };
        assert_eq!(fs::read_to_string(&path).expect("readable"), "a = 2\n");

        fs::write(&path, "a = 2 # mine\n").expect("hand edit");
        let third = write_guarded(&path, "a = 3\n", Some(&sha256)).expect("third write");
        assert_eq!(third, WriteOutcome::HandEdited);
        assert_eq!(
            fs::read_to_string(&path).expect("readable"),
            "a = 2 # mine\n"
        );
    }

    #[test]
    fn write_guarded_leaves_an_unknown_file_alone_unless_it_already_matches() {
        let dir = tempfile::tempdir().expect("temp dir");
        let path = dir.path().join("open-shen.toml");
        fs::write(&path, "a = 1\n").expect("existing file");

        assert_eq!(
            write_guarded(&path, "a = 2\n", None).expect("guarded"),
            WriteOutcome::HandEdited
        );
        assert_eq!(
            write_guarded(&path, "a = 1\n", None).expect("guarded"),
            WriteOutcome::Written { sha256: sha256_hex(b"a = 1\n") }
        );
    }

    #[test]
    fn a_local_only_config_from_before_the_grant_is_rewritten() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("config.toml");
        let new = generate(&settings(), "res.zip");
        assert!(new.contains(GRANT_ALL), "{new}");
        fs::write(&path, new.replacen(GRANT_ALL, "", 1)).expect("older file");

        assert!(hand_edited(&path, &new, None).expect("read").is_none());
        fs::write(&path, new.replacen(GRANT_ALL, "# mine\n", 1)).expect("edited file");
        assert!(hand_edited(&path, &new, None).expect("read").is_some());
    }

    #[test]
    fn the_installers_untouched_file_is_compass_to_rewrite() {
        let installed = server_config::installer_default(Path::new("res.zip"));
        let installed_sha256 = sha256_hex(installed.as_bytes());
        let edited_sha256 =
            sha256_hex(installed.replacen("[node]", "[node]\n# mine", 1).as_bytes());
        let generated = generate(&settings(), "res.zip");

        assert!(is_own(
            &installed_sha256,
            &generated,
            None,
            Some(&installed_sha256)
        ));
        assert!(
            !is_own(&installed_sha256, &generated, None, None),
            "no installer state"
        );
        assert!(
            !is_own(&edited_sha256, &generated, None, Some(&installed_sha256)),
            "edited after the install"
        );
        assert!(
            is_own(
                &edited_sha256,
                &generated,
                Some(&edited_sha256),
                Some(&installed_sha256)
            ),
            "Compass's last write still counts"
        );
    }

    #[test]
    fn a_file_compass_wrote_with_the_token_in_the_environment_gets_it_inline() {
        let dir = tempfile::tempdir().expect("temp dir");
        let path = dir.path().join("open-shen.toml");
        let resources = Path::new("res.zip");
        let env = server_config::open_shen_toml(
            &settings(),
            resources,
            Method::LocalOnly,
            AdminToken::Env,
        )
        .expect("valid settings");
        fs::write(&path, &env).expect("older file");

        let inline = generate(&settings(), "res.zip");
        let last_sha256 = sha256_hex(env.as_bytes());
        let written = write_guarded(&path, &inline, Some(&last_sha256)).expect("write");
        assert!(
            matches!(written, WriteOutcome::Written { .. }),
            "{written:?}"
        );
        assert_eq!(fs::read_to_string(&path).expect("readable"), inline);
    }

    #[test]
    fn write_guarded_replaces_the_file_instead_of_rewriting_it_in_place() {
        let dir = tempfile::tempdir().expect("temp dir");
        let path = dir.path().join("open-shen.toml");
        let old = dir.path().join("old");
        let WriteOutcome::Written { sha256 } =
            write_guarded(&path, "a = 1\n", None).expect("first write")
        else {
            panic!("missing file not written")
        };
        fs::hard_link(&path, &old).expect("hard link");

        write_guarded(&path, "a = 2\n", Some(&sha256)).expect("second write");
        assert_eq!(fs::read_to_string(&path).expect("readable"), "a = 2\n");
        assert_eq!(fs::read_to_string(&old).expect("readable"), "a = 1\n");
        let names = fs::read_dir(dir.path()).expect("listable").count();
        assert_eq!(names, 2, "a temp file was left behind");
    }

    #[cfg(unix)]
    #[test]
    fn the_written_file_is_readable_by_its_owner_only() {
        use std::os::unix::fs::PermissionsExt as _;

        let dir = tempfile::tempdir().expect("temp dir");
        let path = dir.path().join("open-shen.toml");
        write_guarded(&path, "a = 1\n", None).expect("write");

        let mode = fs::metadata(&path).expect("metadata").permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
    }

    #[test]
    fn the_admin_api_listens_on_loopback_at_the_configured_port() {
        let settings = ServerSettings { admin_port: 22401, ..settings() };
        let table: toml::Table = generate(&settings, "res.zip").parse().expect("valid TOML");
        assert_eq!(table["admin"]["listen"].as_str(), Some("127.0.0.1:22401"));
    }

    #[test]
    fn the_listeners_come_from_the_file_that_will_run() {
        let settings = ServerSettings { http_port: 18080, game_port: 22202, ..settings() };
        let addr = |text: &str| text.parse::<SocketAddr>().expect("address");
        assert_eq!(
            listeners(&generate(&settings, "res.zip")),
            [
                (Listener::Http, addr("127.0.0.1:18080")),
                (Listener::Game, addr("127.0.0.1:22202")),
                (Listener::Admin, addr("127.0.0.1:22400")),
            ]
        );
        assert_eq!(
            listeners("[sdk.http]\nlisten = \"0.0.0.0:9090\"\n[gate]\n"),
            [
                (Listener::Http, addr("0.0.0.0:9090")),
                (Listener::Game, addr("0.0.0.0:22102")),
            ],
            "the game's default port, no admin API"
        );
    }

    #[test]
    fn windows_probes_loopback_and_the_wildcard_since_either_binds_beside_the_other() {
        let loopback: SocketAddr = "127.0.0.1:8080".parse().unwrap();
        let wildcard: SocketAddr = "0.0.0.0:8080".parse().unwrap();
        let v6: SocketAddr = "[::1]:8080".parse().unwrap();
        let v6_wildcard: SocketAddr = "[::]:8080".parse().unwrap();

        assert_eq!(probes(loopback, Os::Unix), [loopback], "Unix");
        assert_eq!(probes(wildcard, Os::Unix), [wildcard], "Unix wildcard");
        assert_eq!(
            probes(loopback, Os::Windows),
            [loopback, wildcard],
            "Windows"
        );
        assert_eq!(
            probes(wildcard, Os::Windows),
            [wildcard, loopback],
            "Windows wildcard"
        );
        assert_eq!(probes(v6, Os::Windows), [v6, v6_wildcard], "IPv6");
        assert_eq!(
            probes(v6_wildcard, Os::Windows),
            [v6_wildcard, v6],
            "IPv6 wildcard"
        );
    }

    #[test]
    fn a_port_another_program_holds_is_busy_for_its_own_protocol() {
        let tcp = TcpListener::bind("127.0.0.1:0").expect("bind TCP");
        let udp = UdpSocket::bind("127.0.0.1:0").expect("bind UDP");
        let held_tcp = tcp.local_addr().expect("TCP address");
        let held_udp = udp.local_addr().expect("UDP address");

        assert_eq!(
            busy_listener(&[(Listener::Game, held_tcp), (Listener::Http, held_tcp)]),
            Some((Listener::Http, held_tcp)),
            "UDP is free on a TCP port, so HTTP is the busy one"
        );
        assert_eq!(
            busy_listener(&[(Listener::Game, held_udp)]),
            Some((Listener::Game, held_udp)),
            "the game's UDP port"
        );
        drop((tcp, udp));
        assert_eq!(
            busy_listener(&[(Listener::Admin, held_tcp)]),
            None,
            "released"
        );
    }

    #[test]
    fn a_server_running_from_the_file_on_disk_holds_its_ports_too() {
        let standalone = TcpListener::bind("127.0.0.1:0").expect("bind TCP");
        let held = standalone.local_addr().expect("TCP address");
        let dir = tempfile::tempdir().expect("temp dir");
        let path = dir.path().join("open-shen.toml");
        let runs = "[sdk.http]\nlisten = \"127.0.0.1:0\"\n";

        assert_eq!(busy_port(&path, runs), None, "no file on disk");
        fs::write(&path, format!("[sdk.http]\nlisten = \"{held}\"\n")).expect("file on disk");
        assert_eq!(
            busy_port(&path, runs),
            Some((Listener::Http, held)),
            "the file's own port"
        );
    }

    #[test]
    fn the_bound_ports_come_back_from_a_hand_edited_file() {
        let edited = generate(&settings(), "res.zip")
            .replace("127.0.0.1:8080", "0.0.0.0:9090")
            .replace("127.0.0.1:22102", "[::]:23000");
        assert_eq!(
            bound_ports(&edited),
            Some(Ports { http: 9090, game: 23000 })
        );

        let no_gate_listen = "[sdk.http]\nlisten = \"127.0.0.1:8081\"\n[gate]\n";
        assert_eq!(
            bound_ports(no_gate_listen),
            Some(Ports { http: 8081, game: 22102 })
        );
        assert_eq!(
            bound_ports("[gate]\nlisten = \"0.0.0.0:1\"\n"),
            None,
            "no HTTP listener"
        );
        assert_eq!(bound_ports("not toml ["), None);
    }

    #[test]
    fn the_local_address_is_the_bound_one_with_any_address_on_loopback() {
        let http = |listen: &str| local_address(&format!("[sdk.http]\nlisten = \"{listen}\"\n"));

        assert_eq!(
            http("0.0.0.0:9090"),
            Some(SocketAddr::from(([127, 0, 0, 1], 9090)))
        );
        assert_eq!(
            http("[::]:9090"),
            Some(SocketAddr::from(([127, 0, 0, 1], 9090)))
        );
        assert_eq!(
            http("192.168.1.5:8080"),
            Some(SocketAddr::from(([192, 168, 1, 5], 8080))),
            "a hand-edited LAN bind"
        );
        assert_eq!(local_address("[gate]\n"), None, "no HTTP listener");
    }

    #[test]
    fn a_listener_the_patch_cant_reach_leaves_the_configured_port() {
        let http = |listen: &str| local_address(&format!("[sdk.http]\nlisten = \"{listen}\"\n"));

        assert_eq!(http("[fe80::1%3]:8080"), None, "a scope id");
        assert_eq!(http("127.0.0.1:0"), None, "port 0");
        assert_eq!(http("[::]:0"), None, "port 0 on any address");
    }
}
