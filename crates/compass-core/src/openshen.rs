//! Open Shen server modes, the Local server's files and the client patch's settings.

pub mod autopatch;
pub mod config;
pub mod local;
pub mod patch_config;
pub mod readiness;
pub mod stop;
pub mod swap;

use std::fmt::{self, Write as _};
use std::net::{Ipv4Addr, Ipv6Addr, SocketAddr};

pub use open_shen_install::config::Edition;
use serde::{Deserialize, Serialize};

/// The port Open Shen's HTTP listener binds by default, and the patch's default.
pub const DEFAULT_HTTP_PORT: u16 = 8080;
pub const DEFAULT_GAME_PORT: u16 = 22102;
pub const DEFAULT_ADMIN_PORT: u16 = 22400;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ServerMode {
    #[default]
    Official,
    Offline,
    Hosted,
    LocalServer,
}

impl ServerMode {
    pub const ALL: [Self; 4] = [
        Self::Official,
        Self::Offline,
        Self::Hosted,
        Self::LocalServer,
    ];

    /// The client patch edition this mode swaps in, or none for the official servers.
    pub const fn patch_edition(self) -> Option<Edition> {
        match self {
            Self::Official => None,
            Self::Offline => Some(Edition::Offline),
            Self::Hosted | Self::LocalServer => Some(Edition::Patch),
        }
    }
}

#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum AddressError {
    #[error("the address is empty")]
    Empty,
    #[error("the address has whitespace in it")]
    Whitespace,
    #[error("the address has a scheme; type only host[:port]")]
    Scheme,
    #[error("an IPv6 address needs brackets, as in [::1]:8080")]
    UnbracketedIpv6,
    #[error("`{0}` is not a host name or IP address")]
    Host(String),
    #[error("`{0}` is not a port from 1 to 65535")]
    Port(String),
}

/// An Open Shen server's HTTP address, `host:port`, as a friend types it into Hosted mode.
///
/// `host` holds an IPv6 address without its brackets.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct ServerAddress {
    pub(crate) host: String,
    pub(crate) port: u16,
}

impl ServerAddress {
    pub(crate) fn new(host: String, port: u16) -> Self {
        Self { host, port }
    }

    /// Reads `host[:port]`, with the port 8080 when it's left out.
    pub fn parse(text: &str) -> Result<Self, AddressError> {
        let (host, port) = parse_host_port(text, DEFAULT_HTTP_PORT)?;
        Ok(Self::new(host, port))
    }

    pub fn host(&self) -> &str {
        &self.host
    }

    pub fn port(&self) -> u16 {
        self.port
    }
}

impl fmt::Display for ServerAddress {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.host.contains(':') {
            write!(f, "[{}]:{}", self.host, self.port)
        } else {
            write!(f, "{}:{}", self.host, self.port)
        }
    }
}

impl TryFrom<String> for ServerAddress {
    type Error = AddressError;

    fn try_from(text: String) -> Result<Self, Self::Error> {
        Self::parse(&text)
    }
}

impl From<ServerAddress> for String {
    fn from(address: ServerAddress) -> Self {
        address.to_string()
    }
}

/// Splits `host[:port]` with the rules `ServerAddress` documents.
pub(crate) fn parse_host_port(
    text: &str,
    default_port: u16,
) -> Result<(String, u16), AddressError> {
    let text = text.trim();
    if text.is_empty() {
        return Err(AddressError::Empty);
    }
    if text.chars().any(char::is_whitespace) {
        return Err(AddressError::Whitespace);
    }
    if text.contains("://") {
        return Err(AddressError::Scheme);
    }

    let (host, port) = if let Some(bracketed) = text.strip_prefix('[') {
        let Some((v6, rest)) = bracketed.split_once(']') else {
            return Err(AddressError::Host(text.to_owned()));
        };
        if v6.parse::<Ipv6Addr>().is_err() {
            return Err(AddressError::Host(v6.to_owned()));
        }
        let port = match rest {
            "" => None,
            _ => Some(
                rest.strip_prefix(':')
                    .ok_or_else(|| AddressError::Port(rest.to_owned()))?,
            ),
        };

        (v6, port)
    } else if text.matches(':').count() > 1 {
        return Err(AddressError::UnbracketedIpv6);
    } else {
        let (host, port) = text
            .split_once(':')
            .map_or((text, None), |(h, p)| (h, Some(p)));
        if !is_host_name(host) {
            return Err(AddressError::Host(host.to_owned()));
        }

        (host, port)
    };

    let port = match port {
        None => default_port,
        Some(port) => port
            .parse::<u16>()
            .ok()
            .filter(|port| *port != 0)
            .ok_or_else(|| AddressError::Port(port.to_owned()))?,
    };

    Ok((host.to_owned(), port))
}

