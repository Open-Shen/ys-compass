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
GET) and `sg-downloader-api.hoyoverse.com` (`getPatchBuild`, POST). CN and Bilibili use
`api-takumi.mihoyo.com` (`getBuild`) and `downloader-api.mihoyo.com` (`getPatchBuild`); both CN
hosts answer both calls, checked live on 12-09-2026 with the CN `package_id` and `password` from
`getGameBranches` (the reply doesn't name a host). Every Sophon call takes `branch`, `package_id`
and `password` from the branch, plus `tag` for an older build. CN chunks come from
`autopatchcn.yuanshen.com`, Global from `autopatchhk.yuanshen.com`.

Bilibili's `getBuild` returns the same build and manifest ids as CN's: its Sophon files are the
CN files.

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
  the `channel`, `sub_channel` and `cps` fields in `config.ini` (`cps=bilibili` or `channel=14`
  is Bilibili). Bilibili's SDK files are **not** in its Sophon manifest (above); HoYoPlay fetches
  them as a zip from `getGameChannelSDKs` and lists them in `sdk_pkg_version`. A repair leaves
  them alone, as it does every file no manifest lists. Installing the SDK on a fresh Bilibili
  install isn't built yet.
- The installed version: `game_version` in the folder's `config.ini`, which HoYoPlay writes and
  Compass writes after every job, keeping every key it doesn't own. With no `game_version` there
  (an install made by another launcher, seen with Twintail) and no job unfinished (no
  `.compass_patching`, no fischl job folder but a finished preload's `.patching`),
  `installed_version` reads the executable's release tag (`OSRELWin7.2.0` Global;
  `CNRELWin<x.y.z>` CN and Bilibili, unconfirmed) in 1 MiB chunks, takes it when every tag
  agrees, and writes only `game_version` to `config.ini`, so the scan runs once. No channel keys:
  with no `config.ini` a Bilibili folder reads as CN. A scan that finds nothing or can't write is
  remembered for the session until the executable's size or mtime changes, and a read error
  counts as no tag. Launch backup folders are named from `config.ini` alone. Known limit: an
  install another launcher left mid-update, with the new executable in place, reads as the new
  version; Repair settles it. Unit tests cover the tag matcher, the write-back and the skips;
  adopting such an install is an in-app check. With no tag either, the install is offered a
  repair against the live version.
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
- **Preload.** When `getGameBranches` has a `pre_download` and the install is on the live
  version, `getPatchBuild` for it and `preload`. An install behind live is told to update first.
  When the version goes live, Update runs `patch` with `preloaded = true` for the manifests the
  preload covered, and Compass deletes `.patching` afterwards (see "Game core" below).
- **Repair.** One job over the game and every installed voice pack. It verifies and fixes the
  manifests' files and deletes nothing else (see "Game core" below).

Before a job starts, Compass checks three things and refuses with the reason when one fails:

- The game isn't running (fischl's `is_process_running`). The Astrolabe swap (`004`) and mod
  placement (`006`) make the same check.
- The volume has room for what the job writes: install, update and preload staging, repair, and
  the copy for an older version all check, not only install.
- Compass can write the folder. HoYoPlay's default is under `C:\Program Files\HoYoPlay\games`,
  which a normal user process can't write. Compass then offers to move the install to a writable
  folder, or to run the file work through an elevated copy of itself:
  `ys-compass --elevated-job <id>`, started with `runas`, runs that one job and exits. The core
  writes and removes a probe file in the folder before every job and refuses with
  `GameError::NotWritable`; the elevated helper is deferred to the app phase.

Repair, move and uninstall also refuse unless the folder directly holds the game executable and its
`_Data` folder, and they refuse a drive root, the home folder or a folder holding it outright,
since an uninstall pointed at the wrong folder deletes whatever is in it.

Before any job touches the folder, Compass puts the game back the way the manifests expect: the
original `Astrolabe.dll` restored and the patch removed (`004`), and every placed mod file removed
(`006`; mods are only in the folder during a launch). The app runs both before `JobSlot::run`;
`jobs` doesn't call into `openshen` or `mods`.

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

