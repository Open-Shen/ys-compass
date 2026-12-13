# YS Compass design

System: Collapse Launcher's design language, per the user's direction, in place of a dealt
gpui-taste system. Compass copies its layout, its WinUI 3 values (colours, radii, sizes, shadows,
motion) and its behaviour, and none of its logos, wordmark, intro animation, Lottie icons, mascots
or HoYoverse art.
Tokens: `crates/compass-app/src/ui/tokens.rs` holds every colour, radius, size, shadow and motion
duration, named by role, dark and light. Nothing outside it and `themes/` writes a colour or radius
literal.
Theme files: `themes/theme.json` (`YS Compass Light`, `YS Compass Dark`) maps the same values onto
Kit's roles, so stock Kit pieces (inputs, scroll bars, menus, notifications, dialogs) match.
High contrast: `themes/theme-contrast.json` for Kit, loaded by `crates/compass-app/src/ui/theme.rs`,
and the opaque `CONTRAST_DARK` and `CONTRAST_LIGHT` palettes in `tokens.rs` for the shell.
Components: `crates/compass-app/src/ui/components/`, Collapse's controls built on Kit's focus,
overlays and popup menu.

## Task

- Primary task: start the game, getting it installed or up to date first when it isn't.
- Object being viewed or changed: the Genshin Impact install picked in the top band.
- Actions that stay visible: the install and server mode selector, the bell, and the navigation
  rail; on Home, the play button.
- Keyboard path: Tab runs top band, then navigation rail, then page. Up and Down move between the
  rail's items; while its pane is open, Tab stays inside it and Escape closes it. `Ctrl+,` opens
  App Settings, `Ctrl+1` to `Ctrl+9` show the first nine installs, `Ctrl+Q` quits. Every control answers Enter and Space and shows a ring on keyboard
  focus only. Disabled controls aren't tab stops.

## Shell

```
+---------------------------------------------------------------------------+
| (<) [YS Compass 0.1.0] (Genshin Impact (Global) v|Official v) (bell) [- x] |
|  =                                                                         |
| [H]                                                                        |
|  -                       page, over the art                                |
| [R]                                                                        |
| [M]                                                                        |
|  -                                                                         |
| [O]  Server, then Network: Open Shen, in Local server mode                 |
| [O]                                                                        |
| [G]                                                                        |
|                                                                            |
| [S]                                                                        |
+---------------------------------------------------------------------------+
```

- Window: fixed size, client-drawn, no system title bar, at the profile App Settings saves:
  Normal (1280x720, the default) or Small (1024x576). Picking one resizes the window at once. When
  the display's work area can't hold the saved profile, the window opens at Small, shrunk to the
  work area if even that won't fit, and the radio shows the size drawn. A live resize keeps the
  window's corner where it was: GPUI 0.3.15 can't move a window, so it isn't re-centred.
- Top band, 48px, is the title bar: a press on bare band moves the window, there's no double-click
  maximise. Back (disabled until a page has been left), the logo pill (text wordmark and version,
  a plain label, the version centred beside the name), the centred selector pill (the install combo joined to the server mode combo), the
  bell (a 32px square at radius 4, 18px glyph) with its unread badge, and the minimize and close
  caption pill (2px round-capped glyphs; close turns red on hover). Where the compositor can't
  minimize (Hyprland), the pill holds close alone and App Settings leaves out On Window Close.
- Selector pill: the first combo lists every install by name (with its folder's name when two
  share one), then "Add an Install…" after a separator, which leaves no install on show so Home
  offers Install/Locate Game; with no install listed it's the plain game name. The second is the
  install's server mode: Official, Offline, Hosted, Local server. With no install on show it's the
  region a new install takes, as before.
- Navigation rail, 48px: menu button, Launcher, then Game Repair and Mods under Utilities, then
  Server and Network under Open Shen while the install on show is in Local server mode or the
  server runs; Game Settings and App Settings pinned to the bottom. Headers show only in the open
  pane. The rail, its
  hover strip and its pane run the window's full height behind the band, items starting below it;
  each glyph sits on a soft halo (black 30% blur 15, light white 50% blur 20). Hovering slides in a
  glass strip rounded on its right; the menu button opens a 300px pane with labels over the page,
  its left edge shaded, closed by picking an item, pressing outside it or Escape. While the Local
  server runs, the Server item carries WinUI's dot info badge in the accent: 6px, top right of the
  glyph box when collapsed, at the row's end when open.
