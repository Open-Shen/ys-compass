# Vendored gpui-pre-linux

A copy of [gpui-pre-linux](https://crates.io/crates/gpui-pre-linux) 0.3.15, the gpui-pre snapshot
of Zed's `gpui_linux` crate, Apache-2.0 (`LICENSE-APACHE`). It's vendored because the Wayland
backend ignores `is_resizable`, so tiling compositors (niri, sway, Hyprland) tile the launcher
instead of floating it at its own size. YS Compass goes back to the published crate once upstream
honours `is_resizable` (`docs/agents/008_UPSTREAM.md` item 26).

- Source: crates.io `gpui-pre-linux` 0.3.15, `.crate` sha256
  `e91cb845a791ee8ce6b8b150eb2214eda5ccbf23b84367cc366422e2269754cb` (the `Cargo.lock` checksum).
- Left out: `.cargo-ok`, which cargo writes when it unpacks the crate.

Nothing else differs from the published crate.
