//! Launcher art cached under `cache/art/`, each file named by a hash of its URL.

use std::collections::HashSet;
use std::ffi::OsStr;
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use anyhow::{Context as _, Result, bail};
use sha2::{Digest as _, Sha256};
use tokio::io::AsyncWriteExt as _;
use tracing::debug;

use crate::video;

const HASH_BYTES: usize = 8;

/// Larger than any launcher image, small enough that a bad URL can't fill the disk.
const MAX_IMAGE_BYTES: u64 = 20_000_000;
const MAX_VIDEO_BYTES: u64 = 200_000_000;

static PARTIAL_COUNT: AtomicU64 = AtomicU64::new(0);

/// A name no other write uses, so two fetches of one URL never share a file.
pub(crate) fn partial_path(path: &Path) -> PathBuf {
    let count = PARTIAL_COUNT.fetch_add(1, Ordering::Relaxed);
    path.with_extension(format!("{}-{count}.part", std::process::id()))
}

/// A download's file until it's complete, deleted when dropped unless kept.
///
/// A fetch is dropped mid-await on a region switch or quit, so cleanup can't wait for an error.
struct Partial {
    path: PathBuf,
    kept: bool,
}

impl Partial {
    fn new(path: PathBuf) -> Self {
        Self { path, kept: false }
    }

    fn keep(mut self) {
        self.kept = true;
    }
}

impl Drop for Partial {
    fn drop(&mut self) {
        if !self.kept {
            fs::remove_file(&self.path).ok();
        }
    }
}

/// `cache/art/` inside the data folder.
pub(crate) fn art_dir(data_dir: &Path) -> PathBuf {
    data_dir.join("cache").join("art")
}

/// 16 hex digits of the text's SHA-256.
pub(crate) fn hash_name(text: &str) -> String {
    let digest = Sha256::digest(text.as_bytes());
    let mut hash = String::with_capacity(HASH_BYTES * 2);
    for byte in &digest[..HASH_BYTES] {
        write!(hash, "{byte:02x}").expect("writing to a String can't fail");
    }

    hash
}

/// `<hash of the art's path>.accent`, which holds `rrggbb`.
pub(crate) fn accent_path(dir: &Path, art: &Path) -> PathBuf {
    dir.join(format!("{}.accent", hash_name(&art.to_string_lossy())))
}

/// 16 hex digits of the URL's SHA-256, then the URL's own extension.
pub(crate) fn cache_name(url: &str) -> String {
    let hash = hash_name(url);
    let file = url.split(['?', '#']).next().unwrap_or(url);
    let extension = file
        .rsplit('/')
        .next()
        .and_then(|name| name.rsplit_once('.'))
        .map(|(_, extension)| extension)
        .filter(|extension| {
            !extension.is_empty()
                && extension.len() <= 4
                && extension.chars().all(|c| c.is_ascii_alphanumeric())
        })
        .unwrap_or("img");

    format!("{hash}.{extension}")
}

/// Downloads `url` into `dir`, unless an earlier run already did.
pub(crate) async fn fetch(http: &reqwest::Client, dir: &Path, url: &str) -> Result<PathBuf> {
    fetch_up_to(http, dir, url, MAX_IMAGE_BYTES).await
}

/// [`fetch`] for a background video, which may be ten times an image's size.
pub(crate) async fn fetch_video(http: &reqwest::Client, dir: &Path, url: &str) -> Result<PathBuf> {
    fetch_up_to(http, dir, url, MAX_VIDEO_BYTES).await
}

async fn fetch_up_to(
    http: &reqwest::Client,
    dir: &Path,
    url: &str,
    max_bytes: u64,
) -> Result<PathBuf> {
    let path = dir.join(cache_name(url));
    if tokio::fs::try_exists(&path).await? {
        return Ok(path);
    }

    tokio::fs::create_dir_all(dir).await?;
    let mut response = http.get(url).send().await?.error_for_status()?;
    if response
        .content_length()
        .is_some_and(|length| length > max_bytes)
    {
        bail!("{url} is larger than {max_bytes} bytes");
    }

    // Written aside first, so a cut-short download never reads as cached.
    let partial = Partial::new(partial_path(&path));
    write_body(&mut response, &partial.path, max_bytes)
        .await
        .with_context(|| format!("can't download {url}"))?;
    tokio::fs::rename(&partial.path, &path).await?;
    partial.keep();

    Ok(path)
}

