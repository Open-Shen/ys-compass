use reqwest::{Client, Url};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::Value;

use super::types::{
    Branch, Game, GameBasicInfo, GameBranches, GameContent, LaunchConfig, SophonBuild,
    SophonPatchBuild,
};
use super::{HypError, Language, Region};
use crate::game::Version;

/// Typed calls to the launcher API and Sophon over one shared HTTP client.
#[derive(Clone, Debug)]
pub struct HypClient {
    http: Client,
}

/// `getGameContent` refuses `game_ids[]`, and branches and configs ignore `game_id`.
const GAME_ID: &str = "game_id";
const GAME_IDS: &str = "game_ids[]";

#[derive(Clone, Copy, Debug)]
enum Endpoint {
    Games,
    BasicInfo,
    Content,
    Branches,
    Configs,
}

impl Endpoint {
    const fn name(self) -> &'static str {
        match self {
            Self::Games => "getGames",
            Self::BasicInfo => "getAllGameBasicInfo",
            Self::Content => "getGameContent",
            Self::Branches => "getGameBranches",
            Self::Configs => "getGameConfigs",
        }
    }

    /// Branches and configs take no `language`, so theirs is dropped.
    fn url(self, region: Region, language: Language) -> Url {
        let base = format!(
            "https://{}/hyp/hyp-connect/api/{}",
            region.host(),
            self.name()
        );
        let mut url = Url::parse(&base).expect("hyp hosts and endpoints are valid url parts");
        {
            let mut query = url.query_pairs_mut();
            query.append_pair("launcher_id", region.launcher_id());
            match self {
                Self::Games | Self::BasicInfo | Self::Content => {
                    query.append_pair(GAME_ID, region.game_id());
                    query.append_pair("language", language.code());
                }
                Self::Branches | Self::Configs => {
                    query.append_pair(GAME_IDS, region.game_id());
                }
            }
        }

        url
    }
}

#[derive(Deserialize)]
struct Envelope<T> {
    retcode: i64,
    message: String,
    data: Option<T>,
}

#[derive(Deserialize)]
struct GamesData {
    games: Vec<Value>,
}

#[derive(Deserialize)]
struct BasicInfoData {
    game_info_list: Vec<Value>,
}

#[derive(Deserialize)]
struct ContentData {
    content: Value,
}

#[derive(Deserialize)]
struct BranchesData {
    game_branches: Vec<Value>,
}

#[derive(Deserialize)]
struct ConfigsData {
    launch_configs: Vec<Value>,
}

impl HypClient {
    pub fn new(http: Client) -> Self {
        Self { http }
    }

    pub async fn games(&self, region: Region, language: Language) -> Result<Game, HypError> {
        let body = self.get(Endpoint::Games.url(region, language)).await?;
        parse_games(region, &body)
    }

    pub async fn basic_info(
        &self,
        region: Region,
        language: Language,
    ) -> Result<GameBasicInfo, HypError> {
        let body = self.get(Endpoint::BasicInfo.url(region, language)).await?;
        parse_basic_info(region, &body)
    }

    pub async fn content(
        &self,
        region: Region,
        language: Language,
    ) -> Result<GameContent, HypError> {
        let body = self.get(Endpoint::Content.url(region, language)).await?;
        parse_content(region, &body)
    }

    pub async fn branches(&self, region: Region) -> Result<GameBranches, HypError> {
        let body = self
            .get(Endpoint::Branches.url(region, Language::default()))
            .await?;
        parse_branches(region, &body)
    }

    pub async fn configs(&self, region: Region) -> Result<LaunchConfig, HypError> {
        let body = self
            .get(Endpoint::Configs.url(region, Language::default()))
            .await?;
        parse_configs(region, &body)
    }

    /// Fetches the full build of `branch`, or of an older `tag` on the same branch.
    pub async fn build(
        &self,
        region: Region,
        branch: &Branch,
        tag: Option<&Version>,
    ) -> Result<SophonBuild, HypError> {
        let mut url = sophon_url(region.sophon_build_host(), "getBuild", branch);
        if let Some(tag) = tag {
            url.query_pairs_mut().append_pair("tag", &tag.to_string());
        }

        let body = self
            .http
            .get(url)
            .send()
            .await?
            .error_for_status()?
            .bytes()
            .await?;

        unwrap_envelope(&body)
    }

