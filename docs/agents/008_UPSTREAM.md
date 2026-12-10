# Human - Upstream changes

Offline is not fully built yet. You can message the appropriate agents about the Windows console line editor, .orig, and shared crate.

---

# Agent - Upstream changes

What other repositories have to change for Compass, who has each item, and which Compass phase
waits on it. Compass agents never make these changes themselves (`AGENTS.md`); they add an item
here and say so in their report. Items keep their numbers once assigned, because the other plan
files cite them.

| # | Repository | Change | Blocks | Status |
|---|---|---|---|---|
| 1 | Open Shen (server console) | Enable the line editor on Windows when stdin and stdout are a console (it's `#[cfg(unix)]` in `open-shen-game/src/console.rs` today), and handle `CTRL_BREAK` and `CTRL_CLOSE` beside Ctrl+C | Completion in the Windows terminal (phase 4) | Sent 12-09-2026; the orchestrator routed it to the agent working on the console |
| 2 | Open Shen installer | Put the game's original DLL where the client patch looks for it, `AstrolabeOrig.dll` beside the game executable, instead of `Plugins/Astrolabe.dll.orig` | Installer-patched games; the shared swap logic (phase 4) | Sent 12-09-2026; confirmed by the orchestrator, which agreed the installer is the side to change; waiting for the human to assign |
| 3 | Open Shen installer | Make the repository a workspace with a library crate, `crates/open-shen-install`, holding paths, game detection, the autopatch client, install state, the registry and `install.toml` writes, Wine prefix registry injection and the Astrolabe swap; no GPUI, typed errors | Phase 1, from its first step | Sent 12-09-2026 under the name `open-shen-common`; renamed since, because the Open Shen workspace already has a crate by that name; the orchestrator updated its queued entry with the new name; waiting for the human to assign |
| 4 | openshen.net (autopatch API) | Add the supported game version to each client release in `/manifest/client?edition=<edition>` | The version check (phase 3) | Not sent |
| 5 | Open Shen (client patch) | Take `--server <address>` and fetch everything else from that server | Hosted and Local server (phase 4) | Planned upstream, per the human; not sent |
| 6 | openshen.net (autopatch API), or Open Shen (server) | Serve the stock `resources/keys/` the release archive ships (the ones the stock patch expects) beside `/bin`, which serves only the bare binary today; or have the server embed the stock keys as its default. Not newly generated keys, which wouldn't match the patch | Local server without hand setup (phase 4) | Not sent |
| 7 | openshen.net (autopatch API) | Serve the GM tools' `gm_overlay.dll` as its own stream, like the client | GM tools download (phase 4) | Not sent |
| 8 | Open Shen (server) | Withdrawn: already supported. `[gate]` has `advertise_domain` and `advertise_port`, and `[sdk] gate_address` accepts `name:port` (`005`) | Nothing | Withdrawn |
| 9 | Open Shen (client patch) | Build the offline edition: read the installer's registry keys and start the downloaded server. On Linux the patch runs inside Wine and the server is a native binary, so starting it needs a design of its own | Offline mode (phase 4) | Not built yet, per the human; not sent |

## Notes on the items

Item 1 decides how good the Windows console is. Without it, the terminal still works on Windows,
but Open Shen reads plain lines there: colour, no completion. Compass ships that way if item 1 is
late.

Item 2 matters beyond Compass: as the two repositories stand on 12-09-2026, a game patched by the
installer has the patch in place but its original DLL under a name the patch never loads.

Item 3 is the first thing Compass waits on. Phase 0 doesn't need it (the app shell, theme and
settings don't), but phase 1 starts with it, since the install library needs detection and paths
from it. The crate's name changed from `open-shen-common` to `open-shen-install` after the request
was sent; the orchestrator's queued entry carries the new name.

Items 4 to 7 and 9 are written down so whoever plans each phase can raise them with the right
owner; none has been sent, since the human scoped this session's messages to items 1 to 3.
