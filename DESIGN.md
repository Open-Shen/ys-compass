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
High contrast: `themes/theme-contrast.json`. Loaded by `crates/compass-app/src/ui/theme.rs`.
Components: `crates/compass-app/src/ui/components/`, Collapse's controls built on Kit's focus,
overlays and popup menu.

## Task

- Primary task: start the game, getting it installed or up to date first when it isn't.
- Object being viewed or changed: the Genshin Impact install of the region picked in the top band.
- Actions that stay visible: the region selector, the bell, and the navigation rail; on Home, the
  play button.
- Keyboard path: Tab runs top band, then navigation rail, then page. `Ctrl+,` opens App Settings,
  `Ctrl+Q` quits. Every control answers Enter and Space and shows a ring on keyboard focus only.

## Shell

```
+---------------------------------------------------------------------------+
| (<) [YS Compass 0.1.0]    ( Genshin Impact | Global v )      (bell)  [- x] |
|  =                                                                         |
| [H]                                                                        |
|  -                       page, over the art                                |
| [R]                                                                        |
| [G]                                                                        |
|                                                                            |
| [S]                                                                        |
+---------------------------------------------------------------------------+
```

- Window: 1280x720 (the Normal profile), fixed size, client-drawn, no system title bar. The Small
  profile (1024x576) is in `WindowProfile` for App Settings to offer later.
- Top band, 48px, is the title bar: a press on bare band moves the window, there's no double-click
  maximise. Back (disabled until a page has been left), the logo pill (text wordmark and version,
  a plain label), the centred selector pill (the fixed game name joined to the region combo), the
  bell with its unread badge, and the minimize and close caption pill (close turns red on hover).
- Navigation rail, 48px: menu button, Launcher, a Utilities header, Game Repair, Game Settings,
  and App Settings pinned to the bottom. Hovering slides in a glass strip; the menu button opens
  a 300px pane with labels over the page, closed by picking an item or pressing outside it.
- Art host: the launcher art fills the whole window behind every layer. Leaving Home zooms it 64px
  over 500ms (expo out) and fades a smoke layer in over 300ms. Under reduced motion both jump.
- Notifications: the bell opens a 420px side sheet under the band, holding the inbox rows.
- Pages: Launcher (Home, or the add-an-install page when the region has no install), Game Repair
  (placeholder), Game Settings (the existing page, or the add-an-install page), App Settings
  (the launcher settings and Quit, under a page title).

## Values copied

All colours are `0xRRGGBBAA` in `tokens.rs`; the spec's WinUI `#AARRGGBB` was converted.

- Ground: window `#242424` dark, `#ECECEC` light. Text `#FFFFFF` and `#000000E4`, then 77%, 54%
  and 36% alphas for secondary, tertiary and disabled.
- Glass fills (Collapse with acrylic off): cards `#303030EE` / `#FFFFFFCC`, pills `#222222EE`,
  combos `#22222288` to `#DD`, nav pane `#222222AA`, notification sheet `#222222DD`, caption pill
  `#222222C0`, smoke `#222222EE`.
- Radii: card 20, tile 12, overlay 8, control 4; pills take half their height.
- Sizes: band 48, rail 48 and 300 open, nav item 36 with a 3x16 indicator, icon 16, caption
  buttons 40x32, selector 32 high (game 167 and region 148 minimum), bell 32 with a 16px badge,
  sheet 420, page margins 32 and 40 top, buttons 41 high, controls 32.
- Shadows: WinUI `ThemeShadow` at Z 8, 12, 16 and 32.
- Motion: nav strip 150ms, fades 200ms, smoke 300ms, art zoom 500ms; Fluent's fast-out-slow-in
  and an expo out.