- Art host: the launcher art fills the whole window behind every layer. Leaving Home zooms it 64px
  over 500ms (expo out) and fades a smoke layer in over 300ms. Under reduced motion both jump.
  A new background is decoded first, then fades in over 250ms while the old one waits 125ms and
  fades out over 250ms; the accent changes in the frame it lands. While art downloads or its
  accent isn't cached, a "Loading Background Image" toast with a 20px ring sits 60px in from the
  top left, on Home only. A video background (the region's, or a custom one) plays through the
  user's `ffmpeg` executable, looped and paced by its frame rate, with a play/pause pill under the
  pager. Pause cross-fades to the poster (a custom video, which has none, holds its frame) and is
  saved per region; Play starts the video again. It pauses while the window is unfocused unless
  Keep Play Video When Unfocused is on, and stops while the window is minimised whatever that says.
- Notifications: the bell toggles a 608px drawer from the right, under the band, holding the
  inbox rows. The bell, a press on the dim or Escape closes it. The bell stays filled while the
  drawer is open, and its badge doesn't count meanwhile.
- Pages: Launcher (Home, offering Install/Locate Game while no install is on show), Game Repair,
  Mods, Server, Network, Game Settings and App Settings, each below. Game Repair and Game Settings
  cover themselves with Collapse's "isn't installed" overlay (a static 48px ring, the title, a
  SemiBold subtitle) while the region's folder is missing or doesn't hold the game, and with
  "Game is Currently Running!" while it runs.

## App Settings

One scrolling page with no cards, after Collapse's settings page: a left column of sections, each
a 20px SemiBold header 16 above bare controls (labels 10 above theirs), and a 360px About column
on the right. Sections, in Collapse's order: App Language (combo), App Behavior (close combo,
Automatically Check for Updates, Exit), App Themes (Default/Light/Dark radios, then High
Contrast and Reduce Motion switches), App Background (Use Custom Background with a plain
Select an Image button, Font Awesome's regular
image glyph before the label, and the path beside it, then Video Background Settings:
Force Static Image over Dynamic Background, Keep Play Video When Unfocused, Use FFmpeg for Video
Decoding with its install status and Locate & Use Existing Install), Window Size (Normal/Small
radios with Font Awesome's expand and compress glyphs), App Files Management (the App Data Folder's
path, Open Folder and Save Logs), Additional Settings (Log Level), and on Linux, Linux Runners.
About holds the name and version, the license line and the not-affiliated disclaimer, then
Collapse's Check for Updates block (Current Version, Check for Update, the result). Combos are 32
high, radius 14 and at least 256 wide, in WinUI's control fill with a 1px stroke; Game Settings and
the runner picker use the same combo.

## Values copied

All colours are `0xRRGGBBAA` in `tokens.rs`; the spec's WinUI `#AARRGGBB` was converted.

- Ground: window `#242424` dark, `#ECECEC` light. Text `#FFFFFF` and `#000000E4`, then 77%, 54%
  and 36% alphas for secondary, tertiary and disabled.
- Glass fills (Collapse with acrylic off): cards `#303030EE` / `#FFFFFFCC`, pills `#222222EE` over
  a plain control button (so their hover barely shows, as in Collapse), bell `#222222AA` to `#DD`,
  combos `#22222288` to `#DD`, nav pane `#222222AA`, notification sheet `#222222DD`, caption pill
  `#222222C0`, smoke `#222222EE`. Off Home in dark mode the band's glass blends in `#FFFFFF30`,
  since over the smoke it would vanish; Collapse's acrylic keeps it visible by blurring the art.
- Radii: card 20, panel 16 (social rail, carousel), field 14 (settings combos, dialog and settings
  buttons), tile 12, overlay 8, control 4, version badge 3; pills take half their height.
- Sizes: band 48, rail 48 and 300 open, nav item 36 with a 3x16 indicator, icon 16, caption
  buttons 40x32, selector 32 high (game 167 and region 148 minimum), bell 32 with a 16px badge,
  caption glyphs 10, sheet 608, page margins 32 and 40 top, buttons 41 high, controls 32.
