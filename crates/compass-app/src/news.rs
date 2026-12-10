//! Home's news, social links and background, fetched with every image they show.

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
    pub(crate) icon: PathBuf,
    pub(crate) qr: Option<PathBuf>,
}

/// Fetches the news and every image it shows, plus the region's background.
pub(crate) async fn fetch_news(
    client: &HypClient,
    http: &reqwest::Client,
    dir: &Path,
    region: Region,
    language: Language,
) -> anyhow::Result<(News, Option<PathBuf>)> {
    let background = match client.basic_info(region, language).await {
        Ok(info) => match info.backgrounds.first() {
            Some(first) => match art::fetch(http, dir, &first.background.url).await {
                Ok(path) => {
                    art::remember_background(dir, region_code(region), language.code(), &path);
                    Some(path)
                }
                Err(error) => {
                    tracing::warn!("can't download the background: {error:#}");
                    None
                }
            },
            None => None,
        },
        Err(error) => {
            tracing::warn!("can't read the backgrounds: {error}");
            None
        }
    };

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

        news.social.push(Social { media, icon, qr });
    }

    Ok((news, background))
}
