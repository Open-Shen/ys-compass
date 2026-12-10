//! Private network addresses, read from `tailscale` and `zerotier-cli`.

use std::io;
use std::net::Ipv4Addr;
use std::time::Duration;

use tokio::process::Command;
use tokio::time::timeout;
use tracing::debug;

const TOOL_TIMEOUT: Duration = Duration::from_secs(5);
/// Windows ships `zerotier-cli` as a batch file.
const ZEROTIER_CLI: &str = if cfg!(windows) {
    "zerotier-cli.bat"
} else {
    "zerotier-cli"
};

/// What `zerotier-cli listnetworks` said.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ZeroTier {
    NotInstalled,
    /// It ran and failed: on Linux it needs root or a copy of ZeroTier's `authtoken.secret`.
    Unavailable,
    /// This machine's addresses on every network listed as joined.
    Joined(Vec<Ipv4Addr>),
}

/// Why a tool gave no output to parse.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ToolError {
    NotFound,
    Failed,
}

/// This machine's Tailscale address, or None when Tailscale isn't installed or connected.
pub async fn tailscale_ip() -> Option<Ipv4Addr> {
    parse_tailscale_ip(&run("tailscale", &["ip", "-4"]).await.ok()?)
}

pub async fn zerotier() -> ZeroTier {
    zerotier_from(run(ZEROTIER_CLI, &["listnetworks"]).await)
}

fn zerotier_from(listed: Result<String, ToolError>) -> ZeroTier {
    match listed {
        Ok(stdout) => ZeroTier::Joined(parse_zerotier_networks(&stdout)),
        Err(ToolError::NotFound) => ZeroTier::NotInstalled,
        Err(ToolError::Failed) => ZeroTier::Unavailable,
    }
}

pub fn parse_tailscale_ip(stdout: &str) -> Option<Ipv4Addr> {
    stdout.lines().find_map(|line| line.trim().parse().ok())
}

/// The IPv4 addresses of networks in state `OK` from `zerotier-cli listnetworks`.
///
/// `200 listnetworks <nwid> <name> <mac> <status> <type> <dev> <ip/bits,...>`
pub fn parse_zerotier_networks(stdout: &str) -> Vec<Ipv4Addr> {
    let mut addresses = Vec::new();
    for line in stdout.lines() {
        let fields: Vec<&str> = line.split_whitespace().collect();
        let [_, "listnetworks", _, _, _, "OK", _, _, assigned] = fields[..] else {
            continue;
        };

        let ips = assigned
            .split(',')
            .filter_map(|cidr| cidr.split('/').next()?.parse::<Ipv4Addr>().ok());
        addresses.extend(ips);
    }

    addresses
}

async fn run(program: &str, args: &[&str]) -> Result<String, ToolError> {
    let mut command = Command::new(program);
    command.args(args).kill_on_drop(true);
    // CREATE_NO_WINDOW, or each call flashes a console over the launcher.
    #[cfg(windows)]
    command.creation_flags(0x0800_0000);

    let output = match timeout(TOOL_TIMEOUT, command.output()).await {
        Ok(Ok(output)) if output.status.success() => output,
        Ok(Ok(output)) => {
            debug!("{program} exited with {}", output.status);
            return Err(ToolError::Failed);
        }
        Ok(Err(error)) if error.kind() == io::ErrorKind::NotFound => {
            debug!("{program} isn't installed: {error}");
            return Err(ToolError::NotFound);
        }
        Ok(Err(error)) => {
            debug!("{program} didn't run: {error}");
            return Err(ToolError::Failed);
        }
        Err(_) => {
            debug!("{program} took longer than {TOOL_TIMEOUT:?}");
            return Err(ToolError::Failed);
        }
    };

    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tailscale_prints_its_ipv4_address_on_one_line() {
        assert_eq!(
            parse_tailscale_ip("100.101.102.103\n"),
            Some(Ipv4Addr::new(100, 101, 102, 103))
        );
        assert_eq!(parse_tailscale_ip(""), None);
    }

    #[test]
    fn a_zerotier_cli_that_fails_reads_as_unavailable_not_as_no_networks() {
        assert_eq!(zerotier_from(Err(ToolError::Failed)), ZeroTier::Unavailable);
        assert_eq!(
            zerotier_from(Err(ToolError::NotFound)),
            ZeroTier::NotInstalled
        );
        assert_eq!(
            zerotier_from(Ok(String::new())),
            ZeroTier::Joined(Vec::new())
        );
    }

    #[test]
    fn zerotier_yields_the_ipv4_addresses_of_connected_networks_only() {
        let stdout = include_str!("../../tests/fixtures/network/zerotier-listnetworks.txt");
        assert_eq!(
            parse_zerotier_networks(stdout),
            [Ipv4Addr::new(10, 147, 17, 12), Ipv4Addr::new(172, 26, 4, 9)]
        );
    }
}
