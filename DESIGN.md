# YS Compass design

> On `feat/collapse-design` the launcher is moving to Collapse Launcher's design language; the
> full rewrite of this file comes with the restyle. Until then the code draws the Tasteful deal
> below, minus what this branch removed: the install switcher and its Ctrl+1 to Ctrl+9 (a region
> `Select` holds its column), the server mode picker, and the Server, Network and Mods tabs.

System: Tasteful
Deal: palette=blueprint type=space radius=sharp density=regular signature=numeral-display layout=board. As dealt; the board's tile column becomes the install switcher HoYoPlay users already know, and the navy ground sits well under game art. Four exceptions to the board archetype are listed under "Shell".
Rebuild: `design.py deal --kind game --name 'YS Compass' --palette blueprint --type space --radius sharp --density regular --signature numeral-display --layout board`
Theme file: `themes/theme.json` (`YS Compass Light`, `YS Compass Dark`), loaded by `crates/compass-app/src/ui/theme.rs`. High contrast: `themes/theme-contrast.json`. Dark-first: `START_MODE` is `Some(ThemeMode::Dark)`.
Fonts: copied to `assets/fonts` with `design.py fonts`, `OFL.txt` kept per family. `check --fonts --src` passes. Weights the pairing lacks: Space Grotesk has no 600, so the display line is 700; Space Mono is 400 and 700 only, so a mono 500 draws Regular.

## Task

- Primary task: start the game the way the user picked (official servers, or one of the Open Shen modes), getting it installed or up to date first when it isn't.
- Object being viewed or changed: an install, meaning one game folder with its region, version, server mode and mods.
- Actions that stay visible: the play button (which turns into install, update, resume, or a disabled Running with its reason while the game runs), the server mode picker beside it, and the install switcher.
- Information needed to decide: the installed version against the live one, whether a preload or update is waiting, whether the Open Shen client patch supports this version, download size and free disk space, and on the Server page whether the local server is up.
- Keyboard path: `Ctrl+1` to `Ctrl+9` pick an install; Tab moves from the switcher to the page tabs to the page; on Home, the play button takes initial focus, so Enter plays. `Ctrl+,` opens launcher settings. While the terminal has focus, only Ctrl+Shift chords and Ctrl+Tab reach the app. A command palette on `Ctrl+K` comes in phase 7.

## Shell

