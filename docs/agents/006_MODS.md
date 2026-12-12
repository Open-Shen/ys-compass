# Human - Mods

- Allow users to manage the client mods they have installed, including the Open Shen client patch & the Open Shen Tools GM user interface
- Allow users to specify other mods to load (such as QoL mods, ReShade, GI DLSS) which aren't natively built-in to the launcher

---

# Agent - Mods

A mod is anything Compass loads with the game that the game didn't ship. The Mods page lists the
install's mods with a toggle each. Phase 6, `compass-core::mods`.

## The library

Mods are kept outside the game folder, in `<data>/mods/<mod id>/`, each with a small `mod.toml`
Compass writes when the user adds it. It holds only the mod's own description: name, kind and
files. Which installs enable a mod is stored once, in each install's entry in `compass.toml`
(`001`). Adding a mod
is pointing Compass at a file or folder (or picking a built-in one, below); Compass copies it in.

Mod files enter the game folder only for the length of a launch. Before launch Compass checks the
install's own game isn't running from that folder, refusing with that reason if it is, and places
the enabled mods; after the game exits, and before any job (`002`), it
removes them, with the placed paths recorded in the install's entry first so a crash is cleaned up
on the next start. A repair never meets a mod file, and an update never patches over one.

## Kinds

Each kind loads a different way, and the kind decides where it can run:

| Kind | How it loads | Official | Open Shen modes |
|---|---|---|---|
| Proxy DLL (ReShade as `dxgi.dll`, gi-dlss as `Astrolabe.dll`) | Placed in the game folder under the name the game loads; on Linux, also added to `WINEDLLOVERRIDES` as `<name>=n,b` | yes | yes, except a proxy of `Astrolabe.dll`, which the patch already is: those load by chainload instead |
| Chainload DLL (the GM panel, gi-dlss's main DLL) | Placed in `<game>/mods/` and listed in the patch's `chainload` | no | yes |
| Companion program (an fps unlocker, the XXMI loader) | Started beside the game: before it, after it, or wrapping it, per the mod; on Linux inside the same prefix through `<runner>/proton run` | yes | yes, except one that wraps the game, which can't pass the game `--server` |

gi-dlss shows why the table needs both columns: on official servers it loads as the `Astrolabe.dll`
proxy, and in an Open Shen mode, where the patch holds that name, its DLL goes into `chainload`
instead. A mod that offers both declares both in its `mod.toml`, and Compass picks per mode.

A companion that starts the game itself, as an fps unlocker does, would break the process watch
and the swap order. So Compass always places files (the patch and the mods) before starting the
companion, and watches for the game's process by name whoever started it.

Two DLL mods claiming the same proxy name can't both load; enabling the second shows which one
holds the name. Two companions that wrap the game can't both start it, so the second is refused
the same way.

## Built-in entries

The GM panel (`004`) and the client patch itself appear on the page as built-in rows. The patch row
isn't a toggle: it reflects the server mode and links to it. Known third-party mods (ReShade,
gi-dlss, an fps unlocker, XXMI) get presets that fill in the kind and file names, but Compass
doesn't download them: users bring their own files, so Compass never redistributes them.

## The ban-risk notice

Enabling any mod on an install whose mode is Official opens a dialog, once per install: mods change
the game client, HoYoverse's terms forbid that, and an account can be banned for it. Accepting is
recorded in the install's entry; the Mods page keeps a `warning` caption on official installs with
mods enabled. Open Shen modes show no notice.

The dialog only meets a mod turned on while the mode is Official: one turned on in an Open Shen
mode stays enabled when the install switches to Official. So placement, once the launch runs it
(`002`), refuses an Official launch with any mod enabled while `ban_risk_accepted` is unset,
naming the notice as the reason.

## Design

`mods` is split into `library` (the folder, `mod.toml`, presets) and `placement` (the planner,
placing and cleanup).

- `mod.toml` holds `name` and one table per way the mod can load: `[proxy]` with `file` and the
  `name` the game loads, `[chainload]` with `file`, `[companion]` with `exe`, `args` and `start`
  (`before`, `after` or `wrapping`). A mod offering both a proxy and a chainload declares both
  tables. Files are paths inside the mod's folder and may not climb out of it; a proxy `name` is a
  bare file name, never `AstrolabeOrig.dll` or `mods`, which Compass manages. Both are checked on
  add and on every load. A `ModId` is one folder name, checked when it's deserialised.
- `ModLibrary::new(data_dir)` works on `<data>/mods/`. `add(source, manifest, game_dirs, enabled)`
  copies a file or a folder's contents into `<data>/mods/<id>/`, where the id is the name in
  lowercase with runs of other characters turned into `-`, plus `-2`, `-3` on a clash with a
  folder or with an id in `enabled`, so a mod a crash left listed never comes back under a new
  mod's id; a manifest naming a file the source lacks is refused and nothing is left behind, as
  are a source holding the library, a folder source that is, holds or sits inside one of
  `game_dirs`, and a symlink inside a source folder. `list()` and `remove(id)` complete it.
