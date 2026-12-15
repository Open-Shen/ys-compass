# Human - Open Shen

- Allow users to manage the Open Shen server, including having an interactive console they can use to write directly to the stdin, while supporting Open Shen's TTY interface
- Allow users to manage the client mods they have installed, including the Open Shen client patch & the Open Shen Tools GM user interface
- The launcher is **Open Shen second**. This means having compatibility for a few things:
  - Fully offline - This is where the client manages the server. It should just be a dropdown option
  - Hosted - This is where the user connects to a remote server. The client patch will take in some kind of argument (maybe a `--server` flag?) which is just a single domain name/IP address
  - Local - This is where the launcher spins up the Open Shen server locally. It should allow the user to manage the server with a full terminal, including color, Open Shen's stdin auto-complete, etc.

---

# Agent - Open Shen

Every install has a server mode, picked in the band's server mode combo: Official, Offline,
Hosted or Local server. Official is `002` alone. The other three need the client patch, and Local
server adds the server and its terminal. Phase 4. `compass-core::openshen` and `compass-app`'s
`terminal` module.

## The client patch

The patch is a proxy for the game's `<Data>/Plugins/Astrolabe.dll`: it hooks what it needs, then
forwards every export to the original, which it loads as `AstrolabeOrig.dll` beside the game's
executable. Its settings are `config.toml` beside the executable. Compass gets it from autopatch:
`/manifest/client?edition=<edition>` for the versions (the edition is required),
`/client/<version>?edition=patch` (Hosted and Local server) or `edition=offline` (Offline) for the
file, checked against the manifest's sha256.

The patch must never be in place when the game starts on official servers, and the Sophon
manifests expect the original. So Compass swaps it per launch instead of installing it once. Each
swap first checks the game isn't running (`is_process_running`) and refuses with that reason if it
is.

1. Before launch in an Open Shen mode, keep a pristine copy of the original in
   `<data>/astrolabe/<install id>/<game version>/AstrolabeOrig.dll` (first time only, checked by
   hash), copy it to `AstrolabeOrig.dll` beside the executable, and put the patch at
   `Plugins/Astrolabe.dll`.
2. When the game exits, and before any job (`002`), put the original back and remove
   `AstrolabeOrig.dll`.
3. The swap state is written to the install's entry before the files move, so a Compass crash in
   the middle is repaired on the next start.

The installer currently renames the original to `Plugins/Astrolabe.dll.orig` instead, which the
patch can't find. The installer side is changing to the patch's layout (`008`, item 2), and the
swap logic moves into `open-shen-install` with it, so both apps share one implementation.

## Hosted

The user types one address: a URL, `http://` or `https://`, a host (name, IPv4 or bracketed
IPv6), an optional port and an optional path, or a bare `host[:port]` as before. Compass trims it,
rejects whitespace, a `#fragment`, any other scheme and anything but a host name or IP, and
launches the game with `--server <address>`. The patch (`008`, item 5, client 745096c or later)
fetches `<url>/server.json` for a URL with no path or `/`, any other path as given, and reads a
URL without a scheme as `http://`; everything else comes from that file.

Default ports: a URL with no port takes its scheme's, 80 or 443, as the patch does, and is passed
with its scheme lowercased and a default port dropped (`HTTPS://x:443/` goes as `https://x/`). A
bare `host[:port]` with a port is passed as typed (`play.example.org:8080`), so settings saved
before URLs load unchanged. A bare `host:443` is refused with the `https://host` to type instead,
since the patch would send it as plain http to an https port; settings that already hold one still
load and show that error in the address box and on launch.

A bare host with no port (`openshen.net`) is saved as typed and never passed to the game. Compass
resolves it first, on commit in Game Settings and again at launch while it's still saved bare: it
tries `https://host`, `http://host`, then `http://host:8080`, and the first whose `server.json`
answers as below is saved and passed as `--server <origin>`, so the patch fetches the same place.
When none answers, the status line and the launch both name the three origins tried. https then
http is a downgrade path, taken for a bare host only: a scheme or port the user typed is used as
typed, with no fallback.

A new install starts with `https://openshen.net` saved; an install from older settings, or one
whose address was cleared, keeps no address.

### Socials

Home's social rail shows the server's own links in Hosted and Local server, never HoYoverse's, and
no rail at all in Offline. Compass reads them from the `server.json` the Hosted probe already
fetches: `hosted::resolve` tries the same origins (a bare host: https, http, then `:8080`) with the
same 3 s timeout, 64 KiB cap, redirect rule, client and user agent, and only a body the patch
takes counts. It returns the origin that answered and that body's socials (`Resolved`). Local
server is `http://<config listen>`, read off the UI thread, so it's one GET. Home looks an address
up in a session cache first, keyed by the address it asked for and the origin that answered; a
failed read isn't kept and is tried again when Home is shown next. Home never saves settings. Logs
carry no URL query, which may hold a token. `server.json` carries the links under `socials`, each
key optional (`008`, item 24):

```json
{"socials": {"youtube": "https://youtube.com/@x", "discord": "https://discord.gg/x",
  "homepage": "https://play.example.org"}}
```

`openshen::socials::parse` takes the parsed `socials` value and keeps, in this order, `youtube`,
`twitter`, `discord`, `reddit`, `messenger`, `whatsapp` and `homepage` whose value passes
`web_link`: an `http://` or `https://` URL with a host and no user name or password. It drops
unknown keys and every other value. No `socials`, a server that doesn't answer or a Hosted install
without a usable address show no rail. Each tile draws Font Awesome's glyph for its network (a
solid house for `homepage`), names the link's site and opens it in the browser.

Official keeps HoYoverse's rail as Collapse does: a click opens the entry's icon link, else its
only child link, and hovering an entry with a QR code or child links shows them in a flyout. An
entry with a flyout but nothing to click opens the flyout on click instead, so it stays in reach
of the keyboard. Every link the rail opens, HoYoverse's too, goes through `web_link` first.

Unit tests: the parser (valid, missing, junk types, non-web schemes, user info, unknown keys,
order), the socials kept only from a body the patch takes, the `server.json` URL, and which link
a HoYoverse tile's click opens. In-app: the fetch against a scratch server (`CATALOGUE`, UI-1).

## Local server

Compass downloads and runs the all-in-one `open-shen` binary itself and hosts its console.

**Files.** The binary from `/bin/<windows-x86|linux-x86|linux-arm64>/<version>` and the resource
pack from `/resources/<version>`, into the locations `open-shen-install` defines (the binary in
Open Shen's program folder, `resources.zip` in the user folder), so the installer and Compass share
one copy. In portable mode both go under the portable data folder instead (`001`). The server's
working folder is `<user folder>/server/`, or `<data>/server/` in portable mode: its `data/`
(SQLite databases), `resources/keys/` and the generated `open-shen.toml` live there, because the
server resolves its data and key paths from its working directory.

**Config.** The server starts only the components whose sections exist and requires
`[server] region`, so Compass writes a complete `open-shen.toml` from the install's server settings
with one plain function. Defaults Compass writes: HTTP on 8080 and the game's KCP on UDP 22102,
bound to `127.0.0.1` while the network method (`005`) is Local only, frp or playit (both agents
reach it on loopback) and to `0.0.0.0` for the direct methods,
metrics off, the admin gRPC API on `127.0.0.1` at the install's admin port (22400 by default)
with a 32-byte random token Compass keeps in
its settings and writes inline. `[sdk] auto_create` is on only for Local only;
any other method takes it from the install's "Allow new accounts" setting, off by default, since
Open Shen's `ADMINISTRATION.md` says never to enable it on a server untrusted users can reach.
Behind frp or playit every player arrives from `127.0.0.1`, so Compass raises the per-address
limits they would share: `[sdk] login_failures_per_address`, `[dispatch]
cur_region_limit_per_minute` and `[gate.kcp] connects_per_second_per_ip`. The settings page edits
the keys users need (region name, ports, advertised host from `005`); "Open config file" covers
the rest, and Compass never overwrites a file the user edited by hand: it writes `open-shen.toml`
only when the file still matches the hash of the last version it wrote, through a temp file
renamed over it. For a hand-edited file Compass reads the bound ports back from it for `/healthz`
and `--server`.
The installer (v0.2.6 on) writes its own `open-shen.toml` at install time, with the admin token
inline so the server runs without Compass, and keeps its sha256 as `server_config_sha256` in its
state. Compass takes a file with that hash as its own, as if it had written it, and rewrites it
from its settings on Start or an Offline launch. Compass writes the token inline and the file
owner-only (0600 on Unix), so every file it writes, the adopted one included, also runs on its
own. Start and an Offline launch check the ports of both the file that will run and the one on
disk before they write or place anything, so a server already running on its own keeps its file.

**Keys.** The Open Shen release archive ships the stock `resources/keys/`, but autopatch's `/bin`
serves only the bare binary, so a Compass download has no keys. Compass places them itself with
the installer's `keys::place`, which generates `server.der` and `password.der` and places
`client/2-5.der` in `<UserDir>/server/resources/keys`, never replacing an intact key (a `.pem` of
the same name, or a client file with the same id such as `03.der`, counts; an empty or cut-off
`.der` is written again). It does so before a Local server start, before an Offline launch, and
right after a server download on the Server page or in an Offline launch; a start or launch is
refused when placing fails. A client key file the server would refuse (`keys::rejected`) refuses
the start or launch, naming the file, before any key is written. Generated keys work: the offline
client fetches its keys from the server it started, and falls back to the keys built into the
patch only when that fetch fails with `require_fetched_keys` off. Seen 12-11-2026 on Linux: the
real server reaches Ready on them and serves them from `/starlight/patchConfig`; a client logging
in on them is unconfirmed.

**Start.** Compass spawns the server in a pseudo-terminal (the `terminal` module), with `--config`,
the working folder above, `TERM=xterm-256color` and `COLORTERM=truecolor`. A real terminal is what
switches on Open Shen's line editor: it checks that stdin and stdout are terminals, `TERM` isn't
`dumb`, and it owns the terminal's foreground process group, all of which hold for a child spawned
as the session leader of its own PTY. Before the spawn Compass test-binds every listener the
config names (HTTP and admin on TCP, the game on UDP) and refuses to start, naming the port, when
one is taken. The server is ready when `/healthz` on the HTTP port answers.
The `game serving tunnels at` log line is only a hint: it's logged before the gate, SDK and
dispatch start. Play then launches the game with `--server http://<address>`, the HTTP listener's
address from `open-shen.toml` (never the game port), so the patch fetches the server's
`/server.json` (see "Launch build"). An unspecified listener (`0.0.0.0` or `[::]`) goes as
`127.0.0.1`; a scope id or port 0, which the patch refuses, falls back to `127.0.0.1` and the
configured HTTP port.

**Stop.** Open Shen saves every player before exiting on Ctrl+C at an empty prompt. On Linux
Compass sends Ctrl+U (clear the line) then Ctrl+C into the PTY. On Windows, where the server has no
line editor, Ctrl+U would land as a literal byte, so Compass sends Ctrl+C alone; a line typed at
the prompt eats that first Ctrl+C. Compass never sends a second one on its own: once the server
logs `shutdown requested`, another Ctrl+C exits without saving, and that line can be filtered by
the log level or dropped by Open Shen's lossy log writer. If it doesn't show within 2 s, the page
offers the user another Ctrl+C. Compass then waits up to the server's `shutdown_timeout_ms`
(90 000 ms by default; saves drain within `save_drain_timeout_ms`, 60 000 ms in the example
config) plus 5 s before offering Force stop. The PTY is spawned at least 200 columns wide, since
ConPTY breaks long lines at the terminal width. Force stop
sends a second Ctrl+C first, which makes the server exit with 130, and kills it only if that
doesn't work.
Exit codes are 0 (clean), 1 (failed), 2 (bad config, shown with the config error) and 130
(forced).

**Lifetime.** The server's lifetime is tied to Compass's: closing the window while it runs asks
whether to stop it. On Windows the server goes into a job object with
`JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE`, so a Compass crash closes the job and kills it (a hard stop).
On Linux there is no `PR_SET_PDEATHSIG`, since alacritty's `tty::new` has no pre-exec hook to set
it from. The server leads its PTY's session instead, so when Compass dies the master closes and the
kernel sends the session SIGHUP. On a clean quit, Compass kills the server's process group itself
if it's still alive after the quit prompt. Known limit: Open Shen handles only SIGINT and SIGTERM,
so the crash hangup ends it without saving (`008`).

**Windows.** Open Shen's line editor is Unix-only today: on Windows it reads plain lines, so the
terminal shows colour but no completion, hints or history. Enabling it under ConPTY is with the
agent doing Open Shen's console work (`008`, item 1).

## The terminal

`compass-app`'s `terminal` module is a GPUI element over `alacritty_terminal` 0.26: alacritty's
`tty` module opens the PTY
(Unix PTY or ConPTY, Windows 10 1809 or newer), its event loop thread feeds a `Term` behind a mutex,
and the element draws the visible grid.

- Rendering: one shaped text run per row, split where the style changes, with quads for cell
  backgrounds, the cursor and the selection. The renderer is ported from `gpui_xterm` (MIT), which
  targets an older Kit; Zed's terminal crates are GPL-3.0 and aren't copied from.
- Input: keystrokes become the escape sequences the terminal's modes ask for (application cursor
  keys, bracketed paste); Ctrl+Shift+C and Ctrl+Shift+V copy and paste; mouse selection copies.
