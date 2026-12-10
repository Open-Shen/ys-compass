# Catalogue

Every feature of YS Compass, with the in-app checks that prove it works against the real world.
Nothing is built yet, so the areas below hold no features.

## How to use

- A feature is a top-level checklist item: `- [ ] **<AREA>-<n>** Name: what it does.` Tick it when
  the feature is built and its unit tests pass.
- Its in-app checks nest under it, two spaces in, each starting with `**In-app (Windows):**` or
  `**In-app (Linux):**`, then what to do and what should happen. `.claude/rules/testing.md` says
  when a box may be ticked.
- IDs take the next free number in their area and are never reused.

```sh
grep -n -- "^ *- \[ \] \*\*In-app" docs/CATALOGUE.md
```

lists every check nobody has run yet.

## Areas

### APP: shell, settings, locales

### GAME: installs and jobs

### LINUX: runners and launching

### OS: Open Shen modes, server, terminal

- [ ] **OS-1** Local server lifecycle: Compass writes `open-shen.toml`, waits for `/healthz`, and
  stops the server so every player is saved.
  - [ ] **In-app (Linux):** start the Local server; Play unlocks only after `/healthz` answers, and
    a hand-edited `open-shen.toml` survives the next start unchanged.
  - [ ] **In-app (Linux):** with text typed at the prompt, press Stop; the log shows
    `shutdown requested` and the server exits 0.
  - [ ] **In-app (Windows):** with text typed at the prompt, press Stop; the typed line clears,
    and after 2 s with no `shutdown requested` the page offers another Ctrl+C, which stops the
    server with exit 0. Compass never sends that second Ctrl+C itself.
  - [ ] **In-app (Linux):** start the Local server with a config it refuses; the exit-2 error
    shows at once instead of after the `/healthz` timeout.
- [ ] **OS-2** Autopatch downloads: the server binary, resources and client patch are fetched and
  checked against the manifest's size and sha256.
  - [ ] **In-app (Linux):** download the latest server binary; a corrupted `.part` is deleted and
    the error names the hash mismatch.
- [ ] **OS-3** Server exposure follows the network method: Local only binds `127.0.0.1` and creates
  accounts on login, every other method binds `0.0.0.0` with account creation off unless allowed.
  - [ ] **In-app (Linux):** on Local only, a second machine can't reach port 8080; switched to LAN,
    it can, and a login with an unknown name is refused until "Allow new accounts" is on.
- [ ] **OS-4** GM tools: `mods/gm_overlay.dll` in the patch's `chainload` list is loaded in game.
  - [ ] **In-app (Windows):** enable the GM tools on a Global 7.2 install, launch in Local server
    mode; `config.toml` lists the entry and the GM panel opens in game.
  - [ ] **In-app (Linux):** same, under Proton.

### NET: network

- [ ] **NET-1** Router port mapping over UPnP: UDP game and TCP HTTP mapped, renewed, and removed
  on stop.
  - [ ] **In-app (Linux):** on a UPnP router, map both ports; the router lists them, and they are
    gone after Stop.
- [ ] **NET-2** Tunnel agents: frpc and playit downloaded into `<data>/bin/<tool>/<version>/` and
  checked before they run.
  - [ ] **In-app (Linux):** install frpc; it lands under `bin/frpc/<version>/` and runs
    `frpc --version`.
- [ ] **NET-3** Private networks: the Tailscale and ZeroTier addresses are offered as the
  advertised host.
  - [ ] **In-app (Linux):** with Tailscale connected, the page shows its `100.x` address.
  - [ ] **In-app (Windows):** same, with the Tailscale client.
  - [ ] **In-app (Linux):** with ZeroTier joined and Compass not root, the page says
    `zerotier-cli` is unavailable; with access to `authtoken.secret`, it shows the address.
  - [ ] **In-app (Windows):** with ZeroTier joined, the page shows its address through
    `zerotier-cli.bat`.
- [ ] **NET-4** frp tunnel: frpc connects to the user's frps and the page shares the public
  address from `frpc status`.
  - [ ] **In-app (Linux):** against a test frps, both proxies run and the page shows
    `<frps host>:8080`; `curl 127.0.0.1:7400/api/status` without the password is refused.
  - [ ] **In-app (Windows):** same.
- [ ] **NET-5** playit tunnel: the pinned agent shows its claim link, then the public addresses.
  - [ ] **In-app (Linux):** first run shows the claim link; after claiming, a UDP tunnel to 22102
    and a TCP one to 8080 appear as the shared address; a restart reconnects without a new claim.
  - [ ] **In-app (Linux):** a TCP-only tunnel to 22102 is not offered as the game address.
  - [ ] **In-app (Windows):** same claim and reconnect.

### MOD: mods

### UI: Home and the other screens
