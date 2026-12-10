//! Home's news, social links and backgrounds, fetched with every image they show.

use std::path::{Path, PathBuf};

use compass_core::hyp::{Banner, GameContent, HypClient, Language, Post, Region, SocialMedia};

use crate::art;
use crate::games::region_code;

/// The news and art, with every image already on disk.
pub(crate) struct News {
    pub(crate) banners: Vec<(Banner, PathBuf)>,
    pub(crate) posts: Vec<Post>,
    pub(crate) social: Vec<Social>,
}

pub(crate) struct Social {
    pub(crate) media: SocialMedia,
    /// The API's icons are white; light mode draws the black twin.
    pub(crate) icon: PathBuf,
    pub(crate) icon_dark: Option<PathBuf>,
    pub(crate) qr: Option<PathBuf>,
}

/// Fetches the region's backgrounds in API order, remembering the first for the next start.
pub(crate) async fn fetch_backgrounds(
    client: &HypClient,
    http: &reqwest::Client,
    dir: &Path,
    region: Region,
    language: Language,
) -> Vec<PathBuf> {
    let mut backgrounds = Vec::new();
    match client.basic_info(region, language).await {
        Ok(info) => {
            for entry in &info.backgrounds {
                match art::fetch(http, dir, &entry.background.url).await {
                    Ok(path) => backgrounds.push(path),
                    Err(error) => tracing::warn!("can't download a background: {error:#}"),
                }
            }
        }
        Err(error) => tracing::warn!("can't read the backgrounds: {error}"),
    }

    if let Some(first) = backgrounds.first() {
        art::remember_background(dir, region_code(region), language.code(), first);
    }
    backgrounds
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
