# Vendored gpui-pre-linux

A copy of [gpui-pre-linux](https://crates.io/crates/gpui-pre-linux) 0.3.15, the gpui-pre snapshot
of Zed's `gpui_linux` crate, Apache-2.0 (`LICENSE-APACHE`). It's vendored because the Wayland
backend ignores `is_resizable`, so tiling compositors (niri, sway, Hyprland) tile the launcher
instead of floating it at its own size. YS Compass goes back to the published crate once upstream
honours `is_resizable` (`docs/agents/008_UPSTREAM.md` item 26).

- Source: crates.io `gpui-pre-linux` 0.3.15, `.crate` sha256
  `e91cb845a791ee8ce6b8b150eb2214eda5ccbf23b84367cc366422e2269754cb` (the `Cargo.lock` checksum).
- Left out: `.cargo-ok`, which cargo writes when it unpacks the crate.
- Changed (12-12-2026): on Wayland, a toplevel opened with `is_resizable: false` sets its
  `xdg_toplevel` min and max size to the window size instead of `window_min_size` and the GPU
  texture size, and both follow the window geometry each time it's set (configure and `resize`).
- Changed (12-12-2026): on X11, a window opened with `is_resizable: false` sets `WM_NORMAL_HINTS`
  min and max to its size, and `resize` moves both before asking for the new size.
- Changed (12-12-2026): on Wayland, a floating `is_resizable: false` toplevel keeps the size it
  last asked for when a configure suggests another, leaving fullscreen included, and `resize`
  records that size at once. Its first commit's hint is the outer size: the client-decoration
  inset isn't known until the first draw, and the first configure corrects it.

- Changed (12-12-2026): both changed files open with a one-line "Modified for YS Compass" notice,
  as the Apache License 2.0 asks of modified files.

Nothing else differs from the published crate.