async fn write_body(
    response: &mut reqwest::Response,
    partial: &Path,
    max_bytes: u64,
) -> Result<()> {
    let mut file = tokio::fs::File::create(partial).await?;
    let mut length = 0;
    while let Some(chunk) = response.chunk().await? {
        length += chunk.len() as u64;
        if length > max_bytes {
            bail!("larger than {max_bytes} bytes");
        }

        file.write_all(&chunk).await?;
    }

    file.flush().await?;

    Ok(())
}

/// Deletes other runs' `.part` files, and each video not named in `keep` with its accent.
pub(crate) fn prune(dir: &Path, keep: &HashSet<String>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };

    let own_partial = format!(".{}-", std::process::id());
    for entry in entries.flatten() {
        let path = entry.path();
        let Some(name) = path.file_name().and_then(OsStr::to_str) else {
            continue;
        };

        let partial = path.extension() == Some(OsStr::new("part"));
        let stale_partial = partial && !name.contains(&own_partial);
        let unused_video = video::is_video(&path) && !keep.contains(name);
        if !stale_partial && !unused_video {
            continue;
        }

        if unused_video {
            fs::remove_file(accent_path(dir, &path)).ok();
        }
        match fs::remove_file(&path) {
            Ok(()) => debug!("pruned {}", path.display()),
            Err(error) => debug!("can't prune {}: {error}", path.display()),
        }
    }
}

/// A black copy of a white icon beside it, for light mode, made once.
pub(crate) fn dark_twin(icon: &Path) -> Result<PathBuf> {
    let Some(stem) = icon.file_stem() else {
        bail!("{} has no file name", icon.display());
    };

    let twin = icon.with_file_name(format!("{}-dark.png", stem.to_string_lossy()));
    if twin.is_file() {
        return Ok(twin);
    }

    let mut image = image::open(icon)?.into_rgba8();
    for pixel in image.pixels_mut() {
        pixel.0[..3].fill(0);
    }

    let partial = partial_path(&twin);
    image.save_with_format(&partial, image::ImageFormat::Png)?;
    fs::rename(&partial, &twin)?;

    Ok(twin)
}

fn background_pointer(dir: &Path, region: &str, language: &str) -> PathBuf {
    dir.join(format!("background-{region}-{language}"))
}

/// The background last shown for this region and language, if it's still cached.
pub(crate) fn last_background(dir: &Path, region: &str, language: &str) -> Option<PathBuf> {
    let name = fs::read_to_string(background_pointer(dir, region, language)).ok()?;
    let path = dir.join(name.trim());

    path.is_file().then_some(path)
}

