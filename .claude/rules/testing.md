# Writing tests

`rust.md` covers how a test is named and where it lives. This file covers whether a test gets
written at all, and in what order relative to the code.

## Decide first: unit test, in-app check, or nothing

Not everything gets a test. A test earns its place the same way a comment does: it catches a
mistake a competent stranger would make, and would otherwise ship silently.

**Write a test** for logic that runs in-process and can break without anyone noticing:

- codecs, wire formats and protocol framing (golden bytes, round trips)
- crypto, key derivation, checksums
- parsers and loaders for config, resources and excel data
- state machines, timers, retry and expiry rules
- calculations with a known right answer: formulas, ID packing, bit flags
- values that must match something outside the file (see `rust.md`)

**Write nothing** for:

- getters, constructors, re-exports and one-line delegations
- wiring: spawning tasks, registering handlers, building a router
- what the compiler or type system already proves
- the behaviour of a dependency (`tokio`, `prost`, `serde`)
- log output

**Check it in-app** when the behaviour only shows up in the running launcher, against the real
outside world. YS Compass is a launcher, so a lot of it is:

- anything drawn: layout, focus, states, both themes, every locale
- downloads, updates, preloads and repairs against the live HoYoverse servers
- launching the game, on Windows directly and on Linux through Proton or Wine
- the Open Shen server in the terminal: colour, completion, start and stop
- router port mapping, tunnels and anything else that needs a real network

Don't fake the outside world to unit test these. A mocked HoYoverse API or a mocked router asserts
what the author believed the real one does, which is the exact belief that needs checking. Record
it for in-app testing instead (below).

Mixed code is common: a job that computes something, then performs it. Pull the computation (the
build to fetch, the launch command, the config file to write) into a plain function and test that;
performing it stays an in-app check. Extract a function, not a trait
or a mock layer, since `rust.md` bans single-implementation traits.

## Test-driven, in this order

1. **Design.** Before any code, write down the types, signatures and behaviour the change needs,
   in the plan or a `docs/agents/` file. Include the decision above: which parts get tests, which
   get an in-app check. Short is fine; it has to exist.
2. **Tests.** Write the tests against that design. Stub the implementation with `todo!()` so the
   suite compiles, then run it and watch each test fail. A test that passes before the
   implementation exists is testing nothing.
3. **Implementation.** The least code that turns the tests green.
4. **Clean up** with the tests still green, then run the full gate from `rust.md`.

Backtracking is expected. When a test or the implementation shows the design is wrong, go back to
step 1, fix the design, then fix the tests to match it. Change a test because the design changed,
never because the implementation disagrees with it.

Code with no unit tests (pure wiring, in-app-only behaviour) still goes through step 1. It skips
step 2 and gets its in-app note written instead.

## Recording in-app checks

In-app checks live in `docs/CATALOGUE.md`, nested under the feature they prove; its "How to use"
section holds the format, the IDs and the tags. When the catalogue has no feature for the
behaviour, add one (the next free ID of its area, in its sub-area) in the same change. `INDEX.md`
files carry no checks.

Each check is a Markdown checklist item nested under its feature, two spaces in. It starts with
`**In-app (Windows):**` or `**In-app (Linux):**` so the full list is one grep away, then names what
to do and what should happen. One item per check; a feature can carry several.

```md
- [x] **GAME-<n>** Update an install: the play button turns into an update and patches in place.
  - [ ] **In-app (Windows):** on a 7.1.0 install, press Update; the progress figure reaches 100%
    and the version figure reads 7.2.0.
  - [x] **In-app (Linux):** same, under GE-Proton; the game then starts from the play button.
```

```sh
grep -n -- "^ *- \[[ x]\] \*\*In-app" docs/CATALOGUE.md
grep -n -- "^ *- \[ \] \*\*In-app" docs/CATALOGUE.md
```

The second grep lists only the checks nobody has run yet.

- `[ ]` means not yet seen working in the real launcher. Every new check starts here.
- `[x]` means you, in this task, ran it in the real launcher and saw the expected result. Tick
  it for nothing less: not for passing unit tests, not for a clean log, not on another
  agent's word.
- A check that fails gets a `FAIL <date> <id>: <what was seen>` line nested under it, kept until
  the check passes.
- A ticked check stays in the catalogue. When you change the code behind it, untick it, then run
  it again.
- Delete the item when the code it describes is removed or reworked past it, same as a stale
  comment.

## Running in-app checks

Each check names the OS it ran on, `(Windows)` or `(Linux)`, since most of them behave differently
on the two. Reaching a real game install and a second OS is machine-specific, so the steps live in
`AGENTS.local.md`. Run a check only when that file exists, describes how, and you were not told to
leave the game alone. Otherwise record the check and stop there. A check on the one OS you have
stays unticked for the other.

In the final report to the user, list every in-app check the change added, ticked or unticked,
split into run and not run. For each one run, say what you saw. A change verified only by its unit tests, or
by a clean log, is not verified, and the report must not say it works.