Compass watches for the game's process by name (fischl's `is_process_running`, polled once a
second by `watch_game`), shows Running on the play button while it's up, and adds the session to
the install's play time when it exits. Play is disabled while `Jobs::is_busy` reports a job on
that install; the app enforces it, since `jobs` can't see a launch.

## Game settings (phase 7)

Genshin keeps its settings as a UTF-8 JSON blob in the registry value `GENERAL_DATA_h2389025596`
under `HKCU\Software\miHoYo\Genshin Impact` (Global; the CN key name is to be confirmed). On Linux
the same value lives in the prefix's `user.reg`. The page edits only what's safe outside the game:
text language (15 values), voice language (4 values), and the window mode and resolution. Graphics
settings stay in the game.

[12-10-2026] Design for branch `feat/app-game-settings`, beyond the paragraph above.

Where the values are, read from a real prefix on 12-10-2026:

| Setting | Value | Encoding |
|---|---|---|
| Text language | `GENERAL_DATA_h2389025596`, key `deviceLanguageType` | binary: the JSON's UTF-8 bytes, then a NUL |
| Voice language | the same blob, key `deviceVoiceLanguageType` | as above |
| Window mode | `Screenmanager Is Fullscreen mode_h3981298716` | dword, `1` fullscreen, `0` windowed |
| Resolution | `Screenmanager Resolution Width_h182942802`, `..._Height_h2627697771` | dwords |

The key is `Software\miHoYo\Genshin Impact` for Global and `Software\miHoYo\原神` for CN and
Bilibili (unconfirmed; GAME-11 checks it). Text languages number 1 to 15 in the game's menu order
(English, Simplified Chinese, Traditional Chinese, French, German, Spanish, Portuguese, Russian,
Japanese, Korean, Thai, Vietnamese, Indonesian, Turkish, Italian), voices 0 to 3 (Chinese,
English, Japanese, Korean). Only English (1 and 1) is confirmed from a real prefix; the rest is an
in-app check.

`compass-core::game`:

- `GameSettings { text_language: Option<Language>, voice_language: Option<VoicePack>,
  window_mode: Option<WindowMode>, resolution: Option<Resolution> }`. `None` is a value that's
  missing or that Compass can't read; it's shown as unknown and never written back.
- `Install::read_settings(wine_prefix: Option<&Path>) -> Result<GameSettings, GameError>`: the
  registry on Windows, `<prefix>/pfx/user.reg` when a prefix is given. No key, or no
  `user.reg`, is `GameError::NoSettings` (the game hasn't run yet).
- `Install::write_settings(wine_prefix, change: &GameSettings)` writes only the fields that are
  `Some`. It refuses with `GameError::GameRunning` while `Install::is_running`, and on Linux with
  `GameError::WineserverRunning` while a `wineserver` of this user has `WINEPREFIX=<prefix>/pfx`
  (it rewrites `user.reg` from memory when it saves). Both are checked again right before the
  file is replaced. A missing `GENERAL_DATA` is `GameError::NoSettings`. A language change
  edits the blob's text in place (`"deviceLanguageType":1` -> `:9`), so every other byte stays as
  the game wrote it; a blob that isn't JSON, or whose key isn't one plain integer, refuses with
  `GameError::SettingsUnreadable` instead of being rebuilt.
- `user.reg` is edited as text. Value names match without case and the last duplicate wins, as
  in Wine. Only the changed value's lines are replaced (binary values wrapped
  the way Wine wraps them, so an unchanged blob round-trips byte for byte), a missing dword is
  added at the end of the key, and the file is written through a temporary file and a rename.
  Nothing else in the file moves.

Unit tests: the value table above against a saved `user.reg` (`tests/fixtures/game/user.reg`, the
Genshin key of a real prefix with the SDK and account values left out, plus one SDK protocol value
kept exactly as Wine wrote it for the byte-for-byte round trip); the `WINEPREFIX` matcher on a
`/proc/<pid>/environ` buffer; a language, window and
resolution change round trip that leaves every other line alone; the blob refusals; a missing key.
Writing to the real registry and a real prefix, and the game honouring the values, are in-app
checks (GAME-11).