/// Open Shen's host rule, minus empty or dash-edged labels and dotted digits that aren't IPv4.
fn is_host_name(host: &str) -> bool {
    let valid_label = |label: &str| {
        !label.is_empty()
            && !label.starts_with('-')
            && !label.ends_with('-')
            && label
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
    };
    if !host.split('.').all(valid_label) {
        return false;
    }

    let numeric = host
        .bytes()
        .all(|byte| byte.is_ascii_digit() || byte == b'.');
    !numeric || host.parse::<Ipv4Addr>().is_ok()
}

/// The game's extra arguments for a mode.
///
/// Hosted without an address is `AddressError::Empty`.
pub fn launch_args(
    mode: ServerMode,
    hosted: Option<&ServerAddress>,
    local: SocketAddr,
) -> Result<Vec<String>, AddressError> {
    let server = match mode {
        ServerMode::Official | ServerMode::Offline => return Ok(Vec::new()),
        ServerMode::Hosted => hosted.ok_or(AddressError::Empty)?.to_string(),
        ServerMode::LocalServer => local.to_string(),
    };

    Ok(vec!["--server".to_owned(), server])
}

/// The Local server settings Compass owns, embedded in an install's settings.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ServerSettings {
    /// `[server] region`: lowercase letters, digits and `_`, starting with a letter.
    pub region: String,
    pub http_port: u16,
    pub game_port: u16,
    /// The admin gRPC API's port, always on loopback.
    pub admin_port: u16,
    /// A host name or IP: an IP goes to `[gate] advertise_host`, a name to `advertise_domain`.
    pub advertise_host: Option<String>,
    pub advertise_port: Option<u16>,
    /// Should a login with an unknown name create the account? Always yes for `LocalOnly`.
    pub allow_new_accounts: bool,
    /// Handed to the server through `config::ADMIN_TOKEN_ENV`, never written to the file.
    pub admin_token: String,
}

impl Default for ServerSettings {
    fn default() -> Self {
        Self {
            region: "local".to_owned(),
            http_port: DEFAULT_HTTP_PORT,
            game_port: DEFAULT_GAME_PORT,
            admin_port: DEFAULT_ADMIN_PORT,
            advertise_host: None,
            advertise_port: None,
            allow_new_accounts: false,
            admin_token: generate_admin_token(),
        }
    }
}

impl ServerSettings {
    /// `[sdk] gate_address`: the advertised host and port, or loopback and the bound port.
    pub fn gate_address(&self) -> String {
        let host = self.advertise_host.as_deref().unwrap_or("127.0.0.1");
        let port = self.advertise_port.unwrap_or(self.game_port);
        if host.contains(':') {
            return format!("[{host}]:{port}");
        }

        format!("{host}:{port}")
    }
}

impl fmt::Debug for ServerSettings {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ServerSettings")
            .field("region", &self.region)
            .field("http_port", &self.http_port)
            .field("game_port", &self.game_port)
            .field("admin_port", &self.admin_port)
            .field("advertise_host", &self.advertise_host)
            .field("advertise_port", &self.advertise_port)
            .field("allow_new_accounts", &self.allow_new_accounts)
            .field("admin_token", &"<redacted>")
            .finish()
    }
}

/// Makes 32 random bytes as hex, the shortest token the admin API accepts.
pub fn generate_admin_token() -> String {
    let mut bytes = [0_u8; 32];
    getrandom::fill(&mut bytes).expect("the OS random source is always available");

    to_hex(&bytes)
}