- Scrollback of 10,000 lines; resizing the element resizes the PTY.
- The 16-colour table lives in the module's `theme.rs` (the lint exempts `theme.rs`), a dark and a
  light set tuned to hold 4.5:1 on the ground each theme's tokens give it (`DESIGN.md`).
- Focus: the terminal takes keyboard focus when the Server page opens. While it has focus, only
  Ctrl+Shift chords and Ctrl+Tab reach the app; every other key, Escape included, goes to the
  server. Ctrl+Tab leaves it.

Above the terminal, a status strip: state, uptime, the two ports, players online as the page's key
figure (from the admin API: `RunOp` with `OnlineCount`, or `ListServers`' `load` and `max_load`),
and Start, Stop and Restart. Until the admin API client lands, the key figure is the uptime
(Limits).

## Offline

Offline is the patch's job: its offline edition starts the downloaded server itself. It reads
`HKLM\Software\Open Shen` (64-bit view) `ServerPath`, `ServerSha256` and `UserDir`; on Linux the
same values in the prefix's `pfx/system.reg`, with `Z:\` paths and `ServerPath` naming the native
binary. Any value missing, or no file at `ServerPath`, runs the regular edition; a hash that
doesn't match the file ends the game with an error box. The server runs in `<UserDir>\server`, the
Local server's working folder, so both modes share one `open-shen.toml`, one `data/`, one set of
keys and port 8080.

Compass keeps those values true: before every Offline launch, and right after a server download,
on the Server page or in a launch. An Offline launch that finds the binary or `resources.zip`
missing downloads it first, with its progress on Home, and places any missing keys (Keys, above).
One Offline game uses the server at a time; a second Offline launch is refused meanwhile. HKLM is
admin-only, so on Windows Compass is to run as administrator and writes it in-process; without
admin rights an Offline launch is refused with that reason. On Linux it edits `system.reg`
directly, which a running wineserver would undo, so the write waits for the prefix's wineserver to
exit, and skips the wait when the values already match. The patch writes a default
`open-shen.toml` when none exists; Compass writes its own first, through `write_guarded`.

The Local server and an Offline game never run at once. An Offline launch refuses while the Local
server starts or runs, while the Server page downloads, while another Offline game starts or runs,
or while another program holds a port the config binds; the Server page's Start and Download
refuse while an Offline game runs. On Linux the patch stops its server on a heartbeat, a few
seconds after the game exits, so a launch within 15 s of the last Offline game's end first waits
up to 10 s for the ports `open-shen.toml` binds to free up.

Unconfirmed: whether pressure-vessel (steamrt) shows the native server an install or user folder
outside `$HOME` (if not, the patch finds no file at `ServerPath`, runs the regular edition and
reaches whatever answers on `localhost:8080`), and whether Wine's HKLM `Software` is the view the
64-bit game reads.

## GM tools

The GM panel is `gm_overlay.dll` from the Open Shen Tools releases. Compass downloads it, places it
at `<game>/mods/gm_overlay.dll`, and adds `mods/gm_overlay.dll` to the patch's `chainload` list in
`config.toml`. The GM tools support only the Global client, 7.2 (`OSRELWin7.2.0`) and, after
0.1.2, 7.3, so its toggle on the Mods page (`006`) is shown only for those installs in an Open
Shen mode ("Manual parts" below). Autopatch serves it
as the `gm` stream since 12-11-2026 (`008`, item 7); "GM panel download" below has the design.

## Core API

`compass-core::openshen`, built ahead of the terminal and the swap (no UI, no PTY there):

- `ServerMode` (`Official`, `Offline`, `Hosted`, `LocalServer`) with `patch_edition()`: none for
  Official, `Edition::Offline` for Offline, `Edition::Patch` for the other two.
- `ServerAddress`: `http(s)://host[:port][path]` or a bare `host[:port]`, trimmed, IPv6 only in
  brackets, with the default ports from "Hosted"; refuses whitespace, a scheme other than http or
  https (`AddressError::UnsupportedScheme`), a fragment, an empty host, anything but a host name
  or IP, and a bare port 443 (`AddressError::BareHttpsPort`, holding the `https://` form).
  Settings keep the string the box saved (`Install::hosted_address`) and parse it again at launch,
  so settings saved before URLs load unchanged. Shown as the patch reads it: the scheme
  lowercased, a URL's default port dropped, a bare address's port as typed. `launch_args`
  builds `--server <address>` from it, `--server http://<http listener>` for Local server, and
  nothing for Official and Offline.
- `ServerAddress` keeps its fields crate-private behind `host()` and `port()`; the frp, playit and
  network addresses build it with `ServerAddress::new(host, port)`, a bare `host:port`, and
  `parse_host_port` keeps their rules, `_` included. A Hosted host follows the patch's rule:
  labels of letters, digits and inner `-` (no `_`), or an IP; dotted digits must be IPv4.
- Tests: the parser (http, https, bare, ports, paths, IPv6, a bad scheme, `_`, a fragment, a bare
  port 443, whitespace, empty), a saved `host:port` and a saved `host:443` through `launch_plan`,
  and `launch_args` per mode. In-app: the address box's error and saved form; the game started
  with an https URL and the Local launch's URL.
- `ServerSettings`: region, HTTP, game and admin ports, advertised host and port,
  `allow_new_accounts`, admin token (32 random bytes as hex, never in `Debug`). The integration task embeds it in the
  install settings.
- `config::open_shen_toml(settings, resources, method)` is the one function that writes the file,
  the installer's `server_config::open_shen_toml` with `AdminToken::Inline`. `ServerSettings`,
  `Method` and the region and host rules are that crate's too.
  An advertised IP goes to `[gate] advertise_host`, a host name to `advertise_domain`; an
  unspecified IP, a bad name or port 0 is a `ConfigError`; Local only ignores both advertise
  fields. `config::listeners(text)` lists each listener's address from the file and
  `config::busy_listener` returns the first one another program holds; on Windows it also binds
  the port's wildcard address for a loopback listener and loopback for a wildcard one, since
  Windows lets the two bind side by side (`probes`). `config::busy_port` probes the listeners of
  the file that will run and of the `open-shen.toml` on disk, for Start, an Offline launch and the
  background server update. `config::write_guarded` writes it only
  over a file whose sha256 is the last one Compass wrote, through a temp file and a rename, and
  returns the new hash, which the caller stores at once. A file whose hash is the installer's
  `server_config_sha256` counts as Compass's own (`is_own`, unit tested; the state lookup isn't). `config::bound_ports` reads the HTTP and
  game ports back from a hand-edited file. Start still sets `OPEN_SHEN_ADMIN_TOKEN` to the same
  token, for a hand-edited file that names `token_env`, which the server refuses to start
  without.
