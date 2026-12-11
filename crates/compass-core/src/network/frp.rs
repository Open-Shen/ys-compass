//! frp: the `frpc.toml` Compass writes, and what `frpc status` reports back.

use std::io;
use std::net::{Ipv4Addr, TcpListener};
use std::path::Path;
use std::time::Duration;

use tokio::process::Command;
use tokio::time::timeout;

use crate::openshen::{AddressError, ServerAddress, parse_host_port};

use super::{Ports, endpoint};

pub const HTTP_PROXY: &str = "open-shen-http";
pub const GAME_PROXY: &str = "open-shen-game";
pub const DEFAULT_FRPS_PORT: u16 = 7000;
const ADMIN_USER: &str = "compass";
const STATUS_TIMEOUT: Duration = Duration::from_secs(5);

/// One row of `frpc status`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FrpProxy {
    pub name: String,
    /// `running`, `start error`, `wait start`, ...
    pub status: String,
    /// `<serverAddr>:<remote port>`, empty until the proxy runs.
    pub remote_addr: String,
}

/// Reads the user's frps address, `host[:port]` with port 7000 by default.
pub fn frps_address(text: &str) -> Result<ServerAddress, AddressError> {
    let (host, port) = parse_host_port(text, DEFAULT_FRPS_PORT)?;
    Ok(ServerAddress::new(host, port))
}

/// `frpc.toml` with a TCP proxy for HTTP and a UDP one for the game, each on its own port number.
///
/// The admin API on `admin_port` is how `frpc status` learns the remote addresses.
/// `admin_password` locks it: pass a fresh `generate_admin_token()`.
pub fn frpc_toml(
    frps: &ServerAddress,
    token: &str,
    ports: Ports,
    admin_port: u16,
    admin_password: &str,
) -> String {
    let quote = |text: &str| toml::Value::String(text.to_owned()).to_string();
    let auth = match token {
        "" => String::new(),
        token => format!("auth.token = {}\n", quote(token)),
    };

    format!(
        r#"serverAddr = {host}
serverPort = {server_port}
{auth}webServer.addr = "127.0.0.1"
webServer.port = {admin_port}
webServer.user = "{ADMIN_USER}"
webServer.password = {password}

[[proxies]]
name = "{HTTP_PROXY}"
type = "tcp"
localIP = "127.0.0.1"
localPort = {http}
remotePort = {http}

[[proxies]]
name = "{GAME_PROXY}"
type = "udp"
localIP = "127.0.0.1"
localPort = {game}
remotePort = {game}
"#,
        host = quote(&frps.host),
        password = quote(admin_password),
        server_port = frps.port,
        http = ports.http,
        game = ports.game,
    )
}

/// A loopback port for frpc's admin API, free when asked.
pub fn free_admin_port() -> io::Result<u16> {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
    Ok(listener.local_addr()?.port())
}

/// The proxies in `frpc status` output, whose tables pad each column to a fixed width.
pub fn parse_frpc_status(text: &str) -> Vec<FrpProxy> {
    let mut proxies = Vec::new();
    let mut columns = None;
    for line in text.lines() {
        if line.starts_with("Name") {
            columns = Columns::from_header(line);
            continue;
        }
        // A blank line ends the table; the next line is a type label such as `UDP`.
        if line.trim().is_empty() {
            columns = None;
            continue;
        }

        let Some(columns) = &columns else {
            continue;
        };
        let name = cell(line, 0, columns.status);

        proxies.push(FrpProxy {
            name: name.to_owned(),
            status: cell(line, columns.status, columns.local_addr).to_owned(),
            remote_addr: cell(line, columns.remote_addr, columns.error).to_owned(),
        });
    }

    proxies
}

