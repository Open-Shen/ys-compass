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
  compass-app/     binary `ys-compass`: GPUI Kit views, theme, fonts, locales, actions, terminal
  compass-core/    no GPUI: hyp, game, compat, openshen, network, mods, settings, jobs
```

The split has one reason, and a new crate needs one too (`rust.md`): `compass-core` keeps
everything testable without a window. The plan's unit tests (API parsing, build selection, launch
commands, config writers) all live there, and `cargo test` on it never builds GPUI.

The terminal (a GPUI element over `alacritty_terminal`, with its PTY) is `compass-app`'s
`terminal` module: the Server page is its only consumer, so it doesn't earn a crate. Video
backgrounds get their crate (or module) in phase 7, and only once a Genshin background actually
ships video (`007`).

`compass-core`'s modules map one to one onto plan files: `hyp` and `game` (`002`), `compat`
(`003`, compiled on Linux only), `openshen` (`004`), `network` (`005`), `mods` (`006`), plus
`settings` and `jobs` below. Each library defines its own `thiserror` error enum; only
`compass-app` uses `anyhow`.

## Dependencies

Outside dependencies the plan commits to:

| Crate | Why |
|---|---|
| `gpui-kit = "=0.12.0"` | The UI, pinned to match the installer and the skills; never `gpui-pre` directly |
| `fischl` (path, `vendor/fischl`) | Sophon download, patch, preload, repair; Steam Linux Runtime download |
| `open-shen-install` (git, installer repo) | Paths, game detection, autopatch client, install state, Astrolabe swap |
| `tokio` | fischl needs it; so do the network and process code |
| `reqwest` | Already pulled in by fischl; reuse it for the HoYoPlay API |
| `serde`, `serde_json`, `toml` | API responses, settings, generated config files |
| `alacritty_terminal = "0.26"` | Terminal state and its PTY (Unix PTY and ConPTY) |
| `igd-next` | UPnP-IGD port mapping (`005`) |
| `interprocess` | The single-instance local socket |
| `reflink-copy` | Copying an install for an older version (`002`) |
| `tracing`, `tracing-subscriber` | Logging, to a rolling file in the data folder |
| `thiserror`, `anyhow` | Errors, per `rust.md` |
| `self-replace` | Swapping the running binary during self-update |

fischl v2 has no repository yet. Compass vendors the unreleased copy under `vendor/fischl` as a path
dependency, keeps its GPL-3.0 `LICENSE` file, and records the sha256 of the zip it came from,
`fischl-local.zip`: `a20a1c48f6c2ee3f75bfabe12cc40f9f10f1504e4f4caf0983e077e1d565eb88`. Once v2 is
published, the vendored copy is replaced with the git dependency.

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
socket and exits, and the first raises its window. On Wayland a window can only raise itself with
an activation token, so the second launch forwards its `XDG_ACTIVATION_TOKEN` over the socket.

## Build and release

- CI gate on every push: `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D
  warnings`, `cargo test --workspace`, on Windows and on Ubuntu 22.04 (the installer's glibc floor
  and its package list for GPUI).
- Release builds: `x86_64-pc-windows-msvc` with `windows_subsystem = "windows"` in release and an
  icon and manifest through `winresource`; `x86_64-unknown-linux-gnu` as a bare binary plus an
  AppImage. The installer's `scripts/appimage.sh` hardcodes the installer's name, so Compass keeps
  its own copy with its own name. Assets are named for the autopatch stream (`000`, "Decisions").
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
  how the app knows it's the first start. Unknown keys are ignored on load and dropped on the next
  save. Every field has a default, so a file from an older version loads.
- `Settings::save(&self, path)`: temp file beside it, `sync_all`, rename.

Unit tests: the data-folder choice (portable, XDG, the `~/.local/share` fallback, a relative
`XDG_DATA_HOME`), the round trip, unknown keys, a missing file, an empty file.

`compass-app`: `runtime` (the tokio `Handle` as a GPUI `Global`, `spawn` returning a handle that
aborts on drop), `instance` (the lock and the socket), `logging`, `i18n` (`Locale` with all 15
codes, `t`/`tf`, the system-locale pick, the coverage test), and `ui` (`theme`, `shell`,
`launcher_settings`), plus `store` (the loaded settings as an entity that saves on change). The
installer's Hyprland resize workaround isn't carried over: Hyprland honours the requested and
minimum sizes, and Compass never resizes its own window. The socket name is
`ys-compass-<hash of the data folder>`, so two portable copies don't answer each other. GPUI
0.3.15 has no way to hand a forwarded `XDG_ACTIVATION_TOKEN` to a window, so the first instance
calls `activate_window` without one; on Hyprland the window then doesn't take focus. Settings save
synchronously in the click handler: the file is under a kilobyte, and one writer keeps the renames
in order. A failed save raises a notification. In-app checks go in `docs/CATALOGUE.md` under APP.
