# Catalogue

Every feature of YS Compass, with the in-app checks that prove it works against the real world.
Features land as their phases do; a feature with no ticked in-app check hasn't been seen working.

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

- [x] **APP-1** Window: fixed-size client-drawn shell: the art behind everything, the top band,
  the navigation rail and the current page.
  - [ ] **In-app (Linux):** start with an install listed; the window opens at the saved Window Size
    (1280 by 720 by default) with no system title bar, the art covering it behind the band, the rail
    and Home, cropped rather than stretched.
  - [ ] **In-app (Linux):** on niri, start Compass; it opens floating, not tiled into a column, its
    frame the saved Window Size less the 20 px shadow on each side (1240 by 680 for Normal).
  - [ ] **In-app (Linux):** on niri, pick Small, then Normal, under Window Size in App Settings;
    the floating frame becomes 984 by 536, then 1240 by 680.
  - [ ] **In-app (Linux):** on Hyprland with no window rule for Compass, start it; it opens
    floating with the same frame size as on niri.
  - [ ] **In-app (Linux):** the top band shows Back (disabled), the YS Compass pill with the
    version, the install combo joined to the server mode combo, the bell, and the minimize and
    close pill, in dark and light.
  - [x] **In-app (Linux):** in dark mode, open App Settings, Game Repair and Game Settings; the
    band's pills, selector, bell and caption pill stay visible over the smoke.
  - [x] **In-app (Linux):** on a Local server install, Mods, Server and Network each open their
    page from the rail; Ctrl+1 to an Official install from Network returns to the Launcher.
  - [ ] **In-app (Linux):** hover and press minimize, then close; the fill follows the pill's
    rounded outer corners (minimize rounded on the left, close on the right), with no square edge.
  - [ ] **In-app (Windows):** same.
  - [x] **In-app (Linux):** the minimize and close glyphs draw as 2px strokes with round caps.
  - [x] **In-app (Linux):** the rail, its hover strip and its open pane run from the window's top
    edge behind the band, with Game Settings above App Settings at the bottom.
  - [ ] **In-app (Linux):** from App Settings, change the language or switch region with the
    keyboard; focus stays on the page instead of jumping to the hidden Start Game.
  - [x] **In-app (Linux):** Ctrl+, opens App Settings: the art zooms in under a smoke layer, the
    rail marks App Settings and Back turns enabled.
  - [ ] **In-app (Linux):** Back returns to the Launcher; the art zooms back out and the smoke
    fades.
  - [ ] **In-app (Linux):** with reduced motion on, leaving Home swaps the art and smoke at once,
    with no zoom.
  - [ ] **In-app (Linux):** drag the bare top band; the window moves. A press on a band control
    doesn't move it, and a double click doesn't maximise.
  - [ ] **In-app (Linux):** hover the rail; a glass strip slides in. The menu button opens the
    labelled pane over the page; picking an item or pressing outside it closes the pane.
  - [ ] **In-app (Linux):** Tab goes through the top band, then the rail, then the page; Enter
    and Space press each control, and the focus ring shows on keyboard focus only.
  - [ ] **In-app (Linux):** minimize minimizes; close quits, or minimizes with "On Window Close"
    set to Minimize; close turns red under the pointer.
  - [ ] **In-app (Linux):** on Hyprland, the caption pill shows close only, App Settings has no On
    Window Close choice, and close quits even with Minimize saved in `compass.toml`.
  - [x] **In-app (Linux):** with the region's install listed in an empty or missing folder, or
    nothing listed, Game Repair and Game Settings show "You can't use this feature as the selected
    region isn't installed!", and Quick Settings hides Repair Game.
  - [ ] **In-app (Linux):** start with no `compass.toml`; the Launcher shows Home for the region
    with "Install/Locate Game"; Install/Locate Game opens the install flow and Quick Settings'
    Change Game Location opens a folder picker.
  - [ ] **In-app (Linux):** start with installs listed; the shown install's Start Game has focus.
  - [ ] **In-app (Linux):** on Home, Enter runs Start Game's action without a click first.
  - [ ] **In-app (Linux):** start with an install that needs an update, or an empty folder; Update
    Game and Install/Locate Game don't take focus, and Enter starts nothing.
  - [ ] **In-app (Linux):** after a failed install, the bell's badge counts it and the bell opens
    the notifications drawer under the band, listing it with the install's name and its age; Clear
    All empties the list and the empty text shows.
  - [ ] **In-app (Linux):** with three notifications in the drawer, each row has a square close
    button at its top right named "Dismiss Notification: <install>, <age>"; clicking one removes
    only that row.
  - [x] **In-app (Linux):** in dark and light, each row's glyph, bold name, age and close button
    sit centred on one line, and the close is a 24px square, filled under the pointer and ringed
    on keyboard focus.
  - [x] **In-app (Linux):** Tab reaches each row's close button and Enter dismisses that row.
  - [x] **In-app (Linux):** after Enter on a row's close button, focus sits on the next row's close
    button, or the one above for the last row; Enter again dismisses that row.
  - [x] **In-app (Linux):** dismissing the last row shows the empty text.
  - [x] **In-app (Linux):** after a dismiss, Escape still closes the drawer.
  - [ ] **In-app (Linux):** after Tab to Clear All Notifications and Enter, Escape still closes
    the drawer.
  - [ ] **In-app (Linux):** the bell also lists finished and canceled jobs and launch failures,
    newest first, each with the bold name, its age and text: finished and canceled ones behind
    the accent info glyph, failures behind the red error glyph.
  - [x] **In-app (Linux):** with nothing to show, the drawer centres "No new notifications" in
    large faded type.
  - [x] **In-app (Linux):** the bell slides the drawer in from the right under the band, with no
    title, close button or border, over a dim that darkens toward the right (lightens in light
    mode); the bell, a press on the dim and Escape each close it.
  - [ ] **In-app (Linux):** while the drawer is open the bell is Font Awesome's solid bell; once
    it closes, by any of the three, the outlined bell returns and has keyboard focus.
  - [ ] **In-app (Linux):** while the drawer slides out, a press on the page under the fading dim
    reaches the page.
  - [ ] **In-app (Windows):** start with no `compass.toml`; the window opens at 1280 by 720 with
    the band as its title bar: dragging the band moves it, and minimize and close work.
  - [ ] **In-app (Windows):** click Back, the bell, the region combo, minimize and close; each one
    acts and none of them moves the window, while a drag on bare band between them does.
  - [ ] **In-app (Windows):** Tab to minimize and press Enter; the window minimizes. Tab to close
    and press Space; it closes, or asks first while a job runs.
  - [ ] **In-app (Linux):** at a display scale where the work area is under 1280 by 720 (1080p at
    175%), the window opens at 1024 by 576; under that too, it fills the work area.
  - [ ] **In-app (Linux):** open the rail's pane from the keyboard; Up and Down move between its
    items, Tab stays inside the pane, and Escape closes it. Open it with the mouse; Tab still
    starts inside the pane.
  - [ ] **In-app (Linux):** press the disabled Back; the window doesn't move and Tab skips it.
  - [ ] **In-app (Linux):** with the notifications drawer open, a job ends; the badge stays clear
    and the bell keeps its filled look until the drawer closes.
  - [ ] **In-app (Linux):** turn High Contrast on; the band, rail, caption pill and smoke turn
    opaque with full-strength text, in dark and light, and keyboard focus shows a ring.
  - [ ] **In-app (Linux):** press Ctrl+Q while an install downloads into a scratch folder; a
    dialog asks first, No, Cancel leaves the job going, and Yes stops it, then exits.
- [x] **APP-2** Single instance: a second launch raises the running window and exits.
  - [ ] **In-app (Linux):** with Compass running, start it again; the second process exits and
    the first window is raised or marked urgent.
  - [ ] **In-app (Windows):** same.
  - [x] **In-app (Linux):** start a second Compass while the first is still starting; it waits
    for the socket, the first logs "a second launch asked for the window", and the second exits 0.
- [x] **APP-3** App Settings: `Ctrl+,` or the rail opens Collapse's settings page, sections on the
  left and About on the right, saving each change as it's made.
  - [ ] **In-app (Linux):** change each row; `compass.toml` changes after each one, and the window
    follows the theme, high contrast and language at once.
  - [ ] **In-app (Linux):** Open Folder opens the data folder in the file manager.
  - [ ] **In-app (Linux):** with "On Window Close" set to Minimize, the close button
    minimizes instead of quitting.
  - [ ] **In-app (Linux):** Ctrl+Q quits from any page, and so does "Exit YS Compass" under App
    Behavior.
  - [ ] **In-app (Windows):** same.
  - [ ] **In-app (Linux):** with the data folder read-only, toggle High Contrast; the theme
    follows and an "Unable to save settings" notification appears.
  - [ ] **In-app (Linux):** pick Small under Window Size; the window shrinks to 1024 by 576 at
    once, `compass.toml` reads `window_size = "small"`, and the next start opens at that size.
    Normal returns it to 1280 by 720.
  - [ ] **In-app (Windows):** same.
  - [x] **In-app (Linux):** in dark and light, the Window Size radios show the expand glyph by
    Normal and the compress glyph by Small.
  - [ ] **In-app (Linux):** at a display scale where the work area is under 1280 by 720, the
    Window Size radio reads Small; picking Normal keeps the window inside the work area.
  - [ ] **In-app (Linux):** the language and close combos open their menus under the field, the
    picked item filled with an accent pill at its left; the language menu scrolls.
  - [ ] **In-app (Linux):** in dark and light, the App Settings combos, Game Settings' resolution
    and language combos and the runner picker all draw the same filled field with a thin stroke.
  - [ ] **In-app (Linux):** Tab reaches every combo, radio, switch and button on the page, Enter
    and Space press them, and the ring shows on keyboard focus only.
  - [ ] **In-app (Linux):** Linux Runners lists the runners Game Settings offers; Open Folder
    opens the runners folder, creating it first. The section is absent on Windows.
  - [ ] **In-app (Linux):** Read the License opens the AGPL v3 page in the browser.
  - [x] **In-app (Linux):** About reads "Design based on Collapse Launcher." under the licence
    line, and View Collapse Launcher, under Read the License, opens Collapse Launcher's GitHub page.
- [x] **APP-4** Data folder: `ys-compass-data` beside the binary with a `portable` file, otherwise
  the platform folder.
  - [ ] **In-app (Windows):** with `portable` beside the exe, the data folder is created beside it;
    without, it's `%LOCALAPPDATA%\ys-compass`.
  - [x] **In-app (Linux):** without the marker, the data folder is `$XDG_DATA_HOME/ys-compass`.
  - [x] **In-app (Linux):** a `compass.toml` that won't parse is renamed
    `compass.toml.broken-<unix time>` and Compass starts on defaults; one it can't read (a folder
    in its place) stops startup with the reason on stderr and stays where it is.
  - [ ] **In-app (Windows):** same, with the reason in a message box instead of on stderr.
- [x] **APP-5** Locales: the first start picks the system language; the seven non-Latin languages
  switch the UI face to the system font.
  - [x] **In-app (Linux):** pick 日本語; the window redraws in the system face and the language
    list still draws every native name.
  - [ ] **In-app (Linux):** pick each of the 14 translated languages in turn; Home and Settings
    show no English and no text clipped out of its button or label.
  - [x] **In-app (Linux):** in de-de, Home, Quick Settings, Game Settings with Launch Options, App
    Settings, Mods, Network and both Server tabs, each scrolled to its end, show no text clipped
    out of its button or label.
  - [ ] **In-app (Linux):** in de-de, the Stop the Local Server and Exit? dialog shows its text and
    buttons unclipped.
  - [ ] **In-app (Windows):** on Windows 11, English draws in Segoe UI Variable; on a system
    without it, in Selawik.
- [ ] **APP-6** Install selector: the band's first combo picks the install Home shows, saved as
  `launcher.install`; the second picks its server mode, or the region while an install is added.
  - [x] **In-app (Linux):** with two Global installs listed, open the install combo; both are
    listed, the one on show checked, with "Add an Install…" under a separator. Picking the other
    shows it, and `compass.toml` reads its id under `install`.
  - [x] **In-app (Linux):** two installs with the same name are told apart by their folder names.
  - [x] **In-app (Linux):** Ctrl+1 and Ctrl+2 show the first and second install; Ctrl+3 with two
    listed does nothing.
  - [x] **In-app (Linux):** "Add an Install…" shows Install/Locate Game with the region combo in the
    second half; pick Mainland China and `compass.toml` reads `region = "cn"`. The install combo
    then picks a listed install again, back on its own region.
  - [ ] **In-app (Linux):** after "Add an Install…", cancel the install flow; Install/Locate Game
    stays on show.
  - [x] **In-app (Linux):** open the server mode combo; Official, Offline, Hosted and Local server
    are listed, the install's own checked. Picking Local server writes
    `server_mode = "local_server"` for that install only, and Offline `server_mode = "offline"`.
  - [ ] **In-app (Linux):** with a Global install, Change Game Location on a second Global game
    folder re-points that install; `compass.toml` still lists one Global install.
  - [ ] **In-app (Linux):** start with two Global installs in `compass.toml`; Home shows the first,
    and after a setting changes both are still in the file.
  - [ ] **In-app (Linux):** switch the language; the server mode and region names follow it.
  - [ ] **In-app (Linux):** open the region combo; the menu opens under it at its width, left
    aligned, the picked region filled with an accent pill at its left, in dark and light.
  - [ ] **In-app (Linux):** with Orca, the open region menu reads the picked region as checked.
  - [ ] **In-app (Linux):** start with a `compass.toml` that has only a Mainland China install and
    no `region` under `[launcher]`; Home shows that install, not Install/Locate Game.
  - [ ] **In-app (Linux):** with a Global install listed, pick "Add an Install…", then Mainland
    China, and locate a scratch CN game folder; Home shows it and both installs are listed.
  - [ ] **In-app (Linux):** switch to an install of a region whose art differs; the old art and
    accent stay until the new art loads, with no flash of the fallback accent.
  - [ ] **In-app (Windows):** same as the first.
- [x] **APP-7** Accent: taken from the background art's dominant colour, lifted for dark and
  darkened for light, with a fallback until the art is read.
  - [x] **In-app (Linux):** with the art loaded, the nav indicator takes the art's tone, light in
    dark mode and deep in light mode.
  - [ ] **In-app (Linux):** pick a region whose art differs; the accent changes once it loads.