Layout: board (`references/layouts.md`), with four exceptions: the focus pane takes the surplus instead of the tile column, because the art and the play button are the product; the primary action sits at the bottom-right of the focus pane instead of under its title, because HoYoPlay and Collapse put it there and users look for it there; the tile grid is one column, the install switcher; and on Home the post list scrolls inside the focus pane.
Panes, min / default / max in rem:
- Install switcher (the board's tiles, one column): 10 / 12 / 14. Each tile is the game's icon and the install's name, nothing else. The tile's version and mode live in the focus pane.
- Focus pane: min 40, takes the surplus.
The top strip is the Kit `TitleBar` (client-drawn on Windows and Linux): the page tabs for the selected install on the leading side (Home, Server, Network, Mods, Game settings; Server and Network appear only when the install uses the local mode), notifications and launcher settings on the trailing side.
The one region that scrolls: per page. On Home, the post list inside the news panel. On Server, the terminal's scrollback. On every other page, the page body.
Where the primary action lives: the bottom-right of Home, with the server mode `Select` to its left and the install's menu button (repair, open folder, move, uninstall, launch options) to its right.
What collapses at the minimum window size (60 by 36 rem): below 64 rem of width the switcher becomes a 3.5 rem icon rail with a tooltip per tile; below 40 rem of height the news panel folds to its banner only.

## Home, placed after HoYoPlay and Collapse

```
+-----------------------------------------------------------------------+
| [install] | Home  Server  Network  Mods  Game settings      (bell) (gear)|
| [install] |-----------------------------------------------------------|
| [install] | (preload bar, only while a preload is offered)             |
|           |                                                           |
|           |                 background art                            |
|           |                                                           |
|           | +----------------+                  (soc) (soc) (soc)      |
|           | | banner carousel|          . . o .         7.2.0          |
|           | |----------------|                          Global         |
|           | | Events Notices |               [Official v] [ Play ] [=] |
|           | | post list      |                                         |
+-----------------------------------------------------------------------+
```

- Background: the HoYoverse art for the install's region and the launcher's language, edge to edge behind everything. Its `theme` layer is drawn over a video background when one exists. Pips at the bottom centre switch between backgrounds. Videos play without sound, so there's no mute control.
- News panel, bottom-left: Kit `Carousel` of the banners above `Tabs` for Events, Notices and Info, each a post list.
- Social bar, a row right above the play cluster (a column on the right edge clipped the title bar at the minimum size): one icon button per social link; a click (not hover, so keyboard and touch reach it too) opens a popover with the QR image and the links. The icons arrive white, so in light mode the bar's ground is `foreground` instead of `secondary`.
- Play cluster, bottom-right: the key figure (see "Signature"), then the server mode `Select`, the primary button and the install menu.
- Text never sits on the art. The play cluster, the key figure, the pips and the social icons sit on solid `secondary` surfaces, never directly on the art. Every panel is a solid `secondary` surface with a `border` hairline and the sharp radius. No blur, glass, acrylic or gradient scrim: that is the Fluent look the brief rules out.

## Signature

Where `numeral-display` appears: one key figure per page, in Space Mono at `text_3xl`, label underneath in `muted_foreground`.
- Home at rest: the installed version (`7.2.0`), labelled with the region and mode, plus `{hours} h played` once the install has a full hour.
- Home during a job: the percentage, labelled with the phase and sizes (`Downloading 12.4 of 78.0 GB`).
- Server: the uptime, until the admin API client lands and players online takes its place (`docs/agents/004_OPEN_SHEN.md`).
- Network: the public port players connect to, labelled with the address.
Where it must not appear: tiles, posts, banners, table cells, badges, the terminal, or twice in one view.

## Type

UI face: DM Sans. Display face: Space Grotesk, weight 700 (it has no 600), used for: the page title, only on pages with no key figure (Mods and Game settings). Home, Server and Network carry a key figure instead and have no display title.
Mono face: Space Mono, used for: the key figure, the terminal, versions, paths, ports and hashes.
Ramp: caption `text_xs`, body `text_sm`, subtitle `text_base`, title `text_xl`, display `text_3xl`.
Text colours used: `foreground`, `muted_foreground`, `primary` (links only), `danger` (a failed job's reason, a missing folder and form errors). Weights used: 400, 500, 700.
Script coverage: the bundled faces cover the Latin locales only. Russian, Vietnamese, Thai, both Chinese locales, Japanese and Korean (7 of the 15) have no glyphs in DM Sans. For those locales the loader overrides the theme's UI face with `.SystemUIFont` at runtime and keeps everything else, the mono key figure included (digits are Latin in every locale). A separate `--type system` theme isn't an option: the dealer vetoes the system face with `numeral-display`. Every text style also carries a `FontFallbacks` list of platform CJK, Thai and Cyrillic faces, so names in other scripts (a Chinese item name in the server console, say) still draw in a Latin locale.

## Icons

Navigation icons: none on the page tabs (text only); every switcher tile is the game's own icon.
Icon-only buttons and their tooltips: install menu ("Install options"), notifications ("Notifications"), settings ("Launcher settings"), each social link (the network's name).
Glyphs outside the Kit defaults: the social icons come from the HoYoverse API as images, not glyphs. Lucide only for everything else.

## Density

regular: Kit default sizes everywhere. The terminal uses its own row height from the mono face's metrics.

## Motion

Video backgrounds and the banner carousel's auto-advance are product content, not interface motion, so they're the exception to the motion rules. Both are off under reduced motion, along with every transition.

## Colour budget

Accent fills per screen: one, the play button (or whatever it has turned into). The accent also colours job progress, the focus ring and the active background pip, and nothing else. It's the drafting yellow (`#FFC857`) in dark mode and the palette's navy (`#1B3A6B`) in light mode, per `primary.background` in `themes/theme.json`.
Status colours: `success` for a running server or a finished job, `warning` for an update or preload waiting and for the ban-risk notice on mods, `danger` for failed jobs and a stopped-with-error server, `info` for notifications.
Exceptions: the background art and the HoYoverse images (banners, icons, QR codes) are content, not palette. ANSI colours in the terminal are data and use the 16-colour table in the terminal module's `theme.rs` (the lint exempts `theme.rs`), derived from the theme's roles where possible and tuned to hold 4.5:1 on the dark ground.

## States

| Surface | Empty | Loading | Error | Read-only / offline | Disabled |
| --- | --- | --- | --- | --- | --- |
| Focus pane, no installs | "Add an install" with Detect installs and Download actions | detection running, with its progress | n/a | n/a | n/a |
| Install switcher | "Add an install" tile with the add and detect actions | the Detect installs button spins while detection runs | a tile with a warning badge when its folder is gone | n/a | n/a |
| Home background | the region's static art cached on disk; the palette ground if nothing is cached | the cached art while the new one loads | keeps the cached art, notification only | cached art, no pips | n/a |
| News panel | "No news right now" | skeleton rows | "Couldn't load news. Retry" | cached posts with a "Last updated" caption | n/a |
| Play cluster | Install (it starts the download, no dialog) | job progress with cancel (fischl has no pause) | failed job with the reason and Retry | Play still works offline for an installed game; Install and Update are disabled with the reason | while another job holds the install, with the reason in a tooltip |
| Server page | "The local server isn't running" with Start | terminal with the startup log | exit code and the last log lines, with Start | n/a | n/a |
| Mods page | "No mods yet" with Add mod… | n/a | a row with the reason a mod can't load | n/a | n/a; mods that need Open Shen are shown only for installs in an Open Shen mode |

## Lexicon

| Object or command | Term | Never |
| --- | --- | --- |
| A game folder Compass manages | install | game, profile, instance |
| Official servers | Official | vanilla, retail, live |
| The four ways to start | server mode | connection type, profile |
| Open Shen without a separate window | Offline | single player, local (that's the next one) |
| Open Shen run by Compass with a console | Local server | self-hosted, embedded |
| Someone else's Open Shen | Hosted | remote, online |
| Downloading the next version early | Preload | pre-download, predownload |
| Checking and fixing game files | Repair | verify, scan |
| Installing an older version | Install an older version | downgrade (allowed in docs, never in the UI) |
| The Wine or Proton build | runner | compat tool, wine version |

## Platform notes

Windows: client-drawn `TitleBar` with the system caption buttons; the game needs administrator rights, so Play raises the UAC prompt. Linux: client-drawn `TitleBar`, no resize workaround (Hyprland honours the requested and minimum sizes); Wayland raises the window only with an activation token, which GPUI 0.3.15 can't take, so a second launch doesn't focus it. Modifier display follows the platform (`Ctrl` on both). Inactive windows dim the title bar only.
Run on: Linux (Hyprland), with `design.py check` and `lint` passing. Not verified on: Windows.

## Squint test

Shots: `.gpui-taste/shots/`, light and dark at the default and minimum size, with and without an install. Missing shots and why: Windows, not run.
1. Eye lands first on: the background art, then the key figure in the play panel
2. Accent fills on screen: one, the primary button (Play, Install or Choose a runner…), plus the tab underline and the active banner pip
3. Distinct greys: about five
4. Signature visible at: the play panel's mono key figure, `7.2.0` or `Not installed`
5. Layout recognisable without colour: yes, the board's switcher column and focus pane, with panels pinned to the bottom corners
6. Could it be the previous deal or an admin template: no, the full-bleed art carries it
7. Dark keeps the hierarchy: yes; light too, with the social bar on a dark ground
8. At minimum size: the rail, news, social bar and play panel all fit; the art's own title sits behind the news panel

## Kept warnings

The runtime UI font override for the seven non-Latin locales ("Type") is a deviation `design.py check` can't see, because it reads the theme file and not the loader.

`design.py lint` warns `display-type` on the play panel's `text_3xl` figure (`ui/home.rs`). It's the screen's one display line, the `numeral-display` key figure, so the warning stays.
