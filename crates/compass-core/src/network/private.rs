//! Private network addresses, read from `tailscale` and `zerotier-cli`.

use std::net::Ipv4Addr;
use std::time::Duration;

use tokio::process::Command;
use tokio::time::timeout;
use tracing::debug;

const TOOL_TIMEOUT: Duration = Duration::from_secs(5);

/// This machine's Tailscale address, or None when Tailscale isn't installed or connected.
pub async fn tailscale_ip() -> Option<Ipv4Addr> {
    parse_tailscale_ip(&run("tailscale", &["ip", "-4"]).await?)
}

/// This machine's addresses on every network `zerotier-cli` lists as joined.
pub async fn zerotier_ips() -> Vec<Ipv4Addr> {
    match run("zerotier-cli", &["listnetworks"]).await {
        Some(stdout) => parse_zerotier_networks(&stdout),
        None => Vec::new(),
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

async fn run(program: &str, args: &[&str]) -> Option<String> {
    let mut command = Command::new(program);
    command.args(args).kill_on_drop(true);
    // CREATE_NO_WINDOW, or each call flashes a console over the launcher.
    #[cfg(windows)]
    command.creation_flags(0x0800_0000);

    let output = match timeout(TOOL_TIMEOUT, command.output()).await {
        Ok(Ok(output)) if output.status.success() => output,
        Ok(Ok(output)) => {
            debug!("{program} exited with {}", output.status);
            return None;
        }
        Ok(Err(error)) => {
            debug!("{program} didn't run: {error}");
            return None;
        }
        Err(_) => {
            debug!("{program} took longer than {TOOL_TIMEOUT:?}");
            return None;
        }
    };

    Some(String::from_utf8_lossy(&output.stdout).into_owned())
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
    fn zerotier_yields_the_ipv4_addresses_of_connected_networks_only() {
        let stdout = include_str!("../../tests/fixtures/network/zerotier-listnetworks.txt");
        assert_eq!(
            parse_zerotier_networks(stdout),
            [Ipv4Addr::new(10, 147, 17, 12), Ipv4Addr::new(172, 26, 4, 9)]
        );
    }
}
