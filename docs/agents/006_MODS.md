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
game isn't running (`is_process_running`), refusing with that reason if it is, and places the
enabled mods; after the game exits, and before any job (`002`), it removes them, with the placed
paths recorded in the install's entry first so a crash is cleaned up on the next start. A repair's
prune never meets a mod file, and an update never patches over one.

## Kinds

Each kind loads a different way, and the kind decides where it can run:

| Kind | How it loads | Official | Open Shen modes |
|---|---|---|---|
| Proxy DLL (ReShade as `dxgi.dll`, gi-dlss as `Astrolabe.dll`) | Placed in the game folder under the name the game loads; on Linux, also added to `WINEDLLOVERRIDES` as `<name>=n,b` | yes | yes, except a proxy of `Astrolabe.dll`, which the patch already is: those load by chainload instead |
| Chainload DLL (the GM panel, gi-dlss's main DLL) | Placed in `<game>/mods/` and listed in the patch's `chainload` | no | yes |
| Companion program (an fps unlocker, the XXMI loader) | Started beside the game: before it, after it, or wrapping it, per the mod; on Linux inside the same prefix through `<runner>/proton run` | yes | yes |

gi-dlss shows why the table needs both columns: on official servers it loads as the `Astrolabe.dll`
proxy, and in an Open Shen mode, where the patch holds that name, its DLL goes into `chainload`
instead. A mod that offers both declares both in its `mod.toml`, and Compass picks per mode.

A companion that starts the game itself, as an fps unlocker does, would break the process watch
and the swap order. So Compass always places files (the patch and the mods) before starting the
companion, and watches for the game's process by name whoever started it.

Two DLL mods claiming the same proxy name can't both load; enabling the second shows which one
holds the name.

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

## Tests

Unit tests: which files go where for each kind and mode (a plain function from the mod list and the
mode to placement steps); `WINEDLLOVERRIDES` merging; proxy name conflicts; cleanup of a recorded
placement after a crash. In-app checks: ReShade on official servers under Windows and Proton; gi-dlss
in both modes; an fps unlocker as a companion on Linux; the notice shows once per install.

## Limits

Whether HoYoverse's anti-cheat accepts a given proxy DLL changes with game versions, and Compass
can't test it on the user's behalf. Under Proton, a `dxgi.dll` or `d3d11.dll` proxy collides with
DXVK's own DLLs, so ReShade on Linux may need vkBasalt instead; the preset says so.
