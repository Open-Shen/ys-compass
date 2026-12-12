//! The Local server's `open-shen.toml`, written from `ServerSettings`.

use std::fmt::Write as _;
use std::fs::{self, File};
use std::io::{self, Write as _};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, TcpListener, UdpSocket};
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};

use super::stop::Os;
use super::{DEFAULT_GAME_PORT, ServerSettings, is_host_name, to_hex};
use crate::network::{Method, Ports};

/// Read by `[[admin.tokens]] token_env`, and the server won't start while it's unset.
pub const ADMIN_TOKEN_ENV: &str = "OPEN_SHEN_ADMIN_TOKEN";
pub const DEFAULT_SHUTDOWN_TIMEOUT_MS: u64 = 90_000;

/// The client version every dispatch region accepts, the one Open Shen targets.
const ACCEPT_VERSION: &str = "7.2";
/// Older builds wrote the local-only config without this line.
const GRANT_ALL: &str = "default_permissions = [\"*\"]\n";
/// Behind frp or playit every player comes from 127.0.0.1, so per-address limits are shared.
const TUNNEL_LOGIN_FAILURES: u32 = 1000;
const TUNNEL_CUR_REGION_LIMIT: u32 = 1000;
const TUNNEL_CONNECTS_PER_SECOND: u32 = 500;
const MULTI_SERVICES: [&str; 8] = [
    "mail",
    "social",
    "offline",
    "activity",
    "blueprint",
    "mp",
    "match",
    "gcg",
];

#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    #[error("region `{0}` must be 1 to 32 lowercase letters, digits or `_`, not `global`")]
    Region(String),
    #[error("advertised host `{0}` is not a host name or IP address players can reach")]
    AdvertiseHost(String),
    #[error("advertised port 0 would send every player to a port nobody listens on")]
    AdvertisePort,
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

/// The complete `open-shen.toml` for the all-in-one, run from the server's working folder.
///
/// Databases and keys resolve from the working folder; `resources` is the pack or its zip.
pub fn open_shen_toml(
    settings: &ServerSettings,
    resources: &Path,
    method: Method,
) -> Result<String, ConfigError> {
    let local_only_settings;
    let settings = if method == Method::LocalOnly {
        local_only_settings = ServerSettings {
            advertise_host: None,
            advertise_port: None,
            ..settings.clone()
        };
        &local_only_settings
    } else {
        settings
    };

    let region = &settings.region;
    if !is_region_name(region) {
        return Err(ConfigError::Region(region.clone()));
    }

    let mut gate_extra = String::new();
    if let Some(host) = &settings.advertise_host {
        let key = match host.parse::<IpAddr>() {
            Ok(ip) if !ip.is_unspecified() => "advertise_host",
            Err(_) if is_host_name(host) => "advertise_domain",
            _ => return Err(ConfigError::AdvertiseHost(host.clone())),
        };
        let _ = writeln!(gate_extra, "{key} = {}", quote(host));
    }
    match settings.advertise_port {
        Some(0) => return Err(ConfigError::AdvertisePort),
        Some(port) => {
            let _ = writeln!(gate_extra, "advertise_port = {port}");
        }
        None => {}
    }

    let (mut sdk_extra, mut dispatch_extra) = (String::new(), String::new());
    if matches!(method, Method::Frp | Method::Playit) {
        sdk_extra = format!("login_failures_per_address = {TUNNEL_LOGIN_FAILURES}\n");
        dispatch_extra = format!("cur_region_limit_per_minute = {TUNNEL_CUR_REGION_LIMIT}\n");
        let _ = write!(
            gate_extra,
            "\n[gate.kcp]\nconnects_per_second_per_ip = {TUNNEL_CONNECTS_PER_SECOND}\n"
        );
    }

    let services = MULTI_SERVICES.map(quote).join(", ");
    let resources = quote(&resources.to_string_lossy());
    let gate_address = quote(&settings.gate_address());
    let region_quoted = quote(region);
    let (http_port, game_port, admin_port) =
        (settings.http_port, settings.game_port, settings.admin_port);
    // Open Shen's docs: never let untrusted players create accounts by logging in.
    let local_only = method == Method::LocalOnly;
    let auto_create = local_only || settings.allow_new_accounts;
    // Nobody else reaches a local-only server, so every account on it is the player's.
    if local_only {
        GRANT_ALL.clone_into(&mut sdk_extra);
    }
    // frpc and playit reach the server on loopback, so only the direct methods bind wider.
    let bind = match method {
        Method::LocalOnly | Method::Frp | Method::Playit => "127.0.0.1",
        Method::Lan | Method::Upnp | Method::Tailscale | Method::ZeroTier => "0.0.0.0",
    };

    Ok(format!(
        r#"# Written by YS Compass. Edits made here stop Compass from rewriting this file.

[server]
region = {region_quoted}
shutdown_timeout_ms = {DEFAULT_SHUTDOWN_TIMEOUT_MS}

[metrics]
enabled = false

[broker]
kind = "in_process"

[resources]
path = {resources}

[crypto]
keys_dir = "resources/keys"

[sdk]
regions = [{region_quoted}]
auto_create = {auto_create}
gate_address = {gate_address}
{sdk_extra}
[sdk.http]
listen = "{bind}:{http_port}"

[sdk.database]
url = "sqlite://data/accounts.db"

[dispatch]
{dispatch_extra}
[dispatch.regions.{region}]
title = "Open Shen"
accept_versions = ["{ACCEPT_VERSION}"]

[gate]
listen = "{bind}:{game_port}"
{gate_extra}
[node]

[multi]
services = [{services}]

[admin]
listen = "127.0.0.1:{admin_port}"

[[admin.tokens]]
name = "compass"
token_env = "{ADMIN_TOKEN_ENV}"
permissions = "*"

[dbgate.database]
url = "sqlite://data/region-{region}.db"

[game.tunnel]
listen = "mem"
"#
    ))
}