`compass-app::ui::game_settings::GameSettingsPage`, rebuilt with Home when the install changes,
works out the prefix from the current launch options at each read and write, and reads again when
the game stops:
the page title, then one `Select` per setting, each saved as it's picked (like the launch
options), with the current value selected or an "Unknown, kept as it is" placeholder. Resolutions
are a fixed 16:9 and 21:9 list plus the current one when it isn't in it. States: reading; "Start
the game once" for `NoSettings`, with Retry; the error with Retry; and every control disabled with
the reason while the game runs, or with a saving status while a write is in flight. A failed write shows its reason under the controls.

Not built: a custom resolution typed in by hand, exclusive fullscreen or borderless (launch
arguments, not registry values), and telling the user a voice language's pack isn't installed.

## Tests

Unit tests (`compass-core`):

- each endpoint's reply decodes from a saved response under `tests/fixtures/hyp/`, one per region;
- build selection: the manifests picked for a set of categories and installed voice packs;
- the update decision: patch when the version is in `diff_tags`, repair otherwise, nothing when
  current or held;
- `config.ini` and `audio_lang_14` read and write round trips;
- version ordering (`7.10.0` after `7.2.0`);
- the folder guard refuses a drive root, the home folder and a folder without the executable and
  its `_Data` folder.

In-app checks, each on Windows and Linux: fresh install with one voice pack; update from the
previous version; preload then update; repair after deleting a file, and after adding a stray
file, which survives; adopting a HoYoPlay install; install an older version as a new install;
launching on official servers.

## Game core in `compass-core` (phase 1 design)

The parts below the UI, built on branch `feat/game-core`. Paths are `compass-core::<module>`.

- `hyp`: `Region` (`host`, `launcher_id`, `game_id`, `biz`, `executable`, `data_folder`,
  `sophon_build_host`, `sophon_patch_host`), `Language` (the 15 codes), `HypClient` over one
  shared `reqwest::Client` with one method per endpoint. Each method returns the region's own entry
  (`getGames` lists every game), found by id and decoded alone, so a malformed sibling entry can't
  fail the reply. A `diff_tags` entry that isn't a version is skipped with a warning. Sophon sizes
  arrive as strings and decode to `u64`.
- `game`: `Version` (ordered by number, decodes from the API's tags), `VoicePack` (4 packs,
  folder name and category code), `Install` (folder plus region, guarded; reads and writes
  `config.ini` and `audio_lang_14`), `update_plan`, `select_manifests`, `check_space`,
  `LaunchSpec`, `launch_elevated` (Windows) and the process watch. `Region`, `Version` and
  `VoicePack` serialize as `global`/`cn`/`bilibili`, `7.2.0` and the category code (`en-us`), so
  settings can store them.
- `jobs`: `Jobs::claim(&Install)` returns a `JobSlot` that frees the folder in `Drop`;
  `JobSlot::run(self, &HypClient, Job, &watch::Sender<JobProgress>, cancel)` runs one job and
  frees the slot when it returns. `Jobs::is_busy(&Install)` lets launching refuse while a job
  runs. Jobs are keyed by the install's canonical folder: settings has no install id yet, and the
  folder is what two jobs must not share. Folder reads and writes run on tokio's blocking pool.

Decisions beyond the sections above:

- `config.ini` is edited line by line: the BOM, `CRLF` endings, key order and every other key
  stay as they were. A fresh install seeds `channel`, `cps` and `sub_channel` for its region
  (Global `1`/`hoyoverse`/`0`, CN `1`/`mihoyo`/`1`, Bilibili `14`/`bilibili`/`0`) so the region
  reads back.
- The game folder check (executable plus its `_Data` folder) is `open-shen-install`'s
  `paths::game_data_dir`. Its region detection is private to `detect` and only tells Global from
  China, so Compass keeps the `config.ini` read that tells CN from Bilibili.
