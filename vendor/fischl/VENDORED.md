# Vendored fischl v2

A copy of [fischl-rs](https://github.com/TwintailTeam/fischl-rs) v2.0.0 by TwintailTeam, GPL-3.0
(`LICENSE`). Apart from the changes below it matches the repository's `2.0.0` branch at `26b26b9`.
It stays vendored until upstream takes them (pull requests #6 to #9, opened 12-12-2026); YS Compass
then replaces this folder with a git dependency.

- Source: `fischl-local.zip`, sha256
  `a20a1c48f6c2ee3f75bfabe12cc40f9f10f1504e4f4caf0983e077e1d565eb88`, received 12-09-2026.
- Left out: the zip's `.idea/` folder and `Cargo.lock` (the workspace lock covers it).
- Changed: the `ttarchive` and `hdiffpatch-rs` git dependencies are pinned to the revisions the
  zip's `Cargo.lock` recorded, instead of following their branches.
- Changed (12-11-2026): `send_with_retry`'s backoff moved into `backoff`, shared with
  `fetch_bytes`.
- Changed (12-11-2026): `fetch_bytes` reads the body in chunks, checking the cancel token, and
  retries a failed read up to three times (`BODY_RETRIES`), resuming with a `Range` request. Each
  retry logs at warn, through a new `tracing` dependency.
- Changed (12-11-2026): `DownloadingError::from(reqwest::Error)` keeps the error's causes in its
  message, through the crate-private `utils::error_chain`.
- Changed (12-11-2026): `FischlError::Other` forwards its error's `source()`.
- Changed (12-11-2026): `setup_client`'s HTTP/2 client drops `http2_adaptive_window`, which made
  HoYoverse's CDN close a Sophon manifest's stream after about 1 MB ("broken pipe").
- Changed (12-12-2026): `GameDownloadOptions::only_files` cuts a Sophon download or repair to
  the manifest files it names; a repair still keeps every listed file from pruning.

Nothing else differs from the zip. Until fischl v2's repository is released, fixes are patched
here by the human's call, each listed above and in `docs/agents/008_UPSTREAM.md` item 20, and sent
upstream once it exists.