- Shadows: WinUI `ThemeShadow` at Z 8, 12, 16 and 32.
- Tooltips: 12px text at radius 8. A menu's picked row takes a faint fill and a 3x16 accent pill.
- Dialogs: centred in the window, no frame, buttons centred in Collapse's order: primary (accent),
  secondary, Cancel. Uninstall makes Cancel the accent default.
- Motion: pill fills 83ms, nav strip 150ms, fades 200ms, accent pill's 4px hover lift 250ms,
  smoke 300ms, art zoom 500ms; Fluent's fast-out-slow-in and an expo out.
- Type: Selawik (Segoe UI's open metric twin) at 400, 600 and 700; on Windows the loader swaps
  in Segoe UI Variable when it's installed. Ramp in rem: version 0.5, micro 0.5625, badge 0.625,
  chip 0.6875, caption 0.75, body 0.875, dialog title 1, large body 1.125, section header 1.25,
  page title 2.5.
- Icons: Fluent UI System Icons (20 regular) for everything but the bell, which is Font Awesome's
  regular bell (solid while the drawer is open) as in Collapse, Pause and Resume, Font Awesome's solid pause and play, and the
  Window Size radios' solid expand and compress. The caption glyphs are drawn for the pill. Only
  the glyphs in use are bundled, under `assets/icons/`.

## Accent from the art

The accent is taken from the background art, as Collapse does: the most populous box of a 4-box
median cut over a 5-bit histogram, then saturation x1.2 and a lift halfway to white (dark) or a
darkening (light) in Windows Forms' integer HLS. `ui/accent.rs` has golden tests. Until the art is
read, and when there is none, the accent is the fallback `#FFD52A` dark and `#693758` light.
Each art file's accent is saved beside it as `<hash>.accent` and read again only when the art is
newer, so a switch to cached art never waits on a full decode for its colour.
Collapse weights boxes by volume as well as count, which can pick a minority colour; Compass takes
the most populous box. Collapse's saturation can overflow past 240 and wrap; Compass clamps it.

## Exceptions to gpui-taste

Each one matches Collapse Launcher, the user's direction.

- Glass and translucent fills over full-bleed art, where gpui-taste wants solid surfaces.
- Pill shapes (`pill(h)`, half the height) for buttons, the selector, the bell and badges, beside
  the 4px control radius: a second radius family.
- An accent derived from the art at runtime instead of a fixed palette colour, with a fallback.
- Drop shadows with blur on floating pieces (pills, cards, the open pane), and a full-window smoke
  layer instead of a scrim.
- The selected nav item fills and carries an accent bar; the rail labels show only when open.
- A gradient: the open nav pane's left edge shades from `#40000000` (light `#44FFFFFF`) to clear
  over its first 15%, as Collapse's expanded pane does.
- The selector's halves are an install combo and a server mode combo, not game and region:
  Compass has one game and many installs. The region moves into the install's name.
- The rail's Open Shen header with Server and Network, and Mods under Utilities beside Game Repair,
  since it changes the game's files as Repair does: Collapse has no such pages.
- Game Settings' Server section and the Error dialog before an Official launch with mods: Collapse
  has no server modes or mods, so both use its section and dialog idioms.
- A second gradient: the notifications drawer's dim, black (light white) from half to full alpha
  over 60% of its width, at 30% opacity, as Collapse's.
- The Server page's Console and Settings pivot, its terminal panel and Fluent text boxes:
  Collapse has no server, console or text field of its own on a page like it.
- Quick Settings' Custom Server group and Enable Other Mods switch, where Collapse's Start-up
  group has its arguments switch: Collapse has no server modes or mods.
- Launch Options' Environment Variables rows and the Wine Prefix's Browse…: Collapse has no Linux
  launch options, so they use its text box and plain button idioms.
- Quick Settings' Install Preload and its Error dialog: Collapse only verifies a downloaded
  preload, so it uses its flyout button and dialog idioms.

## Not copied

- The title bar's version badge sits centred beside YS Compass; Collapse raises it to the top edge.
  The human's call, 12-11-2026.
- English dialog buttons are Title Case ("Use Default Directory"), as are every header, label,
  tab, menu item and setting name; Collapse sentence-cases its dialog buttons. The human's call,
  12-11-2026. Strings taken from Collapse keep its casing ("Game is Running!"); ours don't ("Is Not
  Running").
- de-de and ru-ru keep their own Use Default Directory and Locate Directory: Collapse's push the
  folder step's buttons past the dialog's edges.
- The 83ms brush transitions on every control but the pills: GPUI's hover styles switch instantly,
  so only `PillButton` animates its fill.
- The Start button's scale on hover: GPUI can't scale a div. It keeps the 4px lift.
- Acrylic and Mica blur: GPUI draws none, so the acrylic-off fills are the design, not a fallback.
- Mono: Space Mono stays for versions and paths, Collapse has no mono role.
- Game Settings, pending: Collapse's Graphics and Audio sections and the rest of its language
  settings wait on core support; the page has what the core reads and writes today. Not copied:
  the sticky Apply bar (each change saves at once) and the custom arguments' on/off toggle (the
  arguments apply whenever the field holds any).