- Links in the game folder are followed where that's safe (see "Links" below). The folder guard
  also refuses any folder that holds the home folder.
- A repair never deletes a file no manifest lists. Every manifest's run gets the same empty
  `keep_files` set, since fischl prunes everything outside its own manifest without one, and
  Compass doesn't prune afterwards. `dxvk.conf`, ReShade presets, `<Data>/Persistent/`,
  `sdk_pkg_version` and the files it names, and HoYoPlay's separately installed editor
  (`BeyondAssets/`, `beyond_pkg_version`) all survive. So do files an older build had and the
  live one dropped: an update that falls back to a repair leaves them behind, a known cost in
  disk space only.
- The installed voice packs are the ones `audio_lang_14` names plus any whose
  `<Data>/StreamingAssets/AudioAssets/<folder>` exists and isn't empty, so a repair still fixes a
  pack the list forgot.
- Apply-preloaded is Update's patch path: a successful Preload writes the target tag, the
  source version and its manifests' ids to `.patching/compass_preload`. Update patches a
  manifest with `preloaded = true` only when that file names the live tag, the installed version
  and the manifest's id (a republished manifest gets a new id), and patches those first, since
  fischl deletes `.patching` after any patch that isn't preloaded. Every other manifest downloads
  its diff as usual. Compass deletes `.patching` once the whole update succeeds. A preloaded
  manifest that fails isn't retried without the preload: fischl has already moved the files it
  could patch, so the next Update resumes the preloaded patch instead.
- A patch writes `.compass_patching` at the folder root before it starts, holding the target
  tag, the source version and the id of each manifest it has finished, and removes it after
  `config.ini` has the new version. While it exists the installed version reads as unknown. A
  stopped patch, cancelled or failed, leaves it as it is, so the next Update patches only the
  unfinished manifests when the marker's source is still `config.ini`'s version and its tag is
  still live or the preload's. A rerun counts a file the game already holds at the target md5 as
  done (`vendor/fischl`, `008` item 34), so a failure after fischl moved some files resumes too.
  Any mismatch makes the next Update repair. A repair writes an empty marker before it starts, since
  it overwrites files in place, and once it succeeds removes the marker and `.patching`, unless
  `.patching` holds a finished preload newer than the repaired build. An install writes one
  too, removed once `config.ini` has the version, so an install stopped after the game's
  manifest (the executable in place, a voice pack missing) still repairs.
- An installed version newer than the live tag is up to date: an update never downgrades.
- Space needed: install, the selected manifests' uncompressed size; update, twice the diff size
  (blobs plus staged files), or a manifest's full uncompressed size from `getBuild` when the
  patch build has no stats for the installed version; preload, the diff size; apply-preloaded,
  the diff size; repair, the uncompressed size less what the folder already holds, not counting
  fischl's staging folders, `ScreenShot/` or `BeyondAssets/`; an update that falls back to a
  repair, the full uncompressed size, since an older version's files mostly change. Compass can't
  count only the listed files: fischl keeps its manifest decoder private. A volume that reports
  no size isn't blocked.
- Voice packs missing from a build fail the job instead of being skipped.
- Deleting an install (`Jobs::delete`) refuses a folder that isn't a game folder, a busy one
  and a running game. Links follow "Links" below.
  It holds the job slot, writes the patching marker first so an interrupted delete reads as
  needing a repair, removes only the game's own top-level entries, then the folder if nothing
  else is left. The game's entries (`split_entries`) are the executable, the data folder,
  `config.ini`, `ScreenShot/`, `BeyondAssets/`, fischl's staging folders, Compass's marker, every
  `*pkg_version` file and the first path part of every `remoteName` they list, compared without
  case. Everything else stays and is listed to the user.
- A fresh install refuses a folder holding anything but the region's own entries, so a download
  never mixes into another folder's files (`GameError::NotEmpty`).