- `Preset::{ReShade, GiDlss, FpsUnlocker, Xxmi}.manifest(main_file)` fills the tables with the
  file the user picked: ReShade a `dxgi.dll` proxy, gi-dlss an `Astrolabe.dll` proxy plus a
  chainload of the same file, the fps unlocker a companion that wraps the game, XXMI a companion
  started before it. `Preset::collides_with_dxvk` is true for ReShade, for the UI's caveat.
- `plan(mods, target)` with `Target::{Official, OpenShen}` returns a `Plan` of file copies
  (relative to the game folder), chainload entries, companion steps, `WINEDLLOVERRIDES` entries
  and the mods skipped because nothing in them loads on that target. Official uses the proxy;
  Open Shen uses the chainload when one is declared, the proxy otherwise, and a proxy of
  `Astrolabe.dll` becomes a chainload of its file. A `wrapping` companion loads on Official only.
  Two proxies of one name (case ignored) are a `ProxyConflict` naming the holder; the UI runs the
  planner on the would-be set to show it. A second `wrapping` companion is a `WrappingConflict`
  naming the holder.
- `start_order(companions)` sorts the plan's companions by when they start: the `before` ones in
  plan order, then the game, or in its place the `wrapping` one, which starts the game itself, then
  the `after` ones in plan order.
- Proxies are copied to `<game>/<name>`; chainloads to `<game>/mods/<mod id>/<file>`, listed as
  `mods/<mod id>/<file>` so two mods' files can't collide. Writing the chainload list into the
  patch's `config.toml` stays with `openshen`, which owns that file.
- Overrides are `<name without .dll>=n,b`, computed on every OS; only the Linux launch reads them,
  so the planner takes no OS.
- `InstallMods::record_placement(plan, game_dir)` stores the `Placement` record: each file as a
  path relative to the game folder with its source, size and sha256, and the folders to create.
  It refuses a target that already exists, and refuses while the last record isn't clean. The
  caller persists it, then calls `Placement::place(game_dir)`, which drops a target that appeared
  since from the record (persist again). `Placement::clean(game_dir)` tries every path: it
  removes a file only while it still matches its size and hash, then the folders it created if
  they're empty, treats missing or changed files as done (the crash-recovery path), never touches
  a path outside the game folder, and keeps what it couldn't remove in the record.
  `place` copies through a `.compass-part` file renamed into place, and `clean` removes a part
  file a crash left. The caller checks the game isn't running from the folder first.
- `InstallMods { enabled, others_enabled, ban_risk_accepted, placement }` is the per-install
  part `settings` embeds. `others_enabled` is Quick Settings' Enable Other Mods, on by default
  (a table saved without it reads as on). Off, `loaded()` is empty: the launch places no library
  mod and needs no ban-risk notice, while `enabled` stays as it is so turning it back on restores
  the same set. The GM UI isn't a library mod, so the switch leaves it alone.

## Tests

Unit tests: which files go where for each kind and mode (a plain function from the mod list and the
mode to placement steps); `WINEDLLOVERRIDES` merging; proxy name conflicts; two wrapping
companions; the companion start order; cleanup of a recorded placement after a crash. In-app
checks: ReShade on official servers under Windows and Proton; gi-dlss in both modes; an fps
unlocker wrapping the game and XXMI started before it, on Windows and under Proton; the notice
shows once per install.

## Limits

A launch runs plan, fetch, prepare, stage (the patch and the mods), then start, so every file is
in place before any companion starts. The start step follows `start_order`. On Linux any companion
switches the game's command to Proton's `run` verb, and each companion runs through
`companion_command` in the same prefix with its exe's folder as the working folder, spawned and
not waited on; a wrapping one starts the game inside the prefix itself. On Windows each companion
goes through `launch_elevated` with no environment and its exe's folder as the working folder,
since unlockers ask for administrator rights; a wrapping one takes the place of the game's own
call. "Before" means only spawned first: Compass doesn't wait for a `before` companion to be
ready, and on Windows waits only for its UAC answer. The game a wrapping companion starts gets
none of the install's launch arguments, nor on Linux its gamemode, gamescope, MangoHud or command
template; Compass logs a warning when any of them is set.

A companion that fails before the game has started (a `before` one, or the wrapping one) ends the
launch with a `LaunchError::Companion` naming the mod, and the files are settled as for any failed
launch; an `after` one that fails only logs a warning. On Linux every command is built before any
is spawned, so a build error leaves nothing running. The process watch then runs as for any
launch: a wrapping companion that never starts the game ends as never started, and the files are
settled as usual.

On Windows, Compass doesn't stop companions when the game exits. On Linux, once the watch ends
(the game exited or never started), a launch that started any companion runs the runner's
`wineserver -k` with `WINEPREFIX=<prefix>/pfx` (`<runner>/files/bin/wineserver`, or `wineserver`
on `PATH` for system Wine), so a companion left open can't keep the next launch's
`waitforexitandrun` waiting.