- Game Settings' Hosted status line: Collapse has no server to ask, so it's a caption in the
  success and critical colours. Quick Settings' Server Address box shows none.
- The playtime flyout's today, week, month and last session rows: Compass keeps only the total.
- The preload's downloaded state: the info bar offers Preload until the job has run.
- A social entry with a flyout but no link of its own opens the flyout on click, not hover, so the
  keyboard reaches it. A tile without a flyout shows its name in a tooltip, which Collapse hides.
- The carousel's "1 / n" counter pill, top left; the pips carry the position.
- Dialog themes: only Informational (accent strip) and Error (red strip, circle-xmark glyph);
  nothing uses Collapse's Success or Warning yet.
- File Download Settings: the core's downloader has no speed limit to apply, so App Settings has
  no download section until it does. `download_speed_limit_kb` stays in `compass.toml`, unread.
- Game Repair's two steps: Collapse checks, lists the broken files (Name, Type, Source, Size, CRC),
  then repairs on a second press. The core checks and repairs in one job and reports only the files
  it couldn't fetch, so the page runs one Full Check and lists those.
- Backgrounds: Windows Media Foundation decoding, the FFmpeg install wizard (Locate only),
  parallax, video audio with its toggle and volume (no audio dependency), the seek bar, Waifu2X
  upscaling, the swap-chain renderer settings and the per-region custom background.
- Keep Play Video When Unfocused sits in App Settings, not in the art's context menu.
- The notification close's 38px square: it's 24px, the user's call, sized for the drawer's rows.
- Use Custom Background's Select: a plain "Select an Image" button, not the edge tab (user's call).
- Additional Settings' switches (crash reports, console, multiple instances and the rest): the
  section holds only a Log Level combo, which Collapse doesn't have.
- The FFmpeg Decoding Mode combo: FFmpeg is the only decoder, so there's nothing to pick. The
  accent button reads "Locate & Use Existing Install", not "Start New Install or Locate Wizard",
  since it only locates.
- Change Game Location refuses a folder another install lists, or another region's game, so two
  installs never share a folder; Collapse takes any folder but a system one.
- The accent jumps to the new art's colour instead of animating, since re-applying the theme
  every frame isn't cheap; the pager also stays live while art loads.
- The pager's "view more" menu: its audio and parallax switches have nothing behind them in
  Compass, and saving the art files and copying frames to the clipboard are features of their own.
- Quick Settings' Global - Miscellaneous panel: its show/hide switches need settings Compass lacks,
  and the events panel's hover zoom, playtime sync, Create shortcut and Add to Steam don't exist.
