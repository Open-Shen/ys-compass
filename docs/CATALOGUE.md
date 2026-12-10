# Catalogue

Every feature of YS Compass, with the in-app checks that prove it works against the real world.
Features land as their phases do; a feature with no ticked in-app check hasn't been seen working.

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

- [x] **APP-1** Window: Kit title bar with the page tabs, the install switcher and the focus pane.
  - [x] **In-app (Linux):** start with no `compass.toml`; the window opens at 80 by 45 rem in dark
    mode, showing "Add an install" with Detect installs and Download disabled.
  - [x] **In-app (Linux):** shrink the window to its 60 by 36 rem minimum; the switcher folds to a
    3.5 rem icon rail and nothing is clipped.
  - [x] **In-app (Linux):** with an install added to `compass.toml` by hand, the page tabs appear,
    Home shows the news and play panels, and Ctrl+1 selects the install.
  - [x] **In-app (Linux):** with no installs, the switcher shows "Add an install…" and "Detect
    installs", both disabled.
  - [ ] **In-app (Windows):** start with no `compass.toml`; the window opens at 80 by 45 rem in
    dark mode with Kit's caption buttons, showing "Add an install" with Detect installs and
    Download disabled.
  - [ ] **In-app (Windows):** shrink the window to its 60 by 36 rem minimum; the switcher folds to
    a 3.5 rem icon rail and nothing is clipped.
  - [ ] **In-app (Windows):** with an install added to `compass.toml` by hand, the page tabs
    appear, Home shows the news and play panels, and Ctrl+1 selects the install.
- [x] **APP-2** Single instance: a second launch raises the running window and exits.
  - [ ] **In-app (Linux):** with Compass running, start it again; the second process exits and
    the first window is raised or marked urgent.
  - [ ] **In-app (Windows):** same.
  - [x] **In-app (Linux):** start a second Compass while the first is still starting; it waits
    for the socket, the first logs "a second launch asked for the window", and the second exits 0.
- [x] **APP-3** Launcher settings: `Ctrl+,` or the gear opens grouped rows that save as they change.
  - [ ] **In-app (Linux):** change each row; `compass.toml` changes after each one, and the window
    follows the theme, high contrast and language at once.
  - [ ] **In-app (Linux):** Open folder opens the data folder in the file manager.
  - [ ] **In-app (Linux):** with "When the window closes" set to Minimize, the close button
    minimizes instead of quitting.
  - [x] **In-app (Linux):** type `12a` in the speed limit and Tab away; the field shows "Enter a
    whole number, or leave it empty for no limit" in red and `compass.toml` keeps the old limit.
    `2500` then Enter, or Escape, saves it.
  - [x] **In-app (Linux):** Ctrl+Q quits, with or without the settings dialog open, and so does
    "Quit YS Compass" at the foot of launcher settings.
  - [ ] **In-app (Windows):** same.
  - [x] **In-app (Linux):** with the data folder read-only, toggle High contrast; the theme
    follows and a "Couldn't save settings" notification appears.
- [x] **APP-4** Data folder: `ys-compass-data` beside the binary with a `portable` file, otherwise
  the platform folder.
  - [ ] **In-app (Windows):** with `portable` beside the exe, the data folder is created beside it;
    without, it's `%LOCALAPPDATA%\ys-compass`.
  - [x] **In-app (Linux):** without the marker, the data folder is `$XDG_DATA_HOME/ys-compass`.
  - [x] **In-app (Linux):** a `compass.toml` that won't parse is renamed
    `compass.toml.broken-<unix time>` and Compass starts on defaults; one it can't read (a folder
    in its place) stops startup with the reason on stderr and stays where it is.
  - [ ] **In-app (Windows):** same, with the reason in a message box instead of on stderr.
- [x] **APP-5** Locales: the first start picks the system language; the seven non-Latin languages
  switch the UI face to the system font.
  - [x] **In-app (Linux):** pick 日本語; the window redraws in the system face and the language
    list still draws every native name.

### GAME: installs and jobs

### LINUX: runners and launching

