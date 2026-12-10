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

The dispatch reply tells the client where the game listener is, so the server's advertised host and
port must be the address players can reach, not the local one. Open Shen's `[gate]` already takes
both: `advertise_host` sets the advertised IP, `advertise_domain` replaces it with a host name, and
`advertise_port` advertises a port other than the bound one. `[sdk] gate_address` accepts
`name:port`. When a tunnel is active, Compass sets all three from the address the tunnel hands out.

## Ways to reach it, in the order the page offers them

1. **Same network.** The LAN addresses of this machine, ready to copy. No setup.
2. **Router port mapping.** UPnP-IGD through `igd-next`, mapping UDP 22102 and TCP 8080 to this
   machine, with the lease renewed before it expires (a failed renewal retries every minute) and
   removed when the server stops, only if the router still maps it to this machine. If the router's
   external address isn't public (private, in 100.64.0.0/10, loopback, link-local or unset), the
   connection is behind carrier-grade NAT or offline and mapping can't help; the page says so and
   points at a tunnel. PCP and NAT-PMP (`crab_nat`) are added if UPnP proves short.
3. **Tunnels**, for public access without the router:
   - **frp**: the user supplies their `frps` server address and token; Compass writes `frpc.toml`
     with a `tcp` proxy for HTTP and a `udp` proxy for the game.
   - **playit**: Compass runs the playit agent, which prints a claim link the first time; the user
     claims it in the browser, and the agent's secret is kept for later runs. The free tier carries
     UDP; whether its free TCP is enough for the HTTP listener is to be checked in phase 5.
4. **Private networks.** Tailscale and ZeroTier carry UDP between members. Compass detects them
   (`tailscale ip -4`, `zerotier-cli listnetworks`, `zerotier-cli.bat` on Windows) and offers
   their address as the advertised host. On Linux `zerotier-cli` needs root or a copy of the
   service's `authtoken.secret`; when it fails, the page says so instead of showing no networks.
   Every player then needs to be on the same network, and the page says that.

ngrok, cloudflared and Tailscale Funnel aren't offered: none carries public UDP, so they can't
reach the game listener. The page lists them with that one-line reason, because users will look
for ngrok.

## Tunnel agents

frpc and playit are downloaded from their GitHub releases into `<data>/bin/<tool>/<version>/`,
unpacked in a `<version>.partial` folder that is renamed into place only once the binary is there,
and run as child processes whose output streams into a log panel on the page. frp is checked
against its release's `frp_sha256_checksums.txt`; that file comes from the same release as the
archive, so it catches corruption, not a compromised release. playit is pinned to 0.15.26, the
last release that prints its tunnels in `--stdout` mode, with each build's sha256 and size pinned
in Compass, since its assets predate GitHub's digests. Phase 5 revisits playit 2.x, through its
local socket or the playit API. The agents live and die with the Local server: started after it's
ready, stopped before it stops, and killed with Compass (the same child-death handling as the
server, `004`). frpc's public address comes from `frpc status`, playit's from its output.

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
  interface list); `lan::is_public` checks the router's external address.
- `upnp::PortMapping::map` finds the gateway, refuses an external address that isn't public, maps
  both ports with a one-hour lease and renews every half lease, or every minute after a failed
  renewal. A router that only takes permanent mappings gets one, with a warning. `unmap` removes
  each mapping the router lists as pointing at this machine; callers must `unmap().await`, and
  `Drop` only warns, the lease bounding the leak.
- `frp::frpc_toml` writes the config with the admin web server on a loopback port that
  `frp::free_admin_port` finds free at each start (frp's own example uses 7400), locked by
  user `compass` and a random password, because frpc only tells the public address through
  `frpc status`, never in its log. `frpc status -c frpc.toml` reads the password from the same
  file. `parse_frpc_status` reads that table. Remote ports equal the local ones.
- `playit::parse_playit_output` reads the claim link and the 0.15 `--stdout` tunnel lines,
  `<public> => <local> (proto: <Tcp|Udp|Both>, port count: <n>)`. The game port takes only a
  tunnel that carries UDP, the HTTP port one that carries TCP.
- `private`: `tailscale ip -4`, and `zerotier()`, which tells not installed, unavailable and the
  joined networks apart.
- `agents::installed` finds the newest complete install without GitHub, so a start with the
  agent already there works offline; only a missing agent goes on to the next step.
- `agents::release` fetches frp's latest release or playit's pinned one; `agents::install` puts
  the tool in `<data>/bin/<tool>/<version>/` through the staging folder above, frp unpacked with
  the system `tar` (bsdtar reads the zip on Windows 10 1803 and newer). Downloads go through
  `open-shen-install`; the GitHub requests have connect and read timeouts.
- `choose(active, ports)` turns the active method's result into a `Reach` (the HTTP address to
  share and the game address), and `advertise(game, bound_port)` into the `ServerSettings`
  advertised host and port, from which `open-shen.toml` gets `[gate]` and `[sdk] gate_address`.

## Tests

