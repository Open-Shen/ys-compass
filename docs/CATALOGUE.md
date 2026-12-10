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
    mode, showing "Add an install" with Detect installs and Download… enabled.
  - [x] **In-app (Linux):** shrink the window to its 60 by 36 rem minimum; the switcher folds to a
    3.5 rem icon rail and nothing is clipped.
  - [ ] **In-app (Linux):** with an install added to `compass.toml` by hand, the page tabs appear,
    Home shows the news and play panels, and Ctrl+1 selects the install.
  - [x] **In-app (Linux):** with no installs, the switcher shows "Add an install…" and "Detect
    installs", both enabled.
  - [ ] **In-app (Linux):** the Add an install dialog's Detect installs tab runs a detection,
    closes the dialog and reports the result as a notification.
  - [x] **In-app (Linux):** start with installs listed; the selected install's play button has
    focus.
  - [ ] **In-app (Linux):** on Home, Enter runs the play button's action without a click first.
  - [x] **In-app (Linux):** after a failed install, the bell lists it with the install's name and
    its age; Clear all empties the list and the empty text shows.
  - [ ] **In-app (Linux):** the bell also lists finished and cancelled jobs and launch failures,
    newest first.
  - [x] **In-app (Linux):** an install whose folder is gone shows a warning badge on its switcher
    tile at start.
  - [ ] **In-app (Linux):** rename an install's folder, then focus the window again; its tile
    gains the warning badge.
  - [ ] **In-app (Windows):** start with no `compass.toml`; the window opens at 80 by 45 rem in
    dark mode with Kit's caption buttons, showing "Add an install" with Detect installs and
    Download… enabled.
  - [ ] **In-app (Windows):** shrink the window to its 60 by 36 rem minimum; the switcher folds to
    a 3.5 rem icon rail and nothing is clipped.
  - [ ] **In-app (Windows):** with an install added to `compass.toml` by hand, the page tabs
    appear, Home shows the news and play panels, and Ctrl+1 selects the install.
  - [ ] **In-app (Linux):** press Ctrl+Q while an install downloads into a scratch folder; a
    dialog asks first, Keep running leaves the job going, and Quit and cancel stops it, then exits.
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
  - [ ] **In-app (Linux):** pick each of the 14 translated languages in turn; Home, Settings and
    the Server page show no English and no text clipped out of its button or label.

### GAME: installs and jobs

- [ ] **GAME-1** Install: downloads the live build and the chosen voice packs into a new folder.
  - [ ] **In-app (Windows):** install into an empty folder with English; progress counts manifests
    1 to 2, then `config.ini` reads the live `game_version` and `audio_lang_14` lists `English(US)`.
  - [ ] **In-app (Linux):** same into a scratch folder.
  - [ ] **In-app (Linux):** cancel an install part way, rerun it, and it resumes.
  - [ ] **In-app (Linux):** press Cancel straight after Install, before the progress moves; the
    job reads cancelled and nothing is downloaded.
  - [ ] **In-app (Windows):** pick a folder under `C:\Program Files`; the install refuses as not
    writable before it downloads anything.
- [ ] **GAME-2** Update: patches from a version in `diff_tags`, repairs from anything older.
  - [ ] **In-app (Windows):** update a previous-version install; it patches and `game_version`
    reads the live version, with every other `config.ini` key unchanged.
  - [ ] **In-app (Linux):** same, on a scratch copy.
  - [ ] **In-app (Linux):** update a scratch install older than every `diff_tags` entry; it
    repairs to the live version.
  - [ ] **In-app (Linux):** cancel an update part way, then Update again; it patches only the
    manifests left instead of repairing.
- [ ] **GAME-3** Preload: stages the next version, then Update applies it without downloading.
  - [ ] **In-app (Windows):** preload while `pre_download` is up; once live, Update patches
    without a download and `.patching` is gone afterwards.
  - [ ] **In-app (Linux):** same, on a scratch copy.
  - [ ] **In-app (Linux):** on an install behind the live version, Preload refuses and says to
    update first.
- [ ] **GAME-4** Repair: fixes the game and every installed voice pack, deleting nothing else.
  - [ ] **In-app (Windows):** delete a game file and add a `dxvk.conf` the manifests don't list;
    repair restores the first, and the `dxvk.conf`, `ScreenShot/`, `BeyondAssets/`, `config.ini`
    and the voice packs survive.
  - [ ] **In-app (Linux):** same, on a scratch copy.
