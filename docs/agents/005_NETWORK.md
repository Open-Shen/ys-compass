# Human - Network

- Allow users to manage the network-side of their Open Shen server, including port forwarding, UPNP, `frp`, `ngrok`, and other tunneling solutions

---

# Agent - Network

The Network page makes a Local server reachable by other players and tells the server which
address to hand out. Phase 5, `compass-core::network`.

## What has to reach the server

Two listeners, and the second is the one that decides everything:

| Listener | Protocol | Default port |
|---|---|---|
| HTTP (login and dispatch) | TCP | 8080 |
| Game (KCP) | UDP | 22102 |

The dispatch reply tells the client where the game listener is, so the server's advertised host
and port must be the address players can reach, not the local one. Open Shen's `[gate]` already
takes both: `advertise_domain` replaces the advertised IP with a host name, and `advertise_port`
advertises a port other than the bound one. `[sdk] gate_address` accepts `name:port`. When a tunnel
is active, Compass sets all three from the address the tunnel hands out.

## Ways to reach it, in the order the page offers them

1. **Same network.** The LAN addresses of this machine, ready to copy. No setup.
2. **Router port mapping.** UPnP-IGD through `igd-next`, mapping UDP 22102 and TCP 8080 to this
   machine, with the lease renewed before it expires and removed when the server stops. If the
   router's external address is private or in 100.64.0.0/10, the connection is behind
   carrier-grade NAT and mapping can't help; the page says so and points at a tunnel. PCP and
   NAT-PMP (`crab_nat`) are added if UPnP proves short.
3. **Tunnels**, for public access without the router:
   - **frp**: the user supplies their `frps` server address and token; Compass writes `frpc.toml`
     with a `tcp` proxy for HTTP and a `udp` proxy for the game.
   - **playit**: Compass runs the playit agent, which prints a claim link the first time; the user
     claims it in the browser, and the agent's secret is kept for later runs. The free tier carries
     UDP; whether its free TCP is enough for the HTTP listener is to be checked in phase 5.
4. **Private networks.** Tailscale and ZeroTier carry UDP between members. Compass detects them
   (`tailscale ip -4`, `zerotier-cli listnetworks`) and offers their address as the advertised
   host. Every player then needs to be on the same network, and the page says that.

ngrok, cloudflared and Tailscale Funnel aren't offered: none carries public UDP, so they can't
reach the game listener. The page lists them with that one-line reason, because users will look
for ngrok.

## Tunnel agents

frpc and playit are downloaded from their GitHub releases into `<data>/bin/<tool>/<version>/`,
checked against the release's published checksums (frp ships `sha256_checksums.txt`), and run as
child processes whose output streams into a log panel on the page. They live and die with the
Local server: started after it's ready, stopped before it stops, and killed with Compass (the same
child-death handling as the server, `004`). The public address is read from the agent's output.

## Firewall

On Windows, the first Local server start offers a button that adds inbound rules for the two
ports through `netsh advfirewall`, which raises a UAC prompt. On Linux the page shows the
`firewall-cmd` and `ufw` commands and doesn't run them.

## What the page shows

The key figure is the public port players connect to, labelled with the address (`DESIGN.md`). Below
it, the address to share with a Copy button: the exact string a friend pastes into Hosted mode, as
`host[:port]` with no scheme (`004`). Each method above is one row with its state (off, starting,
active with its address, or failed with the reason).

## Core API

`compass-core::network`, no UI:

- `NetworkSettings`: the enabled `Method` (`LocalOnly` by default, `Lan`, `Upnp`, `Frp`, `Playit`,
  `Tailscale`, `ZeroTier`), the frps address and token, the playit secret path.
- `lan::lan_addresses` lists this machine's private IPv4 addresses through `if-addrs` (std has no
  interface list); `lan::is_behind_cgnat` checks the router's external address.
- `upnp::PortMapping::map` finds the gateway, refuses behind carrier-grade NAT, maps both ports
  with a one-hour lease and renews every half lease. `unmap` removes the mappings; `Drop` does it
  on a spawned task when a tokio runtime is still there.
- `frp::frpc_toml` writes the config with the admin web server on `127.0.0.1:7400`, because frpc
  only tells the public address through `frpc status`, never in its log. `parse_frpc_status`
  reads that table. Remote ports equal the local ones.
- `playit::parse_playit_output` reads the claim link and the `<public> => <local>` tunnel lines.
  playit 0.15 prints those lines in `--stdout` mode; 2.x prints them only in its TUI and logs
  nothing about tunnels in stdout mode, so phase 5 has to pick the agent version or read the
  tunnels another way (its IPC or the playit API with the agent secret).
- `private`: `tailscale ip -4` and `zerotier-cli listnetworks`, each with a parse function.
- `agents::install` puts frpc or playit in `<data>/bin/<tool>/<version>/`: frp checked against
  its `frp_sha256_checksums.txt` asset and unpacked with the system `tar` (bsdtar reads the zip on
  Windows 10 1803 and newer), playit checked against the GitHub API's asset digest, since it
  publishes no checksum file.
- `choose(active, ports)` turns the active method's result into a `Reach` (the HTTP address to
  share and the game address), and `advertise(game, bound_port)` into `[gate] advertise_domain`,
  `advertise_port` and `[sdk] gate_address`.

## Tests

Unit tests: carrier-grade NAT detection from an address; `frpc.toml` generation (golden file);
parsing the public address out of saved frpc and playit output; picking the advertised host and
port from the active method. In-app checks: UPnP on a real router; frp against a test `frps`;
playit claim and reconnect; Tailscale address detected; a second machine joins through each.

## Limits

Port mapping assumes a router that answers UPnP and a firewall that allows the mapping. When
either refuses, the page can only report the failure. Everything here assumes one Local server per
machine, which is all Open Shen's default ports allow anyway.