- [ ] **APP-8** Elevated broker (Windows): one UAC prompt at startup starts a helper that launches
  the game, only when its publisher signed it, and writes the Offline server's HKLM values;
  nothing else runs elevated, and each companion keeps a prompt of its own. It checks each game at
  startup and holds its exe locked until Compass exits or a job writes it, so a launch skips the
  signature check. A game on a removable disk is checked at every launch instead, and one on a
  share doesn't launch.
  - [ ] **In-app (Windows):** start Compass; one UAC prompt names YS Compass. Accepted, Task
    Manager's Details tab shows a second `ys-compass.exe` with Elevated "Yes", and Start Game
    starts the game with no prompt of its own and the game's window in front of Compass.
  - [ ] **In-app (Windows):** decline the startup prompt; Compass opens as usual. Start Game shows
    the prompt again and, accepted, starts the game. Declined there too, Home says to accept the
    administrator prompt, and the game folder is as it was.
  - [ ] **In-app (Windows):** end the elevated `ys-compass.exe` in Task Manager, then press Start
    Game; a new prompt shows and, accepted, the game starts.
  - [ ] **In-app (Windows):** on an Offline install, delete `ServerSha256` (`reg delete
    "HKLM\Software\Open Shen" /v ServerSha256 /reg:64`) from an elevated prompt; Start Game
    writes it back with no prompt beyond the startup one, matching `certutil -hashfile`.
  - [ ] **In-app (Windows):** add `COMPASS_CHECK=1` to the install's environment variables and
    start the game; Process Explorer's Environment tab for the game shows it.
  - [ ] **In-app (Windows):** add `PATH` (then `DOTNET_X`) to the install's environment variables
    and press Start Game; Home shows the helper couldn't do it, the log names the variable, and
    no game starts.
  - [ ] **In-app (Windows):** point an install at a scratch folder holding a copy of
    `C:\Windows\notepad.exe` named `GenshinImpact.exe` and an empty `GenshinImpact_Data` folder;
    Start Game shows the helper couldn't do it, the log says it isn't signed by the game's
    publisher, and Notepad doesn't open.
  - [ ] **In-app (Windows):** list that scratch folder too, then start Compass and accept the
    prompt; nothing shows, the log says the helper refused it at startup, and Start Game on it
    still refuses.
  - [ ] **In-app (Windows):** start Compass with an install listed and accept the prompt; the log
    says the helper checked and locked its game exe. Start Game then starts the game with no
    signature pause, and so does a second Start Game after it exits.
  - [ ] **In-app (Windows):** with Compass running and its startup check logged, try to rename the
    game's folder in Explorer, and to open its `GenshinImpact.exe` for writing from PowerShell
    (`[IO.File]::Open('<exe>', 'Open', 'ReadWrite')`); both fail as in use. The same goes for a
    writable mapping (`[IO.MemoryMappedFiles.MemoryMappedFile]::CreateFromFile('<exe>', 'Open')`).
  - [ ] **In-app (Windows):** start a repair from Compass while the lock is held; it runs to the
    end with no sharing violation. The log then says the helper checked the exe again, and the
    next Start Game pauses for no signature check.
  - [ ] **In-app (Windows):** on a scratch copy of an install, Delete from disk removes the game's
    files, and on another, Remove from the list then lets Explorer rename its folder. After
    Locate points an install at a new folder, Explorer can rename the old one, the log says the
    helper locked the new one, and the next Start Game has no signature pause.
  - [ ] **In-app (Windows):** on a scratch copy of an install whose exe the startup check locked,
    delete its `GenshinImpact_Data` folder, then Install into that folder; the install writes the
    exe with no sharing violation.
  - [ ] **In-app (Windows):** quit Compass; the exe opens for writing from PowerShell again, and
    the game's folder renames in Explorer.
  - [ ] **In-app (Windows):** with Compass closed, map the exe writable from PowerShell and keep
    it (`$m = [IO.MemoryMappedFiles.MemoryMappedFile]::CreateFromFile('<exe>', 'Open')`, then
    `$v = $m.CreateViewAccessor()`), and start Compass; the log says the helper refused the exe at
    startup, and Start Game is refused too. After `$v.Dispose(); $m.Dispose()`, Start Game starts
    the game after a signature pause, and the one after it with none.
  - [ ] **In-app (Windows):** Locate an install on a network share (then one under
    `\\wsl.localhost\<distro>\`); the log says the helper refused it at startup as a share
    path, and Start Game shows the helper couldn't do it, with no game started.
  - [ ] **In-app (Windows):** list an install on a USB stick; the log says the helper won't lock
    it, each Start Game starts the game after a signature pause, and the exe stays writable from
    PowerShell while Compass runs and the game is closed.
  - [ ] **In-app (Windows):** on a scratch copy of an install, with Compass closed, run a
    Herpaderping-style swap on its exe (write a payload, map it as an image section, write the
    signed bytes back, close the write handle, keep the section), then start Compass and press
    Start Game; the log says the helper refused the exe at startup, and Start Game shows the
    helper couldn't do it, the log naming a program still mapping it. With the section closed
    first, the startup check locks the exe and the game that starts is the genuine one (Process
    Explorer's image signature).
  - [ ] **In-app (Windows):** on a scratch copy of an install, set the exe read-only
    (`attrib +r <exe>`) with Compass closed, then start Compass and press Start Game; Home shows
    the helper couldn't do it, and the log says the exe won't open for writing, read-only named
    among the causes.
  - [ ] **In-app (Windows):** on a scratch copy of an install, compress the exe with Compass
    closed (`compact /c /exe:lzx <exe>`), then start Compass; the log says the helper checked
    and locked it, Start Game starts the game, and the exe still won't open for writing.
  - [ ] **In-app (Windows):** list a scratch copy of an install inside a OneDrive folder, with
    its exe online-only (then always kept on this device); the log says the helper refused it at
    startup as a cloud file, and Start Game shows the helper couldn't do it, with no game started.
  - [ ] **In-app (Windows):** list a scratch copy of an install on an NTFS volume with no change
    journal (a test VHD, after `fsutil usn deletejournal /d <drive>:`); the log says the helper
    won't lock it, as it isn't in its drive's change journal, and each Start Game starts the game
    after a signature pause.
  - [ ] **In-app (Windows):** on a scratch copy of an install, keep a read handle on its exe open
    from PowerShell (`$h = [IO.File]::Open('<exe>', 'Open', 'Read', 'ReadWrite, Delete')`), start
    Compass so the helper checks and locks it, and note `fsutil usn readdata <exe>`. Change its
    timestamp (`(Get-Item <exe>).LastAccessTime = Get-Date`); the USN moves. Start Game (a full
    check and a new close record), then change the timestamp again; the USN moves again, and the
    next Start Game pauses for a signature check. If the second change leaves the USN, the fast
    path has to go.
  - [ ] **In-app (Windows):** with the lock held on a scratch copy of an install, register a sync
    root over its folder and, through a `WRITE_DAC` handle, run `CfConvertToPlaceholder` (mark in
    sync, dehydrate) then `CfRevertPlaceholder` on its exe, the provider serving an unsigned
    payload; Start Game then pauses for a signature check and refuses, and no payload runs.
  - [ ] **In-app (Windows):** with the lock held on a scratch copy of an install, run woftool's
    stream-rename route on its exe (a named stream renamed to `:WofCompressedData`, then the WOF
    reparse point set); whether or not it gets through, Start Game never starts unsigned bytes.
  - [ ] **In-app (Windows):** on a scratch copy of an install whose exe an elevated tool backed
    with a WIM (`WofSetFileDataLocation`, `WOF_PROVIDER_WIM`), start Compass; the log says the
    helper refused it at startup as a reparse point.
  - [ ] **In-app (Windows):** on a machine with Smart App Control (or an ISG policy) on, run the
    game once, check `fsutil file queryEA <exe>` lists a `$KERNEL.` attribute, then restart
    Compass; the log says the helper checked and locked the exe, and Start Game starts the game.
  - [ ] **In-app (Windows):** in Developer Mode, make `C:\pipetest` a directory symlink to
    `\\localhost\pipe\`, serve a pipe named `GenshinImpact.exe` from an unelevated PowerShell
    (`NamedPipeServerStream`, then `RunAsClient` reading `WindowsIdentity.GetCurrent()`), and
    Locate an install at `C:\pipetest`, then press Start Game; the server sees the broker at
    Identification level only, never Impersonation, and nothing launches.
  - [ ] **In-app (Windows):** with Compass running, add an existing game folder through Add
    (then one found by detection); the log says the helper checked and locked its exe, and its
    first Start Game has no signature pause.
  - [ ] **In-app (Windows):** with the lock held, Start Game; the game reaches the world and its
    protection raises no error for the whole session.
  - [ ] **In-app (Windows):** with the lock held, turn on a wrapping companion (XXMI) and press
    Start Game; the companion starts the game, which reaches the world.
  - [ ] **In-app (Windows):** turn on a mod with a companion (`before`) and press Start Game; a
    separate UAC prompt names the companion's exe, a downloaded one also shows Windows'
    downloaded-file warning, and the game itself starts with no further prompt.
  - [ ] **In-app (Windows):** quit Compass; the elevated `ys-compass.exe` exits within a second,
    and a running game keeps running.
  - [ ] **In-app (Windows):** quit Compass while the startup prompt is still open, then start
    Compass again before answering it; the new Compass opens its own window.
  - [ ] **In-app (Windows):** decline the startup prompt, then download the server on the Server
    page; no prompt shows, and the log says the next Offline launch registers the server.
  - [ ] **In-app (Windows):** while the broker runs, from an unelevated PowerShell, find the pipe
    (`Get-ChildItem \\.\pipe\ | Where-Object Name -like 'ys-compass-broker-*'`) and connect to it
    (`[System.IO.Pipes.NamedPipeClientStream]::new('.', '<name>', 'InOut')`, then `.Connect(1000)`);
    it times out, and the next Start Game still starts the game.
  - [ ] **In-app (Windows):** from an elevated PowerShell, run `ys-compass.exe --broker
    \\.\pipe\ys-compass-broker-00 $PID`; it exits straight away, since its parent is
    PowerShell, not Compass's exe.
  - [x] **In-app (Linux):** start Compass; one `ys-compass` process runs, none with `--broker`.
- [x] **APP-9** Logs: Additional Settings' Log Level (Error to Trace, Info by default) applies at
  once, and App Files Management's Save Logs copies the newest log to the Downloads folder.
  - [x] **In-app (Linux):** at Info, hold a connection to `compass.socket`'s socket past 2 s; no
    line is logged. Pick Debug and do it again; "a second launch stalled for 2s" is logged at DEBUG
    without a restart, and `compass.toml` reads `log_level = "debug"`.
  - [x] **In-app (Linux):** restart with Debug saved; Compass's own DEBUG lines are logged from
    the start, dependencies keep their INFO lines (`gpui_wgpu`, `wgpu_hal`), and none logs below
    INFO.
  - [x] **In-app (Linux):** start with `RUST_LOG=info`; the note under Log Level says `RUST_LOG`
    decides the level, the combo is disabled at its width and opens no menu, and the saved Debug
    logs nothing at DEBUG.
  - [x] **In-app (Linux):** start with `RUST_LOG` empty; there's no note, and the saved Debug
    applies. Start with `RUST_LOG=debug,wgpu=loud`; a WARN says `RUST_LOG` is ignored, there's no
    note, and the saved Debug applies.
  - [x] **In-app (Linux):** with `user-dirs.dirs` pointing Downloads at a scratch folder and the
    day before's `compass.<date>.log` present, press Save Logs; `ys-compass-<date>.log` lands
    there holding the day before's file, then the newest, and a notification gives its path. A
    second press saves `ys-compass-<date> (2).log`. A stray `compass.old.log` is never copied.
  - [x] **In-app (Linux):** while a save is held (the day before's log is a FIFO), Save Logs is
    disabled and further presses do nothing; once it finishes, one ` (3)` copy exists and the
    button is enabled again.
  - [x] **In-app (Linux):** with Downloads pointing at a missing folder, Save Logs says there's no
    Downloads folder and writes nothing.
  - [ ] **In-app (Linux):** with `RUST_LOG` set and Orca running, reach the disabled Log Level
    combo with Orca's review keys (Tab skips it); Orca reads the `RUST_LOG` note after the level.
  - [ ] **In-app (Windows):** Save Logs saves to the Downloads known folder, a second press adds
    ` (2)`, and picking Debug logs DEBUG lines without a restart.
- [ ] **APP-10** App icon: the Open Shen logo marks the exe, the window and the desktop entry.
  - [ ] **In-app (Windows):** Explorer shows the logo on `ys-compass.exe`, and the running window
    shows it in its taskbar button and Alt+Tab.
  - [ ] **In-app (Linux):** integrate the AppImage with Gear Lever; the app menu entry shows the
    logo, and under Wayland the running window's taskbar entry shows it too.
  - [ ] **In-app (Linux):** under an X11 session, the running window's taskbar entry shows the
    logo.
- [ ] **APP-11** Self-update: a release build checks autopatch 30 s after start and every 6 hours,
  offers a newer version in Collapse's "Update is Available!" dialog, downloads and verifies it,
  swaps it in beside the running file and restarts into it.
  - [ ] **In-app (Linux):** run an older release binary from a scratch folder; about 30 s in the
    dialog shows Current Version and New Version, and the inbox gets an "Update to X is available!"
    row. Remind Me Later closes it, and it doesn't open again this session.
  - [ ] **In-app (Linux):** press Update Now; the dialog shows the progress and sizes, then "Version
    has been updated to X!", and Compass exits and comes back as the new version. Only the new
    binary is left beside it after the next check, with the old one's permissions.
  - [ ] **In-app (Linux):** press Cancel mid-download; the dialog offers the update again and no
    `.new` or `.new.part` file is left beside the binary.
  - [ ] **In-app (Linux):** with a game started from Compass, a job running, or the Local server up,
    Update Now is disabled and the reason shows under it; stopping that enables it again. A game
    started during the download makes the swap refuse, and the game keeps running.
  - [ ] **In-app (Linux):** from an AppImage older than the newest release that has the updater
    (no released AppImage has one yet, so a build with its version lowered), press Update Now;
    Compass downloads the new AppImage, swaps it in over the `$APPIMAGE` file and restarts into it.
    The new AppImage stays executable, and after the next check no `.new` or `.old` copy is left
    beside it.
  - [ ] **In-app (Linux):** with the binary's folder read-only, Update Now says the folder can't be
    written to and the running binary is untouched.
  - [ ] **In-app (Linux):** turn off Automatically Check for Updates; a restart checks nothing. App
    Settings' Check for Update still checks, and says "You are using the latest version." when it
    is.
  - [ ] **In-app (Linux):** swap in a new binary that exits with an error at once, or within 10 s
    of starting; the old one is put back and started instead.
  - [ ] **In-app (Linux):** start the bare binary from another AppImage app (its `APPIMAGE` set);
    Compass updates its own binary and leaves the other app's file alone.
  - [ ] **In-app (Linux):** with automatic checks off, turn them on; a check runs at once. With
    them off, a leftover `.old` beside the binary is still deleted.
  - [ ] **In-app (Linux):** press Play while "Version has been updated" shows (after Ctrl+Q closed
    the dialog); the old binary is put back and the update is offered again with the reason.
  - [ ] **In-app (Windows):** run an older release exe and press Update Now; the running exe is
    renamed to `.old`, the new one starts, and the next check deletes the `.old` file.

- [ ] **APP-12** Windows touchscreen: one finger taps, scrolls and drags supported controls;
  two fingers pan a scroll region without triggering the controls underneath.
  - [ ] **In-app (Windows):** tap the navigation, a toggle, a combo option and a dialog button;
    each action fires once, and sliding over those controls scrolls without activating them.
  - [ ] **In-app (Windows):** scroll App Settings with one finger and release with momentum;
    drag a scrollbar thumb and select text by holding and dragging in a text box.
  - [ ] **In-app (Windows):** put two fingers on App Settings and pan vertically and horizontally;
    scrolling stays with its starting region. Lift either finger, then the other; no button fires
    and the next single-finger tap works. A third finger cancels the current scroll.
  - [ ] **In-app (Windows):** while a touch is held, switch to another application, minimize
    Compass, or let another window take capture; returning leaves no stuck touch or pressed
    control, and a new tap and a new two-finger scroll work.
  - [ ] **In-app (Windows):** repeat taps and scrolling at 100%, 150% and 200% display scaling,
    then move the window between monitors with different scaling; touches target the visible
    controls and the scroll threshold has the same logical size.
  - [ ] **In-app (Windows):** drag the bare top band with a finger; the window moves. Touching
    a band control operates it without moving the window.
  - [ ] **In-app (Windows):** after touch input, use the mouse, a pen, a precision touchpad and
    Tab/Enter; their existing clicks, drags, scrolling and focus behavior still work.

### GAME: installs and jobs

- [ ] **GAME-1** Install: downloads the live build and the chosen voice packs into a new folder.
  - [ ] **In-app (Windows):** install into an empty folder with English; progress counts manifests
    1 to 2, then `config.ini` reads the live `game_version` and `audio_lang_14` lists `English(US)`.
  - [ ] **In-app (Linux):** same into a scratch folder.
  - [ ] **In-app (Linux):** cancel an install part way, rerun it, and it resumes.
  - [ ] **In-app (Linux):** press Cancel straight after Install, before the progress moves; the
    job reads Canceled and nothing is downloaded.
  - [ ] **In-app (Windows):** pick a folder under `C:\Program Files`; the install refuses as not
    writable before it downloads anything.
  - [ ] **In-app (Linux):** install with English, and cancel once the game's manifest (1 of 2)
    finishes; `.compass_patching` is in the folder, no `config.ini` is written, and Home shows
    Update, not Start Game.
  - [ ] **In-app (Linux):** install into a game folder on an ntfs3 mount; it moves every staged
    file into the game and `.downloading` is gone.
- [ ] **GAME-2** Update: patches from a version in `diff_tags`, repairs from anything older.
  - [ ] **In-app (Windows):** update a previous-version install; it patches and `game_version`
    reads the live version, with every other `config.ini` key unchanged.
  - [ ] **In-app (Linux):** same, on a scratch copy.
  - [ ] **In-app (Linux):** update a scratch install older than every `diff_tags` entry; it
    repairs to the live version.
  - [ ] **In-app (Linux):** cancel an update part way, then Update again; it patches only the
    manifests left instead of repairing.
  - [ ] **In-app (Linux):** after an update that fails (not cancelled) once fischl has moved some
    files, Home shows Resume, which finishes the patch without a full verify.
- [ ] **GAME-3** Preload: stages the next version, then Update applies it without downloading.
  - [ ] **In-app (Windows):** preload while `pre_download` is up; once live, Update patches
    without a download and `.patching` is gone afterwards.
  - [ ] **In-app (Linux):** same, on a scratch copy.
  - [ ] **In-app (Linux):** on an install behind the live version, Preload refuses and says to
    update first.
- [ ] **GAME-4** Repair: fixes the game and every installed voice pack, deleting nothing else.
  - [ ] **In-app (Windows):** delete a game file and add a `dxvk.conf` the manifests don't list;
    repair restores the first, and the `dxvk.conf`, `ScreenShot/`, `BeyondAssets/`, `config.ini`
    and the voice packs survive.
  - [ ] **In-app (Linux):** same, on a scratch copy.
- [ ] **GAME-5** Launch on official servers, with Running while the game is up.
  - [ ] **In-app (Windows):** with the startup prompt accepted, press Start Game; the game starts
    with no prompt of its own, Running shows until it exits and the session's length is reported.
  - [ ] **In-app (Linux):** press Start Game through the install's runner; Running shows until the game
    exits and the session's length is reported.
  - [ ] **In-app (Linux):** Start Game is disabled while an update runs on that install.
  - [ ] **In-app (Linux):** with the game running from another folder, a second install shows
    its own state ("Select a Runner…"), not Running.
  - [ ] **In-app (Linux):** with the game running from another folder, a repair on a scratch
    install isn't refused as the game running.
  - [ ] **In-app (Linux):** on a scratch install in Local server mode whose runner needs the Steam
    Linux Runtime, press Cancel while it downloads; the launch stops, and the folder holds no
    `AstrolabeOrig.dll`, no patch in `Plugins` and no mod file.
- [ ] **GAME-6** Every job refuses while the game is running.
  - [ ] **In-app (Windows):** with the game open, start a repair; it refuses with "the game is
    running" and touches nothing.
  - [ ] **In-app (Linux):** same, with the game running under its runner.
- [ ] **GAME-7** Jobs start on a vanilla folder: the patch and placed mods are removed first.
  - [ ] **In-app (Linux):** with the client patch and a mod applied, start a repair; it starts
    only after the original `Astrolabe.dll` is back and the mod files are gone.
- [ ] **GAME-8** Add an install: Collapse's install flow for the region on show: an install
  another launcher left, the folder, the voice packs, then the size against the free space.
  - [ ] **In-app (Linux):** with another launcher's install of the region on this computer, the
    flow opens on "Existing Installation Detected!" naming its folder; "Use Existing Installation"
    adds it and Home shows its installed version; nothing in the folder changes.
  - [ ] **In-app (Linux):** "Keep Installing It" moves on to "Locating Installation Folder", which
    names the default directory under the data folder.
  - [x] **In-app (Linux):** the dialog sits centred with no light frame, its buttons centred:
    "Use Default Directory" in the accent, "Locate Directory", then Cancel. Dark and light.
  - [ ] **In-app (Linux):** "Locate Directory" on a non-empty scratch folder that isn't a game
    folder shows the reason in red and stays on the step.
  - [ ] **In-app (Linux):** "Locate Directory" on a scratch game folder goes to "Existing
    Installation Detected!" for it, and "Use Existing Installation" adopts it.
  - [x] **In-app (Linux):** the voice step opens on "Choose Audio Language" with English ticked and
    "(Default: English)" in its text; in de-de, "Audiosprache wählen" and "(Standard: Englisch)".
  - [ ] **In-app (Linux):** in every locale, the folder step's three buttons stay inside the dialog.
  - [ ] **In-app (Linux):** with every voice pack unticked, Next is disabled.
  - [ ] **In-app (Linux):** on an empty scratch folder, "Ready to Install" shows the folder, the
    packs, a required size that grows with each pack and the volume's free space; Install starts
    the download and Home counts it (cancel within seconds).
  - [ ] **In-app (Linux):** on a volume with less free space than the download (a small tmpfs),
    the title reads "Insufficient Disk Space" on the critical red strip with the circle-xmark
    glyph, both figures show and Install is disabled.
  - [ ] **In-app (Linux):** add the same folder twice, once through a symlink; the second time
    says "This folder is already listed" and adds nothing.
  - [ ] **In-app (Windows):** adopt an existing HoYoPlay install through the flow; Home shows its
    version.
  - [ ] **In-app (Linux):** with a Global install in `games/os`, add a second Global install; the
    default directory is `games/os-2`, and both installs are listed after it's added.
  - [ ] **In-app (Linux):** remove the newest install, add another; `compass.toml` gives it a new
    id, not the removed one's.
- [ ] **GAME-9** Detect installs: the install flow first looks for the installs other launchers
  know about, offers the shown region's and lists the rest in empty regions.
  - [ ] **In-app (Linux):** with no installs and another launcher's Global install on disk, Home's
    Install/Locate Game offers it in "Existing Installation Detected!"; "Use Existing Installation"
    lists it as "Genshin Impact (Global)" and Home shows Start Game.
  - [ ] **In-app (Windows):** same, with HoYoPlay installed.
  - [ ] **In-app (Windows):** with the install on a local drive, its folder shows as
    `B:\GameLibrary\...` in the dialog and Game Settings, never `\\?\B:\...`; an install saved as
    `\\?\B:\...` by an older Compass shows plainly after a restart and still starts. On a mapped
    or network drive the folder may still show as `\\?\UNC\...`.
  - [ ] **In-app (Linux):** with a CN install on disk and Global on show, Install/Locate Game lists
    the CN install, says "Added 1 detected installation." and Global stays on show.
  - [ ] **In-app (Linux):** with Global listed in an empty folder, Quick Settings' Change Game
    Location on a game folder re-points the Global install with no detection, and Home shows
    Start Game; on a folder another install lists, or a CN game folder, it shows an error
    notification and changes nothing.
- [ ] **GAME-10** Remove install: Collapse's "Uninstalling Game" dialog; forgets the install, and
  deletes the folder only when asked.
  - [x] **In-app (Linux):** Home's uninstall entry opens "Uninstalling Game: <name>" on the
    critical red strip with the circle-xmark glyph, naming the folder, with Uninstall and then
    Cancel, the accent default, centred.
  - [x] **In-app (Linux):** Uninstall with the box unticked drops it from `compass.toml`
    and the folder stays.
  - [ ] **In-app (Linux):** tick "Delete Game Folder"; the description turns into the
    red warning naming the folder.
  - [ ] **In-app (Linux):** tick the box on a folder that isn't a game folder; Uninstall shows the
    reason in the dialog, stays open and keeps the install.
  - [ ] **In-app (Linux):** tick the box on a scratch game folder that also holds `notes.txt` and
    `MyMods/`; the dialog lists both as staying, and after Uninstall only they are left.
  - [x] **In-app (Linux):** tick the box on an install added through a symlinked folder; the
    dialog says the real folder's game files won't be deleted, and Uninstall removes only the link.
    With Delete Linked Game Files ticked too, it deletes the real folder, then the link.
  - [x] **In-app (Linux):** tick the box on an install whose parent folder is a symlink; Uninstall
    refuses with "is a link", naming the folder, until Delete Linked Game Files is ticked too, then
    deletes the game's files through the link.
  - [ ] **In-app (Linux):** while the delete runs, the Start button shows the install as being
    removed and no job or Start Game can start on it.
  - [ ] **In-app (Linux):** tick "Delete Wine Prefix" on an install whose prefix is under
    `<data>/prefixes`; the prefix folder is gone after Uninstall. A prefix elsewhere offers no box.
  - [x] **In-app (Linux):** same, with that prefix a symlink; the install leaves the list, the
    link's target stays, and the toast reads "Unable to finish uninstalling <name>. Unable to
    delete the Wine prefix."
  - [ ] **In-app (Linux):** on a scratch install with a `patch_swap` record and the patch in
    `Plugins`, Uninstall with the box unticked puts the original `Astrolabe.dll` back first, then
    drops the install; with the game running from it, "was not removed" shows and nothing changes.
- [ ] **GAME-11** Game settings: text and voice language, window mode and resolution, written where the game reads them.
  - [ ] **In-app (Linux):** on a scratch copy with its own prefix, open Game Settings; the four
    values match the game's own settings menu.
  - [ ] **In-app (Linux):** pick Japanese text, Korean voice, Fullscreen and 1920 x 1080, start
    the game; it opens fullscreen at 1920 x 1080 with Japanese text and Korean voices, and every
    other setting is as it was.
  - [ ] **In-app (Linux):** each of the 15 text languages and 4 voices, picked here, is the one
    the game shows.
  - [ ] **In-app (Linux):** while the game runs, the page shows "Game is Currently Running!"
    instead of its controls, and `user.reg` doesn't change.
  - [ ] **In-app (Linux):** while the game runs, switching between Game Settings and Game Repair
    leaves the ring and "Game is Currently Running!" in the same place.
  - [x] **In-app (Linux):** with no install in the region on show, Game Settings shows "You cannot
    use this feature as the selected region is not installed!" under a full accent ring, with the
    subtitle in SemiBold.
  - [ ] **In-app (Linux):** type `-screen-width 1280 -screen-height 720` under Start-up Arguments
    and press Enter; `compass.toml` lists both pairs in `launch_args` and the game opens at
    1280 x 720.
  - [x] **In-app (Linux):** type `-popupwindow` under Start-up Arguments and Tab away;
    `compass.toml` saves `launch_args = ["-popupwindow"]`.
  - [x] **In-app (Linux):** type more Start-up Arguments and, with the box still focused, press
    Retry; `compass.toml` saves them without a Tab.
  - [ ] **In-app (Linux):** an install whose prefix has never run the game shows "Please run the
    game first to generate the necessary files…" with Retry; after one launch, Retry shows the
    four values.
  - [ ] **In-app (Linux):** change a setting in the game, close it; the page shows the new value
    without a restart (pressing Retry is fine if `wineserver` hadn't saved yet).
  - [ ] **In-app (Linux):** with `WINEPREFIX=<prefix>/pfx wineserver -p` running, a pick shows
    the Wine-still-running message and `user.reg` doesn't change.
  - [ ] **In-app (Linux):** point the Launch Options section at another prefix; the page reads and writes that
    prefix's `user.reg` without a restart.
  - [ ] **In-app (Linux):** set Windowed at 1280 x 720 here after the game last ran fullscreen at
    another size; the game opens with these values, not the mode its own menu last saved
    (`currWindowResolutionIndex` in `GENERAL_DATA` is left as it was).
  - [ ] **In-app (Windows):** same as the first two checks, against the registry.
  - [ ] **In-app (Windows):** on a CN or Bilibili install, the values read from
    `HKCU\Software\miHoYo\原神`.
- [ ] **GAME-12** Game Repair page: a full check repairs the install, with Collapse's progress
  columns and the files that couldn't be fetched.
  - [ ] **In-app (Linux):** on a scratch install, Full Check shows the phase as the status, speed
    and percent under Per File Progress, and part, sizes and time left under Total Progress; Cancel
    stops it and the status returns to the hint.
  - [ ] **In-app (Linux):** a repair started from Home shows its progress here too, and Full Check
    stays disabled while an update runs.
  - [ ] **In-app (Linux):** after a repair finishes, the status reads "Repair Completed!".
  - [ ] **In-app (Linux):** with the network cut mid-download, the status counts the files that
    couldn't be repaired and the table lists each with its error.
  - [ ] **In-app (Linux):** while the game runs, the page shows "Game is Currently Running!"; with
    no install in the region on show, the not-installed message.
- [ ] **GAME-13** Installed version without `config.ini`: read from the executable's release tag
  (`OSRELWin7.2.0`) and written to `config.ini`, so another launcher's install isn't re-verified.
  - [x] **In-app (Linux):** on a scratch folder holding a copy of the 7.2.0 `GenshinImpact.exe`,
    `pkg_version` and an empty `GenshinImpact_Data`, with no `config.ini`, listed as a Global
    install in `compass.toml` (not through the add flow); once the live version has loaded, Home
    shows a playable state (Start Game, Pre-Download, or "Select a Runner…" with no runner set),
    not Update, the log reads "config.ini had no game_version; read 7.2.0 from
    GenshinImpact.exe", and `config.ini` holds only `game_version=7.2.0`.
  - [ ] **In-app (Windows):** same.
- [ ] **GAME-14** Job network errors: a manifest fetch resumes a dropped body read, a failed job
  logs its cause, and an Update after a cancel starts clean.
  - [ ] **In-app (Linux):** on a scratch install with the link slowed to about 200 KB/s, start a
    Repair and, while the manifest downloads, reset its connection once (`sudo ss -K dst <cdn ip>`);
    the log shows one `fetch of <manifest url> failed after <n> bytes, retry 1 of 3` warning with
    the cause, the job carries on to verify, then cancel it before chunks download.
  - [ ] **In-app (Windows):** same, resetting the connection with TCPView's Close Connection.
  - [ ] **In-app (Linux):** same setup, reset the manifest's connection four times; after `retry 3
    of 3` the job fails and its `failed on` log line ends with the OS's own cause (an `os error`
    code) after the URL.
  - [ ] **In-app (Windows):** same, with TCPView; the line ends with Windows' own cause text.
  - [ ] **In-app (Linux):** cancel an Update while it verifies, then press Update again; the new
    job fetches the manifest and verifies again instead of failing within seconds.
- [ ] **GAME-15** Links in the game folder: jobs follow a folder link on a path they write and
  ignore every other link; they refuse a file link there, a link into another game, shared with
  another listed install, back into the game, broken or looping, and Uninstall removes links
  unless asked to delete the game's files behind them.
  - [x] **In-app (Linux):** on a scratch install whose `GenshinImpact_Data` is a link to another
    folder, with a tool folder linked beside the game, tick Delete Game Folder; the dialog says the
    linked folder's files won't be deleted and offers Delete Linked Game Files, unticked. Uninstall
    removes the game's files and the data link, and both targets keep every file.
  - [x] **In-app (Linux):** same, with Delete Linked Game Files ticked and a `notes.txt` the lists
    don't name in the data link's target; Uninstall deletes only the listed files there and the
    folders that empties, keeping `notes.txt`, the file beside the target and the tool folder.
  - [x] **In-app (Linux):** on a scratch install whose `GenshinImpact_Data` is a tmpfs mounted in a
    user namespace, Uninstall with Delete Game Folder leaves the mount and its files, and the
    folder above it; with Delete Linked Game Files ticked too, only the listed files there go.
  - [x] **In-app (Linux):** same, with `GenshinImpact_Data` a bind mount of a folder on the same
    drive; the dialog lists it as a linked location, and Uninstall with Delete Game Folder leaves
    every file in the bound folder.
  - [x] **In-app (Linux):** on a scratch install on btrfs whose `GenshinImpact_Data` is an
    unmounted subvolume, the dialog lists no linked location and Uninstall with Delete Game
    Folder deletes the whole folder, subvolume included.
  - [x] **In-app (Linux):** open the uninstall dialog with Delete Linked Game Files ticked, then
    add a folder link on a written path; Uninstall deletes nothing, shows "The linked folders have
    changed." and the dialog lists the new link.
  - [ ] **In-app (Linux):** on a scratch install one version behind whose `GenshinImpact_Data`
    links to another listed scratch install's data folder, press Update Game; it refuses with "is
    shared with another installation", naming the link. Uninstall with Delete Game Folder offers
    no Delete Linked Game Files box and removes only the link.
  - [x] **In-app (Linux):** with two listed scratch installs whose
    `GenshinImpact_Data/StreamingAssets` both link to one folder, Uninstall the first with Delete
    Game Folder; the dialog offers no Delete Linked Game Files box, and Uninstall removes the
    first install and its link while the shared folder keeps its files.
  - [ ] **In-app (Linux):** same two, press Repair on the first; it refuses with "is shared with
    another installation", naming its `StreamingAssets` link.
  - [x] **In-app (Linux):** with a second listed scratch install whose
    `GenshinImpact_Data/Plugins` links into the first's, open Uninstall on the first with Delete
    Game Folder; the dialog says "is shared with another installation", and Uninstall deletes
    nothing.
  - [x] **In-app (Linux):** with a listed scratch install inside another listed one's folder,
    Uninstall the inner one with Delete Game Folder; it's deleted and the outer one is untouched.
  - [ ] **In-app (Windows):** same two, with `GenshinImpact_Data` a junction onto another drive.
  - [ ] **In-app (Linux):** on a scratch install with `GenshinImpact_Data/Plugins` linked into a
    second scratch game folder Compass doesn't list, press Update Game; it refuses with "points
    into another game installation", naming the link, and neither folder changes.
  - [ ] **In-app (Linux):** on a scratch install whose `pkg_version` lists `UnityPlayer.dll`, linked
    to a file outside the game, press Update Game; it refuses with "is a link. Replace it with a
    real file or folder", and the linked file is unchanged.
  - [ ] **In-app (Linux):** same, with no `pkg_version` at all; Repair refuses the same way.
  - [ ] **In-app (Linux):** on a scratch install with its data folder linked onto another drive
    and a listed file there hard-linked to a copy, press Repair; it refuses with "is a hard link.
    Replace it with a copy of the file", naming that file, and the copy is unchanged.
  - [ ] **In-app (Linux):** on a scratch install with a broken link at
    `GenshinImpact_Data/webCaches`, press Repair; the repair runs, the link is ignored.
  - [ ] **In-app (Linux):** on a scratch install with its data folder linked onto another drive,
    press Repair; it repairs through the link, the space check counts only the files off the link
    and fischl's chunks on the game folder's drive, and the files land on the other drive.
  - [ ] **In-app (Windows):** same, with the data folder a junction onto another drive.
  - [ ] **In-app (Windows):** with the elevated helper running, Repair an install added through a
    junctioned game folder; the repair writes the files with no sharing violation.
  - [ ] **In-app (Linux):** on that install one version behind, press Update; it repairs to the
    live version through the link instead of patching.
  - [ ] **In-app (Linux):** on a scratch install in Local server mode with
    `GenshinImpact_Data/Plugins` linked out of the game folder, press Start Game; the launch
    refuses with "Unable to apply the client patch: … is a link" before anything is swapped in.
  - [ ] **In-app (Linux):** on a scratch install with a mod enabled and a top-level `mods` folder
    linked into another game folder, press Start Game; the launch refuses with "points into
    another game installation" and nothing is placed in the other folder.

- [x] **GAME-16** Restore one game file: Restore Files with no copy of the game's own
  `Astrolabe.dll` at hand downloads just that file of the installed version, checks it against
  `pkg_version`, puts it in place and deletes the download folder.
  - [x] **In-app (Linux):** on a scratch 7.2.0 install whose `pkg_version` lists the live
    `Astrolabe.dll` md5, with another server's `Plugins/Astrolabe.dll` and no original, press
    Restore Files in the "Custom Server Patch Detected" dialog; within seconds the game's own
    file is in `Plugins`, the other one is `Astrolabe.dll.aside`, no notice shows and
    `<data>/foreign/fetch/<install>` is gone.
  - [ ] **In-app (Linux):** same, with an md5 in `pkg_version` the download doesn't match; the
    notice reads "Unable to download Astrolabe.dll. Repair the game before playing.", the other
    server's file is still `Plugins/Astrolabe.dll` with a copy at `Astrolabe.dll.aside`, and the
    next Start Game opens the dialog again. A second failed Restore Files adds no `.aside-2`.
  - [x] **In-app (Linux):** same as the first, with the game's own `Astrolabe.dll` in `Plugins`
    and an older md5 in `pkg_version`; Start Game opens the dialog, Restore Files downloads the
    file, sets nothing aside and logs that `pkg_version` is stale.
  - [x] **In-app (Linux):** the first check on a CN install, with `YuanShen_Data`.
  - [ ] **In-app (Linux):** after Compass's own Update, then its Repair, `pkg_version` lists the
    md5 of the `Astrolabe.dll` in `Plugins`, and an Official Start Game opens no dialog.
  - [ ] **In-app (Linux):** same as the first, on an install one version behind live; the file
    of the installed version comes down, not the live one.
  - [ ] **In-app (Windows):** the first check.

- [ ] **GAME-17** Install a preload early: Quick Settings' Install Preload, behind an Error
  dialog, moves an install on the live version to its finished preload before that version is out;
  Start Game on Official stays disabled until it is.
  - [ ] **In-app (Linux):** on a scratch copy on the live version with a finished preload while
    `pre_download` is up, Quick Settings shows Install Preload under Repair Game. With no finished
    preload, with the game running, or once the version is out, it doesn't.
  - [ ] **In-app (Linux):** press Install Preload; the "Install Preload Early?" dialog says the
    game can't be played on Official until the version is released, and Cancel, the accent
    default, closes it with nothing started.
  - [ ] **In-app (Linux):** confirm it on the scratch copy; the job verifies the preload without
    downloading it again, then patches without a download. `config.ini` reads the preload's
    version, and `.patching` and `.compass_patching` are gone.
  - [ ] **In-app (Linux):** after that, on Official, Start Game is disabled under a "Version Not
    Yet Released" info bar; switched to Local server it starts. Repair Game is still offered.
  - [ ] **In-app (Linux):** on that early install, Repair Game rolls it back to the live version;
    `config.ini` reads it and the preload is offered again.
  - [ ] **In-app (Linux):** cancel the install while it patches; Home shows Resume, which finishes
    it against the preload instead of repairing back to the live version.
  - [ ] **In-app (Linux):** once the version is out, the same install shows Start Game and Update
    has nothing to download.
  - [ ] **In-app (Linux):** with one staged blob in `.patching/chunk` truncated, Install Preload
    downloads only that blob again before any game file changes.
  - [ ] **In-app (Linux):** on a scratch copy with `GenshinImpact_Data/Plugins` linked out of the
    folder, Install Preload refuses with "… is a link" and changes nothing.
  - [ ] **In-app (Linux):** on a game folder on an ntfs3 mount, Install Preload moves every
    staged file into the game; `.patching` is gone and no "No such file or directory" fails it.
  - [ ] **In-app (Linux):** after an early install that fails (not cancelled) once some files have
    moved, Home shows Resume, which finishes it against the preload without a full verify.
  - [ ] **In-app (Windows):** the third and fourth checks.

### LINUX: runners and launching

- [ ] **LINUX-1** Runners: downloaded GE-Proton, Proton-CachyOS and Proton-EM, Steam's own Protons
  and system Wine, with a warning below each family's floor.
  - [ ] **In-app (Linux):** download the latest GE-Proton, Proton-CachyOS and Proton-EM; each
    lands in `<data>/runners/<tag>/` and is listed.
  - [ ] **In-app (Linux):** a Proton installed by Steam (`Proton - Experimental`, or one in
    `compatibilitytools.d`) is listed and launches the game in place.
  - [ ] **In-app (Linux):** deleting a runner an install uses is refused with the install's name.
- [ ] **LINUX-2** Launch through Proton in the Steam Linux Runtime, or through system Wine.
  - [ ] **In-app (Linux):** a new prefix gets its first run (`pfx/user.reg` appears), then the
    game starts under GE-Proton.
  - [x] **In-app (Linux):** the game starts under Proton-CachyOS.
  - [ ] **In-app (Linux):** GE-Proton10-26 starts the game through sniper
    (`<data>/steamrt/steamrt3/_v2-entry-point`).
  - [ ] **In-app (Linux):** GE-Proton 11 starts the game through steamrt4
    (`<data>/steamrt/steamrt4/_v2-entry-point`).
  - [ ] **In-app (Linux):** the first Start Game with no runtime downloaded shows the runtime's GB
    progress on Home; Cancel stops it, and a second install's Start Game waits for the first download.
  - [ ] **In-app (Linux):** the game starts under system Wine.
- [ ] **LINUX-3** Launch wrappers: gamemode, gamescope, MangoHud and a `%command%` template.
  - [ ] **In-app (Linux):** with gamemode on, `gamemoded` reports the game as registered.
  - [ ] **In-app (Linux):** with gamescope on and `-W 1280 -H 720`, the game opens in a 1280x720
    gamescope window.
  - [ ] **In-app (Linux):** with MangoHud on, its overlay shows in game.
  - [ ] **In-app (Linux):** a template `env FOO=1 %command%` starts the game.
- [ ] **LINUX-4** Launch Options section of Game Settings: runner, prefix, wrappers and environment variables per install.
  - [ ] **In-app (Linux):** the runner list shows Steam's Protons and system Wine; picking one
    saves it to `compass.toml` and Home's "Select a Runner…" turns into Start Game.
  - [ ] **In-app (Linux):** Download Latest GE-Proton shows its percentage, then the new runner
    is listed as "(downloaded)", selected and saved.
  - [ ] **In-app (Linux):** start Download Latest GE-Proton, then switch region and back, or
    change the language; the percentage carries on and the runner is still picked when it ends.
  - [ ] **In-app (Linux):** "Select a Runner…" on Home opens Game Settings, whose Launch Options
    section holds the runner, then the gamescope, MangoHud and gamemode switches, then the prefix
    and the environment variables; Quick Settings has no launch options sheet.
  - [x] **In-app (Linux):** a wrapper that isn't on `PATH` has its switch disabled and says
    "<binary> is not installed".
  - [ ] **In-app (Linux):** with a `linux` table a newer Compass wrote (an unknown key), the section
    says it was saved by a newer version and saving another install keeps the table unchanged.
  - [x] **In-app (Linux):** type a Wine prefix and Tab away; `compass.toml` saves it. Clear it and
    Tab away; the key is gone.
  - [ ] **In-app (Linux):** an install detected with another launcher's `.../pfx` prefix starts
    the game in that prefix, with no first run and no nested `pfx/pfx` folder.
  - [x] **In-app (Linux):** Browse… sits beside the Wine Prefix box and Tab from the box reaches it.
  - [ ] **In-app (Linux):** a screen reader names the button beside the Wine Prefix box "Browse…".
  - [ ] **In-app (Linux):** Browse… opens the system folder picker; the picked folder fills the
    Wine Prefix box and `compass.toml` saves it.
  - [ ] **In-app (Linux):** press Browse… again while its picker is open; no second picker opens.
  - [x] **In-app (Linux):** add three environment variables and Tab away, then remove the middle
    one; `compass.toml` holds the other two under the install's `env`, and focus moves to the
    next row's name, or to Add Variable after the last row.
  - [x] **In-app (Linux):** give two rows the same name; both say "Not saved: <name> is repeated"
    and `compass.toml` keeps that name's previous value until one is renamed or removed.
  - [x] **In-app (Linux):** with two rows repeated, type in one row's name; its error goes at the
    first key, and the other row's error still names the repeated variable.
  - [x] **In-app (Linux):** with one row in error, remove another row and edit a third;
    `compass.toml` drops the removed variable and saves the edit.
  - [x] **In-app (Linux):** name a row `WINEPREFIX`, then another `STEAM_COMPAT_TOOL_PATHS`; they
    say "Not saved: use Wine Prefix above" and "Not saved: reserved by the launcher", and neither
    reaches `compass.toml`.
  - [x] **In-app (Linux):** a value with spaces and quotes (`--a 'b c' "d"`) is saved as typed and
    shows unchanged after a restart.
  - [x] **In-app (Linux):** Tab runs name, value, remove along each row, then Add Variable; Enter on
    Add Variable adds a row with its name box focused.
  - [ ] **In-app (Linux):** a screen reader names a row's controls "Variable Name 1", "Value of
    DXVK_HUD" and "Remove DXVK_HUD".
  - [ ] **In-app (Linux):** with two rows both named `DXVK_HUD`, a screen reader names the second
    row's controls "Value of Variable 2" and "Remove Variable 2".

### OS: Open Shen modes, server, terminal

- [ ] **OS-1** Local server lifecycle: Compass writes `open-shen.toml`, waits for `/healthz`, and
  stops the server so every player is saved.
  - [x] **In-app (Linux):** with no `server/resources/keys` folder, press Start; `server.der`,
    `password.der` and `client/2.der` to `client/5.der` appear there, the log lists them, and the
    server reaches Ready.
  - [x] **In-app (Linux):** after that start, `/starlight/patchConfig` answers with `sdkKey` from
    the generated `password.der` and `checkSignKey` from the generated `server.der`.
  - [ ] **In-app (Linux):** with a server built from Open Shen main at 65b5f850f or later, after
    that start `/server.json` answers instead of 404.
  - [x] **In-app (Linux):** with only `server.der` in the keys folder, press Start; it stays byte
    for byte and the five missing keys are added.
  - [x] **In-app (Linux):** with the keys folder's parent read-only and no keys, press Start;
    nothing is spawned and the page says it couldn't create the server's keys in that folder.
  - [x] **In-app (Linux):** with a stray `client/x.der` beside the keys, press Start; nothing is
    spawned, no key is written, and the page names that file.
  - [ ] **In-app (Windows):** with no keys folder, press Start; the six keys appear and the server
    reaches Ready.
  - [ ] **In-app (Linux):** hand-edit `open-shen.toml`, then start the server; the file is
    unchanged afterwards.
  - [ ] **In-app (Linux):** with the `open-shen.toml` installer v0.2.6 wrote (its sha256 in
    `installer-state.toml` as `server_config_sha256`), set the region to `friends` and the HTTP port
    to 18080 in Compass, then press Start; the file now has Compass's header, that region and port
    and the admin token from `compass.toml` inline, and the server reaches Ready on 18080.
  - [ ] **In-app (Windows):** same.
  - [ ] **In-app (Linux):** with the server started on its own from the installer's
    `open-shen.toml`, press Start; the page names the busy port, nothing is spawned, the file keeps
    its bytes and last-modified time, and the server still starts on its own once stopped.
  - [ ] **In-app (Windows):** same.
  - [ ] **In-app (Linux):** with the server started on its own from the installer's
    `open-shen.toml` and Compass's HTTP, game and admin ports set to 18080, 22202 and 22401, press
    Start; the page names a port the running server holds, nothing is spawned, and the file keeps
    its bytes and last-modified time.
  - [ ] **In-app (Windows):** same.
  - [x] **In-app (Linux):** with no installs, the server started on its own from Compass's
    `open-shen.toml` on HTTP 18095 and Compass's ports moved to 18096, press Start; the page names
    port 18095, nothing is spawned, and the file keeps its bytes and last-modified time.
  - [ ] **In-app (Linux):** with the installer's untouched `open-shen.toml` and Offline mode, press
    Play; the file now has Compass's header and the admin token from `compass.toml` inline, and
    the game reaches the local server.
  - [ ] **In-app (Windows):** same.
  - [x] **In-app (Linux):** after Compass's Start, Stop it, then run `open-shen --config
    open-shen.toml` from the server's folder with `OPEN_SHEN_ADMIN_TOKEN` unset; the server reaches
    Ready, and `open-shen.toml` is mode 0600.
  - [ ] **In-app (Windows):** same, with `open-shen.exe`, without the mode.
  - [ ] **In-app (Linux):** with a newer server release out and the server started on its own from
    an `open-shen.toml` on ports other than Compass's, wait for the background check; the log says
    the update waits for the busy port, and nothing is downloaded until that server stops.
  - [ ] **In-app (Windows):** same.
  - [x] **In-app (Linux):** with text typed at the prompt, press Stop; the log shows
    `shutdown requested` and the server exits 0.
  - [ ] **In-app (Linux):** type Ctrl+C at an empty prompt; the page switches to Stopping, Stop
    sends nothing more, and the server saves and exits 0.
  - [ ] **In-app (Windows):** with text typed at the prompt, press Stop; the typed line clears and
    after 2 s with no `shutdown requested` the page offers another Ctrl+C.
  - [ ] **In-app (Windows):** press "Send Ctrl+C again" after a Stop the typed line ate; the server
    exits 0.
  - [ ] **In-app (Linux):** start the Local server with a config it refuses; the exit-2 error
    shows at once instead of after the `/healthz` timeout.
  - [ ] **In-app (Linux):** start a server that exits 1 on startup; the page shows the failed exit
    at once instead of waiting for `/healthz`.
  - [ ] **In-app (Linux):** with another program bound to the HTTP port, press Start; nothing is
    spawned and the page names the busy port.
  - [ ] **In-app (Linux):** on the Server page press Start; the state reads Starting, then Ready
    with the bound ports and an uptime figure once `/healthz` answers.
  - [ ] **In-app (Linux):** with the server running, press Stop and then Terminate…; the dialog
    warns about unsaved progress.
  - [ ] **In-app (Linux):** confirm Terminate on a server that ignores Ctrl+C; within `force_wait`
    the process is gone and its ports are free.
  - [ ] **In-app (Linux):** quit with a download and the server both running; one prompt asks in
    Collapse's dialog, and confirming cancels the download and stops the server with exit 0
    before Compass closes.
  - [ ] **In-app (Linux):** kill Compass with SIGKILL while the server runs; the server process
    ends too.
  - [ ] **In-app (Windows):** with the server running, quit Compass and confirm; the server
    stops with exit 0 and no console window is left behind.
  - [ ] **In-app (Windows):** end Compass from Task Manager while the server runs; the job object
    takes the server down with it.
  - [ ] **In-app (Linux):** with the server running, open another install; the Server item in the
    rail carries an accent dot, collapsed and open, and pressing it opens the running install's
    Server page. The dot is gone once the server stops.
- [ ] **OS-2** Autopatch downloads: the server binary, resources and client patch are fetched and
  checked against the manifest's size and sha256.
  - [ ] **In-app (Linux):** download the latest server binary; a corrupted `.part` is deleted and
    the error names the hash mismatch.
  - [ ] **In-app (Linux):** with no server binary, the Server page shows Download; pressing it
    shows a progress bar with the size, and Cancel stops it and leaves no `.part` behind.
  - [ ] **In-app (Linux):** with autopatch refusing the client patch with a reason (a 404 "No
    release yet."), an Open Shen launch reads "Unable to download the client patch: No release
    yet."
  - [ ] **In-app (Windows):** same.
  - [ ] **In-app (Linux):** with autopatch refusing the server with a reason, the Server page's
    Download reads "Unable to download the server: No release yet."
  - [ ] **In-app (Windows):** same.
  - [ ] **In-app (Linux):** with no server downloaded and autopatch refusing it with a reason, an
    Offline Start Game reads "Unable to download the server: No release yet."
  - [ ] **In-app (Windows):** same.
- [ ] **OS-3** Server exposure follows the network method: Local only binds `127.0.0.1` and creates
  accounts on login, every other method binds `0.0.0.0` with account creation off unless allowed.
  - [ ] **In-app (Linux):** on Local only, a second machine can't reach port 8080; switched to LAN,
    it can, and a login with an unknown name is refused until "Allow new accounts" is on.
- [ ] **OS-4** GM tools: `mods/gm_overlay.dll` in the patch's `chainload` list is loaded in game.
  - [x] **In-app (Linux):** on a Global 7.2 Local Server install with a scratch data folder, the
    Mods page's GM panel row reads "Not Installed"; turn its switch on, and `gm_overlay = true` is
    saved, `<data>/gm/gm_overlay.dll` lands with the manifest's sha256, and the row reads
    "Installed" after, its switch never moving.
  - [ ] **In-app (Linux):** on a slow connection, the caption reads "Downloading GM Panel" with a
    percentage that climbs to 100% while the panel downloads.
  - [ ] **In-app (Linux):** Quick Settings' Enable GM UI follows the same setting: off saves
    `gm_overlay = false`, and on again with the kept panel current downloads nothing and reads
    "Installed".
  - [x] **In-app (Linux):** on the Mods page with the kept panel current, turning the switch on
    fetches only the manifest and the row reads "Installed" throughout.
  - [x] **In-app (Linux):** with autopatch unreachable (a dead `HTTPS_PROXY`) and no kept panel,
    turning the switch on shows "Unable to download the GM Panel." and leaves no file in
    `<data>/gm/`; turned off, the row reads "Not Installed".
  - [x] **In-app (Linux):** with no kept panel, turn Quick Settings' Enable GM UI on and off again
    while it reads "Downloading GM Panel, 7%" (a proxy throttling autopatch to 400 KB/s);
    `gm_overlay = false` is saved, `<data>/gm/` holds no file and no `.part`, and it reads "Not
    Installed".
  - [x] **In-app (Linux):** with another install's `gm_overlay` on, turn this one's switch on and
    off mid-download; the download carries on to "Installed" under the switch that's off.
  - [ ] **In-app (Linux):** with a `mods/gm_overlay.dll` Compass didn't place in the game folder,
    a Local Server launch with the switch on still starts, leaves that file as it was and adds no
    `chainload` entry of its own; the log names the file.
  - [ ] **In-app (Linux):** copy the kept panel to `mods/gm_overlay.dll` and list it in
    `config.toml`, as a lost record would; a Local Server launch with the switch off takes out
    both, and the log says so.
  - [ ] **In-app (Linux):** after a GM launch exits, `<data>/gm/launch/` holds no copy.
  - [ ] **In-app (Linux):** with a kept panel and autopatch slow, a launch with the switch on
    starts without waiting on the panel's update, and the update finishes in the background.
  - [ ] **In-app (Linux):** a Local Server launch with the switch on places
    `mods/gm_overlay.dll` and lists it in `config.toml` while the game runs; both are gone once it
    exits.
  - [ ] **In-app (Linux):** with no kept panel and autopatch unreachable, a launch with the switch
    on still starts the game within 15 s, without the panel.
  - [ ] **In-app (Windows):** enable the GM tools on a Global 7.2 install, launch in Local server
    mode; `config.toml` lists the entry and the GM panel opens in game.
  - [ ] **In-app (Linux):** same, under Proton.
- [ ] **OS-5** Server console: the Local server runs in a terminal on the Server page, with its
  colours, prompt, completion and history.
  - [x] **In-app (Linux):** Tab completes a command at the prompt.
  - [x] **In-app (Linux):** Up recalls the last command.
  - [x] **In-app (Linux):** Ctrl+U clears the typed line.
  - [x] **In-app (Linux):** drag across log text; on release it's on the clipboard.
  - [x] **In-app (Linux):** Ctrl+Shift+V pastes the clipboard into the prompt.
  - [x] **In-app (Linux):** paste text holding an ESC or Ctrl+C character; it arrives without it
    and the server doesn't react to it.
  - [x] **In-app (Linux):** the wheel scrolls back through the log.
  - [x] **In-app (Linux):** shrink the window below the server's width; lines stay unwrapped.
  - [x] **In-app (Linux):** in a narrow window, Shift+wheel scrolls the log sideways.
  - [ ] **In-app (Linux):** the hint under the console reads that Ctrl+Tab leaves it, and Ctrl+Tab
    moves focus out.
  - [ ] **In-app (Windows):** the log shows its ANSI colours under ConPTY.
  - [ ] **In-app (Windows):** type `help` and Enter; the server runs it and prints its commands.
  - [ ] **In-app (Windows):** paste two lines; Compass asks before sending them.
- [x] **OS-6** Launch in an Open Shen mode: the client patch is swapped in for the launch and the
  original is back after it; Hosted and Local server pass `--server`.
  - [ ] **In-app (Linux):** on a scratch copy of a game folder, launch in Local server mode with the
    server running; while the game runs `Plugins/Astrolabe.dll` is the patch and `AstrolabeOrig.dll`
    sits beside the exe; after it exits the original is back and `AstrolabeOrig.dll` is gone.
  - [ ] **In-app (Linux):** with the client patch from Open Shen client 745096c or later, on a
    scratch copy, Local server mode with the server stopped and no launch arguments: Start Game
    starts the server, the game logs a new account in and reaches the world, and the swap is undone
    on exit.
  - [ ] **In-app (Windows):** same, with the startup prompt accepted; Start Game asks for nothing
    more.
  - [ ] **In-app (Linux):** with the client patch from Open Shen client 745096c or later, Hosted
    with `play.example.org:8080` in Game Settings starts the game with
    `--server play.example.org:8080` on its command line.
  - [ ] **In-app (Linux):** with the client patch from Open Shen client 745096c or later, Hosted
    with `https://<server>` in Game Settings, a server behind an https proxy, starts the game with
    `--server https://<server>`; the patch log names the fetched `server.json` and the game logs in.
  - [x] **In-app (Linux):** Hosted with no address refuses with "Set a server address in Game
    Settings first." and touches no file.
  - [ ] **In-app (Linux):** add an install and switch it to Hosted; Game Settings' Hosted Server
    Address already shows `https://openshen.net`, and Start Game starts the game with
    `--server https://openshen.net`. Clear the box and restart Compass; it stays empty.
  - [x] **In-app (Linux):** Hosted with `play.example.net:443` saved refuses with "Port 443
    requires https. Change the server address in Game Settings to https://play.example.net." and
    touches no file.
  - [ ] **In-app (Linux):** on a fake game folder with a kept patch and a runner that's gone, Hosted
    fails with the runner message before the patch is swapped in; the folder is as it was.
  - [ ] **In-app (Linux):** kill Compass while the game runs patched, close the game, start Compass
    again; the original `Astrolabe.dll` is back and `patch_swap` is gone from `compass.toml`.
  - [x] **In-app (Linux):** a `patch_swap` record left in `compass.toml`, with the patch in
    `Plugins` and the original as `AstrolabeOrig.dll`, is put back when Compass starts.
  - [ ] **In-app (Linux):** on a scratch copy the one-click installer patched (its offline patch
    in `Plugins`, the game's own `AstrolabeOrig.dll` beside the exe) and no `patch_swap` in
    `compass.toml`, a Hosted Start Game swaps in Compass's patch and starts; after the game exits
    the original is back, `AstrolabeOrig.dll` is gone, the installer's patch is kept as
    `Plugins/Astrolabe.dll.aside`, and the next Start Game shows no "Custom Server Patch Detected".
  - [ ] **In-app (Windows):** same, on a game the one-click installer patched.
  - [ ] **In-app (Linux):** with another server's `Astrolabe.dll` in `Plugins` and an
    `AstrolabeOrig.dll` that isn't the game's own, a Hosted Start Game says "Unable to apply the client
    patch." and touches nothing; pressing it again says the same, never "Custom Server Patch
    Detected".
  - [ ] **In-app (Linux):** with autopatch's client manifest unreachable, an Open Shen launch uses
    the kept patch; with no kept patch it refuses with the download error.
  - [x] **In-app (Linux):** an Official launch with no mods leaves the game folder as it was: no
    `config.toml`, no `AstrolabeOrig.dll`, nothing saved to `compass.toml` but the play time.
  - [ ] **In-app (Linux):** Game Settings, Server: `bad host` shows the invalid-address line in
    red and isn't saved; ` play.example.org:8080 ` saves as `play.example.org:8080`.
  - [x] **In-app (Linux):** Game Settings, Server: the empty box's placeholder reads
    `https://play.example.org`; `ftp://play.example.org` and Enter shows the invalid-address line
    in red and isn't saved; `HTTPS://play.example.org:443/` saves as `https://play.example.org/`.
  - [x] **In-app (Linux):** Game Settings, Server: `play.example.net:443` and Enter shows "Port 443
    is for https. Type https://play.example.net instead." in red and isn't saved; with
    `play.example.net:443` already in `compass.toml`, Compass starts and Game Settings opens with
    that line shown.
  - [ ] **In-app (Linux):** Start Game on Official with a mod on and the notice not accepted opens
    the Error dialog; Cancel starts nothing, Play with Mods saves the acceptance and goes on to the
    launch, and the dialog doesn't come back.
  - [x] **In-app (Linux):** on a scratch folder with the client patch Compass fetched in `Plugins`,
    `AstrolabeOrig.dll` beside the exe and no record, an Official Start Game opens "Custom Server
    Patch Detected" and starts nothing; Restore Files moves the original back into
    `Plugins`, and the next Start Game launches.
  - [x] **In-app (Linux):** with only the old installer's `Plugins/Astrolabe.dll.orig` beside the
    client patch Compass fetched, an Official Start Game opens the same dialog and starts nothing.
    Beside another server's `Astrolabe.dll`, it opens OS-10's dialog, with no Launch Anyway.
  - [x] **In-app (Linux):** with no `pkg_version` line for `Astrolabe.dll`, another server's
    `Astrolabe.dll` in `Plugins` and `AstrolabeOrig.dll` beside the exe, Restore Files renames
    both to `.aside` and the notice reads "Unrecognized Astrolabe.dll in the game folder. Repair
    the game before playing."
  - [x] **In-app (Linux):** with no `pkg_version` line, the client patch Compass fetched in
    `Plugins`, no original and no backup, an Official Start Game opens "Custom Server Patch
    Detected"; Restore Files renames the patch to `Astrolabe.dll.aside` and shows the same notice.
  - [ ] **In-app (Linux):** on a scratch folder swapped by an Open Shen launch, replace
    `Plugins/Astrolabe.dll` and raise `game_version` in `config.ini` (an official update); Start
    Game opens "Outdated Module Backup", and Discard Backup renames `AstrolabeOrig.dll` aside,
    clears `patch_swap`, and the next launch patches.
  - [ ] **In-app (Linux):** same, without raising the version; Start Game opens "Custom Server Patch
    Detected" instead and `patch_swap` stays until Restore Files.
  - [ ] **In-app (Linux):** Uninstall, list only, on an install with that out-of-date backup opens
    the same dialog instead of a notice; after Discard Backup, Uninstall goes through.
  - [ ] **In-app (Linux):** with a `patch_swap` record and the game running from that folder when
    Compass starts, Start Game reads Cancel, its tooltip says the game from this folder is still
    running; once the game exits the original is back within seconds and `patch_swap` is gone,
    with nothing pressed. Cancel instead leaves `patch_swap` for the next start.
  - [ ] **In-app (Windows):** with an antivirus scan holding `AstrolabeOrig.dll` as the game exits,
    the settle retries for about 30 s, then opens the Restore Files dialog.
  - [ ] **In-app (Linux):** Change Game Location on an install with a `patch_swap` record puts the
    original back in the old folder before re-pointing; with its game running, "Unable to change
    the location" shows.
  - [x] **In-app (Linux):** with a `patch_swap` record on a folder whose drive is unmounted,
    Compass starts with the record kept and Home says the game folder is missing.
  - [ ] **In-app (Linux):** same; Change Game Location keeps the install where it was and says to
    connect the drive.
  - [ ] **In-app (Linux):** Local server mode with the server stopped: Start Game starts it, Home
    reads Starting until `/healthz` answers, then the game starts.
  - [ ] **In-app (Linux):** with the server running for one install, Start Game on another Local
    Server install says the server runs for the first and starts nothing.
  - [ ] **In-app (Linux):** same, with a server that fails to start (its HTTP port taken): "The
    Local Server did not start" shows and no file in the game folder moved.
  - [ ] **In-app (Linux):** with the client patch from Open Shen client 745096c or later, a Local
    server launch passes `--server http://127.0.0.1:<http port>`, the HTTP port from the Server
    page's settings, never the game port.
  - [ ] **In-app (Linux):** with the client patch from Open Shen client 745096c or later and
    `open-shen.toml` hand-edited to listen on `0.0.0.0:8080`, a Local server launch passes
    `--server http://127.0.0.1:8080`; on a LAN address, it passes that address.
  - [ ] **In-app (Linux):** same, listening on `[::]:8080` passes `--server http://127.0.0.1:8080`,
    and on `127.0.0.1:0` passes `--server http://127.0.0.1:<http port>` from the Server page.
  - [ ] **In-app (Linux):** a launch whose runner is gone while a `patch_swap` record can't be put
    back (the folder read-only) shows both notices, the launch's and the restore's.
- [ ] **OS-7** Server page in Collapse's idiom: title, status row with Start, Stop and Restart,
  info bars, Console and Settings tabs, the terminal on a rounded panel in the token palette.
  - [x] **In-app (Linux):** with the server files missing, the Console tab shows "Download the Open
    Shen Server" with an accent Download; Start is disabled and no Kit-styled control shows.
  - [ ] **In-app (Linux):** with the files present and no run yet, the Console tab shows "The
    Local Server Is Not Running" on an outlined panel, the status row says Stopped with the ports
    from the install's settings, and Stop and Restart are disabled.
  - [x] **In-app (Linux):** on the Settings tab, type 0 into HTTP Port and press Enter; the red
    line under Ports explains, nothing is saved, and a valid port saves on Tab.
  - [x] **In-app (Linux):** type `Europe` into Region Name and press Enter; the region error
    shows. `eu` saves, and `compass.toml` holds `region = "eu"` for the install.
  - [ ] **In-app (Linux):** type a new HTTP Port and press Start without Tab; `compass.toml` holds
    the new port and the status row shows the server on it.
  - [ ] **In-app (Linux):** Open Config File is disabled before the first start and opens
    `open-shen.toml` after it.
  - [ ] **In-app (Linux):** in dark, light and both high contrast modes, at Normal and Small, the
    page lays out without clipping and the console's ground, text and ANSI colours stay legible.
  - [ ] **In-app (Linux):** start the server; the terminal panel takes focus with an accent
    stroke, the uptime counts, and the Settings tab's boxes are disabled with "Stop the server to
    change its settings."
  - [ ] **In-app (Linux):** Stop, then wait past 2 s without the shutdown line; "Send Ctrl+C
    Again" shows with the data-loss line, and after the wait "Terminate…" opens the Error dialog
    with Cancel as the accent.
  - [ ] **In-app (Linux):** exit while the server runs; "Stop the Local Server and Exit?" opens in
    Collapse's dialog and Stop and Exit waits for the exit.
  - [ ] **In-app (Linux):** paste two lines into the console with no bracketed paste; "Paste Text
    with Line Breaks?" asks in Collapse's dialog.
  - [ ] **In-app (Windows):** the same states and dialogs, with the console under ConPTY.
- [ ] **OS-8** Offline mode: before an Offline launch Compass downloads a missing server, places
  missing keys, writes `open-shen.toml` and makes the values the patch trusts (HKLM, or the
  prefix's `system.reg`) name the server binary and its hash; a server download on the Server
  page rewrites them.
  - [ ] **In-app (Windows):** with the startup prompt accepted, the first Offline launch writes
    the key: `reg query "HKLM\Software\Open Shen" /reg:64` shows `ServerPath` as the server
    binary, `ServerSha256` as `certutil -hashfile <binary> SHA256` prints it, and `UserDir`; the
    game starts and the patch starts the server.
  - [ ] **In-app (Windows):** with the startup prompt and the launch's prompt both declined, an
    Offline launch says to accept the administrator prompt, and the game folder is as it was.
  - [ ] **In-app (Windows):** with the values already matching, a second Offline launch starts with
    no write: the key's last-write time doesn't change.
  - [ ] **In-app (Windows):** delete the server binary and download it again on the Server page;
    `ServerSha256` matches the new file before any launch, and the next Offline launch starts
    without the patch's hash error.
  - [ ] **In-app (Windows):** a portable YS Compass, with HKLM naming the installer's server,
    refuses Offline with "is already registered as the Offline server" and leaves HKLM alone.
  - [ ] **In-app (Linux):** on a scratch game folder's prefix, an Offline launch writes
    `[Software\\Open Shen]` into `pfx/system.reg` with `Z:\` paths; the native server starts
    through the patch's sh wrapper and stops when the game exits.
  - [ ] **In-app (Linux):** with a program still running in the prefix, an Offline launch waits
    about 5 s with Cancel on the start button, then refuses with the Wine-still-running sentence
    and puts the patch back.
  - [ ] **In-app (Linux):** same, pressing Cancel during the wait; the launch stops at once with
    no notice and the patch is put back.
  - [ ] **In-app (Linux):** with the values already matching and a program still running in the
    prefix, an Offline launch starts with no wait.
  - [ ] **In-app (Linux):** hand-edit `ServerSha256` in `pfx/system.reg`; the next Offline launch
    rewrites it before the game starts, and the game reaches the world.
  - [ ] **In-app (Linux):** with the Local Server running, Start Game on an Offline install refuses
    with the Local Server sentence and starts nothing.
  - [ ] **In-app (Linux):** with the Server page downloading the server, Start Game on an Offline
    install refuses with the downloading sentence and starts nothing.
  - [ ] **In-app (Linux):** with an Offline game running, the Server page's Start and Download
    each say an Offline game is using the server, and start nothing.
  - [ ] **In-app (Linux):** with another program listening on the install's HTTP port, Start Game
    on an Offline install refuses naming that port, `open-shen.toml` keeps its last-modified time,
    and no file in the game folder moves.
  - [ ] **In-app (Linux):** with no server downloaded, an Offline Start Game shows the download in
    Home's card with Cancel, then registers and starts the game.
  - [ ] **In-app (Linux):** same, pressing Cancel during the download; the launch stops with no
    notice, no `.part` file is left and no file in the game folder moves.
  - [ ] **In-app (Windows):** with no server downloaded, an Offline Start Game downloads it, then
    writes HKLM and starts the game.
  - [ ] **In-app (Linux):** with the server's `resources/keys` folder gone, an Offline Start Game
    places the six keys before the game starts and leaves any key already there as it was.
  - [ ] **In-app (Linux):** on keys Compass generated, an Offline game logs in to the server the
    patch started.
  - [ ] **In-app (Linux):** with the keys folder unwritable and no keys, an Offline Start Game
    refuses with the couldn't-create-keys sentence and no file in the game folder moves.
  - [ ] **In-app (Linux):** with a stray `client/x.der` beside the keys, an Offline Start Game
    refuses naming that file, and no file in the game folder moves.
  - [ ] **In-app (Linux):** quit an Offline game and press Start Game again within a few seconds;
    the launch waits for the last game's server to free its ports, then starts the game.
  - [ ] **In-app (Windows):** with another program listening on `0.0.0.0` at the install's HTTP
    port, Start Game on an Offline install refuses naming that port; the Server page's Start
    refuses the same way.
  - [ ] **In-app (Linux):** with the installer's `UserDir` relative, the Server page's Download and
    Start each say the user folder isn't usable, and no `server` folder appears beside Compass.
  - [ ] **In-app (Linux):** while one Offline install downloads the server or plays, Start Game on
    a second Offline install refuses with the another-Offline-game sentence and starts nothing.
  - [ ] **In-app (Linux):** with the installer's prefix naming this binary, an Offline launch that
    downloads the server leaves that prefix's `system.reg` holding the new `ServerSha256`.
  - [ ] **In-app (Linux):** same, pressing Cancel while `resources.zip` downloads; the launch stops,
    and that prefix's `system.reg` still holds the new binary's `ServerSha256`.
  - [ ] **In-app (Windows):** with HKLM naming this binary, cancel an Offline launch's download
    while `resources.zip` downloads; `ServerSha256` matches the new binary.
  - [ ] **In-app (Linux):** after a download on the Server page, the keys folder holds the six
    keys before any start.
  - [ ] **In-app (Linux):** with the install and user folders outside `$HOME` (on `/mnt`), an
    Offline launch's native server starts inside the runtime container; if it can't see
    `ServerPath`, the patch runs the regular edition instead (unconfirmed).
  - [ ] **In-app (Linux):** with an Offline install whose prefix doesn't exist yet, a download on
    the Server page logs no warning for it, and its first launch registers.
  - [ ] **In-app (Linux):** with a Wine program running in `~/.wine` and the installer's prefix
    there, a download on the Server page leaves `~/.wine/system.reg` alone and logs why.
  - [ ] **In-app (Linux):** after downloading the server on the Server page, each Offline
    install's `pfx/system.reg`, and the installer's prefix when it named this binary, hold the new
    `ServerSha256`.
- [x] **OS-9** Hosted server status: in Hosted mode, Game Settings' Hosted Server Address box
  fetches the saved address's `server.json` as the patch would and shows whether the server is
  online under the box; a bare host is tried over https, http, then http on 8080.
  - [x] **In-app (Linux):** with a local HTTP server on a free high port serving a `server.json`
    with origin `sdkServer` and `dispatchServer` and an RSA-2048 `dispatchKey`, and `HTTP_PROXY`
    set to a dead port, type `127.0.0.1:<port>` and press Enter; a green "Server is online" sits
    between the box and the help text, and the server logs one GET with a `ys-compass/` User-Agent.
  - [x] **In-app (Linux):** the same address with the port closed, the server answering a web page,
    or a `server.json` whose `dispatchKey` isn't a real key shows a red "Server is offline".
  - [x] **In-app (Linux):** against a port that accepts and never answers, "Checking…" shows, then
    "Server is offline" 3 s later.
  - [x] **In-app (Linux):** typing an address and clicking outside the box probes it as Enter does;
    Enter then clicking outside sends one request.
  - [x] **In-app (Linux):** with a silent port saved and checking, Enter on a live address shows
    "Server is online", and it stays after the silent probe's 3 s pass.
  - [x] **In-app (Linux):** opening Game Settings with a saved address probes it once; the
    launcher's start, leaving and reopening the page, and Back send nothing more. In Official mode
    the page shows no status line and neither opening it nor Enter sends a request.
  - [x] **In-app (Linux):** a bare host saved from Quick Settings isn't probed until Game Settings
    opens, which probes it once.
  - [x] **In-app (Linux):** a bare `127.0.0.1` with a server only on 8080 turns into
    `http://127.0.0.1:8080`, online, in the box and the settings; with one on 80 a bare
    `localhost` turns into `http://localhost`; with a trusted https server on 443 `https://...`.
  - [x] **In-app (Linux):** a bare host nothing answers stays saved as typed, and the line reads
    "Unable to reach the server at https://host, http://host or http://host:8080." A typed port
    (`127.0.0.1:8081`) is tried once, with no fallback, and reads "Server is offline".
  - [x] **In-app (Linux):** Start Game in Hosted with a bare host nothing answers is refused with
    the same sentence in a notification, and nothing starts.
  - [ ] **In-app (Linux):** Start Game in Hosted with a bare host that answers saves the winning
    origin and the game gets `--server <origin>`.
  - [ ] **In-app (Linux):** an https `server.json` that redirects to http reads offline.
  - [x] **In-app (Linux):** every state reads well in both the dark and the light theme.
  - [ ] **In-app (Windows):** the first two, then a bare host that answers over https.

- [x] **OS-10** Foreign client patch: an Official launch with a `Plugins/Astrolabe.dll` that is
  neither the game's own nor a client Compass fetched opens "Custom Server Patch Detected" with
  Save as Mod, Restore Files, Launch Anyway (only with no original at hand) and Cancel.
  - [x] **In-app (Linux):** on a scratch install with another server's `Astrolabe.dll` and no
    original, Start Game opens the dialog with all four buttons and starts nothing.
  - [x] **In-app (Linux):** Save as Mod opens Add a Mod with Other, the name "Custom Server Patch"
    and the file picked; Add Mod saves it, closes, then restores the files. Cancel there moves
    nothing.
  - [x] **In-app (Linux):** with `AstrolabeOrig.dll` beside the exe matching `pkg_version`, the
    dialog has no Launch Anyway; Restore Files with the network cut puts the original in
    `Plugins` and renames the other file and `AstrolabeOrig.dll` to `.aside`.
  - [x] **In-app (Linux):** Launch Anyway starts the launch with the other server's file left in
    place, and the next Start Game opens the dialog again.
  - [x] **In-app (Linux):** on an install whose `Astrolabe.dll` matches `pkg_version`, Start Game
    opens no dialog and launches.
  - [x] **In-app (Linux):** with `Plugins/Astrolabe.dll` deleted after the dialog opened, Save
    as Mod shows "Unable to add the mod." and opens nothing.
  - [ ] **In-app (Windows):** the first four.
- [ ] **OS-11** Open Shen auto-update: on opening and on refocus (at most every 15 minutes),
  Compass replaces a kept server binary, resource pack, client patch or GM panel with the newest
  release that fits the game version of the installs using Open Shen, or the latest when none
  fits.
  - [x] **In-app (Linux):** with an older server binary kept, an Open Shen install shown and the
    server stopped, open Compass; the Server page shows Updating the Open Shen Server with a
    progress bar, then the server starts on the new binary.
  - [ ] **In-app (Windows):** same.
  - [x] **In-app (Linux):** while that background server update downloads, press Start; the
    download stops, no error shows and the server starts on the binary already on disk.
  - [x] **In-app (Linux):** while a background server update downloads, press Play on a Local
    server install; the download stops and the server starts, then the game.
  - [x] **In-app (Linux):** while a background server update downloads, press Play on an Offline
    install; the download stops and the game starts, with no "Wait for the Open Shen server
    download to finish."
  - [ ] **In-app (Windows):** same.
  - [x] **In-app (Linux):** with an older server binary kept, exit an Offline game and refocus
    Compass within 15 seconds of it ending, with the throttle past; no server download starts.
  - [x] **In-app (Linux):** with an older `client/patch/Astrolabe.dll` kept, open Compass; the
    kept file becomes the newest release for 7.2.0 and its sha256 lands in `fetched.sha256`.
  - [x] **In-app (Linux):** while a background client patch download runs, press Play on a
    Hosted install; the background download stops, and the launch fetches and starts as usual.
  - [x] **In-app (Linux):** with the Local server running, refocus Compass after 15 minutes; no
    server download starts, and one starts on the first check after the server stops.
  - [x] **In-app (Linux):** with a game running, refocus Compass after 15 minutes; no client
    patch download starts.
  - [x] **In-app (Linux):** alt-tab away and back several times within a minute; the log shows
    one check, from opening.
  - [x] **In-app (Linux):** with every install on Official, or Automatically Check for Updates
    off, open Compass; the log shows no autopatch request and nothing is downloaded.
  - [x] **In-app (Linux):** with the network down, open Compass; the log shows the manifest
    failing and no kept file is hashed (no pause while the binary is read).
  - [x] **In-app (Linux):** with a hand-built server binary kept (matching no release), open
    Compass; the log says it's no release we know once, and the binary stays.
  - [x] **In-app (Linux):** on a scratch install whose `config.ini` reads `game_version=7.3.0`,
    in Hosted, with both client patch editions kept and older, open Compass; both become the
    latest release, and the notifications sheet reads "No release supports game version 7.3.0
    yet. Using the latest release instead." once, under Open Shen Client Patch.
  - [x] **In-app (Linux):** on that 7.3.0 install with no client patch kept, Start Game; the
    latest client patch downloads and the game starts.
  - [x] **In-app (Linux):** with that 7.3.0 install in Hosted and a 7.2.0 install in Offline, an
    Official install shown, open Compass; the log says the client patch waits for a launch and
    no client patch download starts.
  - [x] **In-app (Linux):** with both client patch editions kept at 0.1.0 on a 7.2.0 install,
    open Compass; both become 0.1.1 in the same check.
  - [x] **In-app (Linux):** with neither server file kept and a folder where the binary goes,
    press Download on the Server page; the resource pack still lands, and the page shows Download
    Failed.
  - [ ] **In-app (Linux):** with neither server file kept and the download server refusing the
    binary, press Download on the Server page; the resource pack still lands, and the page shows
    the binary's error.
  - [x] **In-app (Linux):** press Download on the Server page; the progress reads Checking
    Releases until the first file starts.
  - [x] **In-app (Linux):** start an Official launch while a background server update downloads;
    the game starts as usual.
- [x] **OS-12** Server without a game: with no installs, the rail shows Server and Network,
  which run on the launcher's own `[server]` settings, and the background update keeps the kept
  server binary and resources current.
  - [ ] **In-app (Linux):** with no installs, open Compass; the rail shows Server and Network.
    Download the server files, set the HTTP port to 21001 in Settings and press Start; the server
    starts on 21001 and `compass.toml` gains a `[server]` table holding it.
  - [ ] **In-app (Windows):** same, on a machine with no game installed.
  - [ ] **In-app (Linux):** with an Official install shown, the rail has no Server or Network; pick
    Add an install; they stay hidden.
  - [ ] **In-app (Linux):** with no installs and Same network picked, start the server; the Network
    page shares this machine's address on the `[server]` ports, and Allow New Accounts saves to
    `[server]`.
  - [ ] **In-app (Windows):** same.
  - [ ] **In-app (Linux):** with the server running and no installs, add an install in Local Server
    mode and press Play; the launch is refused with "The Local Server is currently running without
    an installation." and the rail keeps Server and Network. Restart starts it again on `[server]`.
  - [ ] **In-app (Linux):** with no installs and an older server binary kept, open Compass; the
    Server page shows Updating the Open Shen Server, and the log checks no client patch or GM and
    has no "the game version is unreadable" line.
  - [ ] **In-app (Windows):** same.
  - [ ] **In-app (Linux):** with no installs and no server files kept, open Compass; the log shows
    no autopatch request.
  - [ ] **In-app (Linux):** with no installs and an older server binary kept, start the server, then
    refocus Compass after the check interval; nothing downloads and the log says the server or a
    game is in use.
  - [ ] **In-app (Windows):** same.
  - [ ] **In-app (Linux):** with no installs and an older server binary kept, run the kept server
    outside Compass on the `[server]` ports, then open Compass; nothing downloads, and the log says
    once that the port is in use, however often Compass is refocused.
  - [ ] **In-app (Windows):** same.
  - [x] **In-app (Linux):** with no installs, open Compass twice without changing anything; the
    `[server]` admin token in `compass.toml` is the same both times and matches the one the server
    starts with.
  - [ ] **In-app (Linux):** with one install in Local Server mode and its HTTP port set to 21002,
    remove it; Server and Network stay in the rail and the Settings tab shows 21002, and
    `compass.toml`'s `[server]` table holds it.
  - [ ] **In-app (Linux):** with the server running and no installs, add an install in Offline mode
    and press Play; the launch is refused because the Local Server is running.
  - [ ] **In-app (Windows):** same.
  - [ ] **In-app (Linux):** with the server running and no installs, close Compass and pick Quit;
    the server stops and Compass quits once it has exited.
  - [ ] **In-app (Linux):** start the server for a Local Server install, remove that install while
    another Local Server install is shown, then press Restart; the server starts again on the shown
    install's ports.
  - [ ] **In-app (Linux):** start the server for a Local Server install, switch it to Official and
    open the Server page, then press Stop; once the server exits, Compass returns to the Launcher
    and the rail has no Server or Network.
- [x] **OS-13** Manual parts: a client patch or GM panel placed by hand in Compass's data folder
  stays, even when it's a release newer than the one picked, and is used for any game version;
  the Mods page marks it manual. With a server newer than 0.1.5 the server config accepts 7.2,
  7.3 and every game's `major.minor`, with an older one 7.2 alone. An autopatch GM panel newer
  than 0.1.2 loads on 7.3 as well as 7.2.
  - [ ] **In-app (Linux):** on a scratch 7.3.0 install in Hosted, put a hand-built
    `client/patch/Astrolabe.dll` in the data folder and open Compass; the log says it's no release
    we know, the file stays, and the Mods page's client patch row reads "Loaded for Hosted. Added
    manually." Start Game; the hand-built patch is the one swapped in.
  - [ ] **In-app (Windows):** same.
  - [ ] **In-app (Linux):** on that 7.3.0 install, put a hand-built `gm/gm_overlay.dll` in the data
    folder and open the Mods page; the GM panel row shows with "Installed Manually". Turn it on and
    reopen Compass; the panel stays the hand-built file.
  - [ ] **In-app (Windows):** same, then Start Game; the panel loads in game.
  - [ ] **In-app (Linux):** with the 0.1.2 GM panel kept on a 7.3.0 install, in Compass's record
    or not, open the Mods page; the GM panel row stays hidden. Once autopatch lists a newer panel,
    the next update check replaces it, even with every GM switch off, and the row shows.
  - [ ] **In-app (Windows):** on a 7.3.0 Global install in an Open Shen mode, with a GM panel newer
    than 0.1.2 from autopatch, open the Mods page; the GM panel row shows. Turn it on and Start
    Game; the panel loads in game.
  - [ ] **In-app (Windows):** on a 7.3.0 install in Local Server mode with a hand-placed 7.3 server
    binary, press Start; `open-shen.toml` reads `accept_versions = ["7.2", "7.3"]` and the game
    logs in.
  - [ ] **In-app (Linux):** on a 7.3.0 install in Local Server mode with the released 0.1.5
    server, press Start; `open-shen.toml` reads `accept_versions = ["7.2"]`.

### NET: network

- [ ] **NET-1** Router port mapping over UPnP: UDP game and TCP HTTP mapped, renewed, and removed
  on stop.
  - [ ] **In-app (Linux):** on a UPnP router, map both ports; the router lists them, and they are
    gone after Stop.
  - [ ] **In-app (Linux):** behind carrier-grade NAT, or with UPnP off in the router, the page
    shows the reason and points at frp or playit; Restart maps again without the "rejected the
    port mapping" error.
  - [ ] **In-app (Linux):** press Stop while the page still says "Starting…"; once the mapping
    finishes the router lists nothing for this machine.
  - [ ] **In-app (Linux):** with both ports mapped, stop the server and quit; Compass exits within
    a few seconds and the router lists nothing.
- [ ] **NET-2** Tunnel agents: frpc and playit downloaded into `<data>/bin/<tool>/<version>/` and
  checked before they run.
  - [ ] **In-app (Linux):** install frpc; it lands under `bin/frpc/<version>/` and runs
    `frpc --version`.
  - [ ] **In-app (Linux):** with frpc installed and the network unplugged, start the server with
    frp; frpc starts without "Unable to download".
  - [ ] **In-app (Linux):** after an frp and a playit run, `<data>/network/` is `drwx------`,
    and `frpc.toml` and `playit.toml` are `-rw-------`, even after `chmod 644` and a restart.
- [ ] **NET-3** Private networks: the Tailscale and ZeroTier addresses are offered as the
  advertised host.
  - [ ] **In-app (Linux):** with Tailscale connected, the page shows its `100.x` address.
  - [ ] **In-app (Linux):** with Tailscale saved as the method, launching Compass runs no
    `tailscale` process until the Network tab opens.
  - [ ] **In-app (Windows):** same, with the Tailscale client.
  - [ ] **In-app (Linux):** with Tailscale stopped, picking Tailscale says it isn't installed or
    connected, and starting the server shows "Unreachable" with that reason.
  - [ ] **In-app (Linux):** with ZeroTier joined and Compass not root, the page says
    `zerotier-cli` is unavailable; with access to `authtoken.secret`, it shows the address.
  - [ ] **In-app (Windows):** with ZeroTier joined, the page shows its address through
    `zerotier-cli.bat`.
- [ ] **NET-4** frp tunnel: frpc connects to the user's frps and the page shares the public
  address from `frpc status`.
  - [ ] **In-app (Linux):** against a test frps, both proxies run and the page shows
    `<frps host>:8080`; `curl` to the `webServer.port` in `frpc.toml` without the password is
    refused, and the port differs between two starts.
  - [ ] **In-app (Linux):** with frp running, `open-shen.toml` binds `127.0.0.1` and a second
    machine on the LAN can't reach port 8080 directly.
  - [ ] **In-app (Windows):** same.
- [ ] **NET-5** playit tunnel: the pinned agent shows its claim link, then the public addresses.
  - [ ] **In-app (Linux):** first run shows the claim link; after claiming, a UDP tunnel to 22102
    and a TCP one to 8080 appear as the shared address; a restart reconnects without a new claim.
  - [ ] **In-app (Linux):** a TCP-only tunnel to 22102 is not offered as the game address.
  - [ ] **In-app (Windows):** same claim and reconnect.
  - [ ] **In-app (Linux):** "Claim the Agent in the Browser…" opens the claim link; the playit
    log shows under the methods and stops when the server stops.
  - [ ] **In-app (Linux):** leave playit reachable for several minutes of log output; the page
    stays on "Reachable" with the same address.
- [ ] **NET-6** Network page: the methods in the plan's order, the running method's state, the
  public port as the key figure and the address to share with Copy.
  - [x] **In-app (Linux):** the page ends after the firewall commands (or the agent's log); no
    line lists tunnels it doesn't offer.
  - [ ] **In-app (Linux):** on a Local server install, Server and Network show in the rail under
    Open Shen; on an Official install they don't, unless another install's server runs.
  - [x] **In-app (Linux):** on Server or Network, picking another server mode in the band returns
    to Home.
  - [ ] **In-app (Linux):** same, picking another install in the band.
  - [ ] **In-app (Linux):** with the server stopped the page says it isn't running; Start on the
    Server page, and once Ready the state turns to "Only This Computer Can Join" for This Computer
    Only, with `127.0.0.1:8080` and Copy putting exactly that on the clipboard.
  - [ ] **In-app (Linux):** from the press of Start until the server has stopped, the method
    radios, frp fields and new-accounts switch are disabled with "Stop the server to change these
    settings."
  - [ ] **In-app (Linux):** pick Same Network, turn on "Allow New Accounts" and
    start; `open-shen.toml` has `auto_create = true`, and a new player can log in. It starts off.
  - [ ] **In-app (Linux):** with `method = "relay"` in `compass.toml`'s `[network]`, the page
    shows the newer-version note, nothing can be changed, and the table is kept after a save.
  - [ ] **In-app (Linux):** with Orca, Copy says "Copied to Clipboard!", and moving through the
    methods reads each description.
  - [x] **In-app (Linux):** Same Network lists each private address with its own Copy.
  - [ ] **In-app (Linux):** switch to Same Network and start; `open-shen.toml` binds `0.0.0.0`,
    the page asks for a restart to hand out the LAN address, and after Restart the note is gone
    and `[gate] advertise_host` is that address.
  - [x] **In-app (Linux):** type `bad host` in the frps address and Tab away; the error shows in
    red and `compass.toml` keeps the old address.
  - [ ] **In-app (Windows):** same tab, states and Copy.
  - [x] **In-app (Linux):** in dark and light, at Normal and Small, the page has Collapse's title,
    section headers and bare controls with no card or Kit-styled control; the stopped server shows
    the info bar, the radios carry their captions, and the frps fields are WinUI text boxes whose
    bottom edge turns accent on focus.
  - [x] **In-app (Linux):** the token's eye button shows the typed token and hides it again; a
    Copy button turns into a check mark for about 2 s and back.
  - [ ] **In-app (Linux):** a failed run shows the reason in a red info bar, wrapped, not cut off.
- [ ] **NET-7** Same network: this machine's private address on the default route is shared, not
  a Docker or VPN bridge.
  - [ ] **In-app (Linux):** with Docker's `172.17.0.1` up, the page shares the router-side
    address, and a second machine on the network joins through it.
  - [ ] **In-app (Windows):** a second machine on the network joins through the shared address.
- [ ] **NET-8** Firewall: Windows adds both inbound rules after one UAC prompt; Linux shows the
  `firewall-cmd` and `ufw` lines.
  - [ ] **In-app (Windows):** press "Allow Through Windows Firewall…" twice and approve; Windows
    Defender Firewall lists one TCP and one UDP rule named "YS Compass Open Shen", not four,
    each limited to the server's program.
  - [ ] **In-app (Windows):** cancel the UAC prompt; the page says Windows didn't run the command.
  - [ ] **In-app (Linux):** with Same Network picked, both commands show the install's ports and
    Copy copies each; frp and playit show no firewall section.

### MOD: mods

- [ ] **MOD-1** Mod library: add a file or folder, or pick a preset, kept in `<data>/mods/<id>/`.
  - [ ] **In-app (Linux):** add ReShade's DLL with the ReShade preset; it appears with a toggle
    and its folder holds the DLL and `mod.toml`.
  - [x] **In-app (Linux):** a patch saved from "Custom Server Patch Detected" appears as Custom
    Server Patch, Proxy DLL: Astrolabe.dll, off, and its folder holds the file and `mod.toml`.
- [ ] **MOD-2** Placement per launch: proxies, chainloads and companions, removed after the game
  exits and after a crash.
  - [ ] **In-app (Windows):** ReShade on official servers shows its overlay; `dxgi.dll` is gone
    from the game folder after the game exits.
  - [ ] **In-app (Linux):** ReShade on official servers under Proton shows its overlay.
  - [ ] **In-app (Linux):** gi-dlss loads as `Astrolabe.dll` on official servers.
  - [ ] **In-app (Linux):** gi-dlss loads through `chainload` in an Open Shen mode.
  - [ ] **In-app (Linux):** on an Official install with the FPS unlocker preset on, Start under
    Proton starts the unlocker in the game's prefix, it starts the game itself, the frame rate
    unlocks, Home shows the game running, and the placed files are removed after it exits.
  - [ ] **In-app (Linux):** with the XXMI preset on, Start under Proton starts the loader in the
    game's prefix before the game, and its mods show in game.
  - [ ] **In-app (Linux):** with the XXMI preset on, start the game under Proton and exit it; the
    loader closes with it, and a Start with XXMI turned off then starts the game.
  - [ ] **In-app (Linux):** on an Official install with the FPS unlocker on, delete its exe from
    `<data>/mods/<id>/` and press Start; the game starts without the unlocker, and the Mods page
    no longer lists it.
  - [ ] **In-app (Linux):** with two companions that start the game in an Official install's
    `enabled` in `compass.toml`, Start shows an error naming both and moves no file.
  - [ ] **In-app (Windows):** on an Official install with the FPS unlocker preset on, Start starts
    the unlocker with no prompt of its own, it starts the game itself, the frame rate unlocks and
    Home shows the game running.
  - [ ] **In-app (Windows):** with the XXMI preset on, Start starts the loader before the game,
    neither with a prompt of its own, and its mods show in game.
  - [ ] **In-app (Windows):** on an Official install with the FPS unlocker preset on, decline the
    startup prompt and the one Start shows; Home says to accept the administrator prompt and the
    game folder holds no placed file.
  - [ ] **In-app (Linux):** kill Compass while the game runs, exit the game, restart Compass; the
    placed files are removed.
  - [ ] **In-app (Linux):** with ReShade on and Quick Settings' Enable Other Mods off, start the
    game on a scratch copy; no `dxgi.dll` is placed, and no ban-risk dialog opens in Official.
    Turned back on, ReShade loads again.
  - [ ] **In-app (Windows):** same as the Enable Other Mods check above.
- [x] **MOD-3** Mods page: the client patch and GM panel rows, the library's mods with a toggle per
  install, the ban-risk notice, Add Mod… and Remove.
  - [ ] **In-app (Linux):** with a scratch data folder and an empty library, the page shows the
    client patch row and "No Mods Yet" with Add Mod….
  - [ ] **In-app (Linux):** on an Official install, turning a mod on opens the ban-risk dialog;
    Cancel leaves it off, Enable Anyway turns it on and shows the Ban Risk bar, and a second
    mod on the same install turns on without asking.
  - [x] **In-app (Linux):** with ReShade on, turning on a second `dxgi.dll` proxy leaves it off and
    names ReShade in an Error bar under its row.
  - [ ] **In-app (Linux):** add a chainload DLL with Other on an Official install; a Mod Added bar
    on the page says where it shows, and it's listed on an install in an Open Shen mode.
  - [ ] **In-app (Linux):** add a mod with "Copy Entire Folder" ticked; its library folder holds
    the folder's files and the toggle works.
  - [x] **In-app (Linux):** with the ReShade preset picked, the dialog shows the DXVK caveat.
  - [x] **In-app (Linux):** remove a mod enabled on two installs; it leaves the list and no
    install's `enabled` in `compass.toml` names it.
  - [ ] **In-app (Linux):** a Global 7.2 install in an Open Shen mode shows the GM panel row with
    its switch; an Official one doesn't.
  - [x] **In-app (Linux):** with the Global Local Server install's `config.ini` at 7.1.0, neither
    the Mods page nor Quick Settings' Custom Server shows the GM panel switch.
  - [ ] **In-app (Linux):** in 日本語, at Small and in light mode, the page and
    the Add a Mod dialog draw without clipping.
  - [x] **In-app (Linux):** with the data folder read-only, remove a mod; an Error bar on the page
    says it wasn't removed and its library folder is still there.
  - [x] **In-app (Linux):** with one install's `mods` table set to a string in `compass.toml`,
    Remove on any install shows the refusal, and that install's rows draw with every control
    disabled, the patch row included.
  - [x] **In-app (Linux):** turn a chainload-only mod on in an Open Shen mode, then switch the
    install to Official; the mod stays listed, muted, with the line saying it won't load, and its
    switch turns it off.
  - [ ] **In-app (Linux):** with only a chainload-only mod in the library, an Official install
    shows "No mods are available for this server mode." and Add Mod…, not "No Mods Yet".
  - [ ] **In-app (Linux):** while a folder of a few GB copies in, Add mod and Cancel are disabled,
    "Copying the mod…" shows, and Escape or a press outside leaves the dialog open.
  - [x] **In-app (Linux):** with an install's `server_mode` set to an unknown value, the patch row
    says a newer version set the mode.
  - [ ] **In-app (Windows):** same as the ban-risk check.
  - [x] **In-app (Linux):** with Enable Other Mods off in Quick Settings, the page shows the Mods
    Off bar: "Other mods are currently disabled in Quick Settings."
  - [ ] **In-app (Linux):** with Enable Other Mods off on an Official install with a mod on, the Ban
    Risk bar is gone and the mod switches still toggle.
  - [x] **In-app (Linux):** in dark and light, at Normal and Small, the page shows the Mods title,
    the Open Shen and Mod Library sections with 20px headers, each mod's name, caption, Collapse
    switch and round Remove button, and no Kit-styled control.
  - [x] **In-app (Linux):** the ban-risk and Remove dialogs are Collapse's Error dialog (red strip,
    circle-xmark) with Cancel as the accent; Add a Mod has the accent strip, the preset combo, and
    Other's name field, kind radios and Loads As field.
  - [x] **In-app (Linux):** with a companion-only mod in the library, its switch turns it on and
    off, and no bar says companion programs don't start.
  - [x] **In-app (Linux):** on an Official install with the FPS unlocker preset on, turning on a
    second mod that starts the game leaves it off and names the FPS unlocker in an Error bar under
    its row; XXMI still turns on beside it.
  - [x] **In-app (Linux):** in Add a Mod, the FPS unlocker and XXMI presets, and Other with the
    Companion kind, show no line about companion programs.
  - [x] **In-app (Linux):** on an install in an Open Shen mode, mods that start the game themselves
    aren't listed, and XXMI is.
  - [ ] **In-app (Linux):** on an install in an Open Shen mode, add the FPS unlocker preset; a Mod
    Added bar says it shows on installs that play on the official servers.

### UI: Home and the other screens

- [ ] **UI-1** Home: the region's art, a glass card with the banner carousel over the Events,
  Notices and Info posts, and the social rail on the right edge.
  - [x] **In-app (Linux):** with an install selected, the card sits bottom left above the Start
    button, 340 wide, each banner image clipped to the carousel's rounded corners: banners on top with their pips, then the tabs and posts with dates in bold
    accent; the social rail sits on the right edge just under the band. Dark mode.
  - [x] **In-app (Linux):** same in light mode; the social icons draw black on the light rail.
  - [x] **In-app (Linux):** at Small, the card and Start are 280 wide with a 130 high carousel and
    80 high news; the social rail shows only whole tiles between the band and the button bar and
    scrolls to the rest. Dark and light.
  - [x] **In-app (Linux):** hover a social tile; its icon grows and lifts, and the tooltip shows
    in small text at radius 8.
  - [x] **In-app (Linux):** hold a press on a social tile; the tile darkens past its hover fill.
  - [x] **In-app (Linux):** the news tabs show calendar, megaphone and info glyphs, the picked tab
    underlined in the accent.
  - [ ] **In-app (Linux):** while the banners slide, no gap shows between two banners.
  - [ ] **In-app (Linux):** with the art cache emptied, the banners, posts and social rail show
    before every background has downloaded.
  - [ ] **In-app (Linux):** the banners advance every 10 s; a pip jumps to its banner.
  - [x] **In-app (Linux):** pressing a pip only moves to its banner; the banner image still opens
    its link.
  - [ ] **In-app (Linux):** with reduced motion on, the banners don't advance on their own.
  - [ ] **In-app (Linux):** with the pointer over the carousel, or a banner focused, the banners
    stop advancing, and start again after.
  - [ ] **In-app (Linux):** a post's title turns accent under the pointer and opens its link.
  - [x] **In-app (Linux):** in Official, hovering HoYoLAB shows a flyout with its QR code and a
    HoYoLAB Community row that opens its link; a click on the tile opens the icon's link.
  - [x] **In-app (Linux):** in Official, a click on each tile, HoYoLAB through the house, opens
    its icon link: `www.hoyolab.com` for HoYoLAB, `hoyo.link` for the rest.
  - [x] **In-app (Linux):** in Offline, no rail shows.
  - [x] **In-app (Linux):** in Hosted against a scratch server whose `server.json` the patch takes
    and lists `youtube`, `discord`, `homepage`, an unknown key, a `javascript:` link, a number
    and a `twitter` link with a user name, the rail shows YouTube, Discord and the house in that
    order, each opening its link; the rest show nothing. Its request carries
    `User-Agent: ys-compass/<version>`.
  - [x] **In-app (Linux):** switching the same install from Hosted to Official and back swaps the
    server's rail for HoYoverse's and back, with no second request to the server.
  - [x] **In-app (Linux):** in Hosted against a server whose `server.json` has no `socials`, no
    rail shows.
  - [x] **In-app (Linux):** in Local Server with the server down, no rail shows; once it's up,
    leaving Home and coming back shows its X, Reddit, Messenger and WhatsApp tiles, each opening
    its link.
  - [x] **In-app (Linux):** in Local Server, hand-editing the server config's `listen` to a server
    whose `server.json` has `socials` but no `dispatchKey`, then leaving Home and coming back,
    asks the new address once and shows no rail.
  - [x] **In-app (Linux):** in Hosted at `http://<host>:<port>/?token=<secret>` with nothing
    listening, no rail shows and the debug log names the URL without the query.
  - [ ] **In-app (Linux):** in Hosted at a bare host that answers only over https, the rail shows
    its socials; once Game Settings saves the `https://` origin, Home sends no second request.
  - [ ] **In-app (Linux):** in light mode, a server's glyphs draw dark on the light rail.
  - [ ] **In-app (Windows):** in Hosted against a scratch server listing every key, the rail shows
    all seven glyphs in order and each opens its link in the browser.
  - [ ] **In-app (Linux):** hover the top centre of the art; the background pager shows "1 / 4"
    with its pips, and a pip or the chevrons switch the background and the accent follows it.
  - [ ] **In-app (Linux):** with Orca, banners read as "Banner N of M" links and job progress is
    announced as it changes.
  - [ ] **In-app (Linux):** in 日本語, Home draws every label in the system face without
    clipping.
  - [ ] **In-app (Linux):** offline, the card shows "Unable to load news." with Retry, and the last
    background still shows.
  - [ ] **In-app (Windows):** same as the first check.
- [ ] **UI-2** Start button: the accent pill bottom left whose label and action follow the
  install's state, with the progress card and the info bar over the art.
  - [x] **In-app (Linux):** a 7.2.0 install with no runner shows "Select a Runner…" and a "Runner
    Required" info bar.
  - [ ] **In-app (Linux):** with a runner picked, the same install shows "Start Game", and its
    tooltip names the version.
  - [x] **In-app (Linux):** an empty folder listed for the region shows "Install/Locate Game" as one
    full-width pill, with no chevron.
  - [ ] **In-app (Linux):** after a failed install, a red-tinted error info bar with the error
    glyph names the failure with Retry, and Retry runs the install again.
  - [ ] **In-app (Linux):** an update interrupted on a scratch copy shows Resume, which finishes
    the patch.
  - [ ] **In-app (Linux):** while a preload is offered, its info bar shows Preload and closes with
    its close button.
  - [ ] **In-app (Linux):** start an install into a scratch folder; the card turns into the
    progress card with the phase chip, percent, bar, sizes, speed and time left, and Pause/Cancel
    stops it, keeping the partial download.
  - [ ] **In-app (Linux):** press Start Game on a scratch copy with its own prefix; "Game
    Running" shows until the game exits and the playtime grows.
  - [ ] **In-app (Windows):** same as the last two.
- [ ] **UI-3** Quick Settings and Playtime: the glass pills bottom right.
  - [ ] **In-app (Linux):** Playtime shows the install's time as "1h 22m"; pressing it opens the
    statistics flyout with the total.
  - [x] **In-app (Linux):** the Playtime pill has no glyph after the time, and its flyout's total
    reads in the accent.
  - [ ] **In-app (Linux):** Quick Settings opens above its pill: Open Game Folder and Open
    Screenshot Folder open in the file manager.
  - [ ] **In-app (Linux):** Quick Settings opens a 280 wide flyout: Quick Settings, Game
    Installation, Start-up and, in an Open Shen mode, Custom Server titles, the first button of
    Quick Settings and of Game Installation in the accent.
  - [ ] **In-app (Linux):** Change Game Location shows Font Awesome's solid folder-open, unlike
    Open Game Folder's, and opens the system folder picker with no detection dialog.
  - [ ] **In-app (Linux):** Repair Game opens the Game Repair page.
  - [x] **In-app (Linux):** Uninstall Game on a scratch install opens the remove dialog with the
    critical red title strip; Cancel closes it.
  - [ ] **In-app (Linux):** with no install for the region, or one listed in an empty folder, Open
    Game Folder is disabled, Open Screenshot Folder, Repair Game, Uninstall Game, Start-up and
    Custom Server are hidden, and Change Game Location stays enabled.
  - [x] **In-app (Linux):** Open Screenshot Folder shows on an install whose folder holds
    `ScreenShot` and is hidden on one without it.
  - [x] **In-app (Linux):** with the install's folder holding `screenshot` in lower case, Open
    Screenshot Folder shows; made while the flyout is closed, it shows on the next open.
  - [x] **In-app (Linux):** at Small, the flyout sits above its pill, clear of the top band, and
    the wheel scrolls it down to the last group.
  - [x] **In-app (Linux):** at Normal, the flyout stops at 474 high and scrolls.
  - [x] **In-app (Linux):** Enable Other Mods off saves `others_enabled = false` for that install
    only, and its switch reads Disabled.
  - [x] **In-app (Linux):** with the install's `mods` table set to a string in `compass.toml`,
    Enable Other Mods reads Disabled, is disabled, and shows the newer-version note.
  - [x] **In-app (Linux):** a Global Local Server install shows Custom Server with Enable GM UI
    and Open to LAN; ticking Open to LAN saves `method = "lan"`, unticking saves `local_only`.
  - [x] **In-app (Linux):** with frp picked on the Network page, Open to LAN shows ticked;
    unticking it saves `local_only`.
  - [ ] **In-app (Linux):** while the Local server runs, Open to LAN is disabled and its caption is
    the Network page's lock note.
  - [x] **In-app (Linux):** with `[network]` holding a `method` this version can't read, Open to
    LAN is disabled and its caption is the Network page's newer-version note.
  - [x] **In-app (Linux):** on a Hosted install, Server Address with `ftp://bad` and Enter shows
    the red error line; `play.test.org` and Enter saves `play.test.org:8080`, which Game
    Settings' Server box then shows.
  - [x] **In-app (Linux):** on a Hosted install, type an address in Server Address, then press
    Escape; `compass.toml` holds it. Typed again, a press outside the flyout saves it too.
  - [x] **In-app (Linux):** an Official install shows no Custom Server group.
  - [ ] **In-app (Windows):** same as the first two.
- [ ] **UI-4** Backgrounds: cross-faded art switches, the accent cached per art file, the loading
  toast, and video backgrounds through the user's `ffmpeg`.
  - [x] **In-app (Linux):** with the art cached, a pager chevron cross-fades to the next background
    over about a quarter second, and the accent changes in the same frame the new art appears.
  - [ ] **In-app (Linux):** with the art cache emptied, "Loading Background Image" with a spinning
    ring shows top left until the art lands; a restart with the cache full shows no toast.
  - [x] **In-app (Linux):** a custom `.webm` background plays: two frames a second apart differ and
    the video's own clock advances about a second.
  - [x] **In-app (Linux):** the pause button under the pager freezes a custom video and play
    resumes it; with a custom background the pager shows no region pips.
  - [ ] **In-app (Linux):** pause a region's video; its poster cross-fades in and `ffmpeg` exits.
    After a restart the region is still paused and another region's video plays; Play starts it
    again.
  - [x] **In-app (Linux):** Force Static Image over Dynamic Background stops `ffmpeg` and shows the
    region's art with its accent.
  - [ ] **In-app (Linux):** App Background lists Use Custom Background with Select an Image and the
    path, then the three video switches and "Install Status: Installed", with no path for an
    `ffmpeg` found on PATH and "- <folder>" after it for a located one.
  - [x] **In-app (Linux):** Locate & Use Existing Install is an accent button with a chevron, and
    is disabled while a video background plays.
  - [x] **In-app (Linux):** with Use Custom Background on, "Select an Image" is a plain button like
    Open Folder, lined up with the toggle above, the image glyph before its label and the path
    beside it, in both themes.
  - [ ] **In-app (Windows):** same.
  - [ ] **In-app (Linux):** with Keep Play Video When Unfocused off, the video pauses when another
    window takes focus and plays again on return.
  - [ ] **In-app (Linux):** with no `ffmpeg` on PATH, the status reads "Not Installed", a video
    background shows its poster, and Locate & Use Existing Install picks a folder holding one.
  - [ ] **In-app (Linux):** a region whose background is a video plays it, with its poster first.
  - [x] **In-app (Linux):** set the custom background to a file, then delete it and restart; the
    region's art shows with its accent.
  - [ ] **In-app (Linux):** Select a `.txt` file, or a file whose name isn't UTF-8; an error
    notification says why and the custom background doesn't change.
  - [ ] **In-app (Linux):** minimise the window while a video plays; `ffmpeg` exits, and the video
    plays again on restore.
  - [x] **In-app (Linux):** resize the window while a video plays; once the resize settles, the
    video restarts at the new size.
  - [x] **In-app (Linux):** switch to a region whose art isn't cached; the old art stays up with
    the loading toast until the new art lands.
  - [ ] **In-app (Linux):** with Force Static Image on, the art cache gains no new video.
  - [x] **In-app (Linux):** a `.part` file left by another run, and a video no region lists, are
    gone from the art cache after a restart.
  - [ ] **In-app (Windows):** same as the first four, with `ffmpeg.exe` and no console window.
