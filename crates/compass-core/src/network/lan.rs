//! This machine's addresses, and whether the router's own address is public.

use std::io;
use std::net::{IpAddr, Ipv4Addr, SocketAddr, UdpSocket};

/// The private IPv4 addresses of this machine's interfaces, for players on the same network.
pub fn lan_addresses() -> io::Result<Vec<Ipv4Addr>> {
    let mut addresses: Vec<Ipv4Addr> = if_addrs::get_if_addrs()?
        .into_iter()
        .filter_map(|interface| match interface.ip() {
            IpAddr::V4(ip) if ip.is_private() => Some(ip),
            _ => None,
        })
        .collect();
    addresses.sort_unstable();
    addresses.dedup();

    Ok(addresses)
}

/// Is `external` reachable from the internet, rather than private, CGNAT, loopback or unset?
pub fn is_public(external: IpAddr) -> bool {
    match external {
        IpAddr::V4(ip) => {
            !(ip.is_unspecified()
                || ip.is_loopback()
                || ip.is_link_local()
                || ip.is_private()
                || is_shared(ip))
        }
        IpAddr::V6(ip) => {
            !(ip.is_unspecified()
                || ip.is_loopback()
                || ip.is_unicast_link_local()
                || ip.is_unique_local())
        }
    }
}

fn is_shared(ip: Ipv4Addr) -> bool {
    let [first, second, ..] = ip.octets();
    first == 100 && second & 0b1100_0000 == 0b0100_0000
}

/// The local address the OS routes toward `peer`. Connecting a UDP socket sends nothing.
pub(super) fn local_ip_toward(peer: SocketAddr) -> io::Result<IpAddr> {
    let unspecified: SocketAddr = match peer {
        SocketAddr::V4(_) => (Ipv4Addr::UNSPECIFIED, 0).into(),
        SocketAddr::V6(_) => (std::net::Ipv6Addr::UNSPECIFIED, 0).into(),
    };
    let socket = UdpSocket::bind(unspecified)?;
    socket.connect(peer)?;

    Ok(socket.local_addr()?.ip())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn public(ip: &str) -> bool {
        is_public(ip.parse().expect("valid IP"))
    }

    #[test]
    fn only_a_routable_external_address_counts_as_public() {
        for ip in [
            "0.0.0.0",
            "127.0.0.1",
            "169.254.10.1",
            "10.20.0.1",
            "172.16.5.4",
            "192.168.0.1",
            "100.64.0.1",
            "100.127.255.254",
            "::",
            "::1",
            "fe80::1",
            "fd00::5",
        ] {
            assert!(!public(ip), "{ip} counted as public");
        }
        for ip in [
            "203.0.113.7",
            "100.63.255.255",
            "100.128.0.0",
            "172.32.0.1",
            "2001:db8::1",
        ] {
            assert!(public(ip), "{ip} should be public");
        }
    }
}