- [ ] **LINUX-1** Runners: downloaded GE-Proton, Proton-CachyOS and Proton-EM, Steam's own Protons
  and system Wine, with a warning below each family's floor.
  - [ ] **In-app (Linux):** download the latest GE-Proton, Proton-CachyOS and Proton-EM; each
    lands in `<data>/runners/<tag>/` and is listed.
  - [ ] **In-app (Linux):** a Proton installed by Steam (`Proton - Experimental`, or one in
    `compatibilitytools.d`) is listed and launches the game in place.
  - [ ] **In-app (Linux):** deleting a runner an install uses is refused with the install's name.
- [ ] **LINUX-2** Launch through Proton in the Steam Linux Runtime, or through system Wine.
  - [ ] **In-app (Linux):** a new prefix gets its first run (`pfx/user.reg` appears), then the
    game starts under GE-Proton.
  - [ ] **In-app (Linux):** the game starts under Proton-CachyOS.
  - [ ] **In-app (Linux):** GE-Proton10-26 starts the game through sniper
    (`<data>/steamrt/steamrt3/_v2-entry-point`).
  - [ ] **In-app (Linux):** GE-Proton 11 starts the game through steamrt4
    (`<data>/steamrt/steamrt4/_v2-entry-point`).
  - [ ] **In-app (Linux):** the game starts under system Wine.
- [ ] **LINUX-3** Launch wrappers: gamemode, gamescope, MangoHud and a `%command%` template.
  - [ ] **In-app (Linux):** with gamemode on, `gamemoded` reports the game as registered.
  - [ ] **In-app (Linux):** with gamescope on and `-W 1280 -H 720`, the game opens in a 1280x720
    gamescope window.
  - [ ] **In-app (Linux):** with MangoHud on, its overlay shows in game.
  - [ ] **In-app (Linux):** a template `env FOO=1 %command%` starts the game.

### OS: Open Shen modes, server, terminal

- [ ] **OS-1** Local server lifecycle: Compass writes `open-shen.toml`, waits for `/healthz`, and
  stops the server so every player is saved.
  - [ ] **In-app (Linux):** start the Local server; Play unlocks only after `/healthz` answers.
  - [ ] **In-app (Linux):** hand-edit `open-shen.toml`, then start the server; the file is
    unchanged afterwards.
  - [ ] **In-app (Linux):** with text typed at the prompt, press Stop; the log shows
    `shutdown requested` and the server exits 0.
  - [ ] **In-app (Linux):** type Ctrl+C at an empty prompt; the page switches to Stopping, Stop
    sends nothing more, and the server saves and exits 0.
  - [ ] **In-app (Windows):** with text typed at the prompt, press Stop; the typed line clears and
    after 2 s with no `shutdown requested` the page offers another Ctrl+C.
  - [ ] **In-app (Windows):** press "Send Ctrl+C again" after a Stop the typed line ate; the server
    exits 0.
  - [ ] **In-app (Linux):** start the Local server with a config it refuses; the exit-2 error
    shows at once instead of after the `/healthz` timeout.
  - [x] **In-app (Linux):** start a server that exits 1 on startup; the page shows the failed exit
    at once instead of waiting for `/healthz`.
  - [ ] **In-app (Linux):** with another program bound to the HTTP port, press Start; nothing is
    spawned and the page names the busy port.
  - [ ] **In-app (Linux):** on the Server page press Start; the state reads Starting, then Ready
    with the bound ports and an uptime figure once `/healthz` answers.
  - [ ] **In-app (Linux):** with the server running, press Stop and then Force stop…; the dialog
    warns about unsaved progress.
  - [ ] **In-app (Linux):** confirm Force stop on a server that ignores Ctrl+C; within `force_wait`
    the process is gone and its ports are free.
  - [ ] **In-app (Linux):** with the server running, quit Compass; it asks first, and "Stop and
    quit" stops the server gracefully before the window closes.
  - [ ] **In-app (Linux):** kill Compass with SIGKILL while the server runs; the server process
    ends too.
  - [ ] **In-app (Windows):** with the server running, quit Compass and confirm; the server
    stops with exit 0 and no console window is left behind.
  - [ ] **In-app (Windows):** end Compass from Task Manager while the server runs; the job object
    takes the server down with it.
  - [ ] **In-app (Linux):** with the server running, open another install; a title bar chip shows,
    and pressing it opens the running install's Server page.
