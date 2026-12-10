# AGENTS.md

YS Compass is a desktop launcher for Genshin Impact and the Open Shen tools, written in Rust with
GPUI Kit, for Windows and Linux. These are the project-level instructions for every agent.
`CLAUDE.md` only imports this file, so edit this one.

## Components

Read these files only when relevant. Once relevant, they are binding, not advice.

| Before you...                                  | Read                                     |
|------------------------------------------------|------------------------------------------|
| start any work at all                          | `PLAN.md`, then the plan file it names   |
| write or edit Rust or a `Cargo.toml`           | `.claude/rules/rust.md`                  |
| need a Rust rule `rust.md` doesn't state       | the `rust-skills` skill, then BeautifulRust's `rust-best-practices` |
| write or edit GPUI or GPUI Kit code            | the `gpui-guidance` and `gpui-kit` skills |
| design, style or restyle any screen            | `DESIGN.md`, then the `gpui-taste` skill  |
| write or edit a code comment, in any language  | `.claude/rules/comments.md`, then the `comment-voice` skill for wording |
| write or edit a Rust function                  | `.claude/rules/whitespace.md`            |
| write a test, or decide whether one is needed  | `.claude/rules/testing.md`               |
| record, tick or run an in-app check            | `docs/CATALOGUE.md`                      |
| commit, name a branch or open a pull request   | `.claude/rules/commits.md`               |
| create or edit an `INDEX.md`                   | `.claude/skills/agent-index/SKILL.md`    |
| write a plan or progress file                  | `docs/agents/README.md`                  |

Claude Code loads the rule files on its own when a matching file is touched. Any other agent has
to open them.

## Architecture

One Cargo workspace. Every crate is named `compass-<name>` and lives in `crates/`. The crate
layout and the reasons for each split are in `docs/agents/001_ARCHITECTURE.md`. Shared install
logic (paths, game detection, the autopatch client, install state) comes from the
`open-shen-install` crate in the Open Shen installer repository; never copy it into this one.

Outside the workspace: `docs/agents/` holds the plan files, `themes/` the Kit theme files,
`assets/` the embedded fonts and images, `locales/` the UI strings.

## Conventions

- Use the `ponytail` skill, if available, for every coding task.
- Use the `caveman` skill, if available, for chat replies and reports only. Everything written to
  the repository (code, comments, docs, `INDEX.md`, plan files, commit messages, pull requests)
  is normal prose.
- Open Shen's `anti-slop` skill isn't carried over: it's written for Bevy ECS, which Compass
  doesn't use.
- When a skill, plugin or global instruction disagrees with a file in this repository, the
  repository wins. Known case: `ponytail` asks for `ponytail:` comments, `comments.md` bans them.
- A change is finished when the gate in `rust.md` passes and its in-app checks are recorded in
  `docs/CATALOGUE.md` (`testing.md`). Report a gate you could not run as not run, never as passed.
- The launcher is game first. Every path that touches the game must still work, and still launch
  the game unmodified, with every Open Shen feature turned off.
- Commit, push or open a pull request only when asked.

## Working in parallel

Several agents may be working in this repository at the same time.

- Stay inside the task you were given. A change it needs outside its scope gets reported to
  whoever assigned the task, not made.
- A diff you didn't make belongs to another agent. Never revert, reformat or "fix" it; report it
  if it blocks you.
- Shared files (the root `Cargo.toml`, `Cargo.lock`, every `INDEX.md`, `docs/CATALOGUE.md`,
  `locales/*.json`, this file, `.claude/`): add your own lines in sorted position and touch
  nothing else in them.
- Never edit `.claude/rules/`, `.claude/skills/` or this file as a side effect of another task.
  If a rule is wrong or missing, say so in your report.
- A change needed in another repository (Open Shen, its client patch, the installer, the GM tools)
  goes into `docs/agents/008_UPSTREAM.md` and your report, never into that repository.
- If two instructions conflict, or one doesn't cover your case, stop and ask. Don't pick silently.

## Indexes

This project uses an **agent index system**: an `INDEX.md` file describes the folder it sits in.
Not every folder has one.

Each index opens with a `## Notes` section written by a human. Treat those notes as instructions
and never edit them, unless the human dictates a note to you. Below the `---` line is the
agent-maintained list of what the folder holds.

- Before working in a folder, read its `INDEX.md` and the `INDEX.md` of each parent folder.
- When a change adds, removes, renames or moves a file, update the index that lists it in the same
  change.
- Before creating or editing any index, read `.claude/skills/agent-index/SKILL.md`. It holds the
  format and the rules.

## Extra Instructions

- Refer to [the user's local agent instructions](AGENTS.local.md) if it exists. It is
  machine-specific and untracked: never commit it, and never copy its contents into a tracked file.
