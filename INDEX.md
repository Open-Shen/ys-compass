# Index of `ys-compass/`

YS Compass, a Genshin Impact and Open Shen launcher built with GPUI Kit.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `.claude/`: Rules copied from Open Shen and adapted (`rules/`), and the `agent-index` skill.
- `.gitattributes`: Checks out every text file with LF, which rustfmt needs on Windows too.
- `.githooks/pre-push`: Runs `scripts/check-local-paths.sh` on the commits a push sends.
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
- `assets/icon/`: The app icon, `ys-compass.png` at 256 px, for the AppImage and the X11 window.
- `assets/icons/`: The Fluent and Font Awesome SVG glyphs the UI uses, with their licences, and
  `caption/`, the minimize and close glyphs drawn for Compass.
- `crates/compass-app/src/ui/touch.rs`: Windows touch input module and registration exports.
- `crates/compass-app/src/ui/touch/`: Native Windows pointer delivery and contact tracking for
  single-finger input and two-finger scrolling.
- `docs/CATALOGUE.md`: Features and their in-app checks.
- `docs/TRANSLATIONS.md`: Per-locale notes for the native review of the machine translations.
- `docs/agents/`: Plan files: roadmap, architecture, game, Linux, Open Shen, network, mods, UI, upstream.
- `locales/`: UI strings, one flat JSON map per language; `en-us.json` is the fallback.
- `scripts/appimage.sh`: Packs the Linux binary into an AppImage for the release workflow, with
  appimagetool and the type2 runtime each checked against a sha256.
- `scripts/check-local-paths.sh`: Fails when a plan file in `docs/agents/` names a path on
  someone's machine; the pre-push hook and CI run it.
- `themes/`: Kit `ThemeSet` files: `theme.json` and the high-contrast `theme-contrast.json`.
- `vendor/fischl/`: fischl v2 at `1c5570f` with the Sophon patch fixes upstream hasn't taken;
  `VENDORED.md` lists them.