A wrapping companion's own first-run setup can outlast the watch's start timeout, which is sized
for a UAC prompt. The launch then ends as never started, and on Official the game the companion
starts afterwards runs without the mods; on Linux the prefix stop closes the companion instead. The
XXMI preset's start mode (`before`, no arguments) and any arguments XXMI needs to inject without
its own Start button are unverified until checked on a real XXMI.

A mod whose files are gone fails to load, so it drops out of the library and launches go on
without it, as for a DLL mod. `CompanionMissing` covers only an exe removed after the library was
listed for the launch, and fails the launch before any file moves.

Whether HoYoverse's anti-cheat accepts a given proxy DLL changes with game versions, and Compass
can't test it on the user's behalf. Under Proton, a `dxgi.dll` or `d3d11.dll` proxy collides with
DXVK's own DLLs, so ReShade on Linux may need vkBasalt instead; the preset says so.

A mod folder whose `mod.toml` no longer validates, as a remove that stopped halfway leaves, is
logged and left out of the list, so the page can't remove it; it has to be deleted from
`<data>/mods/` by hand.

## Mods page

[10-12-2026] Design for branch `feat/app-mods`, beyond the sections above and `DESIGN.md`.

`ui::mods::ModsPage`, one entity owned by the shell like the Server page, pointed at the selected
install. It lists `ModLibrary::list()` off the UI thread when it's created and after every add or
remove. Every library call runs on the background executor.

- Rows, top to bottom: the client patch, the GM panel, then the library. The patch row is no
  toggle: it says whether the install's server mode loads it; the mode itself is picked in the
  band. The GM panel row shows only for Global 7.2 installs in an Open Shen mode (`004`, "GM
  panel download"), with a live toggle that downloads it and a caption in every state.
- A library row: the name in SemiBold, how it loads as a caption, a `ToggleSwitch` for this
  install and a round remove button. A mod with nothing that loads on the install's target (`plan`
  skips it) isn't shown, as `DESIGN.md` asks; adding one on such an install says where it shows
  instead. One that's still
  enabled there is listed anyway, muted, with its switch, its remove button and a line saying it
  won't load, so it can be turned off.
- Add Mod… heads the Mod Library section whatever the list holds. "No Mods Yet" shows only for an
  empty library; when every mod is hidden on this target, a line says so instead.
- The target is Official for the Official mode and for a mode this version can't read, Open Shen
  for the rest, so an unknown mode still gets the ban-risk notice.
- Enabling runs `plan` on the would-be enabled set for both targets, so a later mode switch can't
  turn two enabled mods into a conflict; a `ProxyConflict` leaves the mod off and shows the holder
  under its row. A mod that wraps the game is left off the same way, as a `WrappingConflict`,
  while another enabled mod wraps it, and that mod is the holder shown; a mod that doesn't wrap
  the game is never refused for it. On an Official target with `ban_risk_accepted` unset, the
  Error dialog asks first; accepting sets it and enables. The `warning` caption shows on an
  Official target while any shown mod is enabled.
- While `others_enabled` is off, an Informational bar says the mods are switched off in Quick
  Settings; the switches stay usable and the ban-risk warning hides, since nothing loads.
- An install whose `mods` table a newer version wrote is shown read only, as launch options do:
  every row is drawn, the patch row included, with its controls disabled. A server mode this
  version can't read gets its own patch row text, since whether it loads the patch isn't known.
- Add Mod…: a dialog with the preset combo (the four, or Other), the file, and "Copy the whole
  folder", which copies the file's folder and keeps the file as the main one. Other asks for a
  name and how it loads: a proxy DLL (with the name the game loads, the file's name by default),
  a chainload DLL, or a companion (with when it starts; no arguments). On Linux the ReShade preset
  carries the DXVK caveat. Errors show in the dialog, which stays open until the copy ends:
  Cancel, Escape and the close button do nothing while it runs. The page passes every install's
  game folder and enabled ids to `add`.
- Remove: the Error dialog, then the id is dropped from every install's `enabled`, and the folder
  goes only once that save has landed; a failed save aborts the remove with a notification.
  Remove is refused while any install's `mods` table is one a newer version wrote, since its
  `enabled` can't be cleaned.

The page never places files: the launch places the enabled mods and takes them out after
(`004`, launch build).

Tests: the target per server mode, the conflict check on the would-be set and on both targets,
whether a mod shows on a target, and the manifest Other builds; in core, the id that skips
enabled ids and the game folder guard, a launch with `others_enabled` off placing nothing, and an
old mods table reading it as on. The rest is in-app (MOD-3).

[12-11-2026] On Windows the game starts through the elevated broker (`004`, "Elevated broker"); companions don't. Each still goes through `launch_elevated` with its own prompt, as above, and a launch with a wrapping companion asks for no broker.

[12-11-2026] (23:45:00) The GM panel row's switch works now that autopatch serves the panel (`008`, item 7): see `004`, "GM panel download".
