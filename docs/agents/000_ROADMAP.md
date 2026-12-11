# Human - YS Compass brief

# YS Compass

YS (Yuan Shen) Compass is a play on the __MongoDB Compass__ tool. It is a user-friendly management app designed for managing the Genshin Impact game client, and the Open Shen surrounding tools.
## Objectives
- Use GPUI to create a responsive user interface
- Create a multi-platform application, such that it works on Linux and Windows (macOS isn't supported natively)
- Allow users to manage which game version they have installed, including upgrading and installing preload patches
- Allow users to manage the Open Shen server, including having an interactive console they can use to write directly to the stdin, while supporting Open Shen's TTY interface
- Allow users to manage the network-side of their Open Shen server, including port forwarding, UPNP, `frp`, `ngrok`, and other tunneling solutions
- Allow users to manage the client mods they have installed, including the Open Shen client patch & the Open Shen Tools GM user interface
- Have the features of the native HoYoPlay launcher, including animated backgrounds
- Have full localization support, including pulling the localized animated backgrounds and supporting all languages that the game supports
- Have full Linux support, including managing Proton, Wine prefixes, etc.
- Allow users to specify other mods to load (such as QoL mods, ReShade, GI DLSS) which aren't natively built-in to the launcher
## Design
- The launcher should have a modern feel to it
- The launcher should be familiar to HoYoPlay or Collapse users
- Use Collapse Launcher as the design base
- Do NOT copy Collapse Launcher's overall design, including the Fluent UI feel
- Instead, use Collapse Launcher as a reference for how to do launcher work (Twintail should be helpful on Linux)
- Use Collapse Launcher also for the placement of buttons and announcements and such
## Specifics
- YS Compass should be portable. This means the executable should not heavily rely on any surrounding files. Localizations will have to be built in. Backgrounds should be pulled from the official `hoyoverse.com` assets
- The launcher is **game first**. This means it should be able to launch the game vanilla, without any modifications
- The launcher is **Open Shen second**. This means having compatibility for a few things:
  - Fully offline - This is where the client manages the server. It should just be a dropdown option
  - Hosted - This is where the user connects to a remote server. The client patch will take in some kind of argument (maybe a `--server` flag?) which is just a single domain name/IP address
  - Local - This is where the launcher spins up the Open Shen server locally. It should allow the user to manage the server with a full terminal, including color, Open Shen's stdin auto-complete, etc.
## References
- [fischl-rs](https://github.com/TwintailTeam/fischl-rs) - NOTE: There is an unreleased v2 that is in `~/Downloads`. You should build based on that, as that is the next version.
- [Collapse Launcher](https://github.com/CollapseLauncher/Collapse) - The user interface inspiration
- [hdiffpatch-rs](https://github.com/TwintailTeam/hdiffpatch-rs) - The library used for applying client patches
- [Cultivation](https://github.com/grasscutters/cultivation) - The launcher by Grasscutters for the Grasscutter server
- [Twintail Launcher](https://github.com/TwintailTeam/TwintailLauncher) - A Linux-compatible anime game launcher

---

If you have any questions, use rounds of the question tool to have them fully addressed by me. This is a mostly autonomous session. You may need to communicate with the other agents, especially `open-shen` ones, to get the work done.

---

# Agent - Roadmap

This is the master plan. `PLAN.md` at the repository root is the short entry point; each
workstream has its own plan file after this one, and this file only orders them. Facts marked
"verified 12-09-2026" were checked against the live service or the source on that date.

## Answers given during planning

The human's answers to the planning questions and the notes sent mid-session, quoted exactly.
The labels before each quote are the agent's.

- Where the plan lives: "PLAN.md + docs/ in repo"; then, on Open Shen's plan-file format: "Both".
- Regions: "Global + CN + Bilibili".
- Relation to the installer: "Installer installs compass. You will need to share a crate for common logic."
- Offline mode: "The client will be the one to invoke the server, but it has to be downloaded. See `open-shen-installer`. It downloads the server to a specific location, and the client patch's offline mode will invoke that server binary when it's time."
- Game versions: "If the game's patch does not match the client's installed version, the launcher should offer a path to install a downgraded version. If the user does not want to downgrade (or install a second version), they can only play vanilla."
- Mods on official servers: "Yes, with ban-risk warning".
- Shared crate location: "Inside installer repo".
- Repository and license: "ys4e/ys-compass, AGPL-3.0".
- Tunnels: the human picked the option offered as "Above plus a 'private network' mode that
  detects Tailscale/ZeroTier IPs and advertises them (every player needs the VPN)", where "above"
  was the option offered as "Router port mapping first (igd-next/crab_nat, CGNAT detection), then
  frp (self-hosted frps) and playit as managed sidecars. ngrok/cloudflared listed in UI as
  unsupported with the reason." Both are the agent's record of the option texts, not the human's
  words.
- Server flag: "I am having you build on something that isn't done yet. In the future, Open Client client will take `--server`, and the server will fetch the proper data from that."
- Coordination: "Offline is not fully built yet. You can message the appropriate agents about the Windows console line editor, .orig, and shared crate."
- "NOTE: You should use `gpui-guidance` and `gpui-taste`."
- "Use https://github.com/leonardomso/rust-skills and https://github.com/morganlinton/BeautifulRust when writing code."
- "Adhere to the rules of Open Shen's repository."
- "You'll need `comment-voice` for comments."

## Plan files

| File | Covers |
|---|---|
| `001_ARCHITECTURE.md` | Crates, threading, state, data folders, portability, build and release |
| `002_GAME.md` | HoYoPlay API, installs, install/update/preload/repair, versions and downgrades, launching |
| `003_LINUX.md` | Runners, prefixes, the Steam Linux Runtime, launch environment |
| `004_OPEN_SHEN.md` | Server modes, the client patch, the server and its terminal, GM tools |
| `005_NETWORK.md` | Port mapping, tunnels, private networks, what the server advertises |
| `006_MODS.md` | The mod library, how each kind of mod loads, the ban-risk notice |
| `007_UI.md` | Screens, backgrounds, news, localization; the look itself is `DESIGN.md` |
| `008_UPSTREAM.md` | What other repositories have to change first, and who has it |

## Decisions already made

These came from the human during planning (see the section above) or follow from the research,
and the plan files build on them without reopening them.

- Repository `github.com/ys4e/ys-compass`, AGPL-3.0, single binary `ys-compass` per platform.
  openshen.net's autopatch stream `/compass/{platform}/{version}` points at GitHub release assets
  of `ys4e/ys-compass` named `ys-compass-windows-x86.exe` and `ys-compass-linux-x86`
  (`apps/api/src/autopatch.ts`, lines 33 to 39, as surveyed on 12-09-2026).
- The installer installs Compass. Logic both need lives in an `open-shen-install` crate inside the
  installer's repository, and Compass git-depends on it.
- Regions: Global, CN and Bilibili. Bilibili is its own HoYoPlay launcher (`umfgRO5gh5`) serving
  the `hk4e_cn` build under its own game id (`T2S0Gz4Dr2`), verified 12-09-2026.
- Game downloads use Sophon only: HoYoPlay's zip packages for Genshin stopped at 5.5.0. The engine
  is fischl v2 (the unreleased copy, GPL-3.0, compatible with AGPL-3.0), vendored under
  `vendor/fischl` until v2 is published (`001`, "Dependencies").
- Older game versions stay downloadable: `getBuild` with `tag=6.0.0` still returns a manifest, and
  its manifest and chunks still download, verified 12-09-2026. Downgrades are a full Sophon build
  of the older tag, never a reverse patch.
- Hosted mode passes `--server <url or host[:port]>` to the client patch, which takes it since
  12-11-2026 (`008`, item 5). The patch fetches everything else from the server.
- Offline mode is the client patch's job; Compass only makes sure the server binary is downloaded
  and the patch can find it. That half isn't built upstream yet, so the mode shows disabled with
  the reason until it is.
- Mods may load on official servers, behind a ban-risk notice.
- Tunnels: UPnP first (PCP and NAT-PMP are added if UPnP proves short), then frp and playit for
  public UDP, then Tailscale and ZeroTier for private networks. ngrok and cloudflared can't carry
  the game's UDP traffic and aren't offered; the page lists them with that reason.
- UI: GPUI Kit 0.12 (`gpui-pre` 0.3.15), Tasteful system, deal recorded in `DESIGN.md`.
- Conventions: Open Shen's, adapted (`.claude/rules/`, `docs/agents/`, `INDEX.md`, the in-app
  catalogue), with `rust-skills` and BeautifulRust as the Rust fallback.

## Phases

Each phase ends with its gate passing and its in-app checks recorded. A phase starts with the
design step from `.claude/rules/testing.md`: the plan file's section for it is that design, and an
agent extends it there before writing code.

- [ ] **Phase 0: foundations** (`001`)
  - [ ] workspace, toolchain pin, `[workspace.lints]`, rustfmt, CI gate in GitHub Actions
  - [ ] vendor the skills into `.claude/skills/`: rust-skills (github.com/leonardomso/rust-skills),
    BeautifulRust (github.com/morganlinton/BeautifulRust) and the GPUI skills (gpui-for-agents)
  - [ ] app shell: theme and fonts loaded, `TitleBar`, board shell, settings file
  - [ ] tokio runtime bridged to GPUI; single instance; data folder and portable mode
  - [ ] locale plumbing with English only, plus the key-coverage test
- [ ] **Phase 1: the game on Windows** (`002`, `007`)
  - [ ] `open-shen-install` from the installer (blocked: `008`, item 3)
  - [ ] HoYoPlay client for the three regions, with golden-JSON tests
  - [ ] install library: add, detect and adopt existing installs, remove, move, with the folder
    guard and the elevated job helper
  - [ ] full install, update, preload, repair, voice packs, through fischl
  - [ ] launch on official servers; process watch; play time
  - [ ] Home: static backgrounds, banners, posts, social bar, preload bar, job progress
- [ ] **Phase 2: the game on Linux** (`003`)
  - [ ] runner catalogue and downloads, Steam Linux Runtime, prefixes
  - [ ] launch through Proton (and plain Wine), gamemode, gamescope, MangoHud
- [ ] **Phase 3: versions** (`002`)
  - [ ] hold an install at its version; install an older version, as a new install or in place
  - [ ] match the install's version against the client patch's supported version (blocked:
    `008`, item 4)
- [ ] **Phase 4: Open Shen** (`004`)
  - [ ] client patch install and the per-launch DLL swap; Hosted mode (blocked: `008`, item 5)
  - [ ] server download, config and keys; Local server mode with the terminal page (blocked:
    `008`, item 5; the keys need item 6 or hand setup)
  - [ ] GM tools (blocked: `008`, item 7); Offline mode (blocked: `008`, item 14, autopatch
    serving `edition=offline`)
- [ ] **Phase 5: network** (`005`)
- [ ] **Phase 6: mods** (`006`)
- [ ] **Phase 7: the rest of HoYoPlay** (`007`, `002`)
  - [ ] all 15 languages translated; video backgrounds; game settings page; command palette
  - [ ] self-update through autopatch; release workflow; AppImage

Phase 2 starts once phase 1's install library step is done, since runners and prefixes hang off
installs; the rest of phases 1 and 2 can run in parallel. Phases 5 and 6 can run in parallel after
4. Phase 3 needs phase 1.

## How the work runs

One writer agent per plan-file section. Per the human's standing instruction, two reviewer agents
then read the writer's diff, each assuming it is wrong and broken, and hand what they find to a
separate fixer agent, which is the only one that edits after review. The gate runs after the
fixer, never only after the writer.
