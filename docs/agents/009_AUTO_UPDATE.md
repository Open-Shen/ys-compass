# Human - Open Shen auto-update

You are the writer for a YS Compass 0.3.0 feature. YS Compass is a Rust + GPUI Kit desktop launcher for Genshin Impact and the Open Shen tools. Your worktree is a copy of this repo (main at ce7ae49). Another agent is releasing 0.2.0 on `main` right now: don't touch `main`, the root `Cargo.toml` version, tags, or the remote.

## Goal

Make Compass keep the Open Shen pieces it manages up to date on its own:
- the local server binary (autopatch stream `bin`)
- the client mods: the client patch (`client` stream, Astrolabe.dll, including its offline edition), the GM tools (`gm` stream), and any other mod stream Compass already installs
- the server resources (`resources` stream)

The check runs when the launcher opens and again whenever its window regains focus. Throttle the refocus check so alt-tabbing doesn't hit autopatch over and over.

Version matching (the user's words): "make an effort to match the game client version to the latest version of the compatible mod/server". So for the server and the client patch, pick the **newest release whose game version matches the installed game client's version**, not just the newest release. Autopatch already knows this: release notes have a `Game version: x.y.z` line and the client manifest serves `game_version` (see `apps/api/src/autopatch.ts` in the openshen.net repo, `docs/agents/008_UPSTREAM.md`, and git history around commits bd80c36 and f27c88c). Check what the `bin` and `gm` manifests expose too. If no release fits the installed game version, keep what's installed and show it in the UI; never install one that doesn't match. Resources are always backward compatible, so for them always take the newest release.

## Where to start

Today, `crates/compass-core/src/openshen/local.rs` `download()` always takes `LATEST` and runs only on the Server page's Download button or when an Offline launch finds the files missing. Compass records no installed version. Study `openshen/autopatch.rs`, `local.rs`, `offline.rs`, `swap.rs`, `gm.rs`, the self-update code from commits 7a3e9c5 and d8ac9a4 (an existing check-on-open pattern), and the `open-shen-install` crate it depends on (`net::Stream`, manifests, install state). Logic that both Compass and the installer need lives in that crate, in another repo: never copy it in here. A change it needs goes into `docs/agents/008_UPSTREAM.md` and your report.

## Rules (binding)

- Read `AGENTS.md` and `AGENTS.local.md` first, then every file its Components table names for your work: `PLAN.md` and the plan file it names, `.claude/rules/rust.md`, `whitespace.md`, `testing.md`, `comments.md` plus the `comment-voice` skill, `gpui-guidance`/`gpui-kit` skills for the UI, `DESIGN.md` for any new UI, `docs/CATALOGUE.md`, `docs/agents/README.md`, and every `INDEX.md` on your path.
- Follow `testing.md` in order: write the design into a `docs/agents/` plan file first, then the tests (watch them fail), then the implementation. Unit test the pure decisions (picking the version, deciding whether an update is due, the throttle). Record downloads, swaps and focus behaviour as unticked in-app checks in `docs/CATALOGUE.md`.
- Game first: no update may block, delay or break launching the unmodified game, and every update must be skippable when Open Shen features are off. Never swap a file that's in use: no server binary/resources update while the local server runs, no client patch update while the game runs or during a launch, and nothing during a running job. Defer it to the next check instead. Downloads are sha256-checked and land atomically (temp file plus rename), like the self-update code.
- Cargo goes only through the build queue: `bq run -C <your worktree> -- cargo ...` (load the `build-queue` skill). Run the full gate from `rust.md` before you finish (fmt, clippy, workspace tests); this time you may run clippy once at the end.
- Never touch a real game install. Don't run in-app checks; leave them unticked.
- UI strings: add them to `locales/en-us.json` in sorted position, in the existing voice (short, Title Case for headings and buttons, US spelling, no narration). Add the same keys to every other locale file only if the repo's convention requires it; check how earlier features did it.
- Comments: few, one line, follow `comments.md` and `comment-voice`. No `ponytail:` comments.
- Keep it as small as it can be. Reuse what's already there (the autopatch client, the self-update check pattern, the existing download paths and progress UI).
- Commit on a branch named after `.claude/rules/commits.md` (probably `feat/openshen-auto-update`), small logical commits, message format from `git log --oneline -50`. End each commit message with `Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>`. Don't merge into main and don't push.
- If something is genuinely ambiguous (for example, what to do when the installed game is newer than any server release), pick the safest default, write it in the design doc, and list it in your report. Don't stall.

## Report

When done, report: the branch name and worktree path, the commits, the design decisions and defaults you chose, any upstream items you added, the gate result (rc of fmt, clippy and test, exactly as run; say "not run" for anything you didn't run), and every in-app check you added, by ID. Keep it tight. Two reviewers will assume your code is broken and go through it next, so be honest about weak spots.

---

# Agent - Open Shen auto-update

Compass keeps the Open Shen files it already holds current: the server binary, the resource pack,
both client patch editions and the GM panel. Nothing is installed by this feature that wasn't on
disk; a missing file stays the Server page's, a launch's or the Mods page's to fetch, as today.

## What autopatch serves (12-13-2026)

| Stream | `game_version` per release | Notes |
|---|---|---|
| `client?edition=patch`, `offline` | yes, `7.2.0` on 0.1.0 and 0.1.1 | |
| `bin/<platform>` | no | 0.1.0 to 0.1.2 |
| `resources` | no | one release, `7.2.0` |
| `gm` | no | 0.1.0 to 0.1.2 |

`net::Release` in `open-shen-install` drops `game_version` (serde ignores the field), so Compass
can't read it through `net::fetch_manifest`. Upstream item 31 adds the field. Until it lands,
`openshen::update` fetches the manifest a second time with ureq, for the version table only, and
builds the URL itself for the three streams that need it (`Part::manifest_url`). The installer's
`net::fetch_manifest` stays the source of the `Manifest` used for the download, so its errors and
refusal reasons are unchanged.

## Picking a release

`openshen::update::pick(listing, game, fit) -> Option<&Release>`, pure:

- `Fit::Any` (resources): the manifest's `latest`.
- `Fit::Game` (server, client patch):
  - If no release in the manifest carries `game_version`, the stream doesn't pin a game version
    yet: take `latest`. This is today's `bin`, so the server keeps updating; once its releases
    gain the line, matching starts on its own.
  - Otherwise, walk the releases from `latest` towards older ones (autopatch lists newest first,
    and anything above `latest` is a pre-release) and skip any whose version looks like a
    pre-release (`-` before any `+`, autopatch's own rule). The first whose `game_version`
    parses as a game `Version` equal to the installed one wins. Equality is on the whole
    `x.y.z`: the client patch hooks a binary, and a different patch level is a different binary.
  - An unknown installed version, or no match, is `None`.

`openshen::update::verdict(listing, kept_sha256, game, fit) -> Verdict`:

- `Current` when the kept file's sha256 is the picked release's.
- `Due(version)` when a release was picked and the kept file differs, older or newer.
- `NoFit` when nothing was picked. The kept file stays, and the notifications sheet says so once
  a session per part and game version (only when the game version was read).

## When a check runs

`openshen::update::Throttle`, pure, records the last check:

- `Why::Opened` always runs.
- `Why::Refocused` runs once `REFOCUS_GAP` (15 minutes) has passed since the last check.

`compass-app`'s `ui::open_shen_updates::OpenShenUpdates`, built by the shell beside `AppUpdate`,
checks on creation and on every window activation, through the throttle. A check is skipped,
without touching the network, when:

- App Settings' Automatically Check for Updates is off (`check_for_updates` now covers both), or
- no install is in an Open Shen mode (every update is skippable with Open Shen off), or
- a check is already under way.

The game version is the shown install's (`shown_install`), read off the UI thread. The server and
resource pack are shared by every install and the client patch editions are shared too, so one
install has to decide; the shown one is the one about to be played. A launch re-picks for its own
install anyway (below).

## Applying an update

The check fetches the listing and hashes the kept file of each part that exists. For each `Due`:

- **Server binary, resource pack.** Only when the Local server isn't starting or running, the
  Server page isn't downloading, no game is starting, running or settling (an Offline game runs
  the server) and no job or removal runs. Then `ServerPage::download_files` runs the Server page's
  own download for those files: its progress column (titled Updating the Open Shen Server), its
  Cancel, its `ServerUse::Download` claim and its `after_download` keys and registry rehash. Start
  is disabled while it runs.
- **Client patch editions.** Only when no game is starting, running or settling and no job or
  removal runs. Then `swap::fetch_client` for that edition runs on the runtime, behind its own
  lock, so a launch that starts meanwhile waits for it and finds the new file kept.
- **GM panel.** When it's kept and an install has it on, under the client patch's conditions,
  `Games::fetch_gm` runs as the Mods page's switch does. The `gm` stream has no `game_version`
  and `gm::fits` already pins the Global 7.2 client, so the panel keeps taking the newest release.

Anything busy is skipped and picked up by the next check that gets past the throttle. Downloads
go through `net::download`: sha256 and size checked, written to `.part` and renamed over.

## Every download picks the same way

- `local::download` and `download_all` take the game version and pick with `Fit::Game` for the
  binary, `Fit::Any` for resources. The Server page passes the shown install's version, an
  Offline launch its own. No fitting release fails with `AutopatchError::NoFit`:
  "No server release supports this game version."
- `swap::fetch_client` takes the launching install's version. No fitting release keeps the kept
  patch (with a warning) or, with none kept, fails the launch: "No client patch release supports
  this game version."

## Defaults chosen

- Installed game newer than every tagged release: nothing installs; the kept file stays and the
  notifications sheet says no release supports that game version yet.
- Stream with no tagged release: newest (`latest`), as above.
- Game version unreadable on a tagged stream: treated as no match.
- A GitHub-flagged pre-release with a plain version listed below `latest` can't be told apart in
  the manifest, and could be picked. Autopatch would need to send the flag.
- An Offline launch while a background server update downloads is refused with the existing
  "Wait for the Open Shen server download to finish."; Official launches are never touched.

## Tests

Unit (`openshen::update`): `pick` for each rule and fallback, `verdict`, `Throttle`, and
`Part::manifest_url` against the installer's paths. In-app: OS-11 in `docs/CATALOGUE.md`.

## Progress

- [12-13-2026] (12:40:00) Design written.
- [12-13-2026] (13:10:00) Built on `feat/openshen-auto-update`: unit tests green, fmt, clippy and
  workspace tests pass. OS-11's in-app checks are recorded and not run. Upstream items 31 and 32.