- A process belongs to an install when its name or first argument ends with the install's
  executable name and its executable path or first argument resolves inside the install's
  canonical folder. On Linux a Wine path (`z:\mnt\games\GenshinImpact.exe`, or Proton's mixed
  `z:\/mnt/games/...`) loses its drive and takes `/`. A process whose path Compass can't read
  (an elevated game on Windows) counts by name alone. The game watch and the job refusal share
  this matcher, so two installs never block or credit each other.

### Links (12-11-2026)

Users link parts of a game folder elsewhere: the data folder or `Persistent` moved to another
drive and linked back, a tool's folder linked in beside the game, or the whole game folder a link.
Compass follows these instead of refusing them, except where a job would then write or delete
somewhere it mustn't. What each writer does with a link, from fischl and Compass:

| Writer | How it writes | A file link | A folder link on the path |
|---|---|---|---|
| Repair (`sophon.rs:371`, `assemble_all` at `:57`) | In place: `create_dir_all`, `open(create, write)`, `set_len`, seek and write each chunk (`:120-143`) | Written through into its target; a retry after a bad checksum deletes the link and writes a plain file there (`:111`) | Followed |
| Install (`sophon.rs:233`) and Update's patch (`:239`) | Into `<folder>/.downloading` or `.patching/staging`, then `move_all` renames each file over the game's (`context.rs:96-137`, `files.rs:104-127`, not strict) | Replaced by the new file; the target is left stale | Followed, but the rename fails with a cross-device error when the target is on another drive, with no copy fallback |
| Update's deletes (`sophon.rs:356-364`) | `FileManager` in strict mode | Removes the link only (`files.rs:164`) | Refused: `create_dir` returns `FischlError::Link` for a link on the parent path (`files.rs:73`), which fails the update |
| Preload (`sophon.rs:376`) | Only into `.patching` | Untouched | Untouched |
| Staging cleanup (`context.rs:76-94`) | Strict `FileManager::remove` | Removes the link only | Errors with "not a directory" when a staging folder itself is a link |
| fischl's prune | Never runs: Compass always passes `keep_files` (`context.rs:102-108`) | | |
| `Install::delete` (`install.rs`, `remove_tree`, `remove_listed`) | Each game entry removed file by file, stopping at a mount point | Removes the link only | Removes the link only; behind a followed link only the listed files go (below). A link is removed through `remove_entry`, on Windows through `remove_dir` for a folder link or junction, since `remove_file` can't delete one |
| `config.ini`, `audio_lang_14` (`write_replacing`) | Temporary file beside it, renamed over; a link at the temporary file's name is removed first (`write_unlinked`) | Replaced | Followed; the temporary file is in the same folder, so no cross-drive rename |
| Mod placement (`mods/placement.rs` `place`) | `create_dir_all`, then a temporary file beside the target renamed over | Refused: an existing target is `Occupied` | Followed, with no check of its own (`inside` is lexical) |
| Patch swap (`open-shen-install` `astrolabe::patch_game`, `restore_game`) | Temporary file beside the target renamed over, with a copy fallback across drives | Replaced | Refused: `refuse_outside_game` (`astrolabe.rs:76-87`) fails with `OutsideGame` when `Plugins` resolves outside the game folder, so a linked data folder fails every swap and every restore (`008`, item 23) |

Compass has no move job; Change Game Location only re-points the record.

The rule, applied by one walk in `install.rs` before every job and before a launch places files:

- **Written paths.** A job writes the files the folder's `*pkg_version` lists name, the folders
  above them, the lists themselves and fischl's staging folders. A list that's missing or a link
  isn't read: without the game's `pkg_version` every top-level file counts (told from a folder
  through a link, so a file link there is refused like a listed one, a tool's too) and so does
  everything under the data folder but `Persistent`; without a voice pack's list, everything
  under its folder in `AudioAssets` counts. A fresh install adds `Persistent/audio_lang_14`. A
  launch writes each mod copy's target and the folders above it. The walk only goes down
  written folders, so a link anywhere else (a tool folder beside the game, `ScreenShot` linked to
  Pictures, a linked `Persistent` once the list exists, a broken link in a cache folder) is
  ignored with everything under it, and nothing else is read.
- **Refused as a link** (`GameError::Link`, `job.error_link`): a link at a path written whole.
  That is a listed file (a dll linked to the user's own build: a repair would write the official
  bytes into the user's file, an install would replace the link), a staging folder (fischl's
  cleanup can't remove through one), a mod target, and a written folder whose link leads to a
  file. Only folder links are followed.
- **Followed:** a folder link at a written folder, as long as its target passes all of these, in
  this order, else the job is refused naming the link:
  - it resolves (`fs::canonicalize`); a missing target or a loop of links is
    `GameError::LinkUnreachable`; any other failure (a Windows ACL) is `GameError::Io` with its
    cause;
  - it neither holds nor sits inside the game folder or another followed link's target, so a
    link back into the game, a link above it and two links to one folder are
    `GameError::LinkOverlaps`;
  - it neither is, holds nor sits inside another listed install's canonical folder, the
    canonical `GenshinImpact_Data` or `YuanShen_Data` under it, or the target of any link on
    that install's own written paths, so a link into another install, detected or only listed
    (mid-install, no executable yet), and a folder two listed installs link to at any depth are
    `GameError::Shared` (`job.error_shared`). YS Compass's own test copies are symlink farms into
    another install, and a repair through them would rewrite that install. The other installs
    are read once per job, launch or dialog, and only once a link is followed, each on its own
    thread; one that hasn't answered within 2 seconds (an offline network drive) is skipped with
    a debug line, so a launch never waits on it;
  - it doesn't sit inside a game folder (`paths::game_data_dir` on the target and each folder
    above it), so a link into an unlisted install is `GameError::LinkIntoGame`;
  - it isn't a drive root or a folder holding the home folder (`refuse_reserved`,
    `GameError::RefusedFolder` naming the target);
  - on Linux, it isn't read-only by its permissions (`GameError::NotWritable` naming the
    target). Windows skips this: a folder's read-only attribute is Explorer's customization flag.
    No probe file is written into a target, so an ACL or an owner that denies writing shows as
    the job's own write error instead.
  The walk goes on inside each followed folder, still only down written paths.
- **Jobs with a followed link write in place.** fischl's moves can't cross drives and its
  deletes refuse links, so Update repairs against the live build instead of patching (a preload
  is wasted; the repair verifies every file and downloads whole files), and Install runs
  fischl's repair into the folder instead of its download, with the same empty `keep_files` so
  nothing is pruned. `update_step` makes the choice. `build_space` then checks the game folder's
  own drive per file (`Install::drive_share`): the listed sizes of the files not under a followed
  link, plus any growth of the new build over the lists, less what the folder's own files take
  now, plus fischl's chunk staging (`.repairing`, the smaller of the compressed download and
  what isn't on disk yet). A list line without a `fileSize` makes it require everything missing.
  The link targets' drives aren't checked: fischl fails a write that runs out of room, and the
  next repair fixes the file it grew.
- **A linked game folder:** `Install::open` resolves the folder, so every job runs on the real
  one.
- **Delete asks.** With Delete Game Folder ticked, the uninstall dialog lists each linked
  location: the listed folder's target when the folder is itself a link, each followed link's
  target, and each mount point on a written path. It offers Delete Linked Game Files, off by
  default (`LinkedFiles`).
  - A mount point is a folder `statx` marks `STATX_ATTR_MOUNT_ROOT`, so a bind mount on the same
    drive counts; before Linux 5.8, a folder on another device than its parent. An unmounted
    btrfs subvolume has its own device but isn't a mount root, so it's deleted like any folder.
    Windows mounts volumes as reparse points, which are links.
  - A listed folder that is or holds another listed install's folder, data folder or link target
    is refused with the box on or off (`refuse_listed`); one that sits inside another listed
    install is deleted as before links were followed.
  - Off: every link is removed as a link and nothing behind a link or a mount point is touched;
    a mount point stays, and so does the game folder above it. The links aren't walked, so a
    symlink farm can be removed without touching the install it points into. A listed folder
    under a linked parent folder is refused (`refuse_linked_folder`), as before links were
    followed.
  - On: the walk (`Install::delete_links`) refuses the links a job would, except that a link
    written whole, a file link and a link shared with another listed install are only removed
    as links. Behind each followed link and mount point, deepest first, only the files the lists
    name go, then the folders that leaves empty, and the target itself once empty; anything else
    there (another install, the user's files) stays, and so does an emptied target that is
    busy (a mount) or whose parent the user can't write, with a debug line. A linked listed
    folder's real folder is deleted like any game folder, then the link once nothing is left in
    it.
  - Uninstall lists the links again when clicked; if they or the folder's real path differ from
    what the dialog shows, it deletes nothing, shows `job.error_links_changed` and the dialog
    lists the new ones.
  - A link beside the game and any link off the written paths (`ScreenShot`, `Persistent`) are
    only ever removed as links.
- **Compass's own files** (the patching marker, `.patching/compass_preload`, the temporary files
  of `write_replacing`, the write probe) replace a link at their name instead of writing through
  it.
