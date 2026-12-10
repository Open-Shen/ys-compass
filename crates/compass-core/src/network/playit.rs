//! What the playit agent prints: its claim link and its tunnels.

use crate::openshen::ServerAddress;

use super::endpoint;

const CLAIM_PREFIX: &str = "https://playit.gg/claim/";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlayitTunnel {
    pub public: ServerAddress,
    pub local_port: u16,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PlayitOutput {
    /// Shown until the agent is claimed in the browser.
    pub claim_url: Option<String>,
    pub tunnels: Vec<PlayitTunnel>,
}

/// Reads the agent's output so far; its status is reprinted, so the last mention wins.
///
/// Tunnel lines are `<public> => <local> (<kind>)`, with a leading `●` in the 2.x TUI.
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
    let (public, local) = line.split_once(" => ")?;
    if local.contains("(disabled)") {
        return None;
    }

    let public = endpoint(public.trim().trim_start_matches('●').trim())?;
    let local = local.split_whitespace().next()?;
    let local_port = local.rsplit_once(':')?.1.parse().ok()?;

    Some(PlayitTunnel { public, local_port })
}

/// The public address of the newest tunnel pointing at `local_port`.
pub(super) fn public_for(tunnels: &[PlayitTunnel], local_port: u16) -> Option<ServerAddress> {
    let tunnel = tunnels
        .iter()
        .rfind(|tunnel| tunnel.local_port == local_port)?;
    Some(tunnel.public.clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tunnel(host: &str, port: u16, local_port: u16) -> PlayitTunnel {
        PlayitTunnel {
            public: ServerAddress { host: host.to_owned(), port },
            local_port,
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
                tunnel("web-demo.gl.at.ply.gg", 7012, 8080),
                tunnel("game-demo.gl.at.ply.gg", 41234, 22102),
            ]
        );
    }

    #[test]
    fn tui_lines_with_a_bullet_read_the_same() {
        let output = parse_playit_output("  ● game-demo.gl.at.ply.gg:41234 => 127.0.0.1:22102\n");
        assert_eq!(
            output.tunnels,
            [tunnel("game-demo.gl.at.ply.gg", 41234, 22102)]
        );
    }
}