/// Writes `contents` unless the file on disk differs from the version Compass last wrote.
///
/// A missing file is always written. `last_sha256` is the hash a previous call returned.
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
    let older = contents.replacen(GRANT_ALL, "", 1);
    if sha256 == sha256_hex(contents.as_bytes())
        || sha256 == sha256_hex(older.as_bytes())
        || Some(sha256.as_str()) == last_sha256
    {
        return Ok(None);
    }

    Ok(Some(String::from_utf8_lossy(&current).into_owned()))
}

/// Writes a temp file beside `path` and renames it over, so a crash never leaves half a file.
fn replace(path: &Path, contents: &[u8]) -> io::Result<()> {
    let mut temp = path.as_os_str().to_owned();
    temp.push(".tmp");
    let temp = PathBuf::from(temp);

    let written = File::create(&temp)
        .and_then(|mut file| {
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

/// The addresses a probe binds for a listener on `addr`.
///
/// Windows lets a loopback bind succeed beside another program's `0.0.0.0`, so it tries that too.
fn probes(addr: SocketAddr, os: Os) -> Vec<SocketAddr> {
    let unspecified = match addr.ip() {
        IpAddr::V4(_) => IpAddr::V4(Ipv4Addr::UNSPECIFIED),
        IpAddr::V6(_) => IpAddr::V6(Ipv6Addr::UNSPECIFIED),
    };
    let wildcard = SocketAddr::new(unspecified, addr.port());

    if os == Os::Windows && wildcard != addr {
        vec![addr, wildcard]
    } else {
        vec![addr]
    }
}

pub(crate) fn sha256_hex(bytes: &[u8]) -> String {
    to_hex(&Sha256::digest(bytes))
}

/// Open Shen's region rule: a lowercase word of at most 32 bytes, and never `global`.
pub fn is_region_name(name: &str) -> bool {
    let mut bytes = name.bytes();
    name != "global"
        && name.len() <= 32
        && bytes.next().is_some_and(|first| first.is_ascii_lowercase())
        && bytes.all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_')
}

fn quote(text: &str) -> String {
    toml::Value::String(text.to_owned()).to_string()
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
        open_shen_toml(settings, Path::new(resources), Method::LocalOnly).expect("valid settings")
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
        let text = open_shen_toml(&settings, Path::new(resources), Method::Frp).expect("valid");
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
        assert!(
            !text.contains("unused"),
            "the admin token never reaches the file"
        );
    }

    #[test]
    fn a_reachable_server_creates_accounts_only_when_allowed() {
        for method in [
            Method::Lan,
            Method::Upnp,
            Method::Frp,
            Method::Playit,
            Method::Tailscale,
            Method::ZeroTier,
        ] {
            for allow_new_accounts in [false, true] {
                let settings = ServerSettings { allow_new_accounts, ..settings() };
                let text = open_shen_toml(&settings, Path::new("res.zip"), method).expect("valid");
                let table: toml::Table = text.parse().expect("valid TOML");
                assert_eq!(
                    table["sdk"]["auto_create"].as_bool(),
                    Some(allow_new_accounts),
                    "{method:?}"
                );
                assert!(
                    !table["sdk"]
                        .as_table()
                        .unwrap()
                        .contains_key("default_permissions"),
                    "{method:?} grants nothing by default"
                );
            }
        }
    }

    #[test]
    fn only_the_direct_methods_bind_every_interface() {
        for (method, bind) in [
            (Method::LocalOnly, "127.0.0.1"),
            (Method::Lan, "0.0.0.0"),
            (Method::Upnp, "0.0.0.0"),
            (Method::Frp, "127.0.0.1"),
            (Method::Playit, "127.0.0.1"),
            (Method::Tailscale, "0.0.0.0"),
            (Method::ZeroTier, "0.0.0.0"),
        ] {
            let text = open_shen_toml(&settings(), Path::new("res.zip"), method).expect("valid");
            let table: toml::Table = text.parse().expect("valid TOML");
            assert_eq!(
                table["sdk"]["http"]["listen"].as_str(),
                Some(format!("{bind}:8080").as_str()),
                "{method:?} HTTP"
            );
            assert_eq!(
                table["gate"]["listen"].as_str(),
                Some(format!("{bind}:22102").as_str()),
                "{method:?} game"
            );
        }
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
    fn an_advertised_ip_goes_to_advertise_host_and_a_name_to_advertise_domain() {
        for (host, key, gate_address) in [
            ("fd00::5", "advertise_host", "[fd00::5]:22102"),
            ("203.0.113.9", "advertise_host", "203.0.113.9:22102"),
            (
                "play.example.org",
                "advertise_domain",
                "play.example.org:22102",
            ),
        ] {
            let settings = ServerSettings {
                advertise_host: Some(host.to_owned()),
                ..settings()
            };
            let text = open_shen_toml(&settings, Path::new("res.zip"), Method::Lan).expect("valid");
            let table: toml::Table = text.parse().expect("valid TOML");
            let gate = table["gate"].as_table().expect("[gate]");
            assert_eq!(gate.get(key).and_then(|v| v.as_str()), Some(host), "{host}");
            assert_eq!(gate.len(), 2, "{host}: listen and {key} only");
            assert_eq!(table["sdk"]["gate_address"].as_str(), Some(gate_address));
        }
    }

    #[test]
    fn a_local_only_server_ignores_the_advertised_values() {
        let settings = ServerSettings {
            advertise_host: Some("play.example.org".to_owned()),
            advertise_port: Some(41022),
            ..settings()
        };
        let table: toml::Table = generate(&settings, "res.zip").parse().expect("valid TOML");
        let gate = table["gate"].as_table().expect("[gate]");
        assert_eq!(gate.len(), 1, "listen only: {gate:?}");
        assert_eq!(
            table["sdk"]["gate_address"].as_str(),
            Some("127.0.0.1:22102")
        );
    }

    #[test]
    fn an_advertised_value_open_shen_would_refuse_is_an_error() {
        for host in ["0.0.0.0", "::", "bad host", "-x.org", "[::1]", ""] {
            let settings = ServerSettings {
                advertise_host: Some(host.to_owned()),
                ..settings()
            };
            let result = open_shen_toml(&settings, Path::new("res.zip"), Method::Lan);
            assert!(
                matches!(result, Err(ConfigError::AdvertiseHost(_))),
                "{host:?} accepted"
            );
        }

        let settings = ServerSettings { advertise_port: Some(0), ..settings() };
        let result = open_shen_toml(&settings, Path::new("res.zip"), Method::Lan);
        assert!(
            matches!(result, Err(ConfigError::AdvertisePort)),
            "port 0 accepted"
        );
    }

    #[test]
    fn a_tunnelled_server_raises_the_per_address_limits_every_player_shares() {
        for method in [Method::Frp, Method::Playit, Method::Lan] {
            let text = open_shen_toml(&settings(), Path::new("res.zip"), method).expect("valid");
            let table: toml::Table = text.parse().expect("valid TOML");
            let failures = table["sdk"].get("login_failures_per_address");
            let connects = table["gate"]
                .get("kcp")
                .and_then(|kcp| kcp.get("connects_per_second_per_ip"));
            if method == Method::Lan {
                assert_eq!((failures, connects), (None, None), "Open Shen's defaults");
            } else {
                assert_eq!(failures.and_then(toml::Value::as_integer), Some(1000));
                assert_eq!(connects.and_then(toml::Value::as_integer), Some(500));
                let per_minute = table["dispatch"].get("cur_region_limit_per_minute");
                assert_eq!(per_minute.and_then(toml::Value::as_integer), Some(1000));
            }
        }
    }

    #[test]
    fn a_region_open_shen_would_refuse_is_an_error() {
        for region in ["", "global", "Dev", "1dev", "dev-1", &"a".repeat(33)] {
            let settings = ServerSettings { region: region.to_owned(), ..settings() };
            let result = open_shen_toml(&settings, Path::new("res.zip"), Method::LocalOnly);
            assert!(
                matches!(result, Err(ConfigError::Region(_))),
                "{region:?} accepted"
            );
        }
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
    fn windows_probes_the_wildcard_too_since_it_lets_loopback_bind_beside_it() {
        let loopback: SocketAddr = "127.0.0.1:8080".parse().unwrap();
        let v6: SocketAddr = "[::1]:8080".parse().unwrap();
        let wildcard: SocketAddr = "0.0.0.0:8080".parse().unwrap();

        assert_eq!(probes(loopback, Os::Unix), [loopback], "Unix");
        assert_eq!(
            probes(loopback, Os::Windows),
            [loopback, wildcard],
            "Windows"
        );
        assert_eq!(
            probes(v6, Os::Windows),
            [v6, "[::]:8080".parse().unwrap()],
            "IPv6"
        );
        assert_eq!(
            probes(wildcard, Os::Windows),
            [wildcard],
            "already the wildcard"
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