- **Launches:** `stage` runs the walk over the mod targets' paths before it places anything, so a
  top-level `mods` link is checked like any followed link. A launch with the client patch refuses
  first when `<data>/Plugins` resolves outside the game folder (`LaunchFilesError::PatchThroughLink`),
  since the installer's swap would refuse it halfway. A plain Official launch with no mods
  touches no file and checks nothing. The checks run after `settle`, so a broken link never
  keeps the last launch's files from being put back.
- **Hard links:** a job that writes in place (any followed link) refuses first when a file on its
  written paths has more than one link (`GameError::HardLinked`, `job.error_hard_link`), since
  fischl's repair writes into the file and so into every copy, `cp -al` clones included. A staged
  job renames new files in, which breaks the link and leaves the other copy as it was. Windows
  isn't checked: std can't count a file's links there yet.
- **Windows:** `FileType::is_symlink` is true for symlinks and junctions alike, and
  `fs::canonicalize` resolves both, so the same rule covers them. The elevated broker
  (`compass-app/src/broker.rs`) keeps its own refusal of reparse points on the files it
  verifies and launches; those are security checks, not part of this rule, and stay as they are.
- `refuse_linked_folder` stays for the Wine prefix delete and for a game delete that keeps the
  linked files.
- **Not covered yet:** a folder with no file list deletes nothing behind its links when Delete
  Linked Game Files is on, and keeps `Persistent` and caches behind a link either way; a mount
  isn't checked against the other listed installs (`canonicalize` doesn't see a bind mount), so
  a job writes through one that shows another install's folder, and Delete Linked Game Files
  deletes the listed files there; that Sophon installs write the `*pkg_version` lists hasn't
  been checked against a live install; `drive_share` reads the installed build's lists, so
  files a new build adds count only as growth; a mount point inside the game folder counts as
  on its drive.

Unit tests (`install.rs`, `jobs.rs`, Linux symlinks in temporary folders): a tool link beside the
game and a broken link off the written paths are ignored; a linked data folder is followed and
the links inside it on written paths too; a file link on a listed path and a linked staging folder
are refused; a link into another game folder is refused; a link into, above or onto the data
folder of another listed install is refused as shared, and only unlinked on delete, and so is a
folder another listed install links to deeper down; a linked file list, a link under a voice
folder without its list and a linked `Persistent` on a fresh install are checked; a top-level file
link with no file list is refused; a hard-linked written file is refused in place; a link back
into the game, above it and two links to one folder are refused; a broken link and a loop of
links on a written path are refused; a link to a folder holding the home folder is refused; a
read-only link target is refused and nothing is written into it; delete with linked files kept
removes every link and leaves the targets, and is refused under a linked parent folder; delete
with them deleted removes only the listed files behind a link and the folders that empties,
refuses a listed folder holding what another listed install uses but not one inside another,
goes on when an emptied target can't be removed, and stops when the links or the folder changed
since they were shown; on a tmpfs and a bind mount in a user namespace, a kept delete leaves the
mount and a deleting one takes only the listed files there (each asserts its body ran, and skips
only where the namespace is refused); a linked patching marker, staged preload and
temporary file are replaced; `update_step` picks a repair in place; `build_space` counts the
files off the links and the chunks in place; a launch refuses a `mods` link into another game
and a linked `Plugins`; the write probe never writes through a link.
On Windows, `remove_entry` removes a junction and leaves its target (compiled by the Windows
clippy run only). The rest is checked in-app (GAME-15).

