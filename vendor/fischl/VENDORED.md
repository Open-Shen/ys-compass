# Vendored fischl v2

An unreleased copy of [fischl-rs](https://github.com/TwintailTeam/fischl-rs) v2.0.0 by TwintailTeam,
GPL-3.0 (`LICENSE`). It's vendored because v2 has no published repository yet; YS Compass replaces
this folder with a git dependency once it does.

- Source: `fischl-local.zip`, sha256
  `a20a1c48f6c2ee3f75bfabe12cc40f9f10f1504e4f4caf0983e077e1d565eb88`, received 12-09-2026.
- Left out: the zip's `.idea/` folder and `Cargo.lock` (the workspace lock covers it).
- Changed: the `ttarchive` and `hdiffpatch-rs` git dependencies are pinned to the revisions the
  zip's `Cargo.lock` recorded, instead of following their branches.
- Changed (12-11-2026): `fetch_bytes` retries the whole GET when reading the body fails, with the
  send's backoff and cancel checks.
- Changed (12-11-2026): `DownloadingError::from(reqwest::Error)` keeps the error's causes in its
  message (`utils::error_chain`), and `FischlError::Other` forwards its error's `source()`.

Nothing else differs from the zip. The 12-11-2026 changes ship ahead of upstream by the human's
call and go upstream once fischl v2's repository is released (`docs/agents/008_UPSTREAM.md`, item
20). Any other fix to fischl goes upstream; don't patch this copy.
