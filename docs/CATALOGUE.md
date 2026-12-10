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

### OS: Open Shen modes, server, terminal

- [ ] **OS-1** Local server lifecycle: Compass writes `open-shen.toml`, waits for `/healthz`, and
  stops the server so every player is saved.
  - [ ] **In-app (Linux):** start the Local server; Play unlocks only after `/healthz` answers, and
    a hand-edited `open-shen.toml` survives the next start unchanged.
  - [ ] **In-app (Linux):** with text typed at the prompt, press Stop; the log shows
    `shutdown requested` and the server exits 0.
  - [ ] **In-app (Windows):** same Stop check under ConPTY, where only Ctrl+C is sent.
- [ ] **OS-2** Autopatch downloads: the server binary, resources and client patch are fetched and
  checked against the manifest's size and sha256.
  - [ ] **In-app (Linux):** download the latest server binary; a corrupted `.part` is deleted and
    the error names the hash mismatch.

### NET: network

- [ ] **NET-1** Router port mapping over UPnP: UDP game and TCP HTTP mapped, renewed, and removed
  on stop.
  - [ ] **In-app (Linux):** on a UPnP router, map both ports; the router lists them, and they are
    gone after Stop.
- [ ] **NET-2** Tunnel agents: frpc and playit downloaded into `<data>/bin/<tool>/<version>/` and
  checked before they run.
  - [ ] **In-app (Linux):** install frpc; it lands under `bin/frpc/<version>/` and runs
    `frpc --version`.

### MOD: mods

### UI: Home and the other screens
