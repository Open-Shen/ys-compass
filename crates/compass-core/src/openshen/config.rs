//! The Local server's `open-shen.toml`, written from `ServerSettings`.

use std::fmt::Write as _;
use std::path::Path;
use std::{fs, io};

use sha2::{Digest, Sha256};

use super::{ServerSettings, to_hex};

/// Read by `[[admin.tokens]] token_env`; the server refuses to start while it's unset.
pub const ADMIN_TOKEN_ENV: &str = "OPEN_SHEN_ADMIN_TOKEN";
pub const ADMIN_LISTEN: &str = "127.0.0.1:22400";
pub const DEFAULT_SHUTDOWN_TIMEOUT_MS: u64 = 90_000;

/// The client version every dispatch region accepts, the one Open Shen targets.
const ACCEPT_VERSION: &str = "7.2";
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
    #[error("config file: {0}")]
    Io(#[from] io::Error),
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
pub fn open_shen_toml(settings: &ServerSettings, resources: &Path) -> Result<String, ConfigError> {
    let region = &settings.region;
    if !is_region_name(region) {
        return Err(ConfigError::Region(region.clone()));
    }

    let mut gate_extra = String::new();
    if let Some(domain) = &settings.advertise_domain {
        let _ = writeln!(gate_extra, "advertise_domain = {}", quote(domain));
    }
    if let Some(port) = settings.advertise_port {
        let _ = writeln!(gate_extra, "advertise_port = {port}");
    }

    let services = MULTI_SERVICES.map(quote).join(", ");
    let resources = quote(&resources.to_string_lossy());
    let gate_address = quote(&settings.gate_address());
    let region_quoted = quote(region);
    let (http_port, game_port) = (settings.http_port, settings.game_port);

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
auto_create = true
gate_address = {gate_address}

[sdk.http]
listen = "0.0.0.0:{http_port}"

[sdk.database]
url = "sqlite://data/accounts.db"

[dispatch]

[dispatch.regions.{region}]
title = "Open Shen"
accept_versions = ["{ACCEPT_VERSION}"]

[gate]
listen = "0.0.0.0:{game_port}"
{gate_extra}
[node]

[multi]
services = [{services}]

[admin]
listen = "{ADMIN_LISTEN}"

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
pub fn write_guarded(
    path: &Path,
    contents: &str,
    last_sha256: Option<&str>,
) -> Result<WriteOutcome, ConfigError> {
    let sha256 = sha256_hex(contents.as_bytes());
    match fs::read(path) {
        Ok(current) => {
            let current = sha256_hex(&current);
            if current != sha256 && Some(current.as_str()) != last_sha256 {
                return Ok(WriteOutcome::HandEdited);
            }
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(error.into()),
    }

    fs::write(path, contents)?;

    Ok(WriteOutcome::Written { sha256 })
}

pub(crate) fn sha256_hex(bytes: &[u8]) -> String {
    to_hex(&Sha256::digest(bytes))
}

/// Open Shen's region rule: a lowercase word of at most 32 bytes, and never `global`.
fn is_region_name(name: &str) -> bool {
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
        open_shen_toml(settings, Path::new(resources)).expect("valid settings")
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
            advertise_domain: Some("play.example.org".to_owned()),
            advertise_port: Some(41022),
            ..settings()
        };
        let text = generate(
            &settings,
            r"C:\Users\Player\AppData\Roaming\Open Shen\resources.zip",
        );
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
    fn a_region_open_shen_would_refuse_is_an_error() {
        for region in ["", "global", "Dev", "1dev", "dev-1", &"a".repeat(33)] {
            let settings = ServerSettings { region: region.to_owned(), ..settings() };
            let result = open_shen_toml(&settings, Path::new("res.zip"));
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
}
