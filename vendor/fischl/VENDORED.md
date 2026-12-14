# Vendored fischl v2

A copy of [fischl-rs](https://github.com/TwintailTeam/fischl-rs) v2.0.0 by TwintailTeam, GPL-3.0
(`LICENSE`). Apart from the changes below it matches the repository's `2.0.0` branch at `1c5570f`,
the revision YS Compass depended on before. It stays vendored until upstream takes them; YS
Compass then goes back to a git dependency (`docs/agents/008_UPSTREAM.md` item 34).

- Left out: `Cargo.lock` (the workspace lock covers it).
- Changed (12-13-2026): `move_all` reads a folder's whole listing before renaming anything out
  of it. On an ntfs3 mount, renaming during the listing lists an entry again, so a patch moved a
  staged file twice and failed with "No such file or directory" halfway through the move.
- Changed (12-13-2026): a Sophon patch counts a file as done when patching it fails but the
  game folder already holds it with the target md5, so a rerun after a partial move finishes
  instead of failing on every file that was already moved.

Nothing else differs from `1c5570f`.
