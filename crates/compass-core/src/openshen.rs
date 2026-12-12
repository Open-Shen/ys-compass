//! Open Shen server modes, the Local server's files and the client patch's settings.

pub mod autopatch;
pub mod config;
pub mod hosted;
pub mod local;
pub mod offline;
pub mod patch_config;
pub mod readiness;
pub mod socials;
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
    #[error("`{0}://` is not http:// or https://")]
    UnsupportedScheme(String),
    #[error("the patch drops a `#fragment`, so leave it out")]
    Fragment,
    #[error("port 443 without a scheme is plain http; type `{0}` instead")]
    BareHttpsPort(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Scheme {
    Http,
    Https,
}

impl Scheme {
    const fn name(self) -> &'static str {
        match self {
            Self::Http => "http",
            Self::Https => "https",
        }
    }

    const fn default_port(self) -> u16 {
        match self {
            Self::Http => 80,
            Self::Https => 443,
        }
    }
}

/// An Open Shen server's HTTP address, a URL or `host:port`, as typed into Hosted mode.
///
/// `host` holds an IPv6 address without its brackets.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct ServerAddress {
    /// None for a bare `host:port`: the patch reads it as http.
    scheme: Option<Scheme>,
    pub(crate) host: String,
    pub(crate) port: u16,
    /// A URL's path and query as typed, empty for a bare address.
    path: String,
    /// Typed with no scheme and no port, so `hosted::candidates` tries it three ways.
    bare_host: bool,
}

impl ServerAddress {
    pub(crate) fn new(host: String, port: u16) -> Self {
        Self {
            scheme: None,
            host,
            port,
            path: String::new(),
            bare_host: false,
        }
    }

    /// Reads `http(s)://host[:port][path]`, or a bare `host[:port]`.
    ///
    /// A URL without a port takes its scheme's, as the patch does.
    pub fn parse(text: &str) -> Result<Self, AddressError> {
        let text = text.trim();
        if text.chars().any(char::is_whitespace) {
            return Err(AddressError::Whitespace);
        }

        if text.contains('#') {
            return Err(AddressError::Fragment);
        }

        let Some((scheme, rest)) = text.split_once("://") else {
            let (host, port) = hosted_host_port(text, DEFAULT_HTTP_PORT)?;
            if port == Scheme::Https.default_port() {
                let url = Self {
                    scheme: Some(Scheme::Https),
                    ..Self::new(host, port)
                };
                return Err(AddressError::BareHttpsPort(url.to_string()));
            }

            // A bracketed IPv6 host's last `:` sits inside its brackets.
            let port_typed = text
                .rsplit_once(':')
                .is_some_and(|(_, port)| !port.ends_with(']'));

            return Ok(Self { bare_host: !port_typed, ..Self::new(host, port) });
        };

        let scheme = match scheme.to_ascii_lowercase().as_str() {
            "http" => Scheme::Http,
            "https" => Scheme::Https,
            "" => return Err(AddressError::Host(text.to_owned())),
            _ => return Err(AddressError::UnsupportedScheme(scheme.to_owned())),
        };

        let (authority, path) = rest.split_at(rest.find(['/', '?']).unwrap_or(rest.len()));
        if authority.is_empty() {
            return Err(AddressError::Host(String::new()));
        }

        let (host, port) = hosted_host_port(authority, scheme.default_port())?;

        Ok(Self {
            scheme: Some(scheme),
            host,
            port,
            path: path.to_owned(),
            bare_host: false,
        })
    }

    pub fn host(&self) -> &str {
        &self.host
    }

    pub fn port(&self) -> u16 {
        self.port
    }

    /// The `server.json` the patch fetches for this address.
    pub fn server_json_url(&self) -> String {
        let origin = Self {
            scheme: Some(self.scheme.unwrap_or(Scheme::Http)),
            path: String::new(),
            ..self.clone()
        };
        let (path, query) = self
            .path
            .split_at(self.path.find('?').unwrap_or(self.path.len()));
        let path = if path.is_empty() || path == "/" {
            "/server.json"
        } else {
            path
        };

        format!("{origin}{path}{query}")
    }

    pub fn is_bare_host(&self) -> bool {
        self.bare_host
    }
}

impl fmt::Display for ServerAddress {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if let Some(scheme) = self.scheme {
            write!(f, "{}://", scheme.name())?;
        }

        if self.host.contains(':') {
            write!(f, "[{}]", self.host)?;
        } else {
            f.write_str(&self.host)?;
        }

        let default_port = match self.scheme {
            Some(scheme) => self.port == scheme.default_port(),
            None => self.bare_host,
        };
        if !default_port {
            write!(f, ":{}", self.port)?;
        }