- [ ] **GAME-5** Launch on official servers, with Running while the game is up.
  - [ ] **In-app (Windows):** press Play; the UAC prompt appears, the game starts, Running shows
    until it exits and the session's length is reported.
  - [ ] **In-app (Linux):** press Play through the install's runner; Running shows until the game
    exits and the session's length is reported.
  - [ ] **In-app (Windows):** on an install with environment variables, the install menu says
    they're ignored on Windows and Play still starts the game.
  - [ ] **In-app (Linux):** Play is disabled while an update runs on that install.
  - [x] **In-app (Linux):** with the game running from another folder, a second install shows
    its own state ("Choose a runner…"), not Running.
  - [ ] **In-app (Linux):** with the game running from another folder, a repair on a scratch
    install isn't refused as the game running.
- [ ] **GAME-6** Every job refuses while the game is running.
  - [ ] **In-app (Windows):** with the game open, start a repair; it refuses with "the game is
    running" and touches nothing.
  - [ ] **In-app (Linux):** same, with the game running under its runner.
- [ ] **GAME-7** Jobs start on a vanilla folder: the patch and placed mods are removed first.
  - [ ] **In-app (Linux):** with the client patch and a mod applied, start a repair; it starts
    only after the original `Astrolabe.dll` is back and the mod files are gone.
- [ ] **GAME-8** Add an install: download a new one into a folder, or adopt an existing folder.
  - [x] **In-app (Linux):** "Use an existing folder" on a game folder adds it with its region and
    Home shows its installed version; nothing in the folder changes.
  - [ ] **In-app (Linux):** "Download a new install" into a non-empty folder that isn't a game
    folder shows the reason under the folder field and adds nothing.
  - [ ] **In-app (Windows):** adopt an existing install; Home shows its version.
  - [ ] **In-app (Linux):** "Download a new install" into an empty scratch folder adds it and
    Home's play cluster counts the download.
  - [ ] **In-app (Linux):** "Download a new install" into a folder that holds a game shows "This
    folder already holds an install" and "Use this install" adopts it instead.
  - [ ] **In-app (Linux):** add the same folder twice, once through a symlink; the second time
    says "That folder is already in the install list" and adds nothing.
  - [ ] **In-app (Linux):** remove the newest install, add another; `compass.toml` gives it a new
    id, not the removed one's.
- [ ] **GAME-9** Detect installs: finds the installs other launchers know about and lists the new ones.
  - [x] **In-app (Linux):** with no installs, Detect installs adds the install another launcher
    knows about as "Genshin Impact (Global)" and selects it.
  - [ ] **In-app (Windows):** same, with HoYoPlay installed.
  - [ ] **In-app (Linux):** with every detected install already listed, Detect installs says "No
    new installs found".
- [ ] **GAME-10** Remove install: forgets it, and deletes the folder only when asked.
  - [x] **In-app (Linux):** Remove install… with the box unticked drops it from `compass.toml`
    and the folder stays.
  - [x] **In-app (Linux):** tick "Also delete the game folder"; the description turns into the
    red warning naming the folder.
  - [x] **In-app (Linux):** tick the box on a folder that isn't a game folder; Remove shows the
    reason in the dialog, stays open and keeps the install.
  - [x] **In-app (Linux):** tick the box on a scratch game folder that also holds `notes.txt` and
    `MyMods/`; the dialog lists both as staying, and after Remove only they are left.
  - [x] **In-app (Linux):** tick the box on an install added through a symlinked folder; Remove
    refuses and nothing is deleted.
  - [ ] **In-app (Linux):** while the delete runs, the play cluster shows the install as being
    removed and no job or Play can start on it.
  - [ ] **In-app (Linux):** tick "Also delete its Wine prefix" on an install whose prefix is under
    `<data>/prefixes`; the prefix folder is gone after Remove. A prefix elsewhere offers no box.