- Type: Selawik (Segoe UI's open metric twin) at 400, 600 and 700; on Windows the loader swaps
  in Segoe UI Variable when it's installed. Ramp in rem: micro 0.5625, badge 0.625, chip 0.6875,
  caption 0.75, body 0.875, dialog title 1, page title 2.5.
- Icons: Fluent UI System Icons (20 regular) for everything but the bell, which is Font Awesome's
  regular bell as in Collapse, and Pause and Resume, Font Awesome's solid pause and play. Only
  the glyphs in use are bundled, under `assets/icons/`.

## Accent from the art

The accent is taken from the background art, as Collapse does: the most populous box of a 4-box
median cut over a 5-bit histogram, then saturation x1.2 and a lift halfway to white (dark) or a
darkening (light) in Windows Forms' integer HLS. `ui/accent.rs` has golden tests. Until the art is
read, and when there is none, the accent is the fallback `#FFD52A` dark and `#693758` light.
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

## Not copied

- Collapse's 83ms brush transitions on hover fills: GPUI's hover styles switch instantly.
- The Start button's scale on hover: GPUI can't scale a div.
- Acrylic and Mica blur: GPUI draws none, so the acrylic-off fills are the design, not a fallback.
- Mono: Space Mono stays for versions and paths, Collapse has no mono role.
- On Home: the event sprite, the carousel's prev/next arrows and countdown ring, Community Tools,
  the side panel's hover zoom, playtime editing and sync, Files Clean-up, Move and Force Close
  (the core has no move or kill), and the progress rings (a bar instead).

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
|  ( Start Game         >> )                ( 1h 22m i )( Quick Settings ) |
+--------------------------------------------------------------------------+
```

- Page frame 32, 8, 32, 32. Side panel 340 wide, 20 above the button bar; the card is radius 20
  with the carousel inset 4 at radius 16 and 158 high, the news 100 high under it.
- Start: the accent pill, 340 by 41, label left, glyph right. Install Game splits off a round
  chevron whose flyout offers "Locate an existing install". During a job the label is
  Pause/Cancel and the card turns into the progress card: phase chip, percent, bar, sizes, part,
  speed chip and time left.
- Playtime and Quick Settings: glass pills, right aligned, 8 apart, as in Collapse's screenshot.
  Quick Settings is Kit's menu in groups: folders, game installation, start-up.
- Social rail: 64 wide, radius 16, 8 from the window edge, centred over the button bar; 48 tiles
  with 32 icons. Light mode draws a black copy of HoYoverse's white icons.
- Background pager: top centre on hover, or always after keyboard input, when the region has
  several backgrounds.
- Info bar: centred at the top, 870 at most; one message at a time, most urgent first.

## States

| Surface | Empty | Loading | Error | Disabled |
| --- | --- | --- | --- | --- |
| Art host | window ground | cached art while new art loads | keeps the cached art | n/a |
| Accent | fallback colour | fallback until the art is read | fallback, warning in the log | n/a |
| Back | n/a | n/a | n/a | until a page has been left |
| Region combo | n/a | n/a | n/a | no menu with a single region |
| Bell | no badge, "No notifications" in the sheet | n/a | n/a | n/a |
| Game Settings | add-an-install page | the page's own reading state | the page's own error | n/a |

## Lexicon

| Object or command | Term | Never |
| --- | --- | --- |
| A game folder Compass manages | install | game, profile, instance |
| Official servers | Official | vanilla, retail, live |
| Downloading the next version early | Preload | pre-download, predownload |
| Checking and fixing game files | Repair | verify, scan |
| The Wine or Proton build | runner | compat tool, wine version |
| The launcher's own settings | App Settings | launcher settings, preferences |

## Platform notes

Windows: the band and caption buttons are hit-tested as caption areas, so the system moves,
minimizes and closes the window. Linux: the band starts a compositor move; minimize and close are
clicks. Wayland raises the window only with an activation token, which GPUI 0.3.15 can't take.
Run on: Linux (Hyprland), dark and light, Home and App Settings. Not verified on: Windows.

## Kept warnings

The runtime face swaps (Segoe UI Variable on Windows, the system face for the seven non-Latin
locales) are invisible to `design.py check`, which reads the theme file and not the loader.