pub(crate) fn to_hex(bytes: &[u8]) -> String {
    bytes.iter().fold(String::new(), |mut hex, byte| {
        let _ = write!(hex, "{byte:02x}");
        hex
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn address(host: &str, port: u16) -> ServerAddress {
        ServerAddress::new(host.to_owned(), port)
    }

    #[test]
    fn only_the_open_shen_modes_need_the_patch_and_offline_takes_its_own_edition() {
        let editions = ServerMode::ALL.map(ServerMode::patch_edition);
        assert_eq!(
            editions,
            [
                None,
                Some(Edition::Offline),
                Some(Edition::Patch),
                Some(Edition::Patch)
            ],
            "editions per mode"
        );
    }

    #[test]
    fn an_address_without_a_port_takes_8080() {
        assert_eq!(
            ServerAddress::parse("play.example.org"),
            Ok(address("play.example.org", 8080))
        );
        assert_eq!(
            ServerAddress::parse("  10.0.0.5:9000 "),
            Ok(address("10.0.0.5", 9000))
        );
    }

    #[test]
    fn an_ipv6_address_needs_brackets_and_keeps_them_when_shown() {
        let parsed = ServerAddress::parse("[::1]:8081");
        assert_eq!(parsed, Ok(address("::1", 8081)));
        assert_eq!(parsed.map(|a| a.to_string()), Ok("[::1]:8081".to_owned()));
        assert_eq!(
            ServerAddress::parse("[fe80::2]"),
            Ok(address("fe80::2", 8080))
        );
        assert_eq!(
            ServerAddress::parse("::1"),
            Err(AddressError::UnbracketedIpv6)
        );
        assert_eq!(
            ServerAddress::parse("[nope]:1"),
            Err(AddressError::Host("nope".to_owned()))
        );
    }

    #[test]
    fn an_address_refuses_whitespace_schemes_paths_and_bad_ports() {
        assert_eq!(ServerAddress::parse(" "), Err(AddressError::Empty));
        assert_eq!(
            ServerAddress::parse("my host"),
            Err(AddressError::Whitespace)
        );
        assert_eq!(
            ServerAddress::parse("http://host"),
            Err(AddressError::Scheme)
        );
        assert_eq!(
            ServerAddress::parse("host/path"),
            Err(AddressError::Host("host/path".into()))
        );
        assert_eq!(
            ServerAddress::parse("host:0"),
            Err(AddressError::Port("0".to_owned()))
        );
        assert_eq!(
            ServerAddress::parse("host:70000"),
            Err(AddressError::Port("70000".into()))
        );
        assert_eq!(
            ServerAddress::parse("host:"),
            Err(AddressError::Port(String::new()))
        );
    }

    #[test]
    fn a_host_with_empty_or_dash_edged_labels_or_a_bad_ipv4_is_refused() {
        for host in [
            "-",
            "..",
            "a..b",
            "-a.org",
            "a-.org",
            "999.1.1.1",
            "1.2.3",
            "org.",
        ] {
            assert_eq!(
                ServerAddress::parse(host),
                Err(AddressError::Host(host.to_owned())),
                "{host}"
            );
        }
        for host in [
            "my_host.example-1.org",
            "10.0.0.5",
            "localhost",
            "1password.com",
        ] {
            assert!(ServerAddress::parse(host).is_ok(), "{host} refused");
        }
    }

    #[test]
    fn an_address_round_trips_through_serde_as_its_string() {
        let parsed = ServerAddress::parse("[::1]").expect("valid address");
        let json = serde_json::to_string(&parsed).expect("serializes");
        assert_eq!(json, "\"[::1]:8080\"");
        let back: ServerAddress = serde_json::from_str(&json).expect("deserializes");
        assert_eq!(back, parsed);
        assert!(
            serde_json::from_str::<ServerAddress>("\"a b\"").is_err(),
            "whitespace refused"
        );
    }

    #[test]
    fn launch_args_pass_the_server_only_for_hosted_and_local_server() {
        let hosted = ServerAddress::parse("play.example.org").expect("valid address");
        let local = SocketAddr::from(([127, 0, 0, 1], 8085));
        let args = |mode, hosted| launch_args(mode, hosted, local);

        assert_eq!(args(ServerMode::Official, Some(&hosted)), Ok(vec![]));
        assert_eq!(args(ServerMode::Offline, None), Ok(vec![]));
        assert_eq!(
            args(ServerMode::Hosted, Some(&hosted)),
            Ok(vec![
                "--server".to_owned(),
                "play.example.org:8080".to_owned()
            ])
        );
        assert_eq!(args(ServerMode::Hosted, None), Err(AddressError::Empty));
        assert_eq!(
            args(ServerMode::LocalServer, None),
            Ok(vec!["--server".to_owned(), "127.0.0.1:8085".to_owned()])
        );
    }

    #[test]
    fn the_gate_address_follows_the_advertised_values_or_falls_back_to_loopback() {
        let mut settings = ServerSettings::default();
        assert_eq!(settings.gate_address(), "127.0.0.1:22102");
        settings.advertise_host = Some("play.example.org".to_owned());
        settings.advertise_port = Some(40000);
        assert_eq!(settings.gate_address(), "play.example.org:40000");
    }

    #[test]
    fn a_generated_admin_token_is_64_hex_digits_and_never_shown_in_debug() {
        let settings = ServerSettings::default();
        assert_eq!(settings.admin_token.len(), 64, "32 bytes as hex");
        assert!(
            settings.admin_token.bytes().all(|b| b.is_ascii_hexdigit()),
            "hex only"
        );
        assert!(
            !format!("{settings:?}").contains(&settings.admin_token),
            "token redacted"
        );
    }
}
