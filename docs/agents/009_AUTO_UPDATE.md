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

Matching is best effort: it never blocks a download or a launch.

`openshen::update::listing(part)` refuses a manifest whose `latest` it doesn't list. A version
table that can't be fetched (or parsed, or is over the 64 KiB cap) logs a warning and counts as
empty, so the stream takes `latest` as if it named no game versions.

`openshen::update::pick(listing, game, fit) -> Picked { release, matched }`, pure:

- `Fit::Any` (resources): the manifest's `latest`, `Match::Fits`.
- `Fit::Game` (server, client patch):
  - The stable releases are those from `latest` towards older ones (autopatch lists newest
    first, and anything above `latest` is a pre-release) whose version doesn't look like a
    pre-release (`-` before any `+`, autopatch's own rule).
  - If none of them carries `game_version`, the stream doesn't pin a game version yet: `latest`,
    `Match::Fits`. This is today's `bin`. A tagged pre-release doesn't switch matching on.
  - Otherwise the first stable release whose `game_version` equals the installed game wins,
    `Match::Fits`. `game_version` is read leniently (`7.3` is `7.3.0`), and equality is on the
    whole `x.y.z`: the client patch hooks a binary, and a different patch level is a different
    binary.
  - An unread game version, or no match, is `latest` with `Match::Latest`. It logs a warning, and
    the notifications sheet says so once a session per part and game version, both client
    patch editions as one (only when the game version was read).

`openshen::update::verdict(listing, picked, kept_sha256) -> Verdict`:

- `Current` when the kept file's sha256 is the picked release's.
- `Due(version)` when the kept file is another release of the manifest, older or newer.
- `Foreign` when it matches no release: a dev or installer-placed build. It's left alone, by the
  background check (logged once a session) and by a launch's client patch fetch alike.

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

The game version comes from the installs in an Open Shen mode only, read off the UI thread; an
Official install says nothing about the Open Shen files. Unreadable ones are left out. When the
rest disagree, the client patch editions aren't checked (each launch picks for its own install),
and the server picks for the newest of their versions.

`update::check` fetches the listing first and hashes the kept file only once it came, so an
offline check never reads the 258 MB binary. Hashes are cached in memory by path, size and mtime
(`update::kept_sha256`, also used by a launch's client patch fetch).

## Applying an update

For each `Due`:

- **Server binary, resource pack.** Only when the Local server isn't starting or running, the
  Server page isn't downloading, no game is starting, running or settling (an Offline game runs
  the server), no job or removal runs and no Offline server lingers after its game. Then
  `ServerPage::download_files(files, Fetch::Update(game))` runs the Server page's own download:
  its progress column (titled Updating the Open Shen Server), its Cancel and its `after_download`
  keys and registry rehash. It holds `ServerUse::Update`, never `ServerUse::Download`: taking
  any other use (Start, Play on a Local server install, an Offline launch) cancels it and goes
  ahead with the files on disk, which only change by rename. Start stays enabled meanwhile. A
  user's Download keeps `ServerUse::Download` and refuses an Offline launch as before.
- **Client patch editions.** Only when no game is starting, running or settling and no job or
  removal runs. Then `swap::update_client` runs on the runtime. It takes the client patch lock
  with `try_lock` and skips when a launch holds it; while it downloads, a launch that starts
  waiting on the lock cancels it, so a launch never waits out a background download. A launch's
  `swap::fetch_client` returns a `KeptClient` that holds the lock until the patch is staged into
  the game, so the hash it records and the file it copies are the same.
- **GM panel.** When it's kept and an install has it on, under the client patch's conditions,
  `Games::fetch_gm` runs as the Mods page's switch does. The `gm` stream has no `game_version`
  and `gm::fits` already pins the Global 7.2 client, so the panel keeps taking the newest release.

Anything busy is skipped and picked up by the next check that gets past the throttle. Downloads
go through `net::download`: sha256 and size checked, written to `.part` and renamed over.

## Every download picks the same way

- `local::download` and `download_all` take the game version and pick with `Fit::Game` for the
  binary, `Fit::Any` for resources. The Server page's Download passes the shown install's
  version, a background update the checked one, an Offline launch its own. `download_all` carries
  on past a failed file, logs each failure and returns the first.
- `swap::fetch_client` takes the launching install's version.

## Defaults chosen

- Installed game newer than every tagged release: `latest`, with the notification above.
- Stream with no tagged stable release: `latest`, silently.
- Game version unreadable on a tagged stream: `latest`, logged only.
- A GitHub-flagged pre-release with a plain version listed below `latest` can't be told apart in
  the manifest, and could be picked. Autopatch would need to send the flag.
- A kept file whose release was withdrawn from the manifest reads as `Foreign` and stops
  updating until it's removed by hand.

## Open items

- A background server update with no elevated helper running leaves HKLM's `ServerSha256`
  stale until the next Offline launch rewrites it, as the Server page's Download does today.
- Automatically Check for Updates covers both Compass and the Open Shen files; there's no switch
  for one without the other.

## Tests

Unit (`openshen::update`): `pick` for each rule and fallback, lenient game versions, tagged
pre-releases, `verdict`, the hash cache, `Throttle`, and `Part::manifest_url` against the
installer's paths. Unit (`server_use`): a background update gives way to every other use and
waits for them. In-app: OS-11 in `docs/CATALOGUE.md`.

## Progress

- [12-13-2026] (12:40:00) Design written.
- [12-13-2026] (13:10:00) Built on `feat/openshen-auto-update`: unit tests green, fmt, clippy and
  workspace tests pass. OS-11's in-app checks are recorded and not run. Upstream items 31 and 32.
- [12-13-2026] (13:08:20) Review fixes: best-effort matching with a `latest` fallback, `Foreign`
  kept files left alone, game version from Open Shen installs only, background server updates
  cancelled by Start and launches, the client patch held from fetch to copy, hashes cached.
- [12-13-2026] (14:17:00) With no installs at all, the background check covers the kept server
  binary and resources with no game version, and skips the client patch and GM (`to_check`;
  design in `007_UI.md`, "Server without a game").
