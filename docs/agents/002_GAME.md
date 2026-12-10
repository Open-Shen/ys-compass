# Human - Game management

- Allow users to manage which game version they have installed, including upgrading and installing preload patches
- Have the features of the native HoYoPlay launcher, including animated backgrounds
- The launcher is **game first**. This means it should be able to launch the game vanilla, without any modifications

If the game's patch does not match the client's installed version, the launcher should offer a path to install a downgraded version. If the user does not want to downgrade (or install a second version), they can only play vanilla.

---

# Agent - Game management

An install is one game folder plus what Compass knows about it. Everything here works with Open
Shen switched off; `004` layers on top. Phases 1, 3 and part of 7.

## Regions

Every HoYoPlay endpoint is `<host>/hyp/hyp-connect/api/<endpoint>?launcher_id=<id>&language=<lang>`,
filtered by `game_id` (or `game_ids[]`) where it applies. Verified 12-09-2026:

| Region | Host | `launcher_id` | `game_id` | Biz | Executable |
|---|---|---|---|---|---|
| Global | `sg-hyp-api.hoyoverse.com` | `VYTpXlbWo8` | `gopR6Cufr3` | `hk4e_global` | `GenshinImpact.exe` |
| CN | `hyp-api.mihoyo.com` | `jGHBHlcOq1` | `1Z8W5NHUQb` | `hk4e_cn` | `YuanShen.exe` |
| Bilibili | `hyp-api.mihoyo.com` | `umfgRO5gh5` | `T2S0Gz4Dr2` | `hk4e_cn` | `YuanShen.exe` |

These are constants in `compass-core::hyp`, as one `Region` enum with `const fn` accessors
(`rust.md`), never loose strings. Sophon for Global is `sg-public-api.hoyoverse.com` (`getBuild`,
GET) and `sg-downloader-api.hoyoverse.com` (`getPatchBuild`, POST). The CN and Bilibili Sophon
hosts weren't checked; read them out of a CN `getGameBranches` reply in phase 1 before writing
them down.

The endpoints Compass uses:

| Endpoint | What Compass takes from it |
|---|---|
| `getGames` | Icon and display name for the install switcher |
| `getAllGameBasicInfo` | Backgrounds: poster `background.url` (webp), `video.url` (webm), `theme.url` overlay (webp), the event `icon` and its link (`007`) |
| `getGameContent` | `banners`, `posts` (activity, announce, info), `social_media_list` (`007`) |
| `getGameBranches` | `main.tag` (the live version), `main.diff_tags` (versions that can patch), `categories` (game and voice packs), `pre_download` |
| `getGameConfigs` | Executable name, install folder name, `audio_pkg_scan_dir` |
| Sophon `getBuild` | Manifests and chunk URLs for one version (any `tag`) |
| Sophon `getPatchBuild` | hdiff manifests to go from a version in `diff_tags` to the live one, or to the preload |

Every response is parsed into typed structs at the boundary; the rest of the code never sees JSON.
`language` takes 15 codes (`007`, "Languages"); anything else falls back to English silently, so
the client only ever sends a code from that list.

## What an install knows

- The folder, the region and its executable, checked as `GenshinImpact.exe` with
  `GenshinImpact_Data` or `YuanShen.exe` with `YuanShen_Data` (the installer's rule, in
  `open-shen-install`). CN and Bilibili both use `YuanShen.exe`, so Compass tells them apart by
  the `channel`, `sub_channel` and `cps` fields in `config.ini`. Bilibili's SDK files are in its
  manifest, so a repair keeps them.
- The installed version: `game_version` in the folder's `config.ini`, which HoYoPlay writes and
  Compass writes after every job, keeping every key it doesn't own. An install with no
  `config.ini` is offered a repair against the live version, which settles it.
- The voice packs: `<Data>/Persistent/audio_lang_14` holds one voice folder name per line
  (`Chinese`, `English(US)`, `Japanese`, `Korean`), which map to HoYoPlay's category codes
  `zh-cn`, `en-us`, `ja-jp` and `ko-kr`.
- The server mode, version hold, mods and launch options (`001`, "State and settings").

Existing installs are found with `open-shen-install`'s detection and adopted in place. On Windows
it looks, in order, at HoYoPlay's registry entries for all three regions, the legacy launcher's
Uninstall key, Epic, the Unity log, then a drive scan. On Linux it looks at Twintail, An Anime Game
Launcher, then Steam shortcuts; there's no drive scan on Linux.

## Jobs

All four go through fischl's `GameDownloader` with a `Sophon` module per manifest: one for the
game and one per voice pack. A job runs its manifests one after another under one progress
figure.

- **Install.** `getBuild` for the live tag; the user picks the folder and the voice packs;
  `download` each manifest.
- **Update.** When the installed version is in `diff_tags`, `getPatchBuild` and `patch` each
  manifest. When it isn't (too old to patch), the update becomes a repair against the live build,
  which only fetches what changed.
- **Preload.** When `getGameBranches` has a `pre_download`, `getPatchBuild` for it and `preload`.
  When the version goes live, Update runs `patch` with `preloaded = true`. fischl leaves the
  `.patching` folder behind after a preloaded patch; Compass deletes it once the patch succeeds.
