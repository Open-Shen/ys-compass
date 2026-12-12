# Index of `ys-compass/`

YS Compass, a Genshin Impact and Open Shen launcher built with GPUI Kit.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `.claude/`: Rules copied from Open Shen and adapted (`rules/`), and the `agent-index` skill.
- `.gitattributes`: Checks out every text file with LF, which rustfmt needs on Windows too.
- `.github/installer-rev`: The installer commit both workflows build against.
- `.github/workflows/`: `ci.yml`, the fmt, clippy and test gate on both OSes; `release.yml`,
  the tagged release.
- `.gpui-taste/history.json`: The theme dealer's history; keeps the next deal off this one.
- `AGENTS.md`: Project instructions for every agent; `CLAUDE.md` imports it.
- `DESIGN.md`: The visual design: Collapse Launcher's system, shell, copied values, accent
  from the art, exceptions to gpui-taste, states, lexicon.
- `PLAN.md`: Entry point to the plan files in `docs/agents/`.
- `THIRD-PARTY-NOTICES.md`: Licence notices for `gpui_xterm` (MIT), Collapse Launcher (MIT),
  `alacritty_terminal` and `gpui-pre-linux` (Apache-2.0), Selawik and Space Mono (OFL), Fluent UI
  System Icons (MIT) and Font Awesome Free (CC BY 4.0).
- `assets/fonts/`: Selawik and Space Mono, with their OFL licences, for embedding.
- `assets/icon/`: The app icon, `ys-compass.svg` and its 512 px `ys-compass.png` for the AppImage.
- `assets/icons/`: The Fluent and Font Awesome SVG glyphs the UI uses, with their licences, and
  `caption/`, the minimize and close glyphs drawn for Compass.
- `docs/CATALOGUE.md`: Features and their in-app checks.
- `docs/TRANSLATIONS.md`: Per-locale notes for the native review of the machine translations.
- `docs/agents/`: Plan files: roadmap, architecture, game, Linux, Open Shen, network, mods, UI, upstream.
- `locales/`: UI strings, one flat JSON map per language; `en-us.json` is the fallback.
- `scripts/appimage.sh`: Packs the Linux binary into an AppImage for the release workflow, with
  appimagetool and the type2 runtime each checked against a sha256.
- `themes/`: Kit `ThemeSet` files: `theme.json` and the high-contrast `theme-contrast.json`.