Unit tests cover what "Tests" lists plus the process watch's state changes (paused time). Jobs,
launching and the process watch against the real game are in-app checks (GAME-1 to GAME-7 in
`docs/CATALOGUE.md`), which wait for the UI.

## Limits

The plan assumes fischl v2's public API stays as it is in the copy reviewed on 12-09-2026
(`GameDownloader`, `Sophon`, `Progress`, `cancel_token`). It's unreleased, so Compass vendors it
(`001`, "Dependencies") and expects to adapt when it ships. It also ships with no tests and builds
every game module, so a broken fix upstream reaches Compass silently unless the in-app checks catch
it.

[12-11-2026] Windows launches no longer use `runas` per launch for the game: it starts through the elevated broker (`004`, "Elevated broker"), with the install's environment variables, after one UAC prompt at Compass's startup, and only when its publisher signed it. Companions keep `launch_elevated` and a prompt each (`006`).

[12-13-2026] (02:28:49) Installing a preload early. Before this, a finished preload only waited in
`.patching` (with `compass_preload` naming its tag, source and manifest ids) until its version went
live; Update then patched with `preloaded = true`. Nothing let the user apply it before that.
Design:

- `Job::ApplyPreload`: refuses an install written through links (`GameError::Link`, the first
  followed link), then `early_source` (pure, tested) checks the install is on the live version,
  the preload patches from it, and `compass_preload` names the preload's tag and that source
  (`JobError::NotPreloaded` otherwise). It then reruns `preload`, which rehashes every staged blob
  and refetches only a broken one without touching the game's files, and finally `patch`es to the
  preload's branch. `config.ini` reads the preload's version and `.patching` is gone.
- `resumable` also matches the preload's tag, so a cancelled early install shows Resume and Update
  finishes it against the preload's branch (tested), instead of repairing back to live.
- Once the version is live, the install is up to date (`update_plan` never downgrades): nothing
  downloads.
- In between, Play on Official is blocked: `PlayState::Unreleased`, Start Game disabled and an
  info bar saying the game can't be played on official servers until the version is released
  (tested). Other server modes play as usual. Repair stays offered and rolls the install back to
  the live version.
- UI: Quick Settings' Game Installation group shows Install Preload only while a finished preload
  waits, the install is on the live version and isn't held (`early_preload`, tested). It opens
  Collapse's Error dialog with Cancel as the accent default; nothing changes for anyone who
  doesn't press it. A failed early install offers no Retry (`offers_retry`, tested), since
  Home's Resume button is the way back in.
- Known limits: a build HoYoverse reissues under the preload's tag isn't noticed once
  installed; Repair fixes it after the release.
- In-app only: the job against the real servers, the dialog and the blocked Start Game (GAME-17).

[12-13-2026] Resuming a failed patch. An early install on an ntfs3 game folder failed halfway
through fischl's move ("No such file or directory" on a staged file it had already moved), and
Compass then emptied the marker, so Update offered a full repair back to the live version.
Design:

- fischl (`vendor/fischl`, `008` item 34): `move_all` reads a folder's whole listing before
  renaming out of it, and a patch counts a file as done when patching fails but the game already
  holds it at the target md5.
- `Run::patch` keeps the marker's record on any failure, not only a cancel, so the main button
  reads Resume and Update picks the patch up (preloaded manifests stay preloaded). For a patch
  that keeps failing, Repair stays offered in Quick Settings and on the Game Repair page.
- No unit test: the bug needs an ntfs3 mount, and `patch` needs HoYoverse's servers. In-app only
  (GAME-17).