    /// Fetches the diffs from every version in `branch.diff_tags` to `branch.tag`.
    pub async fn patch_build(
        &self,
        region: Region,
        branch: &Branch,
    ) -> Result<SophonPatchBuild, HypError> {
        let url = sophon_url(region.sophon_patch_host(), "getPatchBuild", branch);
        let body = self
            .http
            .post(url)
            .send()
            .await?
            .error_for_status()?
            .bytes()
            .await?;

        unwrap_envelope(&body)
    }

    async fn get(&self, url: Url) -> Result<Vec<u8>, HypError> {
        let response = self.http.get(url).send().await?.error_for_status()?;
        Ok(response.bytes().await?.to_vec())
    }
}

fn sophon_url(host: &str, endpoint: &str, branch: &Branch) -> Url {
    let base = format!("https://{host}/downloader/sophon_chunk/api/{endpoint}");
    let mut url = Url::parse(&base).expect("sophon hosts and endpoints are valid url parts");
    url.query_pairs_mut()
        .append_pair("branch", &branch.branch)
        .append_pair("package_id", &branch.package_id)
        .append_pair("password", &branch.password);

    url
}

fn unwrap_envelope<T: DeserializeOwned>(body: &[u8]) -> Result<T, HypError> {
    let envelope: Envelope<T> = serde_json::from_slice(body)?;
    match envelope.data {
        Some(data) if envelope.retcode == 0 => Ok(data),
        _ => Err(HypError::Api {
            retcode: envelope.retcode,
            message: envelope.message,
        }),
    }
}

/// Decodes only the region's entry, so a malformed sibling can't fail the reply.
fn own_entry<T: DeserializeOwned>(
    region: Region,
    entries: Vec<Value>,
    id_pointer: &str,
) -> Result<T, HypError> {
    let entry = entries
        .into_iter()
        .find(|entry| entry.pointer(id_pointer).and_then(Value::as_str) == Some(region.game_id()))
        .ok_or(HypError::GameMissing(region))?;

    Ok(serde_json::from_value(entry)?)
}

fn parse_games(region: Region, body: &[u8]) -> Result<Game, HypError> {
    let data: GamesData = unwrap_envelope(body)?;
    own_entry(region, data.games, "/id")
}

fn parse_basic_info(region: Region, body: &[u8]) -> Result<GameBasicInfo, HypError> {
    let data: BasicInfoData = unwrap_envelope(body)?;
    own_entry(region, data.game_info_list, "/game/id")
}

fn parse_content(region: Region, body: &[u8]) -> Result<GameContent, HypError> {
    let data: ContentData = unwrap_envelope(body)?;
    own_entry(region, vec![data.content], "/game/id")
}

fn parse_branches(region: Region, body: &[u8]) -> Result<GameBranches, HypError> {
    let data: BranchesData = unwrap_envelope(body)?;
    own_entry(region, data.game_branches, "/game/id")
}

