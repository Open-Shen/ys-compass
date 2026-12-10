//! Making a Local server reachable, and the address it hands to players.

pub mod agents;
pub mod frp;
pub mod lan;
pub mod playit;
pub mod private;
pub mod upnp;

use std::fmt;
use std::net::{IpAddr, Ipv4Addr};
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::openshen::{ServerAddress, parse_host_port};

use self::frp::FrpProxy;
use self::playit::{PlayitTunnel, Protocol};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Method {
    /// Only this machine can join.
    #[default]
    LocalOnly,
    Lan,
    Upnp,
    Frp,
    Playit,
    Tailscale,
    ZeroTier,
}

/// The Network page's settings, embedded in the app settings.
#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct NetworkSettings {
    pub method: Method,
    /// `host[:port]` of the user's frps; the port defaults to 7000.
    pub frps_address: String,
    pub frps_token: String,
    pub playit_secret_path: Option<PathBuf>,
}

impl fmt::Debug for NetworkSettings {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("NetworkSettings")
            .field("method", &self.method)
            .field("frps_address", &self.frps_address)
            .field("frps_token", &"<redacted>")
            .field("playit_secret_path", &self.playit_secret_path)
            .finish()
    }
}

/// The Local server's two bound ports.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Ports {
    pub http: u16,
    pub game: u16,
}

/// What the active method found out.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Active {
    LocalOnly,
    /// The bound ports at this address: `Lan`, `Upnp`, `Tailscale` or `ZeroTier`.
    Direct(IpAddr),
    Frp(Vec<FrpProxy>),
    Playit(Vec<PlayitTunnel>),
}

/// The addresses players use: `http` is what they paste into Hosted mode.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reach {
    pub http: ServerAddress,
    pub game: ServerAddress,
}

/// The `[gate]` and `[sdk]` values that make dispatch hand out `Reach::game`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Advertised {
    pub advertise_domain: String,
    /// None when the public port is the bound one.
    pub advertise_port: Option<u16>,
    pub gate_address: String,
}

/// The public addresses for `active`, or None while a tunnel hasn't reported both yet.
pub fn choose(active: &Active, ports: Ports) -> Option<Reach> {
    let direct = |ip: IpAddr| Reach {
        http: ServerAddress { host: ip.to_string(), port: ports.http },
        game: ServerAddress { host: ip.to_string(), port: ports.game },
    };

    match active {
        Active::LocalOnly => Some(direct(IpAddr::V4(Ipv4Addr::LOCALHOST))),
        Active::Direct(ip) => Some(direct(*ip)),
        Active::Frp(proxies) => Some(Reach {
            http: frp::running_remote(proxies, frp::HTTP_PROXY)?,
            game: frp::running_remote(proxies, frp::GAME_PROXY)?,
        }),
        Active::Playit(tunnels) => Some(Reach {
            http: playit::public_for(tunnels, ports.http, Protocol::Tcp)?,
            game: playit::public_for(tunnels, ports.game, Protocol::Udp)?,
        }),
    }
}

pub fn advertise(game: &ServerAddress, bound_game_port: u16) -> Advertised {
    let gate_address = game.to_string();
    let advertise_domain = match gate_address.rsplit_once(':') {
        Some((host, _)) => host.to_owned(),
        None => game.host.clone(),
    };

    Advertised {
        advertise_domain,
        advertise_port: (game.port != bound_game_port).then_some(game.port),
        gate_address,
    }
}

/// `host:port` with an explicit port, as tunnel agents print their public addresses.
fn endpoint(text: &str) -> Option<ServerAddress> {
    let (host, port) = parse_host_port(text, 0).ok()?;
    (port != 0).then_some(ServerAddress { host, port })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::openshen::ServerSettings;

    const PORTS: Ports = Ports { http: 8080, game: 22102 };

    fn address(host: &str, port: u16) -> ServerAddress {
        ServerAddress { host: host.to_owned(), port }
    }

    #[test]
    fn a_direct_method_reaches_the_bound_ports_at_its_address() {
        let ip: IpAddr = "192.168.1.20".parse().expect("valid IP");
        let reach = choose(&Active::Direct(ip), PORTS).expect("direct always reaches");
        assert_eq!(reach.http, address("192.168.1.20", 8080));
        assert_eq!(reach.game, address("192.168.1.20", 22102));
        let local = choose(&Active::LocalOnly, PORTS).expect("loopback always reaches");
        assert_eq!(local.game, address("127.0.0.1", 22102));
    }

    #[test]
    fn frp_reaches_through_its_running_proxies_only() {
        let proxy = |name: &str, status: &str, remote: &str| FrpProxy {
            name: name.to_owned(),
            status: status.to_owned(),
            remote_addr: remote.to_owned(),
        };
        let running = vec![
            proxy(frp::HTTP_PROXY, "running", "frps.example.org:8080"),
            proxy(frp::GAME_PROXY, "running", "frps.example.org:22102"),
        ];
        let reach = choose(&Active::Frp(running.clone()), PORTS).expect("both running");
        assert_eq!(reach.http, address("frps.example.org", 8080));
        assert_eq!(reach.game, address("frps.example.org", 22102));

        let mut failed = running;
        failed[1] = proxy(frp::GAME_PROXY, "start error", "");
        assert_eq!(choose(&Active::Frp(failed), PORTS), None);
    }

    #[test]
    fn playit_reaches_through_the_tunnels_pointing_at_each_port() {
        let tunnel = |public: &str, local_port, protocol| PlayitTunnel {
            public: endpoint(public).expect("valid endpoint"),
            local_port,
            protocol,
        };
        let tunnels = vec![
            tunnel("web-demo.gl.at.ply.gg:7012", 8080, Protocol::Tcp),
            tunnel("game-demo.gl.at.ply.gg:41234", 22102, Protocol::Udp),
        ];
        let reach = choose(&Active::Playit(tunnels.clone()), PORTS).expect("both tunnels");
        assert_eq!(reach.http, address("web-demo.gl.at.ply.gg", 7012));
        assert_eq!(reach.game, address("game-demo.gl.at.ply.gg", 41234));
        assert_eq!(choose(&Active::Playit(tunnels[..1].to_vec()), PORTS), None);
    }

    #[test]
    fn the_advertised_values_name_the_public_game_address_and_port() {
        let tunnelled = advertise(&address("game-demo.gl.at.ply.gg", 41234), 22102);
        assert_eq!(
            tunnelled,
            Advertised {
                advertise_domain: "game-demo.gl.at.ply.gg".to_owned(),
                advertise_port: Some(41234),
                gate_address: "game-demo.gl.at.ply.gg:41234".to_owned(),
            }
        );

        let direct = advertise(&address("192.168.1.20", 22102), 22102);
        assert_eq!(direct.advertise_port, None);
        assert_eq!(
            advertise(&address("fd00::5", 22102), 22102).advertise_domain,
            "[fd00::5]"
        );
    }

    #[test]
    fn the_server_config_derives_the_same_gate_address_as_advertise() {
        let advertised = advertise(&address("game-demo.gl.at.ply.gg", 41234), 22102);
        let settings = ServerSettings {
            advertise_domain: Some(advertised.advertise_domain),
            advertise_port: advertised.advertise_port,
            ..ServerSettings::default()
        };
        assert_eq!(settings.gate_address(), advertised.gate_address);
    }

    #[test]
    fn an_endpoint_needs_an_explicit_port() {
        assert_eq!(endpoint("x.ply.gg:5000"), Some(address("x.ply.gg", 5000)));
        assert_eq!(endpoint("mc.joinmc.link"), None);
    }
}