        f.write_str(&self.path)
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

/// Splits a Hosted `host[:port]`, refusing the `_` that frps allows and the patch doesn't.
fn hosted_host_port(text: &str, default_port: u16) -> Result<(String, u16), AddressError> {
    let (host, port) = parse_host_port(text, default_port)?;
    if host.contains('_') {
        return Err(AddressError::Host(host));
    }

    Ok((host, port))
}

/// Labels of letters, digits, `_` and inner `-`, where dotted digits must be IPv4.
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
        ServerMode::LocalServer => format!("http://{local}"),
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

    fn url(scheme: Scheme, host: &str, port: u16, path: &str) -> ServerAddress {
        ServerAddress {
            scheme: Some(scheme),
            path: path.to_owned(),
            ..address(host, port)
        }
    }

    fn shown(text: &str) -> Result<String, AddressError> {
        ServerAddress::parse(text).map(|address| address.to_string())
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
    fn a_bare_host_is_kept_without_a_port_and_a_typed_port_is_kept_as_typed() {
        let bare = ServerAddress::parse("play.example.org").expect("valid address");
        assert!(bare.is_bare_host(), "bare host");
        assert_eq!(bare.to_string(), "play.example.org", "bare host shown");
        assert_eq!(shown("[fe80::2]"), Ok("[fe80::2]".to_owned()), "bare IPv6");

        let ported = ServerAddress::parse("play.example.org:8080").expect("valid address");
        assert!(!ported.is_bare_host(), "typed port");
        assert_eq!(
            ported.to_string(),
            "play.example.org:8080",
            "typed port shown"
        );
        assert_eq!(
            ServerAddress::parse("  10.0.0.5:9000 "),
            Ok(address("10.0.0.5", 9000))
        );
        assert!(
            ServerAddress::parse("http://play.example.org").is_ok_and(|url| !url.is_bare_host()),
            "URL"
        );
    }

    #[test]
    fn an_ipv6_address_needs_brackets_and_keeps_them_when_shown() {
        let parsed = ServerAddress::parse("[::1]:8081");
        assert_eq!(parsed, Ok(address("::1", 8081)));
        assert_eq!(parsed.map(|a| a.to_string()), Ok("[::1]:8081".to_owned()));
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
    fn a_url_without_a_port_takes_its_schemes_and_keeps_its_path() {
        let parsed = ServerAddress::parse;

        assert_eq!(
            parsed("https://play.example.org"),
            Ok(url(Scheme::Https, "play.example.org", 443, ""))
        );
        assert_eq!(
            parsed("http://10.0.0.5"),
            Ok(url(Scheme::Http, "10.0.0.5", 80, ""))
        );
        assert_eq!(
            parsed(" HTTPS://play.example.org:8443/ "),
            Ok(url(Scheme::Https, "play.example.org", 8443, "/"))
        );
        assert_eq!(
            parsed("http://[::1]:8080/os/server.json?key=1"),
            Ok(url(Scheme::Http, "::1", 8080, "/os/server.json?key=1"))
        );
        assert_eq!(
            parsed("https://play.example.org?token=a"),
            Ok(url(Scheme::Https, "play.example.org", 443, "?token=a"))
        );
    }

    #[test]
    fn a_url_is_shown_as_the_patch_reads_it() {
        for (typed, shown) in [
            ("https://play.example.org", "https://play.example.org"),
            ("HTTPS://play.example.org:443/", "https://play.example.org/"),
            ("Http://play.example.org:80", "http://play.example.org"),
            ("http://play.example.org:443", "http://play.example.org:443"),
            ("http://[fe80::2]/a.json", "http://[fe80::2]/a.json"),
            ("https://[::1]:8443?x=1", "https://[::1]:8443?x=1"),
        ] {
            let address = ServerAddress::parse(typed).map(|address| address.to_string());
            assert_eq!(address, Ok(shown.to_owned()), "{typed}");
        }
    }

    #[test]
    fn a_url_refuses_other_schemes_whitespace_an_empty_host_and_bad_ports() {
        for (typed, error) in [
            (
                "ftp://play.example.org",
                AddressError::UnsupportedScheme("ftp".into()),
            ),
            (
                "://play.example.org",
                AddressError::Host("://play.example.org".into()),
            ),
            ("https://", AddressError::Host(String::new())),
            ("https:///server.json", AddressError::Host(String::new())),
            ("https://my host.org", AddressError::Whitespace),
            ("https://play.example.org/a b", AddressError::Whitespace),
            ("https://play.example.org:0", AddressError::Port("0".into())),
            (
                "http://play.example.org:",
                AddressError::Port(String::new()),
            ),
            ("https://::1", AddressError::UnbracketedIpv6),
            (
                "https://me@play.example.org",
                AddressError::Host("me@play.example.org".into()),
            ),
        ] {
            assert_eq!(ServerAddress::parse(typed), Err(error), "{typed}");
        }
    }

    #[test]
    fn a_bare_address_refuses_whitespace_paths_and_bad_ports() {
        assert_eq!(ServerAddress::parse(" "), Err(AddressError::Empty));
        assert_eq!(
            ServerAddress::parse("my host"),
            Err(AddressError::Whitespace)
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
            "my-host.example-1.org",
            "10.0.0.5",
            "localhost",
            "1password.com",
        ] {
            assert!(ServerAddress::parse(host).is_ok(), "{host} refused");
        }
    }

    #[test]
    fn a_hosted_host_with_an_underscore_is_refused_but_frps_keeps_it() {
        assert_eq!(
            ServerAddress::parse("https://a_b.example.org"),
            Err(AddressError::Host("a_b.example.org".to_owned()))
        );
        assert_eq!(
            ServerAddress::parse("my_host:8080"),
            Err(AddressError::Host("my_host".to_owned()))
        );
        assert_eq!(
            parse_host_port("my_host:7000", 7000),
            Ok(("my_host".to_owned(), 7000))
        );
    }

    #[test]
    fn a_fragment_is_refused_wherever_it_sits() {
        for typed in [
            "https://play.example.org#x",
            "https://play.example.org/#x",
            "https://play.example.org?a=1#x",
            "play.example.org:8080#x",
        ] {
            assert_eq!(
                ServerAddress::parse(typed),
                Err(AddressError::Fragment),
                "{typed}"
            );
        }
    }

    #[test]
    fn a_bare_address_on_port_443_is_refused_with_its_https_url() {
        assert_eq!(
            ServerAddress::parse("play.example.net:443"),
            Err(AddressError::BareHttpsPort(
                "https://play.example.net".to_owned()
            ))
        );
        assert_eq!(
            ServerAddress::parse("[::1]:443"),
            Err(AddressError::BareHttpsPort("https://[::1]".to_owned()))
        );
    }

    #[test]
    fn an_address_round_trips_through_serde_as_its_string() {
        let parsed = ServerAddress::parse("[::1]").expect("valid address");
        let json = serde_json::to_string(&parsed).expect("serializes");
        assert_eq!(json, "\"[::1]\"");
        let back: ServerAddress = serde_json::from_str(&json).expect("deserializes");
        assert_eq!(back, parsed);
        assert!(
            serde_json::from_str::<ServerAddress>("\"a b\"").is_err(),
            "whitespace refused"
        );
    }

    #[test]
    fn the_server_json_url_follows_the_patch() {
        let url = |typed: &str| {
            ServerAddress::parse(typed)
                .expect("valid address")
                .server_json_url()
        };

        assert_eq!(
            url("play.example.org"),
            "http://play.example.org:8080/server.json"
        );
        assert_eq!(url("[::1]:9090"), "http://[::1]:9090/server.json");
        assert_eq!(
            url("HTTPS://play.example.org"),
            "https://play.example.org/server.json"
        );
        assert_eq!(
            url("https://play.example.org/"),
            "https://play.example.org/server.json"
        );
        assert_eq!(
            url("http://127.0.0.1:8085"),
            "http://127.0.0.1:8085/server.json"
        );
        assert_eq!(
            url("https://play.example.org/eu/servers.json?v=2"),
            "https://play.example.org/eu/servers.json?v=2"
        );
        assert_eq!(
            url("https://play.example.org/?token=a"),
            "https://play.example.org/server.json?token=a"
        );
        assert_eq!(
            url("https://play.example.org?token=a"),
            "https://play.example.org/server.json?token=a"
        );
    }

    #[test]
    fn launch_args_pass_the_server_only_for_hosted_and_local_server() {
        let hosted = ServerAddress::parse("play.example.org:8080").expect("valid address");
        let secure = ServerAddress::parse("HTTPS://play.example.org/").expect("valid address");
        let local = SocketAddr::from(([127, 0, 0, 1], 8085));
        let args = |mode, hosted| launch_args(mode, hosted, local);
        let server = |url: &str| Ok(vec!["--server".to_owned(), url.to_owned()]);

        assert_eq!(args(ServerMode::Official, Some(&hosted)), Ok(vec![]));
        assert_eq!(args(ServerMode::Offline, None), Ok(vec![]));
        assert_eq!(
            args(ServerMode::Hosted, Some(&hosted)),
            server("play.example.org:8080")
        );
        assert_eq!(
            args(ServerMode::Hosted, Some(&secure)),
            server("https://play.example.org/")
        );
        assert_eq!(args(ServerMode::Hosted, None), Err(AddressError::Empty));
        assert_eq!(
            args(ServerMode::LocalServer, None),
            server("http://127.0.0.1:8085")
        );

        let v6 = SocketAddr::from((Ipv6Addr::LOCALHOST, 9090));
        assert_eq!(
            launch_args(ServerMode::LocalServer, None, v6),
            server("http://[::1]:9090")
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