- [ ] **GAME-11** Game settings: text and voice language, window mode and resolution, written where the game reads them.
  - [ ] **In-app (Linux):** on a scratch copy with its own prefix, open Game settings; the four
    values match the game's own settings menu.
  - [ ] **In-app (Linux):** pick Japanese text, Korean voice, Fullscreen and 1920 x 1080, start
    the game; it opens fullscreen at 1920 x 1080 with Japanese text and Korean voices, and every
    other setting is as it was.
  - [ ] **In-app (Linux):** each of the 15 text languages and 4 voices, picked here, is the one
    the game shows.
  - [ ] **In-app (Linux):** while the game runs, every control is disabled with "Close the game
    to change its settings.", and `user.reg` doesn't change.
  - [ ] **In-app (Linux):** an install whose prefix has never run the game shows "The game hasn't
    saved its settings yet" with Retry; after one launch, Retry shows the four values.
  - [ ] **In-app (Linux):** change a setting in the game, close it; the page shows the new value
    without a restart (pressing Retry is fine if `wineserver` hadn't saved yet).
  - [ ] **In-app (Linux):** with `WINEPREFIX=<prefix>/pfx wineserver -p` running, a pick shows
    the Wine-still-running message and `user.reg` doesn't change.
  - [ ] **In-app (Linux):** point Launch options at another prefix; the page reads and writes that
    prefix's `user.reg` without a restart.
  - [ ] **In-app (Linux):** set Windowed at 1280 x 720 here after the game last ran fullscreen at
    another size; the game opens with these values, not the mode its own menu last saved
    (`currWindowResolutionIndex` in `GENERAL_DATA` is left as it was).
  - [ ] **In-app (Windows):** same as the first two checks, against the registry.
  - [ ] **In-app (Windows):** on a CN or Bilibili install, the values read from
    `HKCU\Software\miHoYo\原神`.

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
  - [ ] **In-app (Linux):** the first Play with no runtime downloaded shows the runtime's GB
    progress on Home; Cancel stops it, and a second install's Play waits for the first download.
  - [ ] **In-app (Linux):** the game starts under system Wine.
- [ ] **LINUX-3** Launch wrappers: gamemode, gamescope, MangoHud and a `%command%` template.
  - [ ] **In-app (Linux):** with gamemode on, `gamemoded` reports the game as registered.
  - [ ] **In-app (Linux):** with gamescope on and `-W 1280 -H 720`, the game opens in a 1280x720
    gamescope window.
  - [ ] **In-app (Linux):** with MangoHud on, its overlay shows in game.
  - [ ] **In-app (Linux):** a template `env FOO=1 %command%` starts the game.
- [ ] **LINUX-4** Launch options sheet: runner, prefix and wrappers per install.
  - [x] **In-app (Linux):** the runner list shows Steam's Protons and system Wine; picking one
    saves it to `compass.toml` and Home's "Choose a runner…" turns into Play.
  - [x] **In-app (Linux):** Download latest GE-Proton shows its percentage, then the new runner
    is listed as "(downloaded)", selected and saved.
  - [x] **In-app (Linux):** a wrapper that isn't on `PATH` has its switch disabled and says
    "<binary> isn't installed".
  - [ ] **In-app (Linux):** with a `linux` table a newer Compass wrote (an unknown key), the sheet
    says it was saved by a newer version and saving another install keeps the table unchanged.

### OS: Open Shen modes, server, terminal

- [ ] **OS-1** Local server lifecycle: Compass writes `open-shen.toml`, waits for `/healthz`, and
  stops the server so every player is saved.
  - [ ] **In-app (Linux):** start the Local server; Play unlocks only after `/healthz` answers.
  - [ ] **In-app (Linux):** hand-edit `open-shen.toml`, then start the server; the file is
    unchanged afterwards.
  - [x] **In-app (Linux):** with text typed at the prompt, press Stop; the log shows
    `shutdown requested` and the server exits 0.
  - [x] **In-app (Linux):** type Ctrl+C at an empty prompt; the page switches to Stopping, Stop
    sends nothing more, and the server saves and exits 0.
  - [ ] **In-app (Windows):** with text typed at the prompt, press Stop; the typed line clears and
    after 2 s with no `shutdown requested` the page offers another Ctrl+C.
  - [ ] **In-app (Windows):** press "Send Ctrl+C again" after a Stop the typed line ate; the server
    exits 0.
  - [ ] **In-app (Linux):** start the Local server with a config it refuses; the exit-2 error
    shows at once instead of after the `/healthz` timeout.
  - [x] **In-app (Linux):** start a server that exits 1 on startup; the page shows the failed exit
    at once instead of waiting for `/healthz`.
  - [x] **In-app (Linux):** with another program bound to the HTTP port, press Start; nothing is
    spawned and the page names the busy port.
  - [x] **In-app (Linux):** on the Server page press Start; the state reads Starting, then Ready
    with the bound ports and an uptime figure once `/healthz` answers.
  - [x] **In-app (Linux):** with the server running, press Stop and then Force stop…; the dialog
    warns about unsaved progress.
  - [x] **In-app (Linux):** confirm Force stop on a server that ignores Ctrl+C; within `force_wait`
    the process is gone and its ports are free.
  - [x] **In-app (Linux):** with the server running, quit Compass; it asks first, and "Stop and
    quit" stops the server gracefully before the window closes.
  - [ ] **In-app (Linux):** quit with a download and the server both running; one prompt asks,
    and confirming cancels the download and stops the server with exit 0 before Compass closes.
  - [x] **In-app (Linux):** kill Compass with SIGKILL while the server runs; the server process
    ends too.
  - [ ] **In-app (Windows):** with the server running, quit Compass and confirm; the server
    stops with exit 0 and no console window is left behind.
  - [ ] **In-app (Windows):** end Compass from Task Manager while the server runs; the job object
    takes the server down with it.
  - [x] **In-app (Linux):** with the server running, open another install; a title bar chip shows,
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
  - [x] **In-app (Linux):** the log shows its ANSI colours on the dark ground in both themes.
  - [x] **In-app (Linux):** Tab completes a command at the prompt.
  - [x] **In-app (Linux):** Up recalls the last command.
  - [x] **In-app (Linux):** Ctrl+U clears the typed line.
  - [x] **In-app (Linux):** drag across log text; on release it's on the clipboard.
  - [x] **In-app (Linux):** Ctrl+Shift+V pastes the clipboard into the prompt.
  - [x] **In-app (Linux):** paste text holding an ESC or Ctrl+C character; it arrives without it
    and the server doesn't react to it.
  - [x] **In-app (Linux):** the wheel scrolls back through the log.
  - [x] **In-app (Linux):** shrink the window below the server's width; lines stay unwrapped.
  - [x] **In-app (Linux):** in a narrow window, Shift+wheel scrolls the log sideways.
  - [x] **In-app (Linux):** the hint under the console reads that Ctrl+Tab leaves it, and Ctrl+Tab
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
  - [ ] **In-app (Linux):** behind carrier-grade NAT, or with UPnP off in the router, the page
    shows the reason and points at frp or playit; Restart maps again without a "refused" error.
  - [ ] **In-app (Linux):** press Stop while the page still says "Starting…"; once the mapping
    finishes the router lists nothing for this machine.
  - [ ] **In-app (Linux):** with both ports mapped, stop the server and quit; Compass exits within
    a few seconds and the router lists nothing.
- [ ] **NET-2** Tunnel agents: frpc and playit downloaded into `<data>/bin/<tool>/<version>/` and
  checked before they run.
  - [ ] **In-app (Linux):** install frpc; it lands under `bin/frpc/<version>/` and runs
    `frpc --version`.
  - [ ] **In-app (Linux):** with frpc installed and the network unplugged, start the server with
    frp; frpc starts without "Couldn't download".
  - [ ] **In-app (Linux):** after an frp and a playit run, `<data>/network/` is `drwx------`,
    and `frpc.toml` and `playit.toml` are `-rw-------`, even after `chmod 644` and a restart.
- [ ] **NET-3** Private networks: the Tailscale and ZeroTier addresses are offered as the
  advertised host.
  - [ ] **In-app (Linux):** with Tailscale connected, the page shows its `100.x` address.
  - [ ] **In-app (Linux):** with Tailscale saved as the method, launching Compass runs no
    `tailscale` process until the Network tab opens.
  - [ ] **In-app (Windows):** same, with the Tailscale client.
  - [ ] **In-app (Linux):** with Tailscale stopped, picking Tailscale says it isn't installed or
    connected, and starting the server shows "Not reachable" with that reason.
  - [ ] **In-app (Linux):** with ZeroTier joined and Compass not root, the page says
    `zerotier-cli` is unavailable; with access to `authtoken.secret`, it shows the address.
  - [ ] **In-app (Windows):** with ZeroTier joined, the page shows its address through
    `zerotier-cli.bat`.
- [ ] **NET-4** frp tunnel: frpc connects to the user's frps and the page shares the public
  address from `frpc status`.
  - [ ] **In-app (Linux):** against a test frps, both proxies run and the page shows
    `<frps host>:8080`; `curl` to the `webServer.port` in `frpc.toml` without the password is
    refused, and the port differs between two starts.
  - [ ] **In-app (Linux):** with frp running, `open-shen.toml` binds `127.0.0.1` and a second
    machine on the LAN can't reach port 8080 directly.
  - [ ] **In-app (Windows):** same.
- [ ] **NET-5** playit tunnel: the pinned agent shows its claim link, then the public addresses.
  - [ ] **In-app (Linux):** first run shows the claim link; after claiming, a UDP tunnel to 22102
    and a TCP one to 8080 appear as the shared address; a restart reconnects without a new claim.
  - [ ] **In-app (Linux):** a TCP-only tunnel to 22102 is not offered as the game address.
  - [ ] **In-app (Windows):** same claim and reconnect.
  - [ ] **In-app (Linux):** "Claim the agent in the browser…" opens the claim link; the playit
    log shows under the methods and stops when the server stops.
  - [ ] **In-app (Linux):** leave playit reachable for several minutes of log output; the page
    stays on "Reachable" with the same address.
- [ ] **NET-6** Network page: the methods in the plan's order, the running method's state, the
  public port as the key figure and the address to share with Copy.
  - [ ] **In-app (Linux):** on a Local server install the Network tab shows beside Server; on an
    Official install it doesn't.
  - [ ] **In-app (Linux):** with the server stopped the page says it isn't running; Start on the
    Server page, and once Ready the state turns to "Only this machine can join" for This machine
    only, with `127.0.0.1:8080` and Copy putting exactly that on the clipboard.
  - [ ] **In-app (Linux):** from the press of Start until the server has stopped, the method
    radios, frp fields and new-accounts switch are disabled with "Stop the server to change how
    players reach it."
  - [ ] **In-app (Linux):** pick Same network, turn on "Let new players create an account" and
    start; `open-shen.toml` has `auto_create = true`, and a new player can log in. It starts off.
  - [ ] **In-app (Linux):** with `method = "relay"` in `compass.toml`'s `[network]`, the page
    shows the newer-version note, nothing can be changed, and the table is kept after a save.
  - [ ] **In-app (Linux):** with Orca, Copy says "Copied", and moving through the methods reads
    each description.
  - [ ] **In-app (Linux):** Same network lists each private address with its own Copy.
  - [ ] **In-app (Linux):** switch to Same network and start; `open-shen.toml` binds `0.0.0.0`,
    the page asks for a restart to hand out the LAN address, and after Restart the note is gone
    and `[gate] advertise_host` is that address.
  - [ ] **In-app (Linux):** type `bad host` in the frps address and Tab away; the error shows in
    red and `compass.toml` keeps the old address.
  - [ ] **In-app (Windows):** same tab, states and Copy.
- [ ] **NET-7** Same network: this machine's private address on the default route is shared, not
  a Docker or VPN bridge.
  - [ ] **In-app (Linux):** with Docker's `172.17.0.1` up, the page shares the router-side
    address, and a second machine on the network joins through it.
  - [ ] **In-app (Windows):** a second machine on the network joins through the shared address.
- [ ] **NET-8** Firewall: Windows adds both inbound rules after one UAC prompt; Linux shows the
  `firewall-cmd` and `ufw` lines.
  - [ ] **In-app (Windows):** press "Allow through Windows Firewall…" twice and approve; Windows
    Defender Firewall lists one TCP and one UDP rule named "YS Compass Open Shen", not four,
    each limited to the server's program.
  - [ ] **In-app (Windows):** cancel the UAC prompt; the page says Windows didn't run the command.
  - [ ] **In-app (Linux):** with Same network picked, both commands show the install's ports and
    Copy copies each; frp and playit show no firewall section.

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
- [x] **MOD-3** Mods page: the client patch and GM panel rows, the library's mods with a toggle per
  install, the ban-risk notice, Add mod… and Remove.
  - [ ] **In-app (Linux):** with a scratch data folder and an empty library, the page shows the
    client patch row and "No mods yet" with Add mod….
  - [ ] **In-app (Linux):** on an Official install, turning a mod on opens the ban-risk dialog;
    Cancel leaves it off, Turn on anyway turns it on and shows the warning caption, and a second
    mod on the same install turns on without asking.
  - [ ] **In-app (Linux):** with ReShade on, turning on a second `dxgi.dll` proxy leaves it off and
    names ReShade under its row.
  - [ ] **In-app (Linux):** add a chainload DLL with Other on an Official install; a notification
    says where it shows, and it's listed on an install in an Open Shen mode.
  - [ ] **In-app (Linux):** add a mod with "Copy its whole folder" ticked; its library folder holds
    the folder's files and the toggle works.
  - [ ] **In-app (Linux):** with the ReShade preset picked, the dialog shows the DXVK caveat.
  - [ ] **In-app (Linux):** remove a mod enabled on two installs; it leaves the list and no
    install's `enabled` in `compass.toml` names it.
  - [ ] **In-app (Linux):** a Global install in an Open Shen mode shows the GM panel row with its
    toggle disabled; an Official one doesn't.
  - [ ] **In-app (Linux):** in 日本語, at the 60 by 36 rem minimum and in light mode, the page and
    the Add a mod dialog draw without clipping.
  - [ ] **In-app (Linux):** with the data folder read-only, remove a mod; a notification says it
    wasn't removed and its library folder is still there.
  - [ ] **In-app (Linux):** with one install's `mods` table set to a string in `compass.toml`,
    Remove on any install shows the refusal, and that install's rows draw with every control
    disabled, the patch row included.
  - [ ] **In-app (Linux):** turn a chainload-only mod on in an Open Shen mode, then switch the
    install to Official; the mod stays listed, muted, with the line saying it won't load, and its
    switch turns it off.
  - [ ] **In-app (Linux):** with only a chainload-only mod in the library, an Official install
    shows "None of your mods load…" and Add mod…, not "No mods yet".
  - [ ] **In-app (Linux):** while a folder of a few GB copies in, Cancel is disabled, the close
    button is gone and Escape leaves the dialog open.
  - [ ] **In-app (Linux):** with an install's `server_mode` set to an unknown value, the patch row
    says a newer version set the mode.
  - [ ] **In-app (Windows):** same as the ban-risk check.

### UI: Home and the other screens

- [ ] **UI-1** Home: the region's background, banner carousel, posts tabs and social links.
  - [x] **In-app (Linux):** with an install selected, the background, banners, Events posts and
    the social bar load in dark mode.
  - [x] **In-app (Linux):** same in light mode.
  - [x] **In-app (Linux):** the banners show one slide at a time, advancing every 6 s.
  - [x] **In-app (Linux):** with reduced motion on, the banners don't advance on their own.
  - [x] **In-app (Linux):** with the pointer over the carousel the banners stop advancing, and
    start again once it leaves.
  - [ ] **In-app (Linux):** Tab to a banner; the banners stop advancing while it has focus.
  - [ ] **In-app (Linux):** with Orca, banners read as "Banner N of M" links and job progress is
    announced as it changes.
  - [ ] **In-app (Linux):** in 日本語, Home's news, social and play panels draw every label in the
    system face without clipping.
  - [x] **In-app (Linux):** at the 60 by 36 rem minimum, the news, social and play panels fit
    without overlapping the title bar.
  - [ ] **In-app (Linux):** offline, the news panel shows "Couldn't load news" with Retry, and
    the last background still shows.
  - [ ] **In-app (Windows):** same as the first check.
- [ ] **UI-2** Play cluster: the key figure and the one primary action for the install's state.
  - [x] **In-app (Linux):** a 7.2.0 install with no runner shows "7.2.0" and "Choose a runner…".
  - [x] **In-app (Linux):** after a failed install, the reason shows in red with Retry, and Retry
    runs the install again.
  - [ ] **In-app (Linux):** an update interrupted on a scratch copy shows Resume, which finishes
    the patch.
  - [x] **In-app (Linux):** with a runner picked, the same install shows Play.
  - [x] **In-app (Linux):** an empty folder shows "Not installed" and Install.
  - [ ] **In-app (Linux):** while a preload is offered, its note and Preload show; a running
    preload draws its bar with a warning border.
  - [ ] **In-app (Linux):** Repair from the install menu on a scratch install runs with progress
    and ends on Play.
  - [ ] **In-app (Linux):** Open folder from the install menu opens the game folder.
  - [ ] **In-app (Linux):** start an install into a scratch folder; the figure counts the percent,
    the detail shows size and speed, and Cancel stops it, keeping the partial download.
  - [ ] **In-app (Linux):** press Play on a scratch copy with its own prefix; Running shows until
    the game exits and the play time grows.
  - [ ] **In-app (Windows):** same as the last two.