- **Repair.** One job over the game and every installed voice pack, sharing one `keep_files` set,
  then one prune at the end. fischl's repair with no shared set deletes every file outside its own
  manifest, so repairing the game alone would delete the voice packs.

Before a job starts, Compass checks three things and refuses with the reason when one fails:

- The game isn't running (fischl's `is_process_running`). The Astrolabe swap (`004`) and mod
  placement (`006`) make the same check.
- The volume has room for what the job writes: install, update and preload staging, repair, and
  the copy for an older version all check, not only install.
- Compass can write the folder. HoYoPlay's default is under `C:\Program Files\HoYoPlay\games`,
  which a normal user process can't write. Compass then offers to move the install to a writable
  folder, or to run the file work through an elevated copy of itself:
  `ys-compass --elevated-job <id>`, started with `runas`, runs that one job and exits. The elevated
  helper is phase 1 work.

Repair, move and uninstall also refuse unless the folder directly holds the game executable and its
`_Data` folder, and they refuse a drive root or the home folder outright, since a prune or an
uninstall pointed at the wrong folder deletes whatever is in it.

Before any job touches the folder, Compass puts the game back the way the manifests expect: the
original `Astrolabe.dll` restored and the patch removed (`004`), and every placed mod file removed
(`006`; mods are only in the folder during a launch). fischl's `keep_files` matches whole relative
file paths, so a folder entry such as `mods/` protects nothing. Compass adds each file it owns by
path (`config.ini`, the patch's `config.toml`), every file under `ScreenShot/`, and any files the
user marked to keep.

Uninstall deletes the files in the install's manifests plus Compass's own files, then removes the
folder only if it's empty, so screenshots and anything else the user put there survive. The
confirmation names the folder and says that. Move renames when the target is on the same volume,
and copies then deletes otherwise.

## Versions (phase 3)

A version hold stops Compass from offering updates for that install; the play button still plays.

The client patch supports exactly one game version (7.2 today). When an install's mode needs the
patch and the versions differ, Play opens a dialog with three ways out:

1. **Install an older version as a new install.** Copy the current install into a new folder,
   then repair the copy against `getBuild` for the patch's version. The repair fetches only the
   files that differ, and the official install stays untouched. The copy is a reflink where the
   file system has them (Btrfs, XFS, ReFS) and a full copy elsewhere, through `reflink-copy`.
   Hard links are out: fischl's repair seeks into an existing file and writes the fixed chunks in
   place (`games/sophon.rs`, `assemble_all`), which would change the official install too. When
   the disk can't hold a full copy, the dialog offers a fresh download of the older version
   instead.
2. **Change this install to the older version.** The same repair, in place. The dialog says the
   install will need an update before official servers accept it again.
3. **Play on official servers.** Switches the install's mode to Official and plays.

Old builds stay on the CDN: `getBuild` with `tag=6.0.0` returned a manifest whose manifest file
and chunks still downloaded on 12-09-2026. Nothing promises they'll stay; a 404 on an old chunk
fails the job with that reason instead of retrying forever.

Compass needs to know which game version a client patch release supports without downloading it.
That's an addition to the autopatch client manifest (`008`, item 4).

## Launching on official servers

- Windows: `GenshinImpact.exe` asks for administrator rights, so Compass starts it with
  `ShellExecuteW` and the `runas` verb, with the install's arguments. Compass itself stays a
  normal user process.
- Linux: `003`.

Compass watches for the game's process by name (fischl's `is_process_running` and
`wait_for_process`), shows Running on the play button while it's up, and adds the session to the
install's play time when it exits.

## Game settings (phase 7)

Genshin keeps its settings as a UTF-8 JSON blob in the registry value `GENERAL_DATA_h2389025596`
under `HKCU\Software\miHoYo\Genshin Impact` (Global; the CN key name is to be confirmed). On Linux
the same value lives in the prefix's `user.reg`. The page edits only what's safe outside the game:
text language (15 values), voice language (4 values), and the window mode and resolution. Graphics
settings stay in the game.

## Tests

Unit tests (`compass-core`):

- each endpoint's reply decodes from a saved response under `tests/fixtures/hyp/`, one per region;
- build selection: the manifests picked for a set of categories and installed voice packs;
- the update decision: patch when the version is in `diff_tags`, repair otherwise, nothing when
  current or held;
- `config.ini` and `audio_lang_14` read and write round trips;
- version ordering (`7.10.0` after `7.2.0`);
- the `keep_files` set for a repair includes every voice pack, Compass's own files by path and
  every file under `ScreenShot/`;
- the folder guard refuses a drive root, the home folder and a folder without the executable and
  its `_Data` folder.

In-app checks, each on Windows and Linux: fresh install with one voice pack; update from the
previous version; preload then update; repair after deleting a file and after adding a stray one;
adopting a HoYoPlay install; install an older version as a new install; launching on official
servers.

## Limits

The plan assumes fischl v2's public API stays as it is in the copy reviewed on 12-09-2026
(`GameDownloader`, `Sophon`, `Progress`, `cancel_token`). It's unreleased, so Compass vendors it
(`001`, "Dependencies") and expects to adapt when it ships. It also ships with no tests and builds
every game module, so a broken fix upstream reaches Compass silently unless the in-app checks catch
it.