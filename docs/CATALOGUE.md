# Catalogue

Every feature of YS Compass, with the in-app checks that prove it works against the real world.
Nothing is built yet, so the areas below hold no features.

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
  - [ ] **In-app (Linux):** GE-Proton10-26, whose manifest asks for sniper, starts the game through
    the runtime's `_v2-entry-point`.
  - [ ] **In-app (Linux):** GE-Proton 11, whose manifest asks for steamrt4, starts the game with
    `proton` run on the host.
  - [ ] **In-app (Linux):** the game starts under system Wine.
- [ ] **LINUX-3** Launch wrappers: gamemode, gamescope, MangoHud and a `%command%` template.
  - [ ] **In-app (Linux):** with gamemode on, `gamemoded` reports the game as registered.
  - [ ] **In-app (Linux):** with gamescope on and `-W 1280 -H 720`, the game opens in a 1280x720
    gamescope window.
  - [ ] **In-app (Linux):** with MangoHud on, its overlay shows in game.
  - [ ] **In-app (Linux):** a template `env FOO=1 %command%` starts the game.

### OS: Open Shen modes, server, terminal

### NET: network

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
