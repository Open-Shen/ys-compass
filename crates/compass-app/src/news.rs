//! Home's news, social links and backgrounds, fetched with every image they show.

use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

use compass_core::hyp::{
    Background, BackgroundKind, Banner, GameContent, HypClient, Language, Post, Region, SocialMedia,
};
use compass_core::openshen::ServerAddress;
use compass_core::openshen::hosted;
use compass_core::openshen::socials::ServerSocial;

use crate::art;
use crate::games::region_code;

/// The news and art, with every image already on disk.
pub(crate) struct News {
    pub(crate) banners: Vec<(Banner, PathBuf)>,
    pub(crate) posts: Vec<Post>,
    pub(crate) social: Vec<Social>,
}

/// One background's files, all on disk.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct BackgroundArt {
    /// The poster, which stands in for the video.
    pub(crate) image: PathBuf,
    /// Downloaded from `video_url` in a second pass, and only while a video can play.
    pub(crate) video: Option<PathBuf>,
    pub(crate) video_url: Option<String>,
    pub(crate) theme: Option<PathBuf>,
}

pub(crate) struct Social {
    pub(crate) media: SocialMedia,
    /// The API's icons are white; light mode draws the black twin.
    pub(crate) icon: PathBuf,
    pub(crate) icon_dark: Option<PathBuf>,
    pub(crate) qr: Option<PathBuf>,
}

/// Fetches the region's posters and overlays in API order, remembering the first for next start.
pub(crate) async fn fetch_backgrounds(
    client: &HypClient,
    http: &reqwest::Client,
    dir: &Path,
    region: Region,
    language: Language,
) -> Vec<BackgroundArt> {
    let mut backgrounds = Vec::new();
    match client.basic_info(region, language).await {
        Ok(info) => {
            for entry in &info.backgrounds {
                match fetch_background(http, dir, entry).await {
                    Ok(art) => backgrounds.push(art),
                    Err(error) => tracing::warn!("can't download a background: {error:#}"),
                }
            }
        }
        Err(error) => tracing::warn!("can't read the backgrounds: {error}"),
    }

    if let Some(first) = backgrounds.first() {
        art::remember_background(dir, region_code(region), language.code(), &first.image);
    }
    backgrounds
}

/// Prunes the art cache to the videos every region's current backgrounds name.
///
/// Skipped when any region's list can't be read, or its videos would all look unused.
pub(crate) async fn prune_art(client: HypClient, dir: PathBuf, language: Language) {
    let mut keep = HashSet::new();
    for region in Region::ALL {
        match client.basic_info(region, language).await {
            Ok(info) => keep.extend(
                info.backgrounds
                    .iter()
                    .filter(|entry| !entry.video.url.is_empty())
                    .map(|entry| art::cache_name(&entry.video.url)),
            ),
            Err(error) => {
                tracing::debug!("not pruning the art cache: {error}");
                return;
            }
        }
    }

    tokio::task::spawn_blocking(move || art::prune(&dir, &keep))
        .await
        .ok();
}

/// The poster, then the overlay when the entry has one; only the poster must arrive.
async fn fetch_background(
    http: &reqwest::Client,
    dir: &Path,
    entry: &Background,
) -> anyhow::Result<BackgroundArt> {
    let image = art::fetch(http, dir, &entry.background.url).await?;
    let video_url = (entry.kind == BackgroundKind::Video && !entry.video.url.is_empty())
        .then(|| entry.video.url.clone());
    let theme = if entry.theme.url.is_empty() {
        None
    } else {
        art::fetch(http, dir, &entry.theme.url)
            .await
            .inspect_err(|error| tracing::warn!("can't download a background overlay: {error:#}"))
            .ok()
    };

    Ok(BackgroundArt { image, video: None, video_url, theme })
}

/// Downloads each video in `urls`, in order; `None` where there's none or it failed.
pub(crate) async fn fetch_videos(
    http: &reqwest::Client,
    dir: &Path,
    urls: Vec<Option<String>>,
) -> Vec<Option<PathBuf>> {
    let mut videos = Vec::with_capacity(urls.len());
    for url in urls {
        let video = match url {
            Some(url) => art::fetch_video(http, dir, &url)
                .await
                .inspect_err(|error| tracing::warn!("can't download a background video: {error:#}"))
                .ok(),
            None => None,
        };
        videos.push(video);
    }

    videos
}

/// Fetches the news and every image it shows.
pub(crate) async fn fetch_news(
    client: &HypClient,
    http: &reqwest::Client,
    dir: &Path,
    region: Region,
    language: Language,
) -> anyhow::Result<News> {
    let GameContent { banners, posts, social_media_list, .. } =
        client.content(region, language).await?;

    let mut news = News { banners: Vec::new(), posts, social: Vec::new() };
    for banner in banners {
        match art::fetch(http, dir, &banner.image.url).await {
            Ok(path) => news.banners.push((banner, path)),
            Err(error) => tracing::debug!("skipping a banner: {error:#}"),
        }
    }

    for media in social_media_list {
        let Ok(icon) = art::fetch(http, dir, &media.icon.url).await else {
            continue;
        };

        let qr = match &media.qr_image {
            Some(qr) if !qr.url.is_empty() => art::fetch(http, dir, &qr.url).await.ok(),
            _ => None,
        };

        let white = icon.clone();
        let icon_dark = match tokio::task::spawn_blocking(move || art::dark_twin(&white)).await {
            Ok(Ok(twin)) => Some(twin),
            Ok(Err(error)) => {
                tracing::debug!("can't make a dark social icon: {error:#}");
                None
            }
            Err(error) => {
                tracing::debug!("the dark social icon task stopped: {error}");
                None
            }
        };

        news.social.push(Social { media, icon, icon_dark, qr });
    }

    Ok(news)
}

/// Each server's socials by the address asked for and the origin that answered; a miss isn't kept.
static SERVER_SOCIALS: Mutex<BTreeMap<String, Vec<ServerSocial>>> = Mutex::new(BTreeMap::new());

pub(crate) fn cached_server_socials(address: &str) -> Option<Vec<ServerSocial>> {
    SERVER_SOCIALS
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .get(address)
        .cloned()
}

/// The socials of the server at `address`, resolved as the Hosted probe does, once a session.
pub(crate) async fn read_server_socials(address: String) -> Option<Vec<ServerSocial>> {
    if let Some(cached) = cached_server_socials(&address) {
        return Some(cached);
    }

    let found = hosted::resolve(ServerAddress::parse(&address).ok()?).await?;
    let mut cache = SERVER_SOCIALS
        .lock()
        .unwrap_or_else(PoisonError::into_inner);
    cache.insert(found.origin.to_string(), found.socials.clone());
    cache.insert(address, found.socials.clone());

    Some(found.socials)
}