/// Asks the running frpc for its proxies through `frpc status -c config`.
pub async fn status(frpc: &Path, config: &Path) -> io::Result<Vec<FrpProxy>> {
    let mut command = Command::new(frpc);
    command
        .arg("status")
        .arg("-c")
        .arg(config)
        .kill_on_drop(true);
    #[cfg(windows)]
    command.creation_flags(super::CREATE_NO_WINDOW);

    let output = timeout(STATUS_TIMEOUT, command.output())
        .await
        .map_err(|_| io::Error::from(io::ErrorKind::TimedOut))??;
    if !output.status.success() {
        let status = output.status;
        return Err(io::Error::other(format!(
            "frpc status exited with {status}"
        )));
    }

    Ok(parse_frpc_status(&String::from_utf8_lossy(&output.stdout)))
}

/// Where each column after `Name` starts in its table's header.
struct Columns {
    status: usize,
    local_addr: usize,
    remote_addr: usize,
    error: usize,
}

impl Columns {
    fn from_header(header: &str) -> Option<Self> {
        Some(Self {
            status: header.find("Status")?,
            local_addr: header.find("LocalAddr")?,
            remote_addr: header.find("RemoteAddr")?,
            error: header.find("Error")?,
        })
    }
}

fn cell(line: &str, start: usize, end: usize) -> &str {
    let end = end.min(line.len());
    line.get(start..end).unwrap_or_default().trim()
}

/// The remote address of the proxy called `name`, once it runs.
pub(super) fn running_remote(proxies: &[FrpProxy], name: &str) -> Option<ServerAddress> {
    let proxy = proxies.iter().rfind(|proxy| proxy.name == name)?;
    if proxy.status != "running" {
        return None;
    }

    endpoint(&proxy.remote_addr)
}

#[cfg(test)]
mod tests {
    use super::*;

    const PORTS: Ports = Ports { http: 8080, game: 22102 };

    #[test]
    fn the_frpc_config_matches_the_golden_file() {
        let frps = frps_address("frps.example.org").expect("valid address");
        let text = frpc_toml(&frps, "s3cret\"token", PORTS, 7400, "adm1n'pass");
        assert_eq!(text, include_str!("../../tests/fixtures/network/frpc.toml"));
        assert!(text.parse::<toml::Table>().is_ok(), "valid TOML");
    }

    #[test]
    fn an_empty_token_leaves_auth_out() {
        let frps = frps_address("203.0.113.9:7100").expect("valid address");
        let text = frpc_toml(&frps, "", PORTS, 7400, "pass");
        assert!(!text.contains("auth"), "{text}");
        assert!(
            text.starts_with("serverAddr = \"203.0.113.9\"\nserverPort = 7100\n"),
            "{text}"
        );
    }

    #[test]
    fn the_admin_port_is_one_nothing_else_holds_on_loopback() {
        let port = free_admin_port().expect("a free port");
        assert_ne!(port, 0);
        assert!(
            TcpListener::bind((Ipv4Addr::LOCALHOST, port)).is_ok(),
            "{port} is free"
        );
    }

    #[test]
    fn frpc_status_yields_each_proxy_with_its_remote_address() {
        let proxies =
            parse_frpc_status(include_str!("../../tests/fixtures/network/frpc-status.txt"));
        let row = |name: &str, status: &str, remote: &str| FrpProxy {
            name: name.to_owned(),
            status: status.to_owned(),
            remote_addr: remote.to_owned(),
        };
        assert_eq!(
            proxies,
            [
                row(HTTP_PROXY, "running", "frps.example.org:8080"),
                row(GAME_PROXY, "running", "frps.example.org:22102"),
            ]
        );
    }

    #[test]
    fn a_proxy_that_failed_to_start_has_no_remote_address() {
        let proxies = parse_frpc_status(include_str!(
            "../../tests/fixtures/network/frpc-status-error.txt"
        ));
        assert_eq!(proxies.len(), 2, "{proxies:?}");
        assert_eq!(proxies[1].status, "start error");
        assert_eq!(proxies[1].remote_addr, "");
        assert_eq!(running_remote(&proxies, GAME_PROXY), None);
        assert!(
            running_remote(&proxies, HTTP_PROXY).is_some(),
            "HTTP still runs"
        );
    }
}
