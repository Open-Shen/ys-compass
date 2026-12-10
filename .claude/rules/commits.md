# Commit message standards

These rules apply to every commit made in this repository, by a human or an agent. They apply
equally to squash-merge titles, since the squash title becomes the commit subject on `main`.

## Read the history first

Before writing any message, run:

```sh
git log --oneline -50
```

The existing history is the governing authority for scope names, subject phrasing, tense and body
length. Everything below is the default for when the history is silent or does not exist yet. When
the history and this file disagree, the history wins and this file is out of date.

Do not import scopes or phrasing from another repository. A scope that is idiomatic elsewhere can
be meaningless here.

## Format

```
<type>(<scope>): <description>

<optional body>
```

- `<type>` is one of the types below, lowercase.
- `(<scope>)` names the module touched. It is optional when a change genuinely spans the whole
  repository (`chore: bump toolchain`), but most commits have one.
- `<description>` is lowercase, imperative mood ("add", "fix", "remove", not "added" or "adds"),
  and has no trailing period.
- One blank line separates the subject from the body.

### Types

| Type       | Use it for                                                                       |
|------------|----------------------------------------------------------------------------------|
| `feat`     | A new feature or new user-visible behaviour.                                     |
| `fix`      | A bug fix, including a comment a refactor made inaccurate (see below).           |
| `docs`     | Documentation-only changes: Markdown, `INDEX.md` files, agent docs.              |
| `refactor` | Moving files or lines of code without changing behaviour.                        |
| `chore`    | Supporting work: formatting, linting, dependency bumps, CI, comment trimming.    |
| `misc`     | Grab-bag changes that fit nowhere else. Use sparingly.                           |

If a change needs two types, it is probably two commits.

### Scopes

Scopes are module names. In this workspace that means the crate the change lives in, written as
its short name without the `compass-` prefix: `app` for `crates/compass-app`. A change inside
one top-level module of `compass-core` takes that module's name instead of `core`: `hyp`, `game`,
`compat`, `openshen`, `network`, `mods`, `settings`, `jobs`. Once the history establishes a
different convention, follow the history.

A change touching several crates for one reason takes the scope of the crate the reason lives in,
or no scope if there is no single owner.

A change outside every crate (`docs/`, `.claude/`, `.github/`, `resources/`, root files) takes no
scope at all: `docs: describe the plan file format`, `chore: bump toolchain`. Don't invent one.

### Subject

- Backtick identifiers, types, commands, file names and feature names:
  ``feat(hyp): add `Region::launcher_id` ``, ``fix(game): keep unknown keys in `config.ini` ``.
- Describe the change, not the process: `fix(game): refuse a repair while the game runs`,
  not `fix(game): address review comments` or `fix: changes`.
- Keep it to roughly 72 characters so it is not truncated in `git log --oneline` and GitHub.
- No issue numbers, ticket IDs or spec section markers in the subject. Link issues from the PR.
- No emoji, no unicode arrows, no em-dashes.

### Body

- **At most one sentence.** Most commits need no body at all.
- A large change may use a short bullet list naming what moved or changed, one line per bullet.
- No prose essays, no rationale paragraphs, no "this commit does X because Y, which means Z".
  The reasoning belongs in the PR description if anywhere.
- No restating the subject in more words.
- No test output, benchmark numbers or file-by-file changelogs.

Good:

```
chore(hyp): reduce comment volume across the response types

Cuts the narrative down to the traps a reader actually needs.
```

```
refactor(app): split PTY setup out of the terminal element

- move spawning and resizing into `terminal/pty.rs`
- keep `TerminalView` responsible only for drawing and input
```

Bad:

```
Updated the repair code

This commit updates the repair job to make it better. Previously the code was doing the
prune in a way that could cause issues, so I changed it. This should fix the problem
and also improves readability. All tests pass.
```

## Comment fixes get their own commit

A comment made inaccurate by a refactor is a bug. When a moved or reworked function changes who
calls it or what it guarantees, the comment above it must be reworded, and that rewording is a
`fix:` commit of its own:

```
fix(game): word the prune comment for both callers
```

Likewise, when an extraction or move drops comments that existed before it, restoring them is a
fix to that move, not optional cleanup.

Bulk comment trimming with no behaviour change is `chore:`.

## Splitting commits

- One logical change per commit. A reviewer should be able to describe it in the subject line
  without using "and".
- Formatting-only changes (`cargo fmt`, Prettier) go in their own `chore:` commit, never mixed
  into a functional change.
- A rename or move goes in a `refactor:` commit separate from any behaviour change to the moved
  code, so the diff of the behaviour change stays readable.
- Generated files (lockfiles, protobuf output) are committed with the change that caused them to
  regenerate, not separately.

## Branches

- Name a branch `<type>/<scope>-<short-description>`, lowercase and hyphenated, with the same
  type and scope the commits will carry: `feat/hyp-region-constants`, `fix/game-config-ini-keys`. A
  change with no scope drops that part: `docs/plan-file-format`.
- One task per branch. Never commit to a branch another agent is working on.
- Never force-push, rebase or delete a branch you didn't create.

## Pull requests

- The title follows the subject format above; it becomes the squash commit on `main`.
- The body is the repository's pull request template, once it exists, filled in. Delete nothing
  from it; tick what applies and write "None" where a section has nothing.
- Under Testing, list every `**In-app (Windows):**` and `**In-app (Linux):**` check the change
  added to `docs/CATALOGUE.md`, by feature ID, and say which ones are ticked, meaning actually run
  in the real launcher. "Manually tested" is ticked only for those.
- No attribution in the title or body: no "Generated with" line, no session link, no co-author.

## Before committing

- Only commit when asked. If on `main`, branch first.
- Commit only files your task changed. A modified file you don't recognise is another agent's.
- Stage files by name. Do not `git add -A` blindly; check `git status` for stray files, local
  settings and build output.
- Make sure the tree passes the same gate CI runs (format, lint, tests) for the languages touched.