fn parse_configs(region: Region, body: &[u8]) -> Result<LaunchConfig, HypError> {
    let data: ConfigsData = unwrap_envelope(body)?;
    own_entry(region, data.launch_configs, "/game/id")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hyp::{Background, BackgroundKind, PostKind};

    macro_rules! fixture {
        ($name:literal) => {
            include_bytes!(concat!("../../tests/fixtures/hyp/", $name, ".json")).as_slice()
        };
    }

    fn version(text: &str) -> Version {
        text.parse().expect("test versions are well formed")
    }

    #[test]
    fn get_games_picks_the_regions_own_game() {
        for (region, body) in [
            (Region::Global, fixture!("get_games_global")),
            (Region::Cn, fixture!("get_games_cn")),
            (Region::Bilibili, fixture!("get_games_bilibili")),
        ] {
            let game = parse_games(region, body).expect("fixture decodes");
            assert_eq!(game.id, region.game_id(), "{region:?}");
            assert!(
                game.display.icon.url.starts_with("https://"),
                "{region:?} has an icon"
            );
        }
    }

    #[test]
    fn basic_info_decodes_backgrounds_for_every_region() {
        for (region, body) in [
            (Region::Global, fixture!("get_all_game_basic_info_global")),
            (Region::Cn, fixture!("get_all_game_basic_info_cn")),
            (
                Region::Bilibili,
                fixture!("get_all_game_basic_info_bilibili"),
            ),
        ] {
            let info = parse_basic_info(region, body).expect("fixture decodes");
            assert!(!info.backgrounds.is_empty(), "{region:?} has backgrounds");
            assert!(
                info.backgrounds[0].background.url.contains(".webp"),
                "{region:?} poster"
            );
            assert_eq!(
                info.backgrounds[0].kind,
                BackgroundKind::Image,
                "{region:?} type"
            );
        }
    }

    #[test]
    fn a_background_type_reads_as_video_only_when_it_says_so() {
        let kind = |json: &str| {
            let entry = format!(
                r#"{{"id":"a","background":{{"url":"p.webp"}},"icon":{{"url":""}},{json}}}"#
            );
            serde_json::from_str::<Background>(&entry).map(|background| background.kind)
        };

        assert_eq!(
            kind(r#""type":"BACKGROUND_TYPE_VIDEO","video":{"url":"v.webm"}"#).unwrap(),
            BackgroundKind::Video,
            "video"
        );
        assert_eq!(
            kind(r#""type":"BACKGROUND_TYPE_UNSPECIFIED""#).unwrap(),
            BackgroundKind::Image,
            "unspecified"
        );
        assert_eq!(
            kind(r#""type":"BACKGROUND_TYPE_HOLOGRAM""#).unwrap(),
            BackgroundKind::Image,
            "unknown"
        );
        assert_eq!(
            kind(r#""theme":{"url":""}"#).unwrap(),
            BackgroundKind::Image,
            "no type, no video"
        );
    }

    #[test]
    fn game_content_decodes_posts_and_tolerates_an_empty_reply() {
        let global = parse_content(Region::Global, fixture!("get_game_content_global"))
            .expect("fixture decodes");
        assert!(!global.banners.is_empty(), "global has banners");
        assert!(
            global
                .posts
                .iter()
                .any(|post| post.kind == PostKind::Announce),
            "announcements"
        );
        assert!(
            !global.social_media_list.is_empty(),
            "global has social links"
        );

        let cn = parse_content(Region::Cn, fixture!("get_game_content_cn")).expect("decodes");
        assert!(!cn.posts.is_empty(), "cn has posts");

        let bilibili = parse_content(Region::Bilibili, fixture!("get_game_content_bilibili"))
            .expect("fixture decodes");
        assert!(bilibili.posts.is_empty(), "bilibili's content is empty");
    }

    #[test]
    fn game_branches_decode_tags_and_categories() {
        for (region, body) in [
            (Region::Global, fixture!("get_game_branches_global")),
            (Region::Cn, fixture!("get_game_branches_cn")),
            (Region::Bilibili, fixture!("get_game_branches_bilibili")),
        ] {
            let branches = parse_branches(region, body).expect("fixture decodes");
            assert_eq!(branches.main.tag, version("7.2.0"), "{region:?}");
            assert_eq!(
                branches.main.diff_tags,
                [version("7.1.0"), version("7.0.0")]
            );
            assert_eq!(
                branches.main.categories.len(),
                5,
                "{region:?}: game and four packs"
            );
            assert!(branches.pre_download.is_none(), "{region:?} has no preload");
        }
    }

    #[test]
    fn game_configs_name_the_executable_per_region() {
        for (region, body) in [
            (Region::Global, fixture!("get_game_configs_global")),
            (Region::Cn, fixture!("get_game_configs_cn")),
            (Region::Bilibili, fixture!("get_game_configs_bilibili")),
        ] {
            let config = parse_configs(region, body).expect("fixture decodes");
            assert_eq!(config.exe_file_name, region.executable(), "{region:?}");
            let scan = format!("{}/Persistent/audio_lang_14", region.data_folder());
            assert_eq!(config.audio_pkg_scan_dir, scan, "{region:?}");
        }
    }

    #[test]
    fn get_build_decodes_manifest_urls_and_string_sizes() {
        for body in [fixture!("get_build_global"), fixture!("get_build_cn")] {
            let build: SophonBuild = unwrap_envelope(body).expect("fixture decodes");
            assert_eq!(build.tag, version("7.2.0"), "live tag");
            let game = build
                .manifests
                .iter()
                .find(|manifest| manifest.matching_field == "game")
                .expect("a game manifest");
            assert!(
                game.stats.uncompressed_size > 100_000_000_000,
                "the game is over 100 GB"
            );
            assert!(
                game.manifest_url().contains("/manifests/"),
                "{}",
                game.manifest_url()
            );
            assert!(
                game.chunk_download.url_prefix.contains("/chunks/"),
                "chunk base"
            );
        }
    }

    #[test]
    fn get_patch_build_keys_stats_by_source_version() {
        for body in [
            fixture!("get_patch_build_global"),
            fixture!("get_patch_build_cn"),
        ] {
            let patch: SophonPatchBuild = unwrap_envelope(body).expect("fixture decodes");
            assert_eq!(patch.manifests.len(), 5, "game and four packs");
            for manifest in &patch.manifests {
                assert!(
                    manifest.stats.contains_key(&version("7.1.0")),
                    "diff from 7.1.0"
                );
                assert!(
                    manifest.diff_download.url_prefix.contains("/diffs/"),
                    "diff base"
                );
            }
        }
    }

    #[test]
    fn a_nonzero_retcode_is_an_api_error() {
        let body = br#"{"retcode":-1,"message":"bad launcher","data":null}"#;
        let error = unwrap_envelope::<GamesData>(body).err();
        assert!(
            matches!(error, Some(HypError::Api { retcode: -1, .. })),
            "{error:?}"
        );
    }

    #[test]
    fn urls_carry_the_regions_ids() {
        let url = Endpoint::Branches.url(Region::Cn, Language::default());
        assert_eq!(url.host_str(), Some("hyp-api.mihoyo.com"), "cn host");
        assert!(
            url.query_pairs()
                .any(|(key, value)| key == "launcher_id" && value == "jGHBHlcOq1"),
            "{url}"
        );
    }

    #[test]
    fn each_endpoint_sends_the_game_key_it_accepts_and_language_only_where_used() {
        let region = Region::Global;
        for (endpoint, path, key, other, language) in [
            (
                Endpoint::Games,
                "getGames",
                GAME_ID,
                GAME_IDS,
                Some("ja-jp"),
            ),
            (
                Endpoint::BasicInfo,
                "getAllGameBasicInfo",
                GAME_ID,
                GAME_IDS,
                Some("ja-jp"),
            ),
            (
                Endpoint::Content,
                "getGameContent",
                GAME_ID,
                GAME_IDS,
                Some("ja-jp"),
            ),
            (
                Endpoint::Branches,
                "getGameBranches",
                GAME_IDS,
                GAME_ID,
                None,
            ),
            (Endpoint::Configs, "getGameConfigs", GAME_IDS, GAME_ID, None),
        ] {
            let url = endpoint.url(region, Language::JaJp);
            let pairs: Vec<(String, String)> = url
                .query_pairs()
                .map(|(name, value)| (name.into_owned(), value.into_owned()))
                .collect();
            let values = |name: &str| -> Vec<&str> {
                pairs
                    .iter()
                    .filter(|(key, _)| key == name)
                    .map(|(_, value)| value.as_str())
                    .collect()
            };

            assert!(url.path().ends_with(path), "{endpoint:?}: {url}");
            assert_eq!(
                values("launcher_id"),
                [region.launcher_id()],
                "{endpoint:?}"
            );
            assert_eq!(values(key), [region.game_id()], "{endpoint:?}");
            assert!(values(other).is_empty(), "{endpoint:?}: {pairs:?}");
            assert_eq!(values("language"), Vec::from_iter(language), "{endpoint:?}");
        }
    }

    #[test]
    fn a_preload_branch_decodes_and_a_bad_diff_tag_is_skipped() {
        let body = br#"{"retcode":0,"message":"OK","data":{"game_branches":[{
            "game":{"id":"gopR6Cufr3","biz":"hk4e_global"},
            "main":{"package_id":"p","branch":"main","password":"a","tag":"7.2.0",
                "diff_tags":["7.1.0"],"categories":[]},
            "pre_download":{"package_id":"p","branch":"predownload","password":"b","tag":"7.3.0",
                "diff_tags":["7.2.0","bad"],
                "categories":[{"category_id":"10016","matching_field":"game"}]}}]}}"#;
        let branches = parse_branches(Region::Global, body).expect("decodes");
        let preload = branches.pre_download.expect("a preload");
        assert_eq!(preload.tag, version("7.3.0"), "preload tag");
        assert_eq!(preload.diff_tags, [version("7.2.0")], "bad tag skipped");
    }

    #[test]
    fn get_games_still_finds_genshin_when_a_sibling_entry_is_malformed() {
        let body = br#"{"retcode":0,"message":"OK","data":{"games":[
            {"id":"viiywh5G2H","biz":"hyg_global"},
            {"id":"gopR6Cufr3","display":{"name":"Genshin Impact","icon":{"url":"https://i"}}}]}}"#;
        let game = parse_games(Region::Global, body).expect("decodes");
        assert_eq!(game.display.name, "Genshin Impact", "picked by id");
    }
}
