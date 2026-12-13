# Human - Architecture

- Use GPUI to create a responsive user interface
- Create a multi-platform application, such that it works on Linux and Windows (macOS isn't supported natively)
- YS Compass should be portable. This means the executable should not heavily rely on any surrounding files. Localizations will have to be built in. Backgrounds should be pulled from the official `hoyoverse.com` assets

---

# Agent - Architecture

Compass is one GPUI Kit binary over a small set of library crates, with a tokio runtime beside
GPUI's own executor for the network and disk work. This file covers phase 0 and the structure the
later phases build in.

## Crates

```
crates/
  compass-app/     binary `ys-compass`: GPUI Kit views, theme, fonts, locales, actions
  compass-core/    no GPUI: hyp, game, compat, openshen, network, mods, settings, jobs
```

The split has one reason, and a new crate needs one too (`rust.md`): `compass-core` keeps
everything testable without a window. The plan's unit tests (API parsing, build selection, launch
commands, config writers) all live there, and `cargo test` on it never builds GPUI.

Video backgrounds are `compass-app`'s `video` module, which drives the user's `ffmpeg` executable
(`007`).

`compass-core`'s modules map one to one onto plan files: `hyp` and `game` (`002`), `compat`
(`003`, compiled on every OS so its pure parts are tested everywhere), `openshen` (`004`), `network` (`005`), `mods` (`006`), plus
`settings` and `jobs` below. Each library defines its own `thiserror` error enum; only
`compass-app` uses `anyhow`.

## Dependencies

Outside dependencies the plan commits to:

| Crate | Why |
|---|---|
| `gpui-kit = "=0.12.0"` | The UI, pinned to match the installer and the skills; never `gpui-pre` directly |
| `gpui-pre-linux` (patched, `Open-Shen/gpui-pre-linux`) | GPUI's Linux backend, swapped in by `[patch.crates-io]` from a git repository pinned by commit, so a non-resizable window gets a fixed size hint; see that repository's `README.md` |
| `fischl` (git, TwintailTeam/fischl-rs `2.0.0`, pinned rev) | Sophon download, patch, preload, repair; Steam Linux Runtime download |
| `open-shen-install` (git, installer repo) | Paths, game detection, autopatch client, install state, Astrolabe swap |
| `tokio` | fischl needs it; so do the network and process code |
| `reqwest` | Already pulled in by fischl; reuse it for the HoYoPlay API |
| `serde`, `serde_json`, `toml` | API responses, settings, generated config files |
| `igd-next` | UPnP-IGD port mapping (`005`) |
| `interprocess` | The single-instance local socket |
| `reflink-copy` | Copying an install for an older version (`002`) |
| `tracing`, `tracing-subscriber` | Logging, to a rolling file in the data folder |
| `tracing-appender` | The daily rolling log file |
| `sys-locale` | The system language, for the first start's pick |
| `windows-sys` | A message box for startup failures, which a Windows release build can't print; the elevated broker's UAC prompt, pipe ACL, peer and parent checks and the game's signature check (`004`) |
| `thiserror`, `anyhow` | Errors, per `rust.md` |
| `self-replace` | Swapping the running binary during self-update |

fischl v2 (GPL-3.0) comes from its repository's `2.0.0` branch, pinned to a commit in the root
`Cargo.toml`. Compass's changes to it went upstream (`008` item 20), so Compass keeps no copy.

fischl builds OpenSSL from source (`native-tls-vendored`) and needs Rust 1.88 or newer, both fine
under the installer's pinned toolchain (1.100.0, edition 2024), which Compass copies.

## Threading

GPUI owns the main thread and its own executor; fischl calls `tokio::spawn` and
`spawn_blocking`, so it can't run there. Compass starts one multi-thread tokio runtime at boot and
keeps its `Handle` in a GPUI `Global`. Work crosses between the two through tokio's channels,
which don't care which executor awaits them:

- A view starts work by spawning on the runtime handle and keeping the returned `JoinHandle` (or a
  cancel token) in its entity, so dropping the view stops the work (`rust.md`: every task has an
  owner).
- Results come back through a `oneshot`; progress through a `watch`. The view's `cx.spawn` task
  awaits `changed()` and calls `cx.notify()`. A `watch` holds only the latest value, so a slow
  frame skips progress updates instead of queueing them.
- fischl reports progress through a callback every 500 ms by default; the callback writes the
  `watch`.

fischl's speed limit has two traps: its unit is kB of 1000 bytes, and with a limit set each
download takes 2 of the 24 permits, so only 12 run at once.