pub(crate) fn remember_background(dir: &Path, region: &str, language: &str, image: &Path) {
    let Some(name) = image.file_name() else {
        return;
    };

    let pointer = background_pointer(dir, region, language);
    if let Err(error) = fs::write(&pointer, name.to_string_lossy().as_bytes()) {
        tracing::debug!(
            "can't remember the background in {}: {error}",
            pointer.display()
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn extension(name: &str) -> Option<&str> {
        Path::new(name)
            .extension()
            .and_then(|extension| extension.to_str())
    }

    #[test]
    fn every_partial_write_gets_its_own_file() {
        let path = Path::new("/cache/art/abc.png");
        assert_ne!(partial_path(path), partial_path(path));
    }

    #[test]
    fn a_partial_download_is_deleted_unless_kept() {
        let dir = tempfile::tempdir().unwrap();
        let dropped = dir.path().join("dropped.part");
        let kept = dir.path().join("kept.part");
        fs::write(&dropped, b"half").unwrap();
        fs::write(&kept, b"whole").unwrap();

        drop(Partial::new(dropped.clone()));
        Partial::new(kept.clone()).keep();

        assert!(!dropped.exists(), "dropped");
        assert!(kept.exists(), "kept");
    }

    #[test]
    fn pruning_keeps_named_videos_images_and_this_runs_downloads() {
        let dir = tempfile::tempdir().unwrap();
        let file = |name: &str| dir.path().join(name);
        let pid = std::process::id();
        let names = [
            "kept.webm".to_owned(),
            "rotated.webm".to_owned(),
            "poster.webp".to_owned(),
            format!("video.{}-0.part", pid.wrapping_add(1)),
            format!("video.{pid}-1.part"),
        ];
        for name in &names {
            fs::write(file(name), b"").unwrap();
        }
        fs::write(accent_path(dir.path(), &file("rotated.webm")), b"010203").unwrap();

        prune(dir.path(), &HashSet::from(["kept.webm".to_owned()]));

        assert!(file("kept.webm").exists(), "named video");
        assert!(!file("rotated.webm").exists(), "rotated video");
        assert!(
            !accent_path(dir.path(), &file("rotated.webm")).exists(),
            "its accent"
        );
        assert!(file("poster.webp").exists(), "image");
        assert!(!file(&names[3]).exists(), "another run's download");
        assert!(file(&names[4]).exists(), "this run's download");
    }

    #[test]
    fn cache_names_hash_the_url_and_keep_its_extension() {
        let name = cache_name("https://fastcdn.hoyoverse.com/a/b/poster.webp");

        assert_eq!(name.len(), 16 + ".webp".len(), "{name}");
        assert_eq!(extension(&name), Some("webp"), "{name}");
        assert_ne!(
            name,
            cache_name("https://fastcdn.hoyoverse.com/a/c/poster.webp"),
            "another URL, another name"
        );
    }

    #[test]
    fn a_query_or_an_odd_extension_never_reaches_the_file_name() {
        assert!(
            extension(&cache_name(
                "https://x/poster.png?x-oss-process=image/resize"
            )) == Some("png"),
            "query dropped"
        );
        assert!(
            extension(&cache_name("https://x/no-extension")) == Some("img"),
            "no extension"
        );
        assert!(
            extension(&cache_name("https://x/a.../b")) == Some("img"),
            "dots in a folder"
        );
    }

    #[test]
    fn a_dark_twin_keeps_the_shape_and_blackens_the_ink() {
        let dir = tempfile::tempdir().unwrap();
        let icon = dir.path().join("0123456789abcdef.png");
        let white = image::RgbaImage::from_fn(2, 1, |x, _| {
            image::Rgba([255, 255, 255, if x == 0 { 0 } else { 200 }])
        });
        white.save(&icon).unwrap();

        let twin = dark_twin(&icon).unwrap();
        let read = image::open(&twin).unwrap().into_rgba8();

        assert_eq!(
            twin,
            dir.path().join("0123456789abcdef-dark.png"),
            "beside it"
        );
        assert_eq!(read.get_pixel(0, 0).0[3], 0, "clear stays clear");
        assert_eq!(read.get_pixel(1, 0).0, [0, 0, 0, 200], "ink turns black");
        assert_eq!(dark_twin(&icon).unwrap(), twin, "made once");
    }

    #[test]
    fn the_last_background_is_found_only_while_its_file_exists() {
        let dir = tempfile::tempdir().unwrap();
        let image = dir.path().join("0123456789abcdef.webp");

        remember_background(dir.path(), "global", "en-us", &image);
        let before = last_background(dir.path(), "global", "en-us");
        fs::write(&image, b"webp").unwrap();
        let after = last_background(dir.path(), "global", "en-us");

        assert_eq!(before, None, "pointer without the file");
        assert_eq!(after, Some(image), "pointer and file");
        assert_eq!(
            last_background(dir.path(), "cn", "en-us"),
            None,
            "other region"
        );
    }
}
