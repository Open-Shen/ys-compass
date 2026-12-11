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
| 1 | Open Shen (server console) | Enable the line editor on Windows when stdin and stdout are a console (it's `#[cfg(unix)]` in `open-shen-game/src/console.rs` today), and handle `CTRL_BREAK` and `CTRL_CLOSE` beside Ctrl+C | Completion in the Windows terminal (phase 4) | Done 12-09-2026 in Open Shen main (e7f4bedbe, not pushed). On a ConPTY, send one `\x03` and a second only by the user's choice: a second Ctrl+C after `shutdown requested` exits 130 without saving (`004` Core API) |
| 2 | Open Shen installer | Put the game's original DLL where the client patch looks for it, `AstrolabeOrig.dll` beside the game executable, instead of `Plugins/Astrolabe.dll.orig` | Installer-patched games; the shared swap logic (phase 4) | Done 12-09-2026 in installer main (c122fc2, pushed 12-10-2026): the installer writes `AstrolabeOrig.dll` beside the executable |
| 3 | Open Shen installer | Make the repository a workspace with a library crate, `crates/open-shen-install`, holding paths, game detection, the autopatch client, install state, the registry and `install.toml` writes, Wine prefix registry injection and the Astrolabe swap; no GPUI, typed errors | Phase 1, from its first step | Done 12-09-2026 in installer main (a0e9689, pushed 12-10-2026); cancellable, verified downloads added after (fix/net-download, merged). Compass depends on it by path, `../open-shen-installer` |
| 4 | openshen.net (autopatch API) | Add the supported game version to each client release in `/manifest/client?edition=<edition>` | The version check (phase 3) | Not sent |
| 5 | Open Shen (client patch) | Take `--server <address>` and fetch everything else from that server | Hosted and Local server (phase 4) | Done 12-11-2026 in Open Shen main (b66edb87a, client patch 745096c, not pushed): `--server <url>` or `--server=<url>`, a URL with no path or `/` fetches `<url>/server.json`, no scheme is http, and any failure is a message box, then exit. The SDK serves `/server.json`; `[sdk] public_url` sets its origin behind a proxy. Compass passes it for Hosted and Local server (`004`) |
| 6 | openshen.net (autopatch API), or Open Shen (server) | Withdrawn 12-11-2026: Compass and the installer place generated keys with the installer's `keys::place` (`server.der`, `password.der`, `client/2-5.der` in `<UserDir>/server/resources/keys`, never replacing an intact key), and the offline client fetches its keys from the server it started (`/starlight/patchConfig`), so `/bin` needn't serve the stock `resources/keys/` | Nothing | Withdrawn |
| 7 | openshen.net (autopatch API) | Serve the GM tools' `gm_overlay.dll` as its own stream, like the client | GM tools download (phase 4) | Not sent |
| 8 | Open Shen (server) | Withdrawn: already supported. `[gate]` has `advertise_domain` and `advertise_port`, and `[sdk] gate_address` accepts `name:port` (`005`) | Nothing | Withdrawn |
| 9 | Open Shen (client patch) | Build the offline edition: read the installer's registry keys and start the downloaded server. On Linux the patch runs inside Wine and the server is a native binary | Offline mode (phase 4) | Built 12-11-2026 in Open Shen main (b66edb87a, client patch 745096c, not pushed) behind its `offline` feature: it reads `ServerPath`, `ServerSha256` and `UserDir` under `HKLM\Software\Open Shen` (on Linux the prefix's `system.reg`), checks the hash and starts that server; a Linux `ServerPath` runs natively through `/bin/sh` and stops on `SIGTERM` once the game is gone. Compass keeps those values true since 12-11-2026 (`004`, Offline). Whether autopatch serves `edition=offline` is unconfirmed (see item 14) |
| 10 | Open Shen (server) | Treat SIGHUP like SIGTERM (save, then exit), since a PTY hangs up the server when Compass dies; `shutdown.rs` handles only INT and TERM today | A Compass crash losing unsaved players (phase 4) | Not sent |
| 11 | Open Shen installer | Expose the region of a given game folder, telling CN from Bilibili (`detect::region` is private and only knows Global vs China) | Compass dropping its own `config.ini` read (phase 1) | Done 12-10-2026 in installer main (92a863f, pushed 12-10-2026): public `detect::region`; Compass uses it |
| 12 | Open Shen installer | Harden its release workflow like Compass's: `contents: read` at the top and `contents: write` only on the job that publishes, `persist-credentials: false` on every checkout, a numbered `appimagetool` release checked against its sha256 instead of `continuous`, and every action pinned by commit | Nothing in Compass; a build script or a moved tag reaching the installer's release token | Not sent |
| 13 | Open Shen installer | Make the `user.reg` value editing public in `open-shen-install` (read one value, set one value under any key, Wine's escaping and line wrapping); `edit_user_reg` and `reg_escape` in `locations.rs` are private and only handle the Open Shen key | Compass dropping its own `game::user_reg` (phase 7) | Not sent |
| 14 | openshen.net (autopatch API) | Serve the client patch stream: `/manifest/client?edition=patch` answered 404 on 12-10-2026, so Compass can't fetch the patch and an Open Shen launch only works with one already kept in `<data>/client/<edition>/` | Hosted and Local server launches (phase 4) | Not sent |
| 15 | Open Shen installer | Make `locations::read_server(wine_prefix)` public on both OS: Windows has a private one, Linux none. Compass reads HKLM and `system.reg` itself (`openshen::offline::registered`) to skip equal writes and apply the portable rule | Compass dropping its own registry reader (phase 4) | Done 12-11-2026 in installer main (1d0a22e, not pushed): public `locations::read_server` on both OS; Compass uses it |
| 16 | Open Shen installer | A run with `install_server` but not `patch_game` replaces the server binary without rehashing it (`writes_server` needs `patch_game`), so the patch's `ServerSha256` goes stale and the offline game ends with the hash error until Compass or a patching run rewrites it | Offline after an installer-only server update | Done 12-11-2026 in installer main (1d0a22e, not pushed): a server install that replaces the binary but writes no values (server-only, the patch edition) first drops the values its previous Offline install wrote, then rewrites only `ServerSha256` of values still naming its binary that an install it has no state for wrote |
| 17 | Open Shen installer | Give `edit_reg` in `open-shen-install`'s `locations.rs` a unique temp file: it writes every `user.reg` or `system.reg` edit through the fixed `<file>.reg.open-shen` before renaming it over, so two writers to one prefix (two threads, or Compass and the installer at once) overwrite each other's temp file and one edit is lost or a half-written file renamed in | Nothing in Compass, which runs its own `register` calls one at a time; a Compass and an installer writing one prefix at once | Not sent |
| 18 | Open Shen installer | Name `keys::place`'s temp file per call, not only per process: `write` in `open-shen-install`'s `keys.rs` uses `.open-shen-key-<pid>.part` in the keys folder, so two calls in one process (two threads) remove or trip over each other's temp file and one fails or falls back to a non-atomic write | Nothing in Compass, which runs its own `place_keys` calls one at a time | Not sent |
| 19 | openshen.net (autopatch API) | Serve the server binary stream: `/manifest/bin/linux-x86`, `/manifest/bin/linux-arm64` and `/manifest/bin/windows-x86` answered 404 on 12-11-2026 (`/manifest/resources` answers), so Compass can't download the server; the Server page's Download and an Offline launch's download fail with the network sentence | Local server and Offline without a server already in place (phase 4) | Not sent |
| 20 | fischl (vendored v2, `vendor/fischl`) | Take Compass's two patches (`vendor/fischl/VENDORED.md`): `fetch_bytes` retries the GET when the body read fails, where only the send retried, and `DownloadingError::from(reqwest::Error)` keeps the cause chain (`utils::error_chain`), with `FischlError::Other` forwarding `source()` | Swapping the vendored copy for a git dependency without losing them | Patched in Compass 12-11-2026 by the human's call; pending upstream until fischl v2's repository is released |

## Notes on the items

Items 1 to 3 and 5 are done and item 9 is built (table). Item 1 gives the Windows terminal colour
and completion; item 2 lines the installer's swap up with the patch; item 3 is the crate Compass
now builds on; item 5 gives Hosted and Local server their `--server` launch.

Items 4, 7, 10, 12 to 14 and 17 to 19 are written down so whoever plans each phase can raise them
with the right owner; none has been sent, since the human scoped this session's messages to items
1 to 3.

Item 20 waits until fischl v2 has a released repository to send it to.
