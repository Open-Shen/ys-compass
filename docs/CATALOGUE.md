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

- [x] **APP-1** Window: Kit title bar with the page tabs, the install switcher and the focus pane.
  - [x] **In-app (Linux):** start with no `compass.toml`; the window opens at 80 by 45 rem in dark
    mode, showing "Add an install" with Detect installs and Download disabled.
  - [x] **In-app (Linux):** shrink the window to its 60 by 36 rem minimum; the switcher folds to a
    3.5 rem icon rail and nothing is clipped.
  - [x] **In-app (Linux):** with an install added to `compass.toml` by hand, the page tabs appear,
    Home shows the news and play panels, and Ctrl+1 selects the install.
  - [x] **In-app (Linux):** with no installs, the switcher shows "Add an install…" and "Detect
    installs", both disabled.
  - [ ] **In-app (Windows):** start with no `compass.toml`; the window opens at 80 by 45 rem in
    dark mode with Kit's caption buttons, showing "Add an install" with Detect installs and
    Download disabled.
  - [ ] **In-app (Windows):** shrink the window to its 60 by 36 rem minimum; the switcher folds to
    a 3.5 rem icon rail and nothing is clipped.
  - [ ] **In-app (Windows):** with an install added to `compass.toml` by hand, the page tabs
    appear, Home shows the news and play panels, and Ctrl+1 selects the install.
- [x] **APP-2** Single instance: a second launch raises the running window and exits.
  - [ ] **In-app (Linux):** with Compass running, start it again; the second process exits and
    the first window is raised or marked urgent.
  - [ ] **In-app (Windows):** same.
  - [x] **In-app (Linux):** start a second Compass while the first is still starting; it waits
    for the socket, the first logs "a second launch asked for the window", and the second exits 0.
- [x] **APP-3** Launcher settings: `Ctrl+,` or the gear opens grouped rows that save as they change.
  - [ ] **In-app (Linux):** change each row; `compass.toml` changes after each one, and the window
    follows the theme, high contrast and language at once.
  - [ ] **In-app (Linux):** Open folder opens the data folder in the file manager.
  - [ ] **In-app (Linux):** with "When the window closes" set to Minimize, the close button
    minimizes instead of quitting.
  - [x] **In-app (Linux):** type `12a` in the speed limit and Tab away; the field shows "Enter a
    whole number, or leave it empty for no limit" in red and `compass.toml` keeps the old limit.
    `2500` then Enter, or Escape, saves it.
  - [x] **In-app (Linux):** Ctrl+Q quits, with or without the settings dialog open, and so does
    "Quit YS Compass" at the foot of launcher settings.
  - [ ] **In-app (Windows):** same.
  - [x] **In-app (Linux):** with the data folder read-only, toggle High contrast; the theme
    follows and a "Couldn't save settings" notification appears.
- [x] **APP-4** Data folder: `ys-compass-data` beside the binary with a `portable` file, otherwise
  the platform folder.
  - [ ] **In-app (Windows):** with `portable` beside the exe, the data folder is created beside it;
    without, it's `%LOCALAPPDATA%\ys-compass`.
  - [x] **In-app (Linux):** without the marker, the data folder is `$XDG_DATA_HOME/ys-compass`.
  - [x] **In-app (Linux):** a `compass.toml` that won't parse is renamed
    `compass.toml.broken-<unix time>` and Compass starts on defaults; one it can't read (a folder
    in its place) stops startup with the reason on stderr and stays where it is.
  - [ ] **In-app (Windows):** same, with the reason in a message box instead of on stderr.
- [x] **APP-5** Locales: the first start picks the system language; the seven non-Latin languages
  switch the UI face to the system font.
  - [x] **In-app (Linux):** pick 日本語; the window redraws in the system face and the language
    list still draws every native name.

### GAME: installs and jobs

### LINUX: runners and launching

### OS: Open Shen modes, server, terminal

### NET: network

### MOD: mods

### UI: Home and the other screens
