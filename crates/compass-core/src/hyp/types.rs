use std::collections::HashMap;

use serde::{Deserialize, Deserializer};

use crate::game::Version;

#[derive(Clone, Debug, Default, Deserialize)]
pub struct Image {
    pub url: String,
    #[serde(default)]
    pub hover_url: String,
    #[serde(default)]
    pub link: String,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Game {
    pub id: String,
    pub display: GameDisplay,
}

#[derive(Clone, Debug, Deserialize)]
pub struct GameDisplay {
    pub name: String,
    pub icon: Image,
}

#[derive(Clone, Debug, Deserialize)]
pub struct GameBasicInfo {
    pub game: GameRef,
    pub backgrounds: Vec<Background>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct GameRef {
    pub id: String,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Background {
    pub id: String,
    /// The poster, drawn in place of the video when there is one.
    pub background: Image,
    pub icon: Image,
    #[serde(default)]
    pub video: Video,
    /// A transparent overlay drawn over the poster or video.
    #[serde(default)]
    pub theme: Image,
    #[serde(rename = "type", default)]
    pub kind: BackgroundKind,
}

#[derive(Clone, Debug, Default, Deserialize)]
pub struct Video {
    #[serde(default)]
    pub url: String,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
pub enum BackgroundKind {
    #[serde(rename = "BACKGROUND_TYPE_VIDEO")]
    Video,
    /// `BACKGROUND_TYPE_UNSPECIFIED`, or a type this version doesn't know.
    #[default]
    #[serde(other)]
    Image,
}

#[derive(Clone, Debug, Deserialize)]
pub struct GameContent {
    pub game: GameRef,
    pub banners: Vec<Banner>,
    pub posts: Vec<Post>,
    pub social_media_list: Vec<SocialMedia>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Banner {
    pub id: String,
    pub image: Image,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Post {
    pub id: String,
    #[serde(rename = "type")]
    pub kind: PostKind,
    pub title: String,
    pub link: String,
    pub date: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
pub enum PostKind {
    #[serde(rename = "POST_TYPE_ACTIVITY")]
    Activity,
    #[serde(rename = "POST_TYPE_ANNOUNCE")]
    Announce,
    #[serde(rename = "POST_TYPE_INFO")]
    Info,
    #[serde(other)]
    Other,
}

#[derive(Clone, Debug, Deserialize)]
pub struct SocialMedia {
    pub id: String,
    pub icon: Image,
    pub qr_image: Option<Image>,
    #[serde(default)]
    pub qr_desc: String,
    #[serde(default)]
    pub links: Vec<SocialLink>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct SocialLink {
    pub title: String,
    pub link: String,
}

#[derive(Clone, Debug, Deserialize)]
pub struct GameBranches {
    pub game: GameRef,
    pub main: Branch,
    pub pre_download: Option<Branch>,
}

/// One release of the game.
///
/// `package_id`, `password` and `branch` are what Sophon asks for.
#[derive(Clone, Debug, Deserialize)]
pub struct Branch {
    pub package_id: String,
    pub branch: String,
    pub password: String,
    pub tag: Version,
    #[serde(deserialize_with = "versions_skipping_bad")]
    pub diff_tags: Vec<Version>,
    pub categories: Vec<Category>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Category {
    pub category_id: String,
    /// `game`, or a voice pack's code such as `en-us`.
    pub matching_field: String,
}

#[derive(Clone, Debug, Deserialize)]
pub struct LaunchConfig {
    pub game: GameRef,
    pub exe_file_name: String,
    pub installation_dir: String,
    pub audio_pkg_scan_dir: String,
}

#[derive(Clone, Debug, Deserialize)]
pub struct SophonBuild {
    pub build_id: String,
    pub tag: Version,
    pub manifests: Vec<BuildManifest>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct BuildManifest {
    pub category_id: String,
    pub matching_field: String,
    pub manifest: ManifestFile,
    pub chunk_download: SophonDownload,
    pub manifest_download: SophonDownload,
    pub stats: SizeStats,
}

#[derive(Clone, Debug, Deserialize)]
pub struct SophonPatchBuild {
    pub build_id: String,
    pub patch_id: String,
    pub tag: Version,
    pub manifests: Vec<PatchManifest>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct PatchManifest {
    pub category_id: String,
    pub matching_field: String,
    pub manifest: ManifestFile,
    pub diff_download: SophonDownload,
    pub manifest_download: SophonDownload,
    /// Keyed by the version the diff starts from.
    pub stats: HashMap<Version, SizeStats>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct ManifestFile {
    pub id: String,
}

#[derive(Clone, Debug, Deserialize)]
pub struct SophonDownload {
    pub url_prefix: String,
}

#[derive(Clone, Copy, Debug, Deserialize)]
pub struct SizeStats {
    #[serde(deserialize_with = "number_string")]
    pub compressed_size: u64,
    #[serde(deserialize_with = "number_string")]
    pub uncompressed_size: u64,
}

impl BuildManifest {
    pub fn manifest_url(&self) -> String {
        format!("{}/{}", self.manifest_download.url_prefix, self.manifest.id)
    }
}

impl PatchManifest {
    pub fn manifest_url(&self) -> String {
        format!("{}/{}", self.manifest_download.url_prefix, self.manifest.id)
    }
}

fn versions_skipping_bad<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Vec<Version>, D::Error> {
    let tags = Vec::<String>::deserialize(deserializer)?;
    let mut versions = Vec::with_capacity(tags.len());
    for tag in tags {
        match tag.parse() {
            Ok(version) => versions.push(version),
            Err(error) => tracing::warn!("skipping a diff tag: {error}"),
        }
    }

    Ok(versions)
}

/// Sophon sends sizes as `"131897862528"`.
fn number_string<'de, D: Deserializer<'de>>(deserializer: D) -> Result<u64, D::Error> {
    let text = String::deserialize(deserializer)?;
    text.parse().map_err(serde::de::Error::custom)
}
