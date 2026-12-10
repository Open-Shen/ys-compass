# YS Compass plan

YS Compass is a Genshin Impact launcher for Windows and Linux that also runs the Open Shen tools:
the client patch, a local server with its console, the network around it, and mods. It's built
with GPUI Kit, ships as one binary, and launches the game unmodified unless the user picks an Open
Shen mode. Nothing is built yet; this file is the entry point to the plan.

## Where to start

Read `docs/agents/000_ROADMAP.md` first. It holds the human's brief and answers word for word, the
decisions already made, and the phases with their checklists. Each workstream then has its own
plan file:

| File | Covers |
|---|---|
| [`001_ARCHITECTURE.md`](docs/agents/001_ARCHITECTURE.md) | Crates, threading, settings, data folder, build and release |
| [`002_GAME.md`](docs/agents/002_GAME.md) | HoYoPlay API, installs, updates, preloads, repairs, older versions, launching |
| [`003_LINUX.md`](docs/agents/003_LINUX.md) | Runners, prefixes, the Steam Linux Runtime, launch environment |
| [`004_OPEN_SHEN.md`](docs/agents/004_OPEN_SHEN.md) | Server modes, the client patch, the local server and its terminal, GM tools |
| [`005_NETWORK.md`](docs/agents/005_NETWORK.md) | Port mapping, tunnels, private networks |
| [`006_MODS.md`](docs/agents/006_MODS.md) | The mod library and how each kind loads |
| [`007_UI.md`](docs/agents/007_UI.md) | Screens, backgrounds, news, languages, accessibility |
| [`008_UPSTREAM.md`](docs/agents/008_UPSTREAM.md) | Changes other repositories owe Compass, and their status |

The look is in [`DESIGN.md`](DESIGN.md). How agents work here is in [`AGENTS.md`](AGENTS.md).

## Phases

0. Foundations: workspace, conventions, app shell, settings, locales.
1. The game on Windows: installs, updates, preloads, repairs, Home.
2. The game on Linux: runners, prefixes, Proton.
3. Versions: holding a version, installing an older one for the client patch.
4. Open Shen: the client patch, Hosted, Local server with its terminal, GM tools, Offline.
5. Network: port mapping, frp, playit, Tailscale and ZeroTier.
6. Mods.
7. The rest of HoYoPlay: all 15 languages, video backgrounds, game settings, the command palette,
   self-update.

Phase 2 starts once phase 1's install library is done. These steps wait on items in
[`008_UPSTREAM.md`](docs/agents/008_UPSTREAM.md): phase 1 starts with `open-shen-install` from the
installer (item 3); phase 3's version check needs item 4; Hosted and Local server need item 5, the
Local server's keys item 6 (or hand setup), GM tools item 7 and Offline item 9.
