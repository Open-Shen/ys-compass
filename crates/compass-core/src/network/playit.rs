//! What the playit agent prints: its claim link and its tunnels.

use crate::openshen::ServerAddress;

use super::endpoint;

const CLAIM_PREFIX: &str = "https://playit.gg/claim/";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlayitTunnel {
    pub public: ServerAddress,
    pub local_port: u16,
    pub protocol: Protocol,
}

/// What a tunnel carries, from its `(proto: Tcp, ...)` note.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Protocol {
    Tcp,
    Udp,
    Both,
}

impl Protocol {
    fn carries(self, wanted: Self) -> bool {
        self == wanted || self == Self::Both
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PlayitOutput {
    /// Shown until the agent is claimed in the browser.
    pub claim_url: Option<String>,
    pub tunnels: Vec<PlayitTunnel>,
}

/// Reads the agent's output so far.
///
/// It reprints its status, so the last mention wins.
/// Tunnel lines are `<public> => <local> (proto: <Tcp|Udp|Both>, port count: <n>)`.
pub fn parse_playit_output(text: &str) -> PlayitOutput {
    let mut output = PlayitOutput::default();
    for line in text.lines() {
        if let Some(at) = line.find(CLAIM_PREFIX) {
            let url = line[at..].split_whitespace().next().unwrap_or_default();
            output.claim_url = Some(url.to_owned());
        }

        if let Some(tunnel) = tunnel_line(line) {
            output.tunnels.retain(|known| known.public != tunnel.public);
            output.tunnels.push(tunnel);
        }
    }

    output
}

fn tunnel_line(line: &str) -> Option<PlayitTunnel> {
    let (public, rest) = line.split_once(" => ")?;
    let (local, note) = rest.split_once(" (proto: ")?;
    let protocol = match note.split(',').next()? {
        "Tcp" => Protocol::Tcp,
        "Udp" => Protocol::Udp,
        "Both" => Protocol::Both,
        _ => return None,
    };

    let public = endpoint(public.trim())?;
    let local_port = local.rsplit_once(':')?.1.parse().ok()?;

    Some(PlayitTunnel { public, local_port, protocol })
}

/// The public address of the newest tunnel carrying `protocol` to `local_port`.
pub(super) fn public_for(
    tunnels: &[PlayitTunnel],
    local_port: u16,
    protocol: Protocol,
) -> Option<ServerAddress> {
    let tunnel = tunnels
        .iter()
        .rfind(|tunnel| tunnel.local_port == local_port && tunnel.protocol.carries(protocol))?;
    Some(tunnel.public.clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tunnel(host: &str, port: u16, local_port: u16, protocol: Protocol) -> PlayitTunnel {
        PlayitTunnel {
            public: ServerAddress { host: host.to_owned(), port },
            local_port,
            protocol,
        }
    }

    #[test]
    fn the_first_run_shows_the_claim_link_and_no_tunnels() {
        let output = parse_playit_output(include_str!(
            "../../tests/fixtures/network/playit-claim.txt"
        ));
        assert_eq!(
            output.claim_url.as_deref(),
            Some("https://playit.gg/claim/4e1a9c02f7")
        );
        assert!(output.tunnels.is_empty(), "{:?}", output.tunnels);
    }

    #[test]
    fn stdout_mode_lists_each_tunnel_once_and_skips_disabled_ones() {
        let output = parse_playit_output(include_str!(
            "../../tests/fixtures/network/playit-stdout.txt"
        ));
        assert_eq!(output.claim_url, None);
        assert_eq!(
            output.tunnels,
            [
                tunnel("web-demo.gl.at.ply.gg", 7012, 8080, Protocol::Tcp),
                tunnel("game-demo.gl.at.ply.gg", 41234, 22102, Protocol::Udp),
            ]
        );
    }

    #[test]
    fn only_a_tunnel_carrying_udp_reaches_the_game_port() {
        let output = parse_playit_output(
            "game.gl.at.ply.gg:41234 => 127.0.0.1:22102 (proto: Tcp, port count: 0)\n\
             web.gl.at.ply.gg:7012 => 127.0.0.1:8080 (proto: Both, port count: 0)\n",
        );
        assert_eq!(public_for(&output.tunnels, 22102, Protocol::Udp), None);
        assert_eq!(
            public_for(&output.tunnels, 8080, Protocol::Tcp).map(|a| a.to_string()),
            Some("web.gl.at.ply.gg:7012".to_owned())
        );
    }
}
