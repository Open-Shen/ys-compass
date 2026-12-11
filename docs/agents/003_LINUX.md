# Human - Linux support

- Create a multi-platform application, such that it works on Linux and Windows (macOS isn't supported natively)
- Have full Linux support, including managing Proton, Wine prefixes, etc.
- Instead, use Collapse Launcher as a reference for how to do launcher work (Twintail should be helpful on Linux)

---

# Agent - Linux support

On Linux the game runs through Proton inside the Steam Linux Runtime, the way Twintail does it,
with plain Wine as the fallback for users who want it. All of this is `compass-core::compat`,
compiled on every OS so its pure parts are tested everywhere; only Linux calls it. Phase 2.

## Runners

A runner is one Wine or Proton build. Compass lists three kinds:

- **Downloaded Proton builds**: GE-Proton, Proton-CachyOS and Proton-EM, from their GitHub
  releases (fischl's `get_github_release`), downloaded and extracted with fischl's
  `download_runner` into `<data>/runners/<name>.partial/`, renamed to `<name>/` once whole.
  `download_runner` refuses an empty checksum, so Compass reads each release's published checksum
  file first and passes it through.
- **Steam's own Proton installs**: found by reading `libraryfolders.vdf` and listing each
  library's `steamapps/common/Proton*`, plus `compatibilitytools.d`. Used in place, never copied.
- **System Wine**: `wine` on `PATH`, for users who manage Wine themselves.

Twintail's Genshin manifest sets minimum versions (`10.26-proton-ge`,
`10.0-20251222-proton-cachyos`, `10.0-33-proton-em`) and turns protonfixes off; Compass uses the
same floors and warns on a runner below them. Jadeite isn't needed for Genshin: Twintail removed
it for every HoYoverse title.

Runners aren't tied to installs: one download serves every install that picks it. Deleting a
runner an install still uses is refused with the install's name.

## Prefixes

One prefix per install, at `<data>/prefixes/<install id>/` unless the user points it elsewhere.
Compass only creates the folder; the prefix's `pfx/` and its `user.reg` don't exist until
Proton's first run. Before writing registry keys into a new prefix, Compass runs a short first run
(`<runner>/proton run wineboot` with the launch environment below) or waits for the first launch.
With system
Wine, Compass runs `wineboot --init` once and installs DXVK from its GitHub release into the
prefix, since plain Wine ships without it. Proton bundles DXVK, so Proton prefixes skip that step.

The installer already writes Open Shen's registry keys into a prefix's `user.reg` as `Z:\` paths
(`open-shen-install`). Compass reuses that for the Offline mode (`004`) and for the game settings
page (`002`).

## Launching

Proton runs inside the Steam Linux Runtime its `toolmanifest.vdf` asks for, downloaded with
fischl's `download_steamrt`: sniper (`require_tool_appid` 1628350, edition `steamrt3`) for
GE-Proton 10 and older, steamrt4 (4183110, `steamrt4`) for GE-Proton 11, Proton Experimental and
CachyOS's `proton-cachyos-slr` package. Any other answer (soldier's 1391110, or no manifest) runs
`<runner>/proton <verb> ...` straight on the host. The command, after Twintail's
`game_launch_manager.rs`, with `<steamrt>` being `<steamrt root>/<edition>`:

```
<steamrt>/_v2-entry-point --verb=<verb> -- <reaper> SteamLaunch AppId=0 -- <runner>/proton <verb> 'z:\<install folder>/<game exe>' <args>
```

- `<verb>` is `waitforexitandrun`, or `run` when a companion program (an fps unlocker, the XXMI
  loader) is enabled: `waitforexitandrun` first waits for the prefix's running Wine processes to
  exit, and the companion is one of them.
- `<reaper>` is Steam's process reaper. Twintail ships its own copy of the binary; where Compass
  gets one isn't settled, so phase 2 builds the command without it, and without the
  `SteamLaunch AppId=0 --` that are the reaper's own arguments. Adding it back is one branch in
  `launch_command` once a source is picked.
- `AppId=0`: Twintail reads a Steam app id from Steam's environment and falls back to 0, and
  Compass never runs under Steam.
- The game path is the Unix path with `z:\` in front, as Twintail writes it. Twintail switches to
  an `s:\` drive only for its `gamedrive` compat option, which Genshin's manifest doesn't set.

Environment:

| Variable | Value |
|---|---|
| `WINEPREFIX` | `<prefix>/pfx` |
| `WINEARCH` | `win64` |
| `SteamOS` | `1` |
| `STEAM_COMPAT_DATA_PATH` | `<prefix>` |
| `STEAM_COMPAT_INSTALL_PATH` | the install folder |
| `STEAM_COMPAT_CLIENT_INSTALL_PATH` | empty |
| `STEAM_COMPAT_TOOL_PATHS` | `<runner>` |
| `STEAM_COMPAT_LIBRARY_PATHS` | `<install folder>:<prefix>/pfx` |
| `STEAM_COMPAT_SHADER_PATH` | `<prefix>/shadercache` |
| `STEAM_COMPAT_APP_ID`, `SteamGameId` | `0` |
| `PROTONFIXES_DISABLE` | `1` |
| `STEAM_COMPAT_CONFIG` | `noxalia` (Twintail's `proton_compat_config` for Genshin) |
| `WINEDLLOVERRIDES` | `lsteamclient=d`, then the mods' proxy DLLs as `<name>=n,b` (`006`) |

Twintail sets `WINEDLLOVERRIDES` to `lsteamclient=d;KRSDKExternal.exe=d` for every game, Genshin
included. Compass keeps `lsteamclient=d` and drops the second entry: `KRSDKExternal.exe` belongs to
Wuthering Waves' SDK, which Genshin doesn't ship.

Plus the install's own variables, which win. System Wine skips the runtime and runs
`wine <game exe>` with `WINEPREFIX` and the overrides.

Wrappers, each a toggle that's disabled with the reason when its binary isn't on `PATH`:
`gamemoderun`, `gamescope <args> --`, and `MANGOHUD=1`. A custom command template accepts
`%command%` for users who need something else.

The launch command is built by one plain function from the install, the runner and the toggles,
returning the program, its arguments and its environment. That function is what the unit tests
cover.

## Open Shen under Proton

The client patch is a Windows DLL and runs inside Proton like the game. The Open Shen server is a
native Linux binary that Compass runs outside the prefix (`004`). Wine shares the host's network,
so the game reaches a server on `127.0.0.1` with no extra setup. External tools a mod needs (the XXMI
loader) run inside the same prefix through `<runner>/proton run` (`006`); an fps unlocker that
starts the game itself runs on official servers only.

## Phase 2 design

`compat` is split by job: `runners` (kinds, version floors, listing, deletion), `steam` (Steam's
library folders), `catalogue` (GitHub releases and the downloads), `launch` (the commands and
`LinuxOptions`).

- `Runner { name, path, source }` with `RunnerSource::{Downloaded, Steam, SystemWine}`;
  `list_runners(runners_dir)` gathers all three. A downloaded or Steam runner counts only once its
  folder holds a `proton` script, so a half-finished download isn't listed. Steam's are read from
  every Steam root under `$HOME` (native, Flatpak and Snap), each library's
  `steamapps/common/Proton*`, each root's `compatibilitytools.d`, and
  `/usr/share/steam/compatibilitytools.d`, where distro packages (CachyOS's `proton-cachyos`)
  install. Each runner's `toolmanifest.vdf` sets its `runtime`, a `SteamRuntime::{Sniper,
  Steamrt4}` or `None` for the host. Listing is
  synchronous (disk reads only, with a small reader for Steam's text VDF), so the UI runs it off
  its main thread.
- `RunnerId::{Downloaded(name), Steam(path), SystemWine}` is what an install stores.
  `delete_runner` takes the installs' `(name, &LinuxOptions)` pairs and refuses with the first
  install that uses the runner. It deletes only a name the runners folder listing holds.
- Versions are the digit runs of a name (`GE-Proton10-26` -> `[10, 26]`,
  `cachyos-11.0-20261015-slr` -> `[11, 0, 20261015]`, `EM-10.0-37-HDR` -> `[10, 0, 37]`),
  compared in order against the floor of the family the name belongs to. `below_floor(name)`
  returns the floor for the warning, or `None` when the name has no family or no version.
- The catalogue is the latest release of each family (`get_github_release`, which skips drafts
  and prereleases): `GloriousEggroll/proton-ge-custom`, `CachyOS/proton-cachyos` and
  `BananaWorks07/Proton` (Proton-EM moved there). The archive is the `x86_64` `.tar.gz` or
  `.tar.xz`, or the only archive with no architecture in its name (Proton-EM), never CachyOS's
  `_v3` or `-llvm` builds; its checksum file is the same stem with `.sha512sum` or `.sha256sum`.
  A tag that can't be a folder name is refused as `UnsafeTag`. Both families' checksum files are
  `<hex>  <file name>`. The release is extracted into `<runners dir>/<tag>.partial/`, then
  renamed to `<tag>/`. Only x86_64 builds are offered: the game is x86_64.
- Both runtimes are pinned (`SteamRuntime::version`): sniper `3.0.20261110.268881` and steamrt4
  `4.0.20261110.268882`, each its edition's `latest-container-runtime-public-beta` when pinned.
  `download_steamrt(runtime, root)` puts each in `<root>/<edition>/` under a root the caller
  picks; the default is `<data>/steamrt/`, and `LaunchInput::steamrt_root` points there.
  `get_steamrt_version` isn't used, since the versions move only with a code change.
- `LaunchInput` carries everything the builder reads; `launch_command`, `first_run_command` and
  `companion_command` turn it into `LaunchCommand { program, args, env, cwd }`, refusing an
  install folder or prefix with a `:` under Proton, since `STEAM_COMPAT_LIBRARY_PATHS` is
  `:`-separated, and a companion exe with one the same way. The environment is a sorted map. `WINEDLLOVERRIDES` entries are merged by DLL
  name: `lsteamclient=d`, then the mods', then the user's own `WINEDLLOVERRIDES`, later ones
  replacing earlier ones in place; `d3d11,dxgi=n,b` counts as one entry per DLL. Every other user
  variable replaces the base value.
- Wrapper order, outermost first: `gamescope <args> --`, then `gamemoderun`, then the runtime.
  Gamescope's arguments are split on whitespace. A non-empty template runs through `sh -c`, with
  `%command%` replaced by the whole wrapped command, each word single-quoted; a template without
  `%command%` gets the command appended, as Steam does. `find_on_path` is what the UI uses to
  disable a wrapper whose binary is missing; the builder trusts the toggles.
- System Wine runs the Unix path of the exe (`wine <install>/<exe> <args>`), with `WINEPREFIX` at
  `<prefix>/pfx` like Proton, so `user.reg` is in the same place for both.
- First run: `needs_first_run(prefix)` is true until `<prefix>/pfx/user.reg` exists.
  `first_run_command` is `<steamrt>/_v2-entry-point --verb=run -- <runner>/proton run wineboot`
  (no entry point on the host) with the launch environment, or `wine wineboot --init` for system
  Wine;
  `LaunchCommand::run` waits for it and fails on a non-zero exit.
- Companions run with the launch environment as `<runner>/proton run 'z:\<exe>' <args>`, outside
  the runtime, as Twintail does, or `wine <exe> <args>`, with the exe's folder as the working
  folder.
- `stop_prefix_command` is `<runner>/files/bin/wineserver -k`, or `wineserver -k` for system Wine,
  with only `WINEPREFIX` set. A launch that started a companion runs it once the process watch
  ends (`006`).
- `LinuxOptions { runner, prefix, wrappers }` is the per-install part `settings` embeds;
  `prefix_dir(prefixes_root, install_id)` applies the override.

Not built in phase 2: installing DXVK into a system Wine prefix, and the reaper.

## Tests

Unit tests: the launch command for Proton with and without each wrapper, for system Wine, and with
mod overrides merged into user variables; runner version comparison against the floors; reading
Steam's library folders from a saved `libraryfolders.vdf`. In-app checks (Linux): launch with
GE-Proton, Proton-CachyOS and system Wine; each wrapper; a Steam-installed Proton detected and
used.

## Limits

Running Genshin under Wine is outside HoYoverse's support and its terms, and Compass can't change
that. The plan also assumes the Steam Linux Runtime's entry point keeps the `--verb` interface
Twintail uses today; Valve has changed runtime layouts before, so the runtime version Compass
downloads is pinned and moved deliberately.

## Launch environment variables and the prefix picker

[12-11-2026] Design for branch `feat/app-launch-env`. The human asked for a key-value list of
launch environment variables on Linux, with no limit on entries, and a folder picker beside the
Wine Prefix box.

- `Install::env` already reaches every launch (`apply_user_env`); the list only edits it. It
  stays Linux only: the Windows helper refuses some names, so Windows gets no list.
- `LaunchOptions` holds one row per variable: a name box, a value box and a remove button, then
  Add Variable. Rows load from `Install::env` in name order; Add appends an empty row and focuses
  its name; Remove focuses the next row's name, else Add Variable.
- `env_map(rows: &[(String, String)], saved: &BTreeMap<String, String>) -> (BTreeMap<String,
  String>, Vec<Option<EnvError>>)` turns the rows into the map to save and each row's error. The
  name is trimmed, the value kept exactly (no shell sees it). A row with no name and a blank value
  is skipped. `EnvError::{NoName, BadName, BadValue, Duplicate}`: a value with no name, a name
  holding `=`, NUL or whitespace, a value holding NUL, a name two rows share (every row that shares it).
- [12-11-2026] A row in error never holds back the others: the valid rows save, a removed row is
  gone, and a row in error keeps whatever was saved for its name. Its error opens "Not saved".
- [12-11-2026] Editing a row clears its error until the next save. `Duplicate` carries the name
  that was checked, so the error never follows the box as it's retyped.
- [12-11-2026] Rows sharing a name take the numbered accessible names ("Remove variable 2"), so
  a screen reader can tell them apart.
- [12-11-2026] `PREFIX_ENV` and `RUNTIME_ENV` in `compat::launch` list the names Compass sets that
  a user value would break: the prefix's (`EnvError::Prefix`, pointing at Wine Prefix) and
  `WINEARCH` with the runtime's paths (`EnvError::Reserved`). `WINEDLLOVERRIDES` stays allowed,
  since it's merged. A refused name's saved value is dropped on the next save.
- Rows save on Enter, on blur and on Remove, as the prefix box does.
- Browse… opens a directories-only `prompt_for_paths` and saves the pick through `save_prefix`.
  GPUI's prompt has no starting folder, so it opens where the portal last was.
- [12-11-2026] The picker task sits in its own `pick` slot; a press while it's open does nothing.
- Tests: `env_map` (trimming, empty rows, each error, duplicates, values with spaces and quotes).
  The launch side is already covered by `compat::launch`'s user variable tests. In-app (LINUX-4):
  add, remove and reload variables, a duplicate's error, and the Browse… button's name and focus;
  the picker itself stays unticked.
