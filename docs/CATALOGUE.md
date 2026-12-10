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

- [ ] **GAME-1** Install: downloads the live build and the chosen voice packs into a new folder.
  - [ ] **In-app (Windows):** install into an empty folder with English; progress counts manifests
    1 to 2, then `config.ini` reads the live `game_version` and `audio_lang_14` lists `English(US)`.
  - [ ] **In-app (Linux):** same into a scratch folder; cancel part way, rerun, and it resumes.
- [ ] **GAME-2** Update: patches from a version in `diff_tags`, repairs from anything older.
  - [ ] **In-app (Windows):** update a previous-version install; it patches and `game_version`
    reads the live version, with every other `config.ini` key unchanged.
  - [ ] **In-app (Linux):** same, on a scratch copy.
- [ ] **GAME-3** Preload: stages the next version, then Update applies it without downloading.
  - [ ] **In-app (Windows):** preload while `pre_download` is up; once live, Update patches
    without a download and `.patching` is gone afterwards.
  - [ ] **In-app (Linux):** same, on a scratch copy.
- [ ] **GAME-4** Repair: fixes the game and every installed voice pack, deleting nothing else.
  - [ ] **In-app (Windows):** delete a game file and add a `dxvk.conf` the manifests don't list;
    repair restores the first, and the `dxvk.conf`, `ScreenShot/`, `BeyondAssets/`, `config.ini`
    and the voice packs survive.
  - [ ] **In-app (Linux):** same, on a scratch copy.
- [ ] **GAME-5** Launch on official servers, with Running while the game is up.
  - [ ] **In-app (Windows):** press Play; the UAC prompt appears, the game starts, Running shows
    until it exits and the session's length is reported.
- [ ] **GAME-6** Every job refuses while the game is running.
  - [ ] **In-app (Windows):** with the game open, start a repair; it refuses with "the game is
    running" and touches nothing.
  - [ ] **In-app (Linux):** same, with the game running under its runner.

### LINUX: runners and launching

### OS: Open Shen modes, server, terminal

### NET: network

### MOD: mods

### UI: Home and the other screens