Unit tests: carrier-grade NAT detection from an address; `frpc.toml` generation (golden file);
parsing the public address out of saved frpc and playit output; picking the advertised host and
port from the active method. `frp_sha256_checksums.txt` and `playit-release.json` are captured from
the real releases; the frpc status, playit output and ZeroTier fixtures are hand-made from the
tools' documented formats, not captured. In-app checks: UPnP on a real router; frp against a test
`frps`; playit claim and reconnect; Tailscale address detected; a second machine joins through each.

## Limits

Port mapping assumes a router that answers UPnP and a firewall that allows the mapping. When
either refuses, the page can only report the failure. With UPnP the server hands out the router's
public address, so the host's own client may need the router to support NAT loopback (hairpin)
to join through it; joining as `127.0.0.1` always works. Everything here assumes one Local server
per machine, which is all Open Shen's default ports allow anyway.

## Network page build

[12-10-2026] Design for the `feat/app-network` branch, beyond what the sections above say.

`compass-core`:

- `settings::Settings` gains `network: Lenient<NetworkSettings>`, so a method name a newer version
  wrote keeps the table as it was instead of failing the whole file. One per machine, like the
  server folder.
- `lan::lan_address()` picks the private address on the interface the default route uses, else the
  first private one, so a Docker or VPN bridge isn't advertised to LAN players.
- `frp::status(frpc, config)` runs `frpc status -c` with a timeout and parses it.

`compass-app`:

- `runtime::RuntimeTask` is a `Future`, so a GPUI task awaits tokio work directly.
- The Server page writes `open-shen.toml` with the saved method instead of `LocalOnly`.
  `ServerPage::ready()` gives the install and bound ports while the server is Ready.
- `ui::network::NetworkPage` observes the Server page: a run starts when the server turns Ready
  and stops as soon as it leaves Ready (Stop sends the keys, so the agents stop while the server
  saves). The method, the frp fields and the new-accounts switch are locked from the press of
  Start until the server has fully stopped (`ServerPage::busy()`).
- `open-shen.toml` binds `127.0.0.1` for frp and playit as well as Local only; only the direct
  methods bind `0.0.0.0`. The raised per-address limits stay with the tunnels, since every
  tunnelled player arrives from `127.0.0.1`.
- "Let new players create an account" is the install's `allow_new_accounts`, shown for every
  method but Local only (which always creates accounts), off by default.
- A `[network]` table a newer version wrote (`Lenient::Unknown`) makes the page read-only, with
  a note; it never writes over it.
- Tailscale and ZeroTier are detected when the Network tab opens, never at launch.
- frpc and playit run in a `Terminal`, which is the log panel and gives them the server's
  kill-on-quit, PTY hangup and Windows job object. `Terminal::recent_text(lines)` hands playit's
  recent output to `parse_playit_output`; frpc is polled with `frp::status` every 2 s.
  `frpc.toml` (owner-only, fresh admin password and port each start) and playit's secret, unless
  the settings name another path, live in `<data>/network/`. On Unix the folder is tightened to
  0700 and both files to 0600, including ones an earlier version left wider. Once playit is
  reachable it stays so until it exits, since its tunnel lines scroll out of the read window.
- Copy buttons announce "Copied" through one hidden live region; each LAN address has its own.
- Advertised values: once a run is active, `advertise(reach.game, bound)` is compared with the
  running install's `ServerSettings`. When they differ they're saved and the page asks for a
  restart, since the running server's dispatch already holds the old address. Addresses stay put
  between runs (the LAN address, a claimed playit tunnel, the frps host), so this is a first-run
  step, not every run.
- Each UPnP run is one tokio task, held in an app global rather than by the run: it waits for the
  previous run's task, maps, then unmaps once the run drops its stop sender. A stop mid-map lets
  the map finish and then unmaps, and quitting waits up to 5 s for the last unmap.
- Firewall: on Windows one button runs System32's `cmd.exe`, by full path from
  `GetSystemDirectoryW` and with that folder as its working directory, through `ShellExecuteW`
  with `runas` (one UAC prompt for both rules, each deleted by name first so repeats don't
  stack). The rules are scoped to the server binary with `program=`, any profile. On Linux the page
  shows the `firewall-cmd` and `ufw` lines with Copy. Shown for the direct methods only; frpc and
  playit reach the server on loopback.

Unit tests: the LAN address pick, the settings round trip with and without `[network]`, the frp
and playit run states, the restart check, the firewall commands. In-app (catalogue NET-1 to
NET-8): everything that maps, tunnels, detects, copies or raises a UAC prompt.

## Network page restyle

[12-10-2026] The page moves to Collapse's look (`DESIGN.md`, Network) with no change of behaviour.
Kit's buttons, clipboard, inputs, radios and switch give way to `PillButton`, `ToggleSwitch`, a
new `TextBox` (Kit's input without its frame, inside WinUI's text box) and `RadioGroup`, which
gains per-option captions and a disabled state. `InfoBar` gains `wrap()` for long reasons. Copy
writes the clipboard itself and swaps its glyph to a check mark for 2 s. Nothing here is pure
logic, so no unit tests: NET-6 carries the in-app checks.