- On Home: the event sprite, the carousel's prev/next arrows and countdown ring, Community Tools,
  the side panel's hover zoom, playtime editing and sync, Files Clean-up, Move and Force Close
  (the core has no move or kill), and the job progress rings (a bar instead; the not-installed
  overlay keeps Collapse's static ring).

## Home body

```
+--------------------------------------------------------------------------+
|              ( 1 / 4  < o o o o > )   pager, on hover                     |
|       [ info bar: failure, blocker, update check or preload ]      [soc] |
|                                                                    [soc] |
|  +------------------------+                                        [soc] |
|  | banner carousel, pips  |  glass card, 340 wide                        |
|  | Events Notices Info    |                                              |
|  | post title ...   12/04 |                                              |
|  +------------------------+                                              |
|  ( Start Game         >> )                  ( 1h 22m )( Quick Settings ) |
+--------------------------------------------------------------------------+
```

- Page frame 32, 8, 32, 32. Side panel 340 wide, 20 above the button bar; the card is radius 20
  with the carousel inset 4 at radius 16 and 158 high, the news 100 high under it. At Small, as
  Collapse's profile has it: 280 wide, 12 above the bar, carousel 130 and news 80; Start is 280.
  Slides butt with no gap. The news tabs carry glyphs (calendar, megaphone, info) and an accent
  underline.
- Start: the accent pill, 340 by 41, label left, glyph right. Install/Locate Game is the same single
  pill, with no chevron. During a job the label is
  Pause/Cancel and the card turns into the progress card: phase chip, percent, bar, sizes, part,
  speed chip and time left.
- Playtime and Quick Settings: glass pills, right aligned, 8 apart, as in Collapse's screenshot.
  Playtime shows the total in the accent, no glyph after it. Quick Settings opens Collapse's flyout,
  4 above the pill, 280 wide with 16 padding and at most 474 high, padding included; it scrolls once
  it outgrows that or the room above the pill. Section titles (Quick Settings, Game Installation,
  Start-up, Custom Server) sit over full-width radius-14 buttons, the first button of Quick Settings
  and of Game Installation in the accent, or Collapse's label-over-switch rows. Open Screenshot
  Folder shows only once the game has made `ScreenShot`, in any case, looked for each time the
  flyout opens. Game Installation holds Repair Game, Uninstall Game and Change Game Location (Font
  Awesome's solid folder-open). Install Preload sits under Repair Game only while a finished preload
  waits for its version to come out, and asks first in Collapse's Error dialog, Cancel the accent
  default. Until that version is out, Start Game on Official stays disabled under a blocker info
  bar. Start-up holds the Enable Other Mods switch. Custom Server shows in
  an Open Shen mode: the GM UI switch on a Global 7.2 install, with the Mods page's caption,
  the Server Address text box in Hosted, and the Open to LAN checkbox with its caption in Local
  Server. Closing the flyout saves a half-typed address, as leaving the box does. Until the game is
  on disk, Open Game Folder is disabled, and Repair, Uninstall, Start-up and Custom Server are
  hidden.
- Social rail: 64 wide, radius 16, 8 from the window edge, 28 under the band; 48 tiles with 32
  icons. It shows only the whole tiles that fit above the button bar and scrolls the rest. Hover
  grows an icon to 36.8 and lifts it 2; a press darkens the tile. Light mode draws a black copy of
  HoYoverse's white icons. Official and no install show HoYoverse's links: a click opens the icon's
  link, else the entry's only link, and hovering an entry with a QR code or links shows them in a
  flyout. Offline shows no rail (the human's call, 12-11-2026). Hosted and Local server show the
  server's `socials` instead (`004`), as Font Awesome glyphs in the text colour, inset 4 to match
  the margin in HoYoverse's icons, and no rail without them.
- Background pager: top centre on hover, or always after keyboard input, when the region has
  several backgrounds.
- Info bar: centred at the top, 870 at most; one message at a time, most urgent first.

## Game Repair

Collapse's repair page with one button: the title, the status line, two progress columns (Per File
Progress: phase, speed and percent; Total Progress: part, sizes and percent), then Full Check and
Cancel. After a repair, a Name and Issue table lists what couldn't be fetched.

## Server

Game Repair's idiom for a page Collapse lacks: the title, a status row (the state in large body
type, the ports and uptime under it, Start in the accent with Stop and Restart beside it, each
disabled when it can't act), info bars for failures and notes, then Console and Settings as the
news pivot's underline tabs. Console is the terminal on a panel at radius 16 with a hairline
stroke (the accent while focused) and the Z16 shadow, its hint under it; with the server files
missing it is the download column (title, line, Download, then bar, sizes and Cancel). Settings
holds Region, Ports and Config File as App Settings sections, with Fluent text boxes (radius 4,
control fill, an accent underline while focused) that save on Enter or blur, locked while the
server runs. Exit, Terminate and a multi-line paste ask in Collapse's dialog; Terminate on
the Error strip with Cancel as the accent default.
The console's colours come from the tokens: its ground is the card over the smoke, its text and
dim text the token text colours, with a dark and a light ANSI set each held to 4.5:1, so it
follows dark, light and both high contrast palettes.

## Game Settings

One scrolling page of Collapse sections: Game Resolution (Fullscreen switch, resolution combo),
Language Settings (text and voice combos), Server (the Hosted address, checked and saved on Enter
or blur, a red line under it when it isn't a URL or `host[:port]`; in Hosted mode a caption line
between the box and its help says whether the server answers: muted "Checking…", green "Server is
online", red "Server is offline", or the three origins a bare host was tried at, and a bare host
that answers takes the origin that did), Custom Start-up Arguments
(Advanced) (a field that saves on Enter or blur, straight double quotes group a value with spaces)
and, on Linux, Launch Options
(runner combo, Download Latest GE-Proton, the gamescope, MangoHud and gamemode switches, Wine
Prefix with Browse…, then Environment Variables: name, value and remove per row, Add Variable
below). The
GE-Proton download belongs to the shell, so it carries on through page rebuilds; one runs at a time.

## Mods

App Settings' idiom: the Mods title, then info bars, then two sections. The bars: Warning while a
mod loads on the official servers, Error for an unreadable library, Informational for a mods table a
newer version wrote or for Enable Other Mods turned off in Quick Settings, and one closable bar for
the last failed remove or a new mod that shows on other installs. Open Shen holds the client patch
(name over its state caption) and, on a Global 7.2 install in an Open Shen mode, the GM panel: its
name over a caption it always has (Installed, Not Installed, the download's percentage or its
failure), then its switch. Mod Library holds Add Mod… (a plain button), then each mod: its name in
SemiBold, how it loads as a caption, then its switch with Enabled or Disabled and a round Remove
button. A refused switch gets an Error bar under its row. Turning a mod on for the official servers,
and removing one, open Collapse's Error dialog with Cancel as the accent default. Add a Mod is an
Informational dialog: the preset combo, as Collapse's download settings dialog picks from a list,
Other's Fluent text boxes for the name and the file the game loads, kind and start radios, Select
File… beside the path, and "Copy Entire Folder" as a switch. The Warning bar takes WinUI's caution
fill (`#433519` dark, `#FFF4CE` light) with its `!` glyph in `#FCE100` or `#9D5D00`.

## Network

One scrolling page in App Settings' idiom, no cards: the title, the state, then sections under 20px
SemiBold headers. Stopped, the state is an Informational info bar; running, a "Status:" line with
the state in bold (green once reachable), or an Error info bar with the reason once it fails. A
needed restart is an info bar with Restart Server. Address to Share, once reachable: the public
port as a 40px mono figure, the address with a round Copy button (a check mark for 2 s), the game
address in caption. How Players Reach This Server: the method radios with a caption under each,
the lock note, the new-accounts switch, then the method's details: WinUI text boxes for frp
(radius 4, accent bottom edge on focus, an eye button on the token), playit's claim as the compact
accent pill, the LAN addresses each with Copy. Then Firewall for the direct methods and the agent's
log in the terminal panel. Collapse has no such page, and its settings have no radio captions or
text boxes; these are WinUI's.

## Install flow

Install/Locate Game opens Collapse's dialog chain over the smoke. It first looks for installs other
launchers left: one for the region on show offers "Existing Installation Detected!", the rest are
listed in their empty regions. It then asks for the folder (Use Default Directory, Locate
Directory), the voice packs, and shows the size against the free space ("Insufficient Disk Space"
on the red strip when it won't fit). A second install of a region defaults to `games/<region>-2`
and on. Quick Settings' Change Game Location is Collapse's plain folder picker: it re-points the
install on show, or lists one, with no detection.

## Notifications sheet

The bell's 608px drawer, with no title, close button or border: rows of Collapse's InfoBar
(glyph, bold install name, age and close on one line, the text under them), finished and canceled
jobs Informational, failures Error; "Clear All Notifications" at the foot, and "No new
notifications" centred in large faded type when empty. Each row's close is a transparent square with
the 4px radius, filled under the pointer with WinUI's subtle hover and pressed fills.

## States

| Surface | Empty | Loading | Error | Disabled |
| --- | --- | --- | --- | --- |
| Art host | window ground | cached art while new art loads | keeps the cached art | n/a |
| Accent | fallback colour | fallback until the art is read | fallback, warning in the log | n/a |
| Video background | n/a | the current art until the first frame | its poster, warning in the log | static image when ffmpeg is missing, Use FFmpeg is off, or Force Static or reduced motion is on; its poster while paused |
| Back | n/a | n/a | n/a | until a page has been left |
| Install combo | the game's name, no menu | n/a | n/a | n/a |
| Server mode combo | the region combo while no install is on show | n/a | n/a | n/a |
| Bell | no badge, "No new notifications" in the drawer | n/a | n/a | n/a |
| Art host on a region switch | n/a | the old art and accent until the new art loads | keeps the old art | n/a |
| Game Settings | not-installed overlay | "Reading game settings"; "Checking…" under the Hosted address | the reason, with Retry; "Server is offline" or the origins tried under the Hosted address | each control while a save runs |
| Game Repair | not-installed overlay | n/a | the files it couldn't fetch, in a table | Full Check while another job runs |
| Mods | "No Mods Yet" under Add Mod…, or a note when none load on this mode | no rows until the library is read | Error info bar; a refused switch's reason under its row | every switch and Remove while a newer version's mods table is read only; the dialog's buttons while a copy runs |
| Quick Settings | Open Game Folder disabled, Repair, Uninstall, Start-up and Custom Server hidden until the game is on disk | n/a | the Server Address error line under its box | Enable Other Mods off on a newer version's mods table, with its note; Open to LAN while the server runs, with the lock note, or on a newer `[network]`, with the newer-version note |
| Network | the stopped-server info bar | "Status: Starting…", "Downloading frpc…" | an Error info bar with the reason | methods, frp fields and the switch from Start until stopped; all of it on a newer `[network]` |
| Server | "Is Not Running" panel, or the download column while files are missing | Starting, the bar while downloading | an Error info bar with the reason; the log stays on the panel | Start while it runs or files are missing; Stop and Restart while stopped; Settings while it runs |

## Lexicon

| Object or command | Term | Never |
| --- | --- | --- |
| A game folder Compass manages | installation in sentences; Install on labels | game, profile, instance |
| Official servers | Official | vanilla, retail, live |
| Downloading the next version early | Preload | pre-download, predownload |
| Checking and fixing game files | Repair | verify, scan (Collapse's own repair.idle keeps "verify") |
| The Wine or Proton build | runner | compat tool, wine version |
| The launcher's own settings | App Settings | launcher settings, preferences |
| Closing the launcher | Exit | Quit |
| Killing the server at once | Terminate | Force Stop, force stop |
| English spelling | US: behavior, license, canceled | British: behaviour, licence, cancelled |
| The user's own PC | computer | machine |

## Platform notes

Windows: the bare band and the caption buttons are hit-tested as caption areas, so the system
moves, minimizes and closes the window; every other band control occludes the band, so it isn't
read as caption. Enter and Space on the caption buttons minimize and close from the app. Linux: the band starts a compositor move; minimize and close are
clicks. Wayland raises the window only with an activation token, which GPUI 0.3.15 can't take.
Run on: Linux (Hyprland), dark and light, Home and App Settings. Not verified on: Windows.

## Kept warnings

`design.py lint` warns `gradient` on the open nav pane's shade (`ui/components/nav.rs`) and the
notifications drawer's dim (`ui/components/side_sheet.rs`): both are Collapse's, listed under the
exceptions above.

`themes/theme.json`'s light `secondary.hover` stays `#0000000F` instead of the control token's
`#F9F9F980`: WinUI's light hover is invisible on its rest fill, and `design.py check` fails it.

The runtime face swaps (Segoe UI Variable on Windows, the system face for the seven non-Latin
locales) are invisible to `design.py check`, which reads the theme file and not the loader.