`jobs` serializes work per install: one job (install, update, preload, repair, move, version change)
at a time per install, any number across installs, with fischl's global limit of 24 concurrent
downloads shared by all. Before it starts, every job checks the game isn't running (fischl's
`is_process_running`) and refuses with that reason if it is (`002`). A job is cancelled through
fischl's `cancel_token`. fischl has no pause, so Pause is cancel plus a later rerun; its work
folders and HTTP range requests make the rerun resume where it stopped.

## State and settings

One settings file, `compass.toml`, in the data folder:

- launcher settings: language, theme mode, high contrast, reduced motion, download speed limit
  (fischl's `set_global_download_speed_limit_kb`, see "Threading"), close behaviour;
- the install list: per install, an id, a name, the folder, the region, the server mode, the
  hosted address, the version hold, the runner and prefix on Linux, the enabled mods, launch
  arguments and environment.

It's written atomically (temp file, then rename) on every change. Anything Compass can rebuild
(background images, API responses) goes in `cache/`, never in the settings file. Installs Compass
adopted from elsewhere (HoYoPlay, Twintail) are referenced, not moved.

## Data folder and portability

The binary carries everything it needs: themes, fonts and locales are embedded with
`include_str!` and `include_bytes!`, the HoYoverse art is downloaded at runtime and cached, and
every helper (runners, the server, tunnel agents, mods) is downloaded into the data folder on
demand.

The data folder, settings included, is:

1. `ys-compass-data/` next to the binary when a file named `portable` sits beside it;
2. otherwise `%LOCALAPPDATA%\ys-compass` on Windows and `$XDG_DATA_HOME/ys-compass` on Linux.

It never lives inside Open Shen's user folder. The installer's uninstaller purges that folder only
when `purge_user_data` is set, which defaults to false, and with it set it would take Compass's
runners and prefixes with it.

Game installs never default into the data folder; the user picks each install's folder. Runners
and prefixes default under the data folder, each with its own path setting. The Local server's
folder and its downloads use the shared locations from `open-shen-install`, so the installer and
Compass share one copy; in portable mode they go under the portable data folder instead.

## Single instance

A second launch must not start a second set of jobs on the same installs. The first instance
holds an exclusive `File::try_lock` on `compass.lock` in the data folder and listens on an
`interprocess` local socket; a second launch that fails the lock sends "show yourself" over the
socket and exits, and the first raises its window. The socket name goes in `compass.socket` beside
the lock, since Windows won't let another process read a locked file. On Wayland a window can only
raise itself with an activation token; GPUI 0.3.15 can't hand one to an open window, so the second
launch doesn't forward `XDG_ACTIVATION_TOKEN` until it can.

On Windows, `ys-compass --broker <pipe> <pid>` is the elevated broker (`004`, "Elevated broker").
`main` hands it off before the data folder, the log, the lock or any window, and the first
instance starts it only once it holds the lock, so a second launch never prompts.

## Build and release

- CI gate on every push to `main` and every pull request (`.github/workflows/ci.yml`): `cargo fmt
  --check` (workspace members only; `--all` would also format fischl and the installer), `cargo
  clippy --workspace --all-targets --locked -- -D warnings`, `cargo test --workspace --locked`, on
  Windows and on Ubuntu 22.04 (the installer's glibc floor and its package list for GPUI).
- Both workflows check Compass out to `ys-compass/` and `Open-Shen/installer` to
  `open-shen-installer/` beside it, so the `../open-shen-installer` path dependency resolves. The
  installer is checked out at the commit named in `.github/installer-rev`, which must be pushed
  before CI can pass; bump that file with `Cargo.lock`. The checkout reads the `INSTALLER_TOKEN`
  secret, a fine-grained token with read access to that repository's contents, and falls back to
  `github.token` when it's unset (enough only while the installer is public).
- Both workflows read with `contents: read`, keep no credentials in the checkouts, and pin every
  action by commit; only the release job can write.
- Release (`.github/workflows/release.yml`, on a `v*` tag): runs the `compass-core` and
  `compass-app` tests, builds both targets on their own runners and attaches
  `ys-compass-windows-x86.exe`, `ys-compass-linux-x86` and `ys-compass-THIRD-PARTY-NOTICES.md` to
  a GitHub release, plus `ys-compass-linux-x86.AppImage` when `assets/icon/ys-compass.png` exists
  (`scripts/appimage.sh` needs the icon; the job warns when it's missing), which carries the
  notices in `usr/share/doc/ys-compass/`. A tag with a `-` is a pre-release, and a re-run
  replaces the assets of the existing release. No signing; `appimagetool` is a pinned release
  checked against its sha256.
- Release builds: `x86_64-pc-windows-msvc` with `windows_subsystem = "windows"` in release;
  `x86_64-unknown-linux-gnu` as a bare binary plus an AppImage. The Windows icon and manifest
  through `winresource` and the AppImage both wait on `assets/icon/`. The installer's
  `scripts/appimage.sh` hardcodes the installer's name, so Compass keeps its own copy with its own
  name. Assets are named for the autopatch stream (`000`, "Decisions").
- Self-update (phase 7): read `/manifest/compass/<platform>` from autopatch, compare, download
  `/compass/<platform>/<version>`, check its sha256, swap with `self-replace`, restart. The
  installer's autopatch client in `open-shen-install` does the first three. The swap waits until
  no job, game or Local server is running.

## Phase 0 tests

Unit tests: the data-folder choice (portable marker or not), the settings file round trip and its
migration of unknown keys, the locale key-coverage test (every key in `en-us.json` exists in each
locale, and no locale has keys English lacks). In-app checks: the window opens on both platforms
in both modes at the default and minimum size, and a second launch raises the first.

## Limits

The tokio-beside-GPUI split assumes GPUI never needs to block on a tokio future. If a GPUI API
ever demands a synchronous answer from core work, the answer has to be cached in the entity ahead
of time; there is no safe way to block the main thread on the runtime.

## Phase 0 app shell

[12-09-2026] (21:30:00) Design for the app shell branch, beyond what the sections above say.

`compass_core::settings`:

- `data_dir() -> Result<PathBuf, SettingsError>` reads the exe folder and the environment, then
  calls `resolve_data_dir(exe_dir, env)`, a plain function the tests drive. An `XDG_DATA_HOME`
  that isn't absolute is ignored, per the XDG spec, and falls back to `$HOME/.local/share`.
- `Settings { launcher: Launcher, installs: Vec<Install> }`, saved as `[launcher]` and
  `[[installs]]`. `Launcher` holds `language` (a locale code, `en-us`), `appearance`
  (`system`, `light`, `dark`; dark by default, `DESIGN.md`'s `START_MODE`), `high_contrast`,
  `reduced_motion` (on forces it; off follows the OS), `download_speed_limit_kb` (`None` is
  unlimited, kB of 1000 bytes like fischl) and `close` (`quit` or `minimize`; no tray yet).
- `Install` holds the id, name, folder, region and server mode (plain strings until their types
  land), hosted address, version hold (a bool, `002`), launch arguments and environment.
- `Settings::load(path) -> Result<Option<Settings>>`: `None` when the file doesn't exist, which is
  how the app knows it's the first start. Unknown keys are kept in an `extra` table on each struct
  and written back on save, so a downgrade loses nothing. An enum value a newer version wrote
  falls back to its default. Every field has a default, so a file from an older version loads.
- `Settings::save(&self, path)`: temp file beside it, `sync_all`, rename, then a sync of the folder
  on Unix. A failed rename removes the temp file.
- `broken_file_backup(error, unix_secs)`: `compass.toml.broken-<secs>` for a parse error, `None`
  for anything else. The app moves only an unparsable file aside; an I/O error stops startup with
  a message box on Windows and stderr on Linux, and leaves the file alone.

Unit tests: the data-folder choice (portable, XDG, the `~/.local/share` fallback, a relative
`XDG_DATA_HOME`), the round trip, unknown keys surviving a save, unknown enum values, a missing
file, an empty file, the parse-only backup and a failed rename. In `compass-app`: every key the
code asks for exists in `en-us.json`, every locale file is embedded, and an unknown saved language
falls back to English.

`compass-app`: `runtime` (the tokio `Handle` as a GPUI `Global`, `spawn` returning a handle that
aborts on drop), `instance` (the lock and the socket), `broker` (the elevated helper on Windows,
`004`), `logging`, `i18n` (`Locale` with all 15
codes, `t`/`tf`, the system-locale pick, the coverage test), and `ui` (`theme`, `shell`,
`launcher_settings`), plus `store` (the loaded settings as an entity that saves on change). The
installer's Hyprland resize workaround isn't carried over: Hyprland honours the requested and
minimum sizes, and Compass never resizes its own window. The socket name is
`ys-compass-<pid>.sock`, written to `compass.socket` by the instance holding the lock; a second
launch reads it and retries the connect for 3 s while the first is still starting. GPUI 0.3.15 has
no way to hand a forwarded `XDG_ACTIVATION_TOKEN` to a window, so the first instance calls
`activate_window` without one; on Hyprland the window then doesn't take focus. Settings save on
GPUI's background executor, each write queued behind the last, and the app waits for the last one
when it quits. A failed save raises a notification. The speed limit saves on blur or Enter and
shows an error under the field for anything but a whole number. Ctrl+Q and a button in launcher
settings quit, since Minimize on close leaves no other way out without a tray. In-app checks go in
`docs/CATALOGUE.md` under APP.

## Self-update

[12-13-2026] (02:40:00) Design for `feat/app-self-update`, replacing the plan's `self-replace`: the
installer's `net::download` already verifies into a `.part` file and renames, so a few renames in
Compass do the rest without a new dependency.

What runs, and the file an update replaces (`compass_core::self_update::running`):

| Runs as | Replaced file | Autopatch platform | Swap |
|---|---|---|---|
| Windows exe | `current_exe()` | `windows-x86` (`Stream::Compass`) | rename the running exe aside, rename the new one in |
| Linux binary | `current_exe()` | `linux-x86` (`Stream::Compass`) | same; the running inode lives on |
| Linux AppImage (`$APPIMAGE` set, `current_exe()` inside `$APPDIR`) | `$APPIMAGE`, never the read-only mount | `linux-x86-appimage` (`008` item 28) | same, on the AppImage file |

An `$APPIMAGE` without a matching `$APPDIR` leaked from another AppImage app that started the bare
binary, so that runs as the Linux binary. Anything else (another OS or arch) has no stream, and the
updater stays off. The AppImage's
manifest and download URLs are built in Compass, as the GM panel's were, until the installer's
`Stream` can name them (`008` item 29). While autopatch answers 404 for that platform, the check
falls back on the `linux-x86` manifest and offers Download Update, which opens the GitHub release
page, instead of Update Now.

- Versions: `semver`, never strings. An update is offered only when the manifest's `latest`
  parses, is listed in `versions`, and is greater than `CARGO_PKG_VERSION`
  (`self_update::newer`). Unparsable versions are no update.
- Trust: the sha256 and size come from the same autopatch server as the file, over HTTPS. There's
  no signature, so a compromised autopatch or GitHub release reaches every Compass that updates.
- Swap (`self_update::Swap`), all beside the replaced file so every rename stays on one file
  system: download to `<file>.new` (the installer writes `<file>.new.part` and checks size and
  sha256 before renaming it in), copy the old file's permissions onto it (a file system that
  refuses chmod only logs it), rename the old file to `<file>.old`, rename the new one into place.
  A failed second rename puts `<file>.old` back. A discard never deletes `<file>.new` while
  `<file>` is missing.
- Restart: once the swap is done the app exits through the normal exit path (settings saved,
  ports unmapped). `main`, after letting go of the instance lock, starts the new file and waits,
  with no time limit, for it to write its own name into `compass.socket` or exit, then watches it
  10 s more, since it takes the lock before its window exists. If it can't start or exits with an
  error in that time, `Swap::roll_back` (tried up to 10 times, 200 ms apart) puts the old file
  back and starts that instead. `<file>.old`, `<file>.new` and `<file>.new.part` are deleted
  before each check, and on each scheduled tick while automatic checks are off. Quitting
  mid-download stops the download.
- When: 30 s after start (the old Compass waits 10 s on the new one before it exits), then every 6
  hours, while App Behavior's Automatically Check for Updates (`launcher.check_for_updates`, on by
  default) is on; turning it on runs one right away. Debug builds never check on their own. App
  Settings' About column has Collapse's Check for Updates block (Current Version, Check for Update,
  the result) for a check by hand.
- Gate (`AppUpdate::blocker`): Update Now is disabled, with the reason, while a game
  Compass launched runs or is starting, waiting on its server or being put back, while a job, an
  uninstall, the GE-Proton, GM panel or Local server download (or the key placing after it) runs,
  or while the Local server runs. The same rule is checked again after the download, right before
  the swap; a refusal there discards the download. It's checked once more after "Version has been
  updated", right before the exit; a refusal there rolls the swap back and takes back the restart.
  A running game is never stopped. Download Update (the release page) is never gated.
- UI: an automatic check that finds a new version opens Collapse's "Update is Available!" dialog
  once per version per session (Current Version, New Version, Update Now, Remind Me Later) and
  adds an inbox row. Update Now turns the dialog into the download's progress with Cancel, then
  "Version has been updated to X!" before the exit. A failed or refused download, or a failed
  swap, goes back to the offer with the reason under it, once the download is deleted. Cancel
  pressed after the last chunk still counts as a cancel. An automatic check that finds the
  version already offered keeps the reason.

Unit tests (`compass-core`): the run mode and platform for each OS, arch, `$APPIMAGE` and
`$APPDIR`, a leaked pair included; `newer`
for newer, equal, older, pre-release and two-digit versions and a bad `latest`; the AppImage URLs;
the swap's file names; a swap that keeps the old file and the old permissions; a failed swap that
leaves the old file in place; a roll back; the clean up; a discard that keeps the only download. The gate is three `if`s and gets in-app checks only. In-app checks:
APP-10.