- `stop::StopPlan::new(os, config_text)`: the bytes to send once (Ctrl+U then Ctrl+C on Unix,
  Ctrl+C alone on Windows, where a first Ctrl+C at a typed line only clears it), `key_gap` (150 ms)
  between them so the line editor reads each key on its own, the 2 s after
  which a missing `shutdown requested` line means the user may send another, then the wait (the
  file's `shutdown_timeout_ms`, 90 000 ms when unset or unreadable, plus 5 s). Never a Ctrl+C
  after that line on Compass's own initiative: it exits with 130 without saving. Force stop is the
  user's choice after the wait, labelled as losing unsaved progress: Ctrl+C, 5 s, then kill. This
  follows Open Shen's `docs/wiki/ADMINISTRATION.md`, "A program that hosts the server on Windows".
- `readiness`: `wait_until_healthy(http_port, timeout, exited)` polls `/healthz` every 500 ms
  with a client that ignores proxy variables, and stops with `NotReady::Exited` once the child's
  exit future resolves. Another program answering on the port reads as ready. `is_ready_hint`
  matches the startup log line; `is_shutdown_requested` finds `shutdown requested` anywhere in a
  line once every CSI, OSC and other escape sequence is stripped. `MIN_PTY_COLUMNS` is the
  narrowest PTY the spawn may use.
- `patch_config::set_chainload` adds or removes one `chainload` entry in the patch's
  `config.toml` through `toml_edit`, leaving every other byte alone. Entries compare without case
  and with `\` and `/` equal, so a hand-written `mods\gm_overlay.dll` isn't added twice.
  Removing an entry that isn't there, or from a missing file, changes nothing.
- `autopatch`: `fetch_manifest` and `download` through `open-shen-install`'s `net` client on
  blocking threads, under a `ys-compass` user agent. `Edition` is that crate's. Compass adds two
  guards the shared crate lacks: manifest versions must be safe to put in a URL, and a download
  with no matching manifest release is refused instead of fetched unverified.

Unit tests: `open-shen.toml` generation (golden files), the hand-edit hash check and atomic
replace, the address parser, the launch arguments, the stop plan, the readiness matchers, the
chainload edit and the manifest version check. The Astrolabe swap and the terminal's key table
get theirs when that code is written. `manifest-bin.json` is hand-made from autopatch's
documented schema, not captured. `wait_until_healthy` against a live server and the downloads are
in-app checks.

## Tests

Unit tests: `open-shen.toml` generation (a golden file per mode), the hand-edit hash check, the
launch arguments per mode, the readiness log-hint matcher, the Astrolabe swap as a plain function
from the current file state to the steps to run (including the crash-recovery states), and the
key-to-escape-sequence table in the `terminal` module.

In-app checks: Hosted against a running server; Local server on Linux with colour, Tab completion
and history; Local server on Windows with colour (completion after `008`, item 1); Stop saves and
exits 0; a bad config shows the exit-2 error; official launch after an Open Shen launch finds the
original DLL back; the GM panel opens in game.

## Limits

The swap trusts that nothing else rewrites `Astrolabe.dll` while the game runs. A HoYoPlay update
started in parallel would; Compass can't prevent that, but the swap state lets it notice on the
next start and repair the install instead of guessing.

The Server page shows the uptime as its key figure instead of players online: Compass has no admin
API client yet, and players online needs one.

On Windows the generated keys inherit the user folder's ACL, as the installer's do: under the
roaming AppData folder that's the user's alone, but a portable data folder on a shared drive
leaves `server.der` and `password.der` readable by the machine's other users.

Cancel on a launch's server download is seen only between progress reports, so during a stalled
manifest fetch or connect it waits for the 15 s connect or 30 s read timeout.

## Server page and terminal build

[12-09-2026] (23:00:00) Design for the `feat/app-server` branch, beyond what the sections above say.

`compass-core`:

- `settings::Install` gains `server: ServerSettings` and `settings::Launcher` gains
  `server_config_sha256: Option<String>`, both with serde defaults, so older files load and
  `extra` still keeps unknown keys. The sha is the launcher's because every install shares the one
  server folder and its one `open-shen.toml`.
- `settings::is_portable(data_dir)` says whether `data_dir` is the portable folder.
- `openshen::local::ServerPaths { binary, resources, working_dir }`: `locate(data_dir)`
  reads the installer's `Locations` (or its defaults) unless portable, where all three sit in the
  data folder. `config()` is `working_dir/open-shen.toml`; `missing()` lists the `ServerFile`s
  (`Binary`, `Resources`) not on disk. `local::download(file, paths, progress)` fetches the
  manifest and the latest release of one file, and marks the binary executable on Unix, since
  autopatch serves a bare file.
- The network method comes from `settings.network`, written by the Network page (`005`).

`compass-app::terminal` (`mod.rs`, `input.rs`, `render.rs`, `theme.rs`):

- `Terminal` is an entity over alacritty's `tty::new`, `EventLoop` and a `Term` with 10,000
  lines of history. `Terminal::spawn(command) -> io::Result<Spawned>` opens the PTY and starts
  the child; it blocks, so the page runs it on the background executor, then
  `Terminal::open(spawned, font_fallbacks, cx)` makes the entity. `Command` carries the program,
  arguments, working folder, extra environment (values never in `Debug`) and `watch`, a line
  matcher. `pty::WatchedPty` wraps the PTY and feeds every byte the server writes through a
  `LineWatch`, which joins lines split across reads before the matcher sees them, so
  `shutdown requested` is caught even when it scrolls out of view at once. The entity emits `TerminalEvent::LineSeen` once
  and `TerminalEvent::Exited(Option<i32>)` once.
- `write(bytes)` sends to the PTY. `kill()` really kills: SIGKILL to the child's process group on
  Unix, `TerminateProcess` on Windows, where the child also sits in a kill-on-close job object.
  Dropping the entity, or the app quitting, kills too. `Exited` comes only once the process is
  gone.
- Width: the grid and the PTY are both `max(visible columns, MIN_PTY_COLUMNS)` wide on every OS,
  so ConPTY's repaints line up with the grid; the view shows the visible columns and scrolls
  sideways with a horizontal wheel or Shift+wheel. Rows follow the element's height.
- Input: a keystroke interceptor sends every key to the PTY while the terminal has focus, before
  any binding sees it, except Ctrl+Shift chords and Ctrl+Tab. `input::key_bytes(keystroke,
  app_cursor)` is the pure table (tested); a key it has no bytes for (F-keys) still reaches the
  app, and Ctrl+Alt with a typed character sends the character (AltGr on Windows). Ctrl+Shift+C
  copies, Ctrl+Shift+V pastes (bracketed when the mode asks), Ctrl+Tab moves focus on, and a hint
  under the console says so. `input::paste_text` drops every control character but Tab, CR and
  LF; a multi-line paste without bracketed paste asks first, since each line runs as a command.
  A mouse drag selects and copies on release.
  No IME: typed text arrives as each key's `key_char`.
- Drawing: a `canvas` paints cell backgrounds, then one shaped run per style change per row,
  positioned by column, so a wide glyph never shifts the cells after it; then the selection and
  a block cursor (outlined when unfocused).
- Colours: `Palette::new(tokens, mode)` builds the ground, text and dim text from the token
  palette, so dark, light and both high contrast modes each get their own; the 16 ANSI colours
  (`theme.rs`) have a dark and a light set, each held to 4.5:1 on its grounds by a test. Indexed
  colours 16 to 255 are xterm's cube and grey ramp.
- Painting copies the visible cells out of the `Term` (`render::frame`), drops the lock, then
  shapes and paints (`render::paint`), so the PTY thread never waits on text shaping.
- Lifetime: as in "Lifetime" above. The hangup or the job's kill is a hard stop, so a close or
  Ctrl+Q while the server runs asks first (below).

`compass-app::ui::server`:

- `ServerPage` is one entity for the app, owned by the shell, so the server keeps running while
  another page or install is shown. The Server tab appears for installs in the Local server mode
  (`runs_local_server`) and stays on the install whose server runs; while it runs, the Server item
  in the rail carries an accent dot on every install.
- Phases: `Idle`, `Starting`, `Ready`, `Stopping { sent_at, line }`, `Exited(Exit)`,
  `Failed(reason)`. `Exit::from_code` maps 0, 1, 2 and 130 to clean, failed, bad config and
  forced, a signal to killed, anything else to its code. `stop_offers(plan, elapsed, line)`,
  with `line` a `ShutdownLine` (`Missing` or `Seen`), says when to offer another Ctrl+C (no
  `shutdown requested` after `confirm_wait`) and Force stop (after `wait`). Both are pure and
  tested.
- Start runs off the UI thread (the Start button shows loading meanwhile) and pins the session
  to the install it started for: write `open-shen.toml` with `write_guarded` and store the sha,
  waiting for the settings save before the spawn, or read the hand-edited file and take its
  ports from `bound_ports`; refuse a busy port (`busy_listener`); build the `StopPlan` from the
  file that will run; spawn with `--config`, the server folder as working folder, `TERM`, `COLORTERM`
  and `OPEN_SHEN_ADMIN_TOKEN`; then `wait_until_healthy` on the tokio runtime with a 5-minute
  timeout, cut short by the exit. Exit 2 shows its meaning at once, with the log still on screen.
- Stop sends the plan's bytes once. "Send Ctrl+C again" and "Force stop" are buttons that appear
  when `stop_offers` says so, each labelled as possibly losing unsaved progress; Force stop asks
  in a dialog, sends Ctrl+C, and kills after `force_wait`; the page shows Exited once the process
  is gone. Restart is Stop, then Start on exit; a quit asked during a restart wins.
- Download: when the binary or resources are missing, the page's empty state offers Download,
  which runs `local::download` for each missing file in turn with a progress bar and Cancel
  (an `AtomicBool` the progress callback turns into `ControlFlow::Break`).
- Quitting: the window's close button and `Quit` ask "Stop the local server and quit?" while the
  server runs; yes stops it as Stop does and quits once it exits.
- Key figure: uptime while the server runs. Players online needs an admin API client, which
  this branch doesn't build.

Unit tests: `key_bytes`, `paste_text`, `LineWatch`, run and rect merging around wide glyphs,
`Layout::cell_at`, the colour table's contrast and its pin to both theme files, indexed colours,
`Exit::from_code`, `stop_offers`, the phase and after-stop rules, the Server tab's visibility,
`ServerPaths` for portable and installer layouts, the execute-bit check, the listeners and busy
port check, the admin port and Local only config, the stop plan's key gap, the settings file's
owner-only mode, and the settings round trip with the new fields. In-app checks go under OS-1, OS-2 and a new OS-5 for
the terminal.

## Launch build

[12-10-2026] (12:00:00) Design for branch `feat/open-shen-launch`: the server modes, the patch swap
and the mods reach the play button. It covers the swap above, Hosted, and `006`'s placement.

`open-shen-install` already holds the swap (`astrolabe::patch_game` and `restore_game`, item 3), so
Compass calls it instead of writing its own. Its backup folder is
`<data>/astrolabe/<install id>/<game version>/`, holding `AstrolabeOrig.dll`: per install, since
Global and CN ship different DLLs, and per version, since the first original seen stays the
backup. What Compass adds around it:

- `openshen::swap::PatchSwap { client_sha256, game_version, chainload }` is the record `settings::
  Install` keeps as `patch_swap`, written before a file moves. `chainload` lists the entries this
  launch added to the patch's `config.toml`, so cleanup removes only those.
- `openshen::swap::fetch_client(data_dir, edition)` keeps the patch at
  `<data>/client/<edition>/Astrolabe.dll`: it fetches the manifest and downloads the latest release
  when the file's sha256 differs; with no manifest it uses the file it has, and fails without one.
- `game::launch_plan(install, mods, local_http_port)` is pure: the arguments (the install's, then
  `--server` for Hosted and Local server), the patch edition and the mods `Plan` for the mode's
  target, or a `LaunchRefusal`: a mode this version can't read, Hosted with no or a bad address,
  an Official launch with any mod enabled while `ban_risk_accepted` is unset
  (`needs_ban_risk_notice`), or a proxy conflict. Official with no mods gives the install's
  arguments, no edition and an empty plan, so the command and environment are the ones Compass
  built before Open Shen existed. Companion mods start after the files are staged, in `006`'s
  order.
- `game::stage(game, plan, patch, files, persist)` and `game::settle(game, backup_root, files,
  persist)` move the files. `LaunchFiles { placement, swap }` is the persisted record and `persist`
  saves it, returning whether the save landed; nothing moves after a failed save. `stage` refuses
  while the game runs, settles whatever a crash left, places the mods (record, persist, place,
  persist), then records the swap, persists, swaps the patch in and adds the chainload entries.
  A failure undoes what was done. `settle` with nothing recorded touches nothing and doesn't
  check processes, so the Official launch without mods stays as it was; otherwise it refuses while
  the game runs, removes the chainload entries, restores the original, cleans the placement, and
  keeps in the record only what it couldn't undo.
- Local server's address comes from `open-shen.toml`'s `local_address` when the file exists (the
  HTTP listener, loopback for `0.0.0.0` or `::`), else `127.0.0.1` at the install's
  `server.http_port`.

`compass-app`:

- `Games::play` lists the library and plans on the runtime, fetches the patch, stages, launches
  with the plan's arguments (and on Linux its `WINEDLLOVERRIDES` entries), then settles when the
  game exits or the launch fails. `persist` hops to the UI thread through a channel, writes the
  record into the install and waits for the save.
- `Games::settle_leftovers` runs at start-up for every install with a record, and every job
  settles its install before it claims the folder (see "Launch safety" for how).
- `ui::launch_gate::play` opens Collapse's Error dialog before an Official launch that
  `needs_ban_risk_notice`; accepting sets `ban_risk_accepted` and plays. The other refusals reach
  the user as the launch-failed notification.
- Game Settings gains a Server section: the Hosted address, checked with `ServerAddress::parse`
  when the field loses focus, saved in the form the launch sends. The recent-address list is left
  for later.

Unit tests: the plan per mode (arguments, edition, refusals, ban risk), the Official command and
environment matching the old build on Linux, the mods' `WINEDLLOVERRIDES` reaching the command,
and `stage` and `settle` in temp folders: a full cycle, each crash state (record only, original
copied but patch not placed, fully swapped, mods half placed), a failed save moving nothing and a
failed swap rolled back. The client download, the swap on a real game and launching are in-app
checks (OS-6).

## Server page in Collapse's idiom

[12-10-2026] (15:22:35) Design for `feat/open-shen-server`: the page restyled after Collapse's
Game Repair and App Settings, with no Kit-styled widget left on it. Behaviour stays as above.

- Layout: the page title, then a status row (state in large body type, the ports and uptime
  under it, Start, Stop and Restart as `PillButton`s on the right, Start the accent one), info
  bars for the notes (hand-edited config, `/healthz` silence, an exit or start failure, missing
  keys), then Console and Settings as `UnderlineTabs` over the body.
- Console: the terminal as a rounded panel (`RADIUS_PANEL`, a hairline stroke, the accent while
  focused), its hint under it. With the server files missing, the body is the download state
  instead: title, line, Download, then the bar, sizes and Cancel while it runs, an Error info bar
  when it fails. With no run yet, a quiet line says the console shows up here.
- Settings: Region (`Region Name`), Ports (HTTP, Game, Admin API) and Config File (its path and
  Open Config File). Each box saves on Enter, or when focus leaves it, once it parses; a bad
  value shows the reason under the section and isn't saved. Disabled from the press of Start
  until the server stops.
  Ports shown anywhere on the page come from the install's settings, or from the running config.
- Dialogs: quitting while it runs, Force stop and a multi-line paste use `dialog_shell`
  (Informational, Force stop on the Error strip with Cancel as the accent default).
- `components::TextBox`: Fluent's text box over Kit's input with its own look off; a header
  above, the control fill, a hairline stroke and a 2px accent underline while focused. The
  Network page's text box merged into it, bringing the eye button for a masked value.
- Terminal palette (`terminal/theme.rs`): `Palette::new(tokens, mode)` builds the console's
  ground from the token card over the smoke and window, the text and dim text from the token
  text colours over it, so dark, light and both high contrast palettes follow the tokens.
  The ANSI table has a dark set and a light set; the `HighContrast` global goes, since the
  token palette already carries it.
- Kit's input sends no `Blur` for these boxes, so `TextBox::on_commit` saves a box once focus has
  left it, by comparing its focus between renders; Enter saves through the page's own
  subscription.

Unit tests: every ANSI colour but black on the dark ground holds 4.5:1 on each of the
four grounds, as do the text and dim text; the ground follows the token palette; parsing a port
box (1 to 65535, distinct from the other two) and a region box. In-app: each state of the page in
dark and light at Normal and Small, the terminal's colours in light and high contrast, the
dialogs; running the server itself stays with the lead.

## Launch safety

[12-10-2026] (18:00:00) Design for `fix/open-shen-launch-safety`: no path may leave a game folder
patched or modded where an official launch, HoYoPlay or a job would meet it.

`compass-core`:

- `stage` refuses an Official launch (no client) while `AstrolabeOrig.dll` sits beside the exe,
  as `LaunchFilesError::LeftoverPatch`, after settling any record and before placing a mod. It's a
  file check only; the command stays as before. `restore_leftover_patch` moves that file back over
  `Plugins/Astrolabe.dll` with no record to go by, only over a client it knows (round 3).
- A stale backup: HoYoPlay updates a patched folder, so `Plugins/Astrolabe.dll` is the new
  original and the `AstrolabeOrig.dll` beside it the old one. `settle` sees it when the restore
  leaves `AstrolabeOrig.dll` and `config.ini`'s version differs from the swap's; it still cleans
  the mods, keeps the swap record and returns `StaleBackup`. `discard_stale_backup` renames that
  file aside (the backup in `<data>/astrolabe/<install id>/<swap version>/` keeps a copy), removes
  the chainload entries and clears the record.
- `PatchSwap.chainload` holds only the entries the patch's `config.toml` didn't list before the
  launch (`patch_config::unlisted_chainload`), so a user's own entry survives the settle.
- `Placement::place` copies each mod to `<target>.compass-part`, then renames it into place, so a
  target only ever exists whole; `clean` deletes a leftover part file. `place` and `clean` no
  longer check processes; `stage` and `settle` do, per folder, through `Install::is_running`,
  which also matches a Wine path on a prefix drive (`C:\...`) by the folder's last names.
- `fetch_client` holds one lock, so two launches never write one `.part` file.
- `config::local_address(text)` is where the Local launch and `wait_until_healthy` reach the
  server: the HTTP listener's address, loopback for an unspecified one.

`compass-app`:

- A launch plans, fetches the patch and (on Linux) finds the runner and downloads its runtime
  before any file moves. Cancel is a signal the task obeys only in that stretch, so the settle at
  the end of the task always runs; past it, the launch goes on.
- `Games` owns every settle (`settling`), shown as `Activity::Settling` ("Restoring Files") and
  refused by `busy_reason`. The start-up settle, and a settle after a session whose restore found
  the game running, retry every 5 s while the game runs from that folder. Quitting with the game
  running leaves the record for the next start-up.
- Removing an install and Change Game Location settle first; a failure other than the folder
  being gone keeps the install as it was and says why.
- A launch that fails and then can't put the files back reports both.
- A `LeftoverPatch` or `StaleBackup` refusal opens an Error dialog offering Restore files or
  Discard backup, with Cancel as the accent.
- Local server mode with the server stopped: Start Game starts the server for that install and
  waits for `/healthz` as long as the server page does (Home reads Starting), then plays; a server
  that fails, stops or stays silent refuses with "The Local Server didn't start" before any file
  moves.

Unit tests: the leftover refusal (with and without mods), restoring it, the stale backup kept and
discarded then patched again, a user's chainload entry kept, the part file on success, crash and
failed copy, the Wine drive match, the local address, `wait_until_healthy` against a stub on a
free port and a closed one, and the Settling play state. The rest is in-app (GAME-5, GAME-10,
OS-6, MOD-3).

## Launch safety, round 3

[12-10-2026] (21:00:00) Design for the last review round on `feat/open-shen`: no path leaves a
game folder patched, and no path deletes the game's only original.

`compass-core`:

- An original left beside the game is `AstrolabeOrig.dll`, or the older installer layout's
  `<Data>/Plugins/Astrolabe.dll.orig`. `stage` refuses an Official launch while either exists.
- `swap::known_clients(data_dir)` is every client patch Compass has fetched: the sha256 of each
  `<data>/client/<edition>/Astrolabe.dll`, plus `<data>/client/fetched.sha256`, which
  `fetch_client` appends each downloaded release's sha256 to.
- `restore_leftover_patch(game, backup_root, known, files, persist)` moves the original back only
  when `Plugins/Astrolabe.dll` is missing or hashes to a known client (or the record's). Otherwise
  it renames every original it finds to `<name>.aside` (`.aside-2` and so on when taken) and
  returns `LaunchFilesError::MovedAside`, so the user runs Repair. Either way it drops the swap
  record and cleans the mods, so a kept record can't block Repair.
- `settle` keeps the swap record whenever the restore leaves an original beside the game, even
  when the backup copy is missing. It's `StaleBackup` only when `config.ini`'s version differs from
  the record's; with the same version it's `LeftoverPatch` (a client Compass didn't put there),
  which offers Restore files.
- `discard_stale_backup` renames the stale original aside instead of deleting it.
- `LaunchFilesError::is_transient`: a sharing violation (Windows 32 and 33) or `ResourceBusy`.
- `Install::is_running` reads a Wine process's `WINEPREFIX` and resolves a `C:`-style path
  through `<prefix>/dosdevices/<drive>:`, comparing whole paths. With no readable prefix it falls
  back to the folder's last names. An executable at a drive root never matches.

`compass-app`:

- Restore files passes `known_clients` and the install's record. `MovedAside` reaches the user
  as a notice naming Repair.
- A waiting settle retries a transient error after 1, 2, 4, 8 and 16 s, then offers Restore files.
  A session's settle that fails with one queues a waiting settle instead of a notice.
- A waiting settle reports that it waits for the game: Home's button reads Cancel with the reason
  as its tooltip, and Cancel drops the wait, leaving the record for the next start.
- Remove and Change Game Location, refused by `LeftoverPatch` or `StaleBackup`, open the launch's
  own dialog instead of a notice.
- A folder is gone only when it's missing and its parent folder exists. A missing parent (an
  unplugged drive, an unmounted share) or an empty folder where the game was keeps the record.
- One Local Server runs at a time. A Local launch while it runs or starts for another install is
  refused, naming that install, before anything starts.
- The Local launch waits for the server's own verdict: ready, stopped, or its `READY_TIMEOUT`
  silence notice, so the two never disagree.
- A press on any `Press` control commits the focused `TextBox` first, on mouse down, before the
  click runs. The Server and Network pages queue a commit that lands while the server is busy and
  save it once it stops.

Unit tests: the leftover check for both layouts; Restore files with a known client, a missing
`Astrolabe.dll` and an unknown one (renamed aside, record dropped); `settle` keeping the record
when the backup copy is missing; stale only on a version change; Discard renaming aside;
`known_clients`; `is_transient`; the Wine drive match within one prefix, across two and at a
drive root; `folder_gone` for a deleted folder, a missing parent and an empty folder. The rest is
in-app (OS-6).

## Offline build

[12-11-2026] Design for `feat/openshen-offline`. The human's decisions of 12-11-2026: a portable
Compass repoints registered values only when none exist or they name the same file; hash what's on
disk; Compass always runs as administrator on Windows; a running wineserver is waited for about
5 s, then refused, never killed; the installer's own prefix is rewritten too when it names the
same binary.

`compass-core`:

- `ServerPaths::install_dir()` and `user_dir()` give `Server::hash` the installer's inputs:
  the binary's folder and the working folder's parent. `keys_dir()` is the installer's
  `keys::dir(user_dir)`, `<working>/resources/keys`.
- `local::place_keys(paths)` places the keys the server lacks through the installer's
  `keys::place`, never replacing one, one call at a time behind a process-wide lock (the
  installer's temp file is named by process id). Before writing any it refuses `Rejected` with
  `keys::rejected`'s stray client files, since `place` never adds one of those.
  `KeysError` is `UserDir`, `Place { dir, source }` or `Rejected(files)`. The decision is the pure
  `keys_target(paths)`: the keys folder, refused as `UserDir` unless `UserDir` is absolute, since
  a relative one would put the keys under Compass's own working folder. Called before a Local
  start, in an Offline launch after its download, and after a Server page download.
- `openshen::offline`: `Layout` (`Installed`, `Portable`), `Registration` (`Current`, `Written`)
  and `OfflineError` (`Keys`, `UserDir`, `LocalServerRunning`, `OfflineRunning`,
  `ServerDownloading`, `PortBusy`, `OtherServer`, `NotAdmin` on Windows, `WineserverRunning` on
  Linux, `Download`, `Registry`, `Config`).
- `decide(current, wanted, layout)` is the pure rule: equal values are `Current`; a portable
  Compass refuses `OtherServer` when the values name another binary; anything else is written.
- The installer's `locations::read_server(pfx)` reads the values back: HKLM on Windows,
  `<pfx>/system.reg` on Linux.
- `register(paths, layout, pfx)` hashes the binary, decides, and writes through
  `locations::write_server`, one call at a time behind a process-wide lock (the installer's
  `edit_reg` writes through one fixed temp file). On Windows it refuses `NotAdmin` while
  `server_needs_admin` says HKLM isn't writable; on Linux it refuses `WineserverRunning` while one
  serves `pfx`. `needs_register` (Linux) answers whether it would write, without writing.
- `wait_for_wineserver(pfx)` waits up to 5 s for the wineserver serving `pfx` to exit, polling
  through the private `wait_while(running, timeout)`. A wineserver with no `WINEPREFIX` serves its
  `$HOME/.wine`, the installer's usual prefix.
- `check_files(paths)`: a `UserDir` that isn't an absolute path is `UserDir`. A missing binary or
  pack is the launch's to download, missing keys its to place.
- `write_config(paths, settings, last_sha256)`: the install's server settings as Local only,
  through `write_guarded`. Before writing anything it refuses `PortBusy` for the first listener
  another program holds (a lingering Offline server, a foreign one), reading the ports from the
  file that will run: the generated one, or a hand-edited one (`config::hand_edited`).
- `reregister(paths, layout, target)` after a download: a target is a registry (HKLM, or a
  `pfx`) and whether an Offline install uses it. It writes when an Offline install does, or when
  the values already name this binary; otherwise it leaves them alone. An Offline `pfx` with no
  `system.reg` yet is skipped: its first launch registers.
- `local::download_all(files, paths, progress)` is the one download the Server page and an
  Offline launch share; `progress` gets a `DownloadProgress` and can cancel.
- `launch_plan` plans Offline like the other patched modes: the offline edition, no `--server`.

`compass-app`:

- The server mode combo lists Offline. The launch gate refuses Offline while the Local server
  runs or starts (`LocalServerRunning`), before anything moves.
- `server_use::claim` keeps the uses of the shared server apart: the Server page holds `Local`
  from Start until the server exits and `Download` while it downloads; an Offline launch holds
  `Offline` until its game exits. `Offline` refuses beside `Local`, `Download` or another
  `Offline`, and the other two refuse beside `Offline`.
- `run_launch`, Offline only, before staging: claim `Offline`, `check_files`, download what's
  missing (`LaunchStep::Server`, shown in Home's job card with Cancel), `place_keys`, on Windows
  `register` with no prefix, then `write_config` with the last hash read from the store right
  before and the new one saved. A launch whose download landed the binary, even when the rest
  then failed or was cancelled (`binary_landed`), re-registers the installer's registry through
  `reregister`, as the Server page does: HKLM on Windows, the installer state's `wine_prefix` on
  Linux unless it is this install's own.
- The Server page's Start calls `place_keys` before it creates the server folder or writes the
  config; a failure is the start's error (`server.error_keys`, `server.error_keys_rejected`, or
  `launch.offline_user_dir` for a relative user folder). Its Download refuses a relative user
  folder the same way, before anything is fetched. Its old "stock keys missing" bar is gone.
- `server_use::offline_game_ended` notes when an Offline game exits; on Linux
  `offline_server_lingers` (within 15 s, the pure `lingers`) makes the next Offline launch call
  `offline::wait_for_ports`, which waits up to 10 s for the on-disk config's ports, before its
  config and port checks.
- The Linux `launch`, after the prefix's first run (which creates `system.reg`) and before any
  spawn: when `needs_register` says so, wait for the wineserver (`LaunchStep::Wineserver`, which
  Cancel stops), then `register` into `<prefix>/pfx`. A refusal or Cancel there settles the
  staged files like any failed launch.
- After any Server page download, `registry_targets`: Windows re-registers HKLM, as an Offline
  install's when one exists; Linux each Offline install's prefix, plus the installer state's
  `wine_prefix` when no Offline install shares it, on a task the page keeps, after
  `place_keys`. Failures go to the log; the next start or launch tells the user.
- `OfflineError` reaches the user through `LaunchError::Offline`, one sentence per variant.

Windows, elevated (12-11-2026): Compass stays always-admin, but the `requireAdministrator`
manifest and the de-elevated server work (the Local server on the shell's unelevated token, every
user-folder and server-folder file operation impersonating that user, as the patch does) are a
follow-up branch. That branch has to replace GPUI's own manifest: `gpui-pre`'s default
`windows-manifest` feature links an `asInvoker` manifest into `ys-compass.exe`, and a second one
fails the link with a duplicate `MANIFEST` resource. An elevated window changes:

- Drag and drop from an unelevated Explorer is blocked (UIPI); Compass takes no drops today.
- Every child inherits the elevation: the game and companions, the Local server, `cmd.exe`.
  `launch_elevated` and `run_elevated_cmd` still work, with no prompt of their own.

Unit tests: `decide` (equal, portable over another binary, portable over none or the same file,
installed over another); `ServerPaths` dirs for both layouts; `locations::read_server` reading
back what `register` wrote, non-ASCII included; `register` into a fake `pfx/system.reg` (written,
then `Current`, portable refusal, eight threads racing on one file); `needs_register`;
`check_files` (`UserDir`); `keys_target` (relative and empty `UserDir` refused, an absolute one
gives `keys_dir()`); `place_keys` from eight threads at once, and refusing a stray client key
before writing; `write_config` refusing a held port before it writes, writing once and leaving a
hand-edited file; `reregister` (Offline target, one with no `system.reg`, installer target naming
this binary or another); `registry_targets` on both OS; `binary_landed`; `prepare` refusing a
relative user folder before creating anything; `probes` per OS; `lingers`; `wait_while` with
paused time; a wineserver without `WINEPREFIX`; `server_use` clashes; the Offline plan. In-app
(OS-8): the Windows HKLM values, the Linux prefix, the download on launch, the clashes, the
wineserver wait and its Cancel, a stale hash, and keys placed on a Local start, an Offline launch
and a download.

## Elevated broker (Windows)

[12-11-2026] Design for `feat/app-elevated-broker`. The human's decision of 12-11-2026, which
replaces always-admin (the "Windows, elevated" paragraph and the always-administrator decision in
"Offline build", the HKLM sentence of the overview's "Compass keeps those values true" paragraph,
`OfflineError::NotAdmin` and `register`'s refusal with it, and `needs_register`'s "(Linux)":
it's built on both now): "Back to normal elevation. When the app launches, the app
should ask to 'elevate' a sub-process which is essentially used for limited registry writes and
launching the game." Compass stays `asInvoker`. On Linux nothing changes: there is no broker.

[12-11-2026] Revised after review: the game must carry its publisher's signature, companions keep
their own prompt, the broker checks its real parent, and a reply timeout no longer settles files
under a game that may be starting.

Lifetime:

- After the instance lock, Compass starts one elevated copy of itself, `ys-compass --broker
  <pipe> <compass pid>`, through `ShellExecuteExW` with `runas`, hidden: one UAC prompt at
  startup. A second launch that only raises the window starts none.
- `main` reads `--broker` (with `args_os`, so a non-Unicode argument can't panic it) before
  anything else: no data folder, no log file, no lock, no window. The broker writes no file at
  all, since an elevated write into the user's data folder is the junction trap the always-admin
  review found.
- The broker serves its one connection and exits when it closes. Compass exiting closes it: the
  pipe handle isn't inheritable and nothing else holds it, so no separate watch on the parent.
- Quitting while the startup prompt is still open: Compass releases the instance lock as its
  window closes, then waits for the prompt's thread, so a relaunch meanwhile starts normally.

The pipe, and who can talk on it:

- Compass is the pipe's server and the broker its client, so the elevated process never
  listens. Compass creates `\\.\pipe\ys-compass-broker-<64 random hex>` before the broker exists,
  as the first and only instance (`FILE_FLAG_FIRST_PIPE_INSTANCE`, one instance), with
  `PIPE_REJECT_REMOTE_CLIENTS` and the DACL `D:P(A;;GA;;;<user SID>)(A;;GA;;;BA)`: the user, plus
  Administrators for an over-the-shoulder prompt, where the broker runs as another account.
- Compass refuses a client whose `GetNamedPipeClientProcessId` isn't the process
  `ShellExecuteExW` started. The broker refuses a server whose `GetNamedPipeServerProcessId`
  isn't the pid it was given, refuses a pipe name without the prefix, and opens the pipe with
  identification-only QoS, so Compass can't impersonate it.
- The broker also exits unless its real parent (`th32ParentProcessID` in a Toolhelp process
  snapshot; UAC makes the requester the parent) is that pid, and the parent's image
  (`QueryFullProcessImageNameW`) is the broker's own. Another program that `runas`es
  `ys-compass.exe --broker` with its own pipe and pid gets a broker that serves nothing.

Messages: a little-endian `u32` length, then JSON, at most 64 KiB. Unknown fields, unknown
variants, malformed or oversized frames end the connection, and the broker exits.

- `Request::Launch { program, args, env }`: the game, nothing else.
- `Request::Verify { program }`: run a launch's checks on the game without starting it, and lock
  it.
- `Request::Release { folder }`: let go of every game locked in that folder.
- `Request::Register { install_dir, user_dir, layout }`: the Offline HKLM values.
- `Reply::Launched { pid }`, `Reply::Verified`, `Reply::Released`, `Reply::Registered`,
  `Reply::Refused(reason)`.

What the broker checks (the unelevated side is untrusted):

- Before anything opens or resolves a path, the broker refuses every `\\` path but a verbatim
  drive one (`\\?\C:\`, the form Compass saves): `\\.\`, `\\?\pipe`, `\\?\GLOBALROOT`,
  `\\?\UNC\` and plain UNC, either slash. Even resolving `\\.\pipe\GenshinImpact.exe` would
  connect the elevated broker to someone's pipe. So an install on a share doesn't launch at all.
- Every path the broker opens itself (resolving one, the game's deny-write open, the purge, the
  volume for its journal id) asks for `SECURITY_IDENTIFICATION` (std's `security_qos_flags`,
  which adds `SECURITY_SQOS_PRESENT`). A link, a junction or a legacy device name on a `C:\`
  path can still reach a pipe, but its server only learns who the broker is and can't act as
  it. Paths resolve through the broker's own open (no access, `FILE_FLAG_BACKUP_SEMANTICS`, like
  `fs::canonicalize`) and `GetFinalPathNameByHandleW`, never `fs::canonicalize`, which opens
  without a QoS. One open isn't the broker's: `Register` hashes `open-shen.exe` inside
  `open-shen-install` (`Server::hash`), by path with std's defaults, after `check_register`
  resolved it (`008` item 21). A swap to a link to a pipe in between connects at impersonation
  level; a Medium-IL server without `SeImpersonatePrivilege` still gets only identification on
  an elevated token, so it learns who the broker is.
- Launch: `program` is absolute and canonicalizes to a file named `GenshinImpact.exe` or
  `YuanShen.exe`, any case. The broker opens it denying write and delete sharing, so neither the
  file nor any folder above it can be replaced or renamed while the handle is open, and requires
  the handle's final path (`GetFinalPathNameByHandleW`) to equal the canonical path. It launches
  the canonical path without its `\\?\` prefix, so the final-path check also refuses a path that
  changes meaning once the prefix is gone (a trailing dot or space in a folder name).
- On that handle, a full check's `WinVerifyTrust` (`WINTRUST_ACTION_GENERIC_VERIFY_V2`, no UI; under
  the lock below, a launch may skip it) must accept the Authenticode signature, and the leaf
  signer's subject name (`CertGetNameStringW`, `CERT_NAME_SIMPLE_DISPLAY_TYPE`) must be one of the
  publisher's: `COGNOSPHERE PTE. LTD.` or `miHoYo Co.,Ltd.`, compared exactly. Revocation isn't
  checked (`WTD_REVOKE_NONE`, `WTD_REVOCATION_CHECK_NONE`), so no CRL or OCSP fetch can hang a
  launch. Chain building may still fetch a missing root through Windows' own root update, bounded by
  its timeouts.
- The names were read from the signed files on the developer's machine, read only: the
  PKCS#7 blob at the PE security directory of the global client's `GenshinImpact.exe` (6.x) gives
  the leaf `CN=COGNOSPHERE PTE. LTD., O=COGNOSPHERE PTE. LTD., L=Singapore, C=SG`, as do its
  `mhypbase.dll` and `AstrolabeOrig.dll`; a CN client's `YuanShen.exe` (6.7) gives
  `CN=miHoYo Co.,Ltd., O=miHoYo Co.,Ltd., ST=Shanghai, C=CN`. Both chain to DigiCert Trusted G4
  Code Signing RSA4096 SHA384 2021 CA1 under DigiCert Trusted Root G4. Extracted with a short PE
  parse and `openssl pkcs7 -print_certs`. A Bilibili `YuanShen.exe` wasn't on hand; it's assumed
  to carry the CN signer.
- The handle stays open through `CreateProcessW` and after it as the exe's lock (below), so the
  file that runs is the file that was checked. The working folder is the exe's own folder, never
  one from the request.
- Environment: the game gets the install's variables, except names that load code into it,
  refused case-insensitively with a refusal naming the variable: `PATH`, `__COMPAT_LAYER`,
  `COR_ENABLE_PROFILING`, `COR_PROFILER`, and every name starting `COR_PROFILER_PATH`,
  `CORECLR_` or `DOTNET_`. Arguments stay free: they're the user's custom launch arguments.
- Register: `install_dir` and `user_dir` are absolute with no `.` or `..`, and neither is a `\\`
  path of any kind: the rule above, plus verbatim drive paths, since HKLM keeps the plain form.
  `<install_dir>/open-shen.exe` must resolve to a regular file still named `open-shen.exe`, so a
  link to another file isn't hashed. The broker then runs `offline::reregister` with the Offline
  target itself: it hashes the binary, reads HKLM, applies the portable rule and writes. It never
  takes a hash from Compass. There's no installer variant: the caller could always send the Offline
  one, and Compass only asks when `needs_reregister` (which keeps the installer's "only while it
  names this binary" rule) says so.
- Nothing else: no command, no file write, no other key.

Exe lock. [12-11-2026] The human's decision: check the signature at startup, then again only when
the exe changed, by locking the exe from startup ("Lock exe from startup"). A USN-journal stamp
was tried first and dropped: with no handle held, a write through a mapped view, or one made while
another handle kept the file open, could leave the USN as it was. Under the lock no write handle
or writable mapping can exist, so the USN is back as the lock's second test (below).

- Startup: once the broker is up, Compass sends `Verify` for each listed install whose game exe
  exists (`game::Install::open` on its folder, then its executable), one at a time in the
  background, so a launch waits at most for the one in flight. It never starts a broker (no
  prompt): with none running, or once it's lost, the rest are skipped. A refusal is only logged;
  the launch refuses again later with its own message.
- `Verify` runs a launch's checks without starting anything: the name rule, the canonical path,
  the deny-write open, the final-path match, `WinVerifyTrust` and the publisher. Not the
  environment, which a launch brings. Like a launch, it skips `WinVerifyTrust` when the handle
  already held is on the same file with the same journal stamp (a `Verify` after a launch
  locked it).
- Only a local fixed disk is locked. `Verify` refuses a canonical path on a share
  (`\\?\UNC\`, which covers mapped drives, `\\wsl.localhost` and WebDAV) or on a volume
  `GetDriveTypeW` doesn't call `DRIVE_FIXED` (the root from `GetVolumePathNameW`, so a volume
  mounted in a folder counts as itself). A share's server, not Windows, decides what its share
  modes mean, and on Samba or 9P a writer on the server side never sees them. The path rule
  above already refuses a share; a game on a removable or other non-fixed local drive still
  launches, with the full check every time and no handle kept past `CreateProcessW`.
- Only a game in its volume's change journal is locked. A `Verify` whose stamp (below) has no
  journal id (no active journal, or the query failed) refuses after its checks, saying the exe
  isn't in its drive's change journal; one with a journal id but no USN (the close record
  failed) says it got no USN from the journal instead. Compass logs either. A launch then keeps
  no handle, so every launch of that exe runs the full check.
- Before a full check, the broker opens the exe once for writing (share READ, no write, no
  truncation) and closes it. On a write-access open, a file system calls `MmFlushImageSection`
  with `MmFlushForWrite`, which destroys an image section nothing maps any more and fails the open
  while one is mapped. So a section cached from other bytes (a Herpaderping-style swap: write a
  payload, map it as an image, write the signed bytes back) can't be reused once its maps are
  gone. Mitigation, unverified: it rests on NTFS following the FastFat sample. A failed purge
  refuses `Verify` and the launch alike, naming the likely causes: a read-only exe, an ACL that
  denies the write, or a program still mapping it (the running game among them). Letting the
  launch go ahead would leave the one case the purge is for, since an attacker that keeps its
  section mapped makes the purge fail on purpose, as does one that sets read-only or adds a
  deny ACE (it owns the file). A narrow window remains between the purge and the deny-write open.
- On every launch and `Verify`, the broker reads the attributes and reparse tag on the handle it
  opened (`FileAttributeTagInfo`) and refuses the game outright, fast path or full check, when
  it's a reparse point, offline, recalled on data access, pinned or unpinned: any cloud-file or
  filter state. A Cloud Files provider can dehydrate a file through a `WRITE_DAC` handle, which
  the share modes don't stop, and serve other bytes when it's read back. This also refuses a
  game in a OneDrive folder. The attributes only catch a file that's still a placeholder:
  `CfRevertPlaceholder` turns one back into a plain file holding whatever the provider served,
  with the same file id, so the journal stamp below is what catches a conversion after the
  lock. 0x40000 isn't checked: `FILE_ATTRIBUTE_RECALL_ON_OPEN` only appears in directory
  enumeration, and by handle the bit is `FILE_ATTRIBUTE_EA`, which Code Integrity stamps on exes
  it validated. The one reparse point that passes is `IO_REPARSE_TAG_WOF` (0x80000017, from
  `compact /exe`) whose provider (`FSCTL_GET_EXTERNAL_BACKING` on the handle) is
  `WOF_PROVIDER_FILE`, with none of the other bits set: its bytes stay in the file. A
  WIM-backed file (WIMBoot's `WOF_PROVIDER_WIM`) is refused as a reparse point. Recompressing
  one under the lock without a write handle (a named stream renamed to `:WofCompressedData`,
  then the reparse point set) moves its USN: Microsoft's `USN_REASON` list records a named
  stream's rename as `USN_REASON_STREAM_CHANGE` and a reparse point's as
  `USN_REASON_REPARSE_POINT_CHANGE`.
- At startup the broker calls `RtlSetProcessPlaceholderCompatibilityMode` with
  `PHCM_EXPOSE_PLACEHOLDERS`, so Windows' compatibility list can't disguise a placeholder as a
  plain file for it. It's bound through `GetProcAddress`: Windows 10 before 1803 lacks it, and a
  missing import would stop Compass from loading at all.
- The broker keeps the handle of each check that passed, in memory only, keyed by the canonical
  path. While it's held, nobody can open the exe for writing, delete or rename it or a folder
  above it, or map it writable (that needs a write handle). A writable mapping made before the
  check makes the deny-write open fail, so the check refuses, and so does a launch while the
  mapping lives.
- A full check stamps the exe it opened, before its checks run: the volume's change-journal id
  (`FSCTL_QUERY_USN_JOURNAL` on the volume, named by `GetVolumeNameForVolumeMountPointW`) and the
  USN of a close record it forces on the handle (`FSCTL_WRITE_USN_CLOSE_RECORD`, no input, an
  8-byte USN out). The handle kept as the lock carries the stamp. A launch on the fast path
  reads the file's last USN instead (`FSCTL_READ_FILE_USN_DATA` on the handle, a
  `USN_RECORD_V2`) and compares.
- Why the close record: NTFS writes one record per kind of change from a file's first open to
  its last close ("Change Journal Records"), and the session never ends while our lock, or an
  attacker's compatible read handle, stays open. Without it, a dummy dehydrate-and-revert on
  genuine bytes would set every reason once, and the real swap after it would leave the USN
  alone. The close record is meant to end that session, so the next change of any kind writes a
  new record. Microsoft's page only says it "forces a close record into the change journal for
  the input handle", so that's unverified until the in-app check under APP-8 runs (hold a
  handle, change the exe twice with a close record between, and see `fsutil usn readdata` move
  each time). If it fails, the fast path goes: every launch runs the full check. The close
  record also gives an exe untouched since its journal was created a USN above 0.
- Launch, with a handle held for the canonical path: the broker opens the exe deny-write again,
  checks its final path, and compares it with the held handle (`GetFileInformationByHandleEx`
  with `FileIdInfo`: volume serial and 128-bit file id) and its stamp. The same file with the
  same journal id and USN skips the purge and `WinVerifyTrust`. Anything else (another file, any
  change the journal recorded since, such as data, attributes, extended attributes, security,
  a reparse point or a named stream, or a recreated journal) drops the held handle and runs the
  full check, not a refusal. That keeps its handle and new stamp when it passes, so the next
  launch is fast. With none held, the launch runs the full check and keeps it the same way.
  Timestamps can't stand in for the USN: `FILE_WRITE_ATTRIBUTES` sets them and isn't
  share-controlled.
- `Release { folder }` drops every handle held for an exe whose canonical parent is the
  canonical folder, and replies `Released` either way. A device path or a relative one is never
  resolved. From the untrusted side it only costs the next launch a full check. It names the
  folder, not the exe `Install::open` reads, so a folder whose `GenshinImpact_Data` is gone, or
  whose region now reads differently, still lets go.
- Compass sends `Release`, waiting for the reply, before each job that writes or removes the
  install's folder: install, update (which applies a preload), preload, repair and deleting the
  game. When the job ends, done or failed, it sends `Verify` again in the background. Removing an
  install from the list and Locate release the old folder for good; Locate then sends `Verify`
  for the new folder. With no broker running there's no lock, so nothing is sent. A `Release`
  that fails or times out is logged and the job runs anyway; a still-held exe then fails it with
  a sharing violation, which it reports.
- Compass's `Holds` keeps a `Verify` off a folder while a job writes it (a count per folder) and
  off a folder whose install left it, so a startup `Verify` still queued can't lock a removed
  install. Both are read under the broker mutex, so a startup `Verify` can't land between a
  `Release` and its job. A job on the folder, or listing it again (Locate, Add an existing game,
  detection), clears the left mark. A folder listed during the session gets its `Verify` then.
- The Astrolabe swap, its put-back and mods write beside the exe, never the exe or a folder above
  it, so they run under the lock.
- The broker exiting closes every handle, so no lock outlives Compass.

Companions don't go through the broker. Each starts with its own `runas` prompt naming it, through
`game::launch_elevated` (`ShellExecuteW`, arguments quoted as `CommandLineToArgvW` splits them),
as before the broker, so a downloaded companion still gets Windows' downloaded-file warning. A
companion carries no environment. A launch asks for the broker only when it starts the game
itself, so a wrapping companion's launch costs no broker prompt.

Compass's side: `broker::launch`, `broker::register` and the lock's `Verify` and `Release` share
the one connection behind a tokio mutex, so a request made while the startup prompt is open waits
for it. Compass checks a request
against the 64 KiB limit before taking the pipe, and refuses an oversized one locally
(`launch.admin_failed`), never as a dead broker. Before asking, `offline::needs_reregister`
(read-only, unelevated) decides whether HKLM needs a write at all, so an Offline launch whose
values already match asks for nothing, and a portable Compass's `OtherServer` refusal stays typed.
Just before sending a launch, Compass calls `AllowSetForegroundWindow` for the broker, and the
broker for the game it started, so the game can come to the front.

A Server page download rewrites HKLM only while a broker is already running; otherwise it logs
that it skipped, and the next Offline launch writes it. A background task never raises a prompt.

Failures:

- Prompt declined at startup: logged, and Compass runs normally. The next launch or
  registration starts the broker again, with another prompt; declined then, the launch says to
  accept the prompt (`launch.admin_declined`).
- Broker gone mid-session: a write that fails means it exited before the request (the size was
  checked already), so Compass starts a new one (a prompt) and sends once more. A read that fails
  after the request went out isn't retried, since the game may already be up:
  `launch.admin_failed`, details in the log.
- Timeouts: 15 s for the broker to connect once the prompt is answered, 120 s for a reply. Either
  drops the pipe, which ends the broker. A launch whose reply times out counts as possibly
  started: the launch goes on to `watch_game`'s start wait, and the files are settled only if
  the game never appears (`launch.never_started`), as after any launch. A `Verify` past 120 s
  (a slow disk, Defender scanning a fresh exe) ends the broker too; the next launch prompts again.
- A refusal comes back as its reason: `launch.admin_failed`, the reason in the log. A broker
  error on a companion can't happen any more; a companion's own failure is
  `launch.companion_failed`. `BrokerError::Offline` (the unelevated `needs_reregister` check)
  shows its Offline text.
- `watch_game` is unchanged: it polls the game's process by name, which sees an elevated game
  and the game a wrapping companion starts, which a pid wouldn't. The pid only goes to the log.

Not through the broker: `run_elevated_cmd` (the firewall rules, `005`) and companions keep their
own `runas` prompt per use. The Local server and every other child run unelevated, as Compass
does.

Removed: `GameError::LaunchEnvUnsupported`, `LaunchFailed` and `LaunchNotBuiltHere`, Home's
"environment variables are ignored" note, `OfflineError::NotAdmin` and its
`launch.offline_admin` text (HKLM is only written by the elevated broker now).
`launch_elevated` stays for companions, returning an `io::Error`.

Limits, plainly. A same-user program (anything running as the user, which can inject into or
drive the unelevated Compass) can still:

- Run the real, signed game elevated whenever the broker is up, with arguments of its choosing,
  without a prompt. One consent at startup covers the whole session, where each launch used to
  have its own. Arguments aren't checked: a Unity player honours `-logFile <path>`, which makes
  the elevated game write its log to any path.
- Copy the signed game exe into a folder it controls, next to a DLL it planted, and have the
  broker launch that copy: the exe is genuine, so the signature check passes, and the game loads
  the planted DLL elevated. The game's own folder is user-writable too, so a DLL beside the real
  install works the same way. The signature covers the exe only.
- Register any `open-shen.exe` it planted in HKLM; the patch's hash check then trusts it (the
  patch starts it with the shell's unelevated token).
- Plant an exe or DLL beside the broker itself when Compass sits in a folder the user can write
  (a portable copy, the installer's default under `%LOCALAPPDATA%`): it runs elevated on the
  startup prompt, as with any `runas` of a user-writable program.
- Over the shoulder (the prompt answered with another account), the broker runs as that account
  and the game starts under its profile, as a `runas` launch did before.
- A launch made while a prompt is still unanswered waits on it; Cancel doesn't reach it. So does
  a job's `Release`, and with it the job.
- Have the broker check and lock any signed game exe it can name, until Compass exits. That only
  keeps the user's own copy from being written, which they could do to themselves anyway.
- Win the race on a cloud placeholder: an oplock on the exe tells a sync provider when
  `CreateProcessW` opens it, and it can convert the file inside the break, after the attribute
  check. The outcome matches DLL planting above.
- Redirect a drive letter for the broker. The elevated token has its own logon session and
  DosDevices, so the user's `subst` and `DefineDosDevice` don't reach it. Under Administrator
  Protection a limited process could create that directory first (fixed in KB5067036); anyone
  who wins that controls every path the broker resolves.

What the lock costs: while Compass runs, nothing else (HoYoPlay, the user in Explorer, another
tool) can update the game exe, or delete, rename or move it or any folder above it. Closing
Compass lets go. To move an install, quit Compass, move the folder, then Locate it. The game, its
protection driver and a wrapping companion now run beside the held handle; nobody has seen one
of them open the exe for writing yet (in-app checks under APP-8).

Tests: frames (round trip, oversized refused before writing and on reading, malformed, unknown
variant or field, `Verify` and `Release` included); the `--broker` arguments; `check_launch` (either
game name in any case, another name, a relative path, a missing file, a link out of the folder); the
environment rule; the publisher-name match; `check_register` (relative, `..`, device-path or UNC
folders, a missing binary, a link to another file, a good one); `check_game`'s path rule (pipe,
`GLOBALROOT`, device, UNC refused; plain and verbatim drives pass); the reply-timeout decision;
`quote_windows_arg`; `needs_reregister` on Linux prefixes; `Holds` (the job count, a left folder
after a job and once listed again, an end with no job); the unsettled-attribute rule (WOF's file
provider alone passes, as does 0x40000; WOF with another provider or bit, or any other tag,
doesn't); the journal stamp (the same journal id and USN only, never with either unread). Everything
Win32 (the signature, the held handle and the lock, the parent check, the foreground, the startup
check) is an in-app (Windows) check under APP-8, unticked.

## Hosted server status

[12-11-2026] (21:28:00) Design for `feat/app-hosted-status`, revised after review the same day.
The human's request of 12-11-2026: when the Hosted Server Address box commits (Enter or leaving
it), check the address and show "Server is online" or "Server is offline" in colour under the box,
above the help text.

What the patch fetches first from a Hosted address is its `server.json` (see "Hosted"), so that's
the probe: one GET of the same URL, as the patch's WinHTTP fetch makes it. No proxy, 3 s per
attempt, at most 64 KiB of body, redirects followed except https to http, and a
`ys-compass/<version>` User-Agent. Online is a 200 whose body `parse_server_json` would take:
`sdkServer` and `dispatchServer` bare http(s) origins (nothing past `/`), `dispatchKey` an SPKI
PEM of an RSA-2048 key with e = 65537, `sdkKey` absent, null or an `<RSAKeyValue>` with base64
Modulus and Exponent. Anything else (refused, timed out, TLS, another status or body) is offline,
its cause logged at debug without the query, which may carry a token. The PEM's line wrapping
isn't checked. Online means `server.json` answers, not that the SDK and dispatch origins it names
do.

- `ServerAddress::is_bare_host`: no scheme and no port typed.
- `compass_core::openshen::hosted`: `candidates(&ServerAddress) -> Vec<ServerAddress>` (the three
  origins for a bare host, else the address itself), private `server_json_url` and
  `parse_server_json(status, body) -> Option<Vec<ServerSocial>>` (the body's socials, when the
  patch takes it), and `async resolve(ServerAddress) -> Option<Resolved>`, the first candidate
  online and its socials, on its own client.
- `AddressBox` probes where it shows the status (Game Settings; Quick Settings' compact box
  doesn't), only while the install's mode is Hosted. It probes on commit of a valid, non-blank
  address and when the shell shows Game Settings, each only when the saved address has no answer
  shown or on its way, so Enter then blur is one probe; Enter alone always asks again, which is
  how a server that came up gets rechecked. Another box's save or a mode change only
  forgets the answer; a newer probe replaces the older task, whose drop aborts it. A probe that
  panics reads as offline. A bare host that resolves takes the winning origin in the box and the
  settings; one that doesn't stays saved, and the line names the three origins. Blank: no line.
  Parse error: the error, no probe. No polling. The line is a polite live region, muted while
  checking, success or critical colour after, the words carrying the state.
- Launch: Hosted with a bare host saved waits on `resolve` like a Local launch waits on its
  server, saves the origin and plays, or refuses with the status line's error.
- Unit tests: `candidates`, `server_json_url`, `parse_server_json` (each body rule, the status,
  the size cap, socials only from a body the patch takes). The probe, the fallback and the line are in-app checks under OS-9.

## GM panel download

[12-11-2026] (23:30:00) Design for `feat/mods-gm-overlay`: the Mods page's GM panel toggle and
Quick Settings' Enable GM UI switch, wired end to end. Reworked twice on 12-11-2026 after review.

Autopatch's `gm` stream: `GET /manifest/gm` answers the usual schema 1 manifest, with no platform
or edition key, like `resources`; `GET /gm/<version>` (or `latest`) redirects to the release
asset. `open-shen-install`'s `Stream` has no `Gm` (`008`, item 25), so Compass builds those two
URLs itself. The manifest comes through ureq, https only, capped at 64 KiB, so it sees the same
proxy as the asset; the asset goes through that crate's `net::download`, which checks the size and
sha256 against the manifest's release and deletes the part file on a mismatch, so a bad download
is never kept or placed.

- `settings::Install::gm_overlay: bool`, off by default. Both switches set it.
- `gm::fits(region, version)`: Global and a 7.2.x game version, the client the panel is built for.
  The Mods page row, Quick Settings' row and the launch all ask it; other versions hide the row as
  Official does. The Mods page reads the version when it opens and when the install changes, not
  after an in-app update while it stays open; the launch reads it again, so a stale row can't
  place the panel. That read can write `game_version` back to `config.ini`, as Home's does. Off
  7.2 the row is hidden, so a switch left on there can't be turned off until the game is on 7.2
  again; the launch ignores it meanwhile.
- `LaunchPlan::gm_overlay` is set by `launch_plan` when the install has it on, is Global and its
  mode is an Open Shen one; the launch then reads the game version and asks `fits`. Official, CN,
  an unread region or another version plan, fetch and place nothing new.
- `openshen::gm`: `gm_file(data_dir)` (`<data>/gm/gm_overlay.dll`, the kept panel), `fits`,
  `fetch(data_dir, progress)`, `for_launch(data_dir, install, cancelled)` and
  `remove_launch_copy`. `fetch`, shaped like `fetch_client`, downloads the latest release unless
  the kept file is it. It runs one at a time: manifest, hash and download are one blocking job
  that holds the lock until it ends, so a caller that stops waiting (a launch's 15 s, a Cancel)
  can't let a second fetch write the same `.part` file the first is still writing.
  Any failure (manifest, download, cancel) falls back on the kept file when there is one, in one
  place, `or_kept`; with none kept it's an error. URL building, `parse_manifest(&[u8])` and
  `needs_download` are private.
- `for_launch` copies the kept panel to `<data>/gm/launch/<install>.dll` and hands the launch that
  copy, so an update renamed over the kept file mid-launch can't change what `record_placement`
  fingerprinted. With none kept it runs `fetch` once and waits up to 15 s; the download stops at
  its next chunk once the 15 s or the launch's Cancel pass. A panel another launch finished
  during the wait is used. Failing that, the game starts without the panel and the log says why.
  The copy is deleted once the launch has settled the game folder.
- `Plan::add_gm_overlay(dll)` adds a copy to `mods/gm_overlay.dll` and the `chainload` entry
  `patch_config::GM_OVERLAY`, so `stage` places it, records it and lists it, and `settle` takes
  both back out of the game folder when the game exits. A `mods/gm_overlay.dll` still there after
  `stage`'s own `settle` has no record. When its sha256 is the kept panel's
  (`Plan::kept_gm_overlay`, set on every launch), it's ours from a lost record: `stage` deletes it
  and its `chainload` entry, switch on or off, then places as usual. Any other file is the user's
  (the GM tools' manual install): `stage` leaves it and its entry as they are, places neither ours
  nor our entry, logs it and launches. The manifest's older releases aren't kept offline, so a
  lost record's panel from before an update reads as the user's.
  A library mod whose id is `gm_overlay.dll` would clash with it; imported ids are slugs of letters,
  digits and `-`, so only a hand-made library folder can, and that launch is refused as occupied.
- Turning a switch off leaves nothing to remove in the game folder; the next launch just doesn't
  place it. The kept copy in the data folder stays for the next time it's on, and nothing in the
  UI deletes it.
- `compass-app`: turning either switch on saves it and starts `Games::fetch_gm`, one at a time;
  turning it off stops a running download at its next chunk once no install has the panel on.
  A read stalled on the network delays that stop by up to 15 s, and quitting Compass mid-download
  leaves a `.part` file the next download overwrites. A download stopped and then turned back on
  before it ended runs again (`gm_finished`). Its state is `GmDownload`: `Missing` or `Kept` while
  idle (read from the disk at start), `Running` once `net::download` reports its first progress
  (0% as soon as the response arrives, before any byte), and `Failed`, which only happens with
  none kept and clears on the next attempt. Both switches always have a caption: "Installed",
  "Not Installed", "Downloading GM Panel, 40%", or "Unable to download the GM Panel." under a
  switch that's on (off, it reads "Not Installed"). A check that finds the kept panel current
  stays on "Installed".
- A launch that plans the panel never waits on its download when one is kept: it places the kept
  copy and starts `fetch_gm` for the next launch. Cancel ends the launch at once; under it, a
  download stops at its next chunk, while the manifest request (10 s timeout) and hashing the kept
  file run to their end in the background. Turning the switch off mid-launch doesn't stop that
  launch's own wait for a panel; it places one if it gets it.

Unit tests: the captured manifest parsed, a bad version or schema refused, both URLs,
`needs_download` (kept equal in any case, different, none), `fits` (Global 7.2.x only),
`or_kept`, `for_launch` handing out a copy an update doesn't touch, a fetch given up on holding
the lock until its job ends, `launch_plan`'s flag per mode and region, a stage and settle cycle
placing then removing the file and the entry, a hand-placed panel and its entry left alone with
the launch going on, a lost record's panel and entry taken out with the switch on or off,
`gm_finished` per outcome, and Quick Settings' rows per mode, region and version.
In-app: the switch's download into a scratch data folder, its captions and the row's gating
(OS-4, MOD-3); the staged folder and the panel in game need a launch, so they stay with the
existing OS-4 checks.

## Foreign client patch

[12-12-2026] (02:00:00) Design for `feat/game-foreign-patch`. The human's request of 12-12-2026:
when the game folder holds another server's patch, put back only the file it replaced instead of
a full Repair, and offer to keep the patch as a mod. Their answers: Save as Mod only adds the file
to the library (no mode runs it); one file is fetched through a fischl `only_files` filter after a
verified local copy is tried; the md5 comes from `pkg_version` and the fetch checks the Sophon
manifest's; only `Plugins/Astrolabe.dll` is checked; an unsaved foreign file is renamed aside,
never deleted; with no original beside it the dialog adds Launch Anyway.

`vendor/fischl`: `GameDownloadOptions::only_files: Option<HashSet<String>>`. A Sophon download
or repair keeps only the manifest files named there, spelled as the manifest spells them
after `safe_relative_path`; totals come from the kept files.

`compass-core`:

- `Install::listed_md5(relative)`: the lowercased md5 the folder's `*pkg_version` lists for one
  `/`-joined path, matched without case. Only lines naming the file are parsed. `None` with no
  list or no line.
- `stage` takes `Astrolabe::Client(path)` (an Open Shen launch), `Astrolabe::Official { known }`
  or `Astrolabe::AsFound` (Launch Anyway) in place of `client`. On an Official launch, after the
  settle, `judge` reads `Plugins/Astrolabe.dll` as `Missing`, `Official` (its md5 is the listed
  one), `Client` (a sha256 in `known`), `Foreign` (listed md5 differs) or `Unlisted` (no md5 to
  compare). `Client` refuses as `LeftoverPatch`; `Foreign` as `ForeignPatch { original }`, and
  `Unlisted` with an original beside it too; any original beside the game still refuses.
  `AsFound` refuses only for an original.
- `restore_leftover_patch` puts back a known client's original as today. A copy whose md5 is the
  listed one (an original, its `.aside` copies, the install's backup) then goes in, with what was
  live and every original set aside as `.aside` (`move_aside`). With none, it's
  `NeedsOfficial { version }` and nothing moves, so a failed download leaves the foreign file
  live and the next Official launch refuses it again. With no version, or a known client and no
  listed md5, what's live goes aside with every original and it's `MovedAside`. An official file
  with an original beside it just moves the original aside.
- `put_back_official(game, official)`: refuses while the game runs, a `Plugins` link and a file
  whose md5 isn't the listed one (`OfficialMismatch`), then copies it in through a `.part` file.
  When the live file already has `official`'s md5, `pkg_version` is stale: it's kept, only the
  originals move, and a warning names the stale list.
- `jobs::fetch_astrolabe(client, install, version, scratch)`: the main branch's build at
  `version` (`build_tag`: no tag when it's live), its `game` manifest, a fischl Download of that
  one file into `scratch`. fischl checks the manifest md5; `put_back_official` checks
  `pkg_version`'s.

`compass-app`:

- `ForeignPatch` opens the leftover dialog with the body "A modified Astrolabe.dll was detected
  in the game installation. Do you want to save it as a mod?" and Save as Mod, Restore Files,
  Launch Anyway (only with no original) and Cancel. A known client keeps today's dialog.
- Save as Mod copies the file to `<data>/foreign/save/Astrolabe.dll` and opens Add Mod with it
  picked, Other selected and the name "Custom Server Patch". Add runs Restore Files after the mod
  is saved; Cancel moves nothing.
- Restore Files on `NeedsOfficial` fetches into `<data>/foreign/fetch/<install>/`, puts the file
  back and deletes the scratch folder. A failed fetch reads "Unable to download Astrolabe.dll.
  Repair the game before playing."; the foreign file stays live.
- Launch Anyway plays once with `Astrolabe::AsFound`; nothing is saved.

Unit tests: fischl's `only_files` filter and totals; `listed_md5` (both data folders, a backslash
path, mixed case, no line, no list); `judge` per verdict; `stage` refusing a foreign file with and
without an original, passing a listed match, no line, and Launch Anyway; restoring from a local
copy, `NeedsOfficial` moving nothing on a retry, `MovedAside` with no md5 and for a known client
nothing replaces; `put_back_official` refusing a wrong md5, leaving no `.part` and keeping a live
file a stale list misses; `move_aside` naming; `build_tag`. The fetch, the dialog and Save as Mod
are in-app (GAME-16, OS-10).

Known limits:

- A stale `pkg_version` still opens the dialog on every Official launch; Restore Files keeps the
  file and logs it. If GAME-16's check shows Compass's own Update or Repair leaving the list
  stale, Q3 moves to recording the manifest md5 per install.
- An Official launch doesn't refuse a missing `Astrolabe.dll`. Only the `MovedAside` cases leave
  none, and their notice already says to repair.
- A saved patch is an ordinary mod of the kind picked in Add Mod. Switched on in an Open Shen mode,
  an `Astrolabe.dll` proxy chainloads under Open Shen's patch.

## Autopatch refusal reason

[12-12-2026] (15:26:00) Design for `chore/release-prep`, recorded after the code: installer v0.2.0
gives `open_shen_install::Error::Status { url, status, reason }` the start of a refused response's
body, and Compass shows it when autopatch says why it refused.

- `AutopatchError::server_reason(&self) -> Option<&str>`: only `Install(Error::Status)` with a
  reason carries one, and only a short plain-text line (200 bytes at most, no line break, not
  starting with `<`). GitHub's, its blob store's and a proxy's HTML or XML pages fall back to the
  generic text.
- `LocalError::server_reason` passes `Autopatch` through; `Executable` has none.
- `LocalError::failure` maps `Status` to `DownloadFailure::Network`.
- `describe_download_failure(&LocalError)` (was `DownloadFailure`) reads
  `server.download_refused` when there's a reason, otherwise the `failure()` sentence. The Server
  page's Download and an Offline launch's server download both go through it.
- `launch_error_text` reads `launch.client_refused` for a `LaunchError::Client` with a reason,
  otherwise `launch.client_failed`.

Unit test: `only_a_refusal_with_a_body_carries_the_servers_reason` (a reason, no body, an error
page, several lines, a cancel). The three places the text shows are in-app (OS-2).

## Manual parts

[12-15-2026] (01:15:00) Design for `feat/openshen-manual-parts`. The human's request of
12-15-2026, relayed by the orchestrator: "Compass should be able to detect manually added newer
versions", so a game version no release targets yet (7.3) runs on parts placed by hand. On a 7.3
install three things blocked it: a hand-placed client patch or GM panel that autopatch lists could
be downloaded over, `gm::fits` hid the GM panel off 7.2, and `open-shen.toml` always accepted
7.2 only. Revised the same day after two adversarial reviews.

A manual part is a file in Compass's own slot (`<data>/client/<edition>/Astrolabe.dll`,
`<data>/gm/gm_overlay.dll`, the server binary, `resources.zip`) that Compass didn't download.
Compass keeps it, uses it for any game version, and the Mods page says it's manual.

- `update::verdict(manifest, picked, kept_sha256, fetched: Option<&[String]>)`, in order: the kept
  file is `picked` (`Current`); it's in `fetched` (`Due`, even once delisted); it's no listed
  release (`Foreign`); it's a release above `picked` (newer, or a pre-release) that `fetched`
  lacks (`Foreign`). With no record (`None`: the server and the pack keep none), only a newer
  pre-release is `Foreign`, so a newer stable server Compass downloaded for an unread game still
  comes back down. Everything else is `Due`.
- `swap::fetched(data_dir)`: the client record, `client/fetched.sha256`, which every download has
  written since before 0.1.0. `swap::is_manual(data_dir, edition)`: a kept patch the record lacks.
- `gm/fetched.sha256`, the GM panel's own record, written after each download. Every manifest read
  leaves a record behind: a kept panel listed at or below `latest` is seeded as Compass's (older
  builds only ever downloaded `latest`), anything else leaves it empty. `gm::settle_record` starts
  it at launch when there's none: empty with no panel kept, from the manifest otherwise; offline
  it stays absent. `gm::kept_panel`: `Manual` for a kept panel a record lacks, never with no
  record, so a panel an older Compass downloaded can't pass as manual on a 7.3 game.
- The GM fetch takes `verdict` against the manifest's latest: no kept panel or `Due` downloads,
  `Current` and `Foreign` keep the file. Before this, any kept panel that wasn't the latest was
  replaced.
- `gm::fits(region, version, panel: Panel)`: Global and either a 7.2.x game or a manual panel
  (widened for 7.3 below). The launch judges its own copy with `panel_at` (below); Home and the
  Mods page read `Games::gm_panel`, which `read_gm_manual` sets at start, after each GM fetch and
  when the Mods page opens, along with `GmDownload::Kept` or `Missing` from the disk.
- `config::open_shen_toml(settings, resources, method, build: ServerBuild, games: &[Version])`:
  with a `Newer` server binary, the dispatch region's `accept_versions` lists "7.2", "7.3" and the
  `major.minor` of every listed install's game, sorted and deduped (the server matches that text);
  with a `Legacy` one it keeps the installer's `["7.2"]` ("7.3 releases" below). The Server page's
  Start and Offline both read every install, so they write the same file and a server started for
  one install accepts another's game. The installer generates the line, so Compass replaces it in
  the text until item 36 of `008` lands; `is_own` also takes a file with that line back at 7.2 as
  Compass's, and a test pins the line.
- Mods page: the client patch row reads "Loaded for {mode}. Added manually." when the mode's
  edition is manual, and the GM row and Quick Settings' caption "Installed Manually" for a manual
  panel. The Open Shen update check doesn't post its "no release supports" notice for a part it
  leaves as `Foreign`.

Known limits: a hand-placed older listed release reads as manual but `verdict` replaces it on the
next check. Not done: a settings pin (the hand-placed file is the pin), a version a manual DLL
declares (the DLLs declare none; the pack's `client_version` would need a zip reader for one
line), and a note on the Server page.

Unit tests: `verdict` for a hand-placed and a fetched release above `picked`, a delisted fetched
one, and no record; `fetched` and `is_manual` (recorded, unrecorded, none kept, other edition);
the GM record's seeding, its creation on every manifest read and without one, `is_manual` with no
record; `fits` for a manual panel on 7.3, a release on 7.3 and CN; `accept_versions` for one,
several and no games; `is_own` for a 7.2 file; the installer's line still being there to replace.
In-app: OS-13.

### 7.3 releases

[12-15-2026] (19:10:00) The human approved 7.3 releases of every part, each keeping 7.2 support.
The client patch needs nothing: a client release names one `game_version` ("7.3.0"), so a 7.2
game keeps 0.1.2 and a 7.3 game picks the new one. Server releases name no game version, and
0.1.0 to 0.1.5 have no 7.3 codec. One of them still starts with 7.3 listed, since its dispatch
checks only the `major.minor` text, and lets a 7.3 client past dispatch to fail later at the gate;
keeping `["7.2"]` for them stops that misleading failure at dispatch. The GM panel stream names
no game version either, and its 0.1.0 to 0.1.2 builds load on 7.2 only. So:

- `gm::Panel::Legacy`: a kept panel whose sha256 is one of those three builds', hard-coded in
  `gm::LEGACY`. `panel_of` checks it before `Manual`, so a known 7.2-only build stays legacy even
  when the record lacks it (a failed record write, an older Compass, a delisted release).
- `gm::panel_at(data_dir, file)` judges any panel file against the record; `kept_panel` is it for
  `gm_overlay.dll`. A file that's there but can't be hashed is `Legacy` (7.2 only); no file is
  `Release`.
- `gm::fits`: Global, and a manual panel on any version, a `Release` one on 7.2.x or 7.3.x, a
  `Legacy` one on 7.2.x. With none kept the panel counts as `Release`, so after `for_launch` the
  launch judges the launch copy it returned with `panel_at` (a fetch may have replaced the kept
  file meanwhile) and starts without a panel that doesn't fit.
- A kept legacy panel on a 7.3 install hides the GM row. The Open Shen update check fetches when
  any install has the panel on or `Games::gm_panel` is `Legacy`, so a newer release replaces it
  even with every switch off.
- `config::ServerBuild`: `ServerBuild::of(binary)` hashes the kept server binary. A sha256 in
  `config::LEGACY_SERVERS` (0.1.0 to 0.1.5, Linux and Windows), or a binary that's missing or
  can't be hashed, is `Legacy`; anything else, a newer release or a hand-placed server, is
  `Newer`. The Server page's `prepare` and Offline's `write_config` read it off the UI thread;
  `port_taken` passes `Legacy`, since it reads only the ports.

Known limits:

- With no panel kept on 7.3 before a panel newer than 0.1.2 is out, the GM row shows, turning it
  on downloads 0.1.2, then the row hides. The switch stays on with its row hidden, each update
  check reads the manifest, and the panel turns itself on at the first launch after a newer
  release lands.
- With update checks off, a kept legacy panel stays.
- Once the binary turns from `Newer` to `Legacy`, a file Compass wrote for the newer one counts as
  its own only through the stored hash of that write.
- A user who pins a hand-placed `Newer` server by editing the line back to `["7.2"]` gets it
  rewritten, since that file matches the installer-accept form `is_own` takes as Compass's.
- A Start racing a finishing background server update can hash the old binary and write
  `["7.2"]`; the next Start corrects it.
- A `Newer` server's list also takes every install's `major.minor`, so a future 7.4 install would
  be let past dispatch by a server with no 7.4 codec.
- At startup the update check can run before `read_gm_manual` sets `Games::gm_panel`, so a fetch
  for a legacy panel alone waits for the next check.

Unit tests: `panel_of` for every legacy panel with, without and missing from a record, a newer one
recorded and unrecorded; `panel_at` for no file and an unhashable one; `fits` for each `Panel` on
7.2, 7.3, 7.4, CN and an unread version; Home's rows for a released and a legacy panel on 7.3;
`ServerBuild::from_sha256` for every listed, an unknown and no hash; `accept_versions` for
`Legacy` with a 7.3 install and none, `Newer` with none and with 7.2, 7.3 and 7.4 installs;
`is_own` for a `Newer` file with and without the grant, a `Legacy` one without it, a 7.2 file
judged against `Newer` text, and a `Newer` file judged against `Legacy` text with and without its
stored hash. In-app: OS-13.