- [ ] **OS-2** Autopatch downloads: the server binary, resources and client patch are fetched and
  checked against the manifest's size and sha256.
  - [ ] **In-app (Linux):** download the latest server binary; a corrupted `.part` is deleted and
    the error names the hash mismatch.
  - [ ] **In-app (Linux):** with no server binary, the Server page shows Download; pressing it
    shows a progress bar with the size, and Cancel stops it and leaves no `.part` behind.
- [ ] **OS-3** Server exposure follows the network method: Local only binds `127.0.0.1` and creates
  accounts on login, every other method binds `0.0.0.0` with account creation off unless allowed.
  - [ ] **In-app (Linux):** on Local only, a second machine can't reach port 8080; switched to LAN,
    it can, and a login with an unknown name is refused until "Allow new accounts" is on.
- [ ] **OS-4** GM tools: `mods/gm_overlay.dll` in the patch's `chainload` list is loaded in game.
  - [ ] **In-app (Windows):** enable the GM tools on a Global 7.2 install, launch in Local server
    mode; `config.toml` lists the entry and the GM panel opens in game.
  - [ ] **In-app (Linux):** same, under Proton.
- [x] **OS-5** Server console: the Local server runs in a terminal on the Server page, with its
  colours, prompt, completion and history.
  - [ ] **In-app (Linux):** the log shows its ANSI colours on the dark ground in both themes.
  - [ ] **In-app (Linux):** Tab completes a command at the prompt.
  - [ ] **In-app (Linux):** Up recalls the last command.
  - [ ] **In-app (Linux):** Ctrl+U clears the typed line.
  - [x] **In-app (Linux):** drag across log text; on release it's on the clipboard.
  - [ ] **In-app (Linux):** Ctrl+Shift+V pastes the clipboard into the prompt.
  - [ ] **In-app (Linux):** paste text holding an ESC or Ctrl+C character; it arrives without it
    and the server doesn't react to it.
  - [x] **In-app (Linux):** the wheel scrolls back through the log.
  - [ ] **In-app (Linux):** shrink the window below the server's width; lines stay unwrapped.
  - [x] **In-app (Linux):** in a narrow window, Shift+wheel scrolls the log sideways.
  - [ ] **In-app (Linux):** the hint under the console reads that Ctrl+Tab leaves it, and Ctrl+Tab
    moves focus out.
  - [ ] **In-app (Linux):** with high contrast on, dim log text draws in the lighter muted colour.
  - [ ] **In-app (Windows):** the log shows its ANSI colours under ConPTY.
  - [ ] **In-app (Windows):** type `help` and Enter; the server runs it and prints its commands.
  - [ ] **In-app (Windows):** paste two lines; Compass asks before sending them.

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

- [ ] **MOD-1** Mod library: add a file or folder, or pick a preset, kept in `<data>/mods/<id>/`.
  - [ ] **In-app (Linux):** add ReShade's DLL with the ReShade preset; it appears with a toggle
    and its folder holds the DLL and `mod.toml`.
- [ ] **MOD-2** Placement per launch: proxies, chainloads and companions, removed after the game
  exits and after a crash.
  - [ ] **In-app (Windows):** ReShade on official servers shows its overlay; `dxgi.dll` is gone
    from the game folder after the game exits.
  - [ ] **In-app (Linux):** ReShade on official servers under Proton shows its overlay.
  - [ ] **In-app (Linux):** gi-dlss loads as `Astrolabe.dll` on official servers.
  - [ ] **In-app (Linux):** gi-dlss loads through `chainload` in an Open Shen mode.
  - [ ] **In-app (Linux):** an fps unlocker starts as a companion in the game's prefix and the
    game reaches the unlocked frame rate.
  - [ ] **In-app (Linux):** kill Compass while the game runs, exit the game, restart Compass; the
    placed files are removed.

### UI: Home and the other screens
