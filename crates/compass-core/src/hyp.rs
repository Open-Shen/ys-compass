//! The official launcher's API and Sophon build lookups, per region.

mod client;
mod types;

use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};

pub use client::HypClient;
pub use types::{
    Background, BackgroundKind, Banner, Branch, BuildManifest, Category, Game, GameBasicInfo,
    GameBranches, GameContent, GameDisplay, GameRef, Image, LaunchConfig, ManifestFile,
    PatchManifest, Post, PostKind, SizeStats, SocialLink, SocialMedia, SophonBuild, SophonDownload,
    SophonPatchBuild, Video,
};

#[derive(Debug, thiserror::Error)]
pub enum HypError {
    #[error("request: {0}")]
    Http(#[from] reqwest::Error),
    #[error("decode: {0}")]
    Decode(#[from] serde_json::Error),
    #[error("api returned {retcode}: {message}")]
    Api { retcode: i64, message: String },
    #[error("the reply has no entry for {0:?}")]
    GameMissing(Region),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Region {
    Global,
    Cn,
    Bilibili,
}

impl Region {
    pub const ALL: [Self; 3] = [Self::Global, Self::Cn, Self::Bilibili];

    pub const fn host(self) -> &'static str {
        match self {
            Self::Global => "sg-hyp-api.hoyoverse.com",
            Self::Cn | Self::Bilibili => "hyp-api.mihoyo.com",
        }
    }

    pub const fn launcher_id(self) -> &'static str {
        match self {
            Self::Global => "VYTpXlbWo8",
            Self::Cn => "jGHBHlcOq1",
            Self::Bilibili => "umfgRO5gh5",
        }
    }

    pub const fn game_id(self) -> &'static str {
        match self {
            Self::Global => "gopR6Cufr3",
            Self::Cn => "1Z8W5NHUQb",
            Self::Bilibili => "T2S0Gz4Dr2",
        }
    }

    pub const fn biz(self) -> &'static str {
        match self {
            Self::Global => "hk4e_global",
            Self::Cn | Self::Bilibili => "hk4e_cn",
        }
    }

    pub const fn executable(self) -> &'static str {
        match self {
            Self::Global => "GenshinImpact.exe",
            Self::Cn | Self::Bilibili => "YuanShen.exe",
        }
    }

    pub const fn data_folder(self) -> &'static str {
        match self {
            Self::Global => "GenshinImpact_Data",
            Self::Cn | Self::Bilibili => "YuanShen_Data",
        }
    }

    pub const fn sophon_build_host(self) -> &'static str {
        match self {
            Self::Global => "sg-public-api.hoyoverse.com",
            Self::Cn | Self::Bilibili => "api-takumi.mihoyo.com",
        }
    }

    pub const fn sophon_patch_host(self) -> &'static str {
        match self {
            Self::Global => "sg-downloader-api.hoyoverse.com",
            Self::Cn | Self::Bilibili => "downloader-api.mihoyo.com",
        }
    }
}

/// The 15 `language` codes the API takes.
///
/// Anything else silently becomes English.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Language {
    #[default]
    EnUs,
    ZhCn,
    ZhTw,
    FrFr,
    DeDe,
    PtPt,
    RuRu,
    JaJp,
    KoKr,
    EsEs,
    ThTh,
    ViVn,
    IdId,
    TrTr,
    ItIt,
}

impl Language {
    pub const ALL: [Self; 15] = [
        Self::EnUs,
        Self::ZhCn,
        Self::ZhTw,
        Self::FrFr,
        Self::DeDe,
        Self::PtPt,
        Self::RuRu,
        Self::JaJp,
        Self::KoKr,
        Self::EsEs,
        Self::ThTh,
        Self::ViVn,
        Self::IdId,
        Self::TrTr,
        Self::ItIt,
    ];

    pub const fn code(self) -> &'static str {
        match self {
            Self::EnUs => "en-us",
            Self::ZhCn => "zh-cn",
            Self::ZhTw => "zh-tw",
            Self::FrFr => "fr-fr",
            Self::DeDe => "de-de",
            Self::PtPt => "pt-pt",
            Self::RuRu => "ru-ru",
            Self::JaJp => "ja-jp",
            Self::KoKr => "ko-kr",
            Self::EsEs => "es-es",
            Self::ThTh => "th-th",
            Self::ViVn => "vi-vn",
            Self::IdId => "id-id",
            Self::TrTr => "tr-tr",
            Self::ItIt => "it-it",
        }
    }
}

impl fmt::Display for Language {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.code())
    }
}

#[derive(Debug, thiserror::Error)]
#[error("{0:?} isn't one of the 15 HoYoPlay language codes")]
pub struct UnknownLanguage(pub String);

impl FromStr for Language {
    type Err = UnknownLanguage;

    fn from_str(code: &str) -> Result<Self, Self::Err> {
        Self::ALL
            .into_iter()
            .find(|language| language.code().eq_ignore_ascii_case(code))
            .ok_or_else(|| UnknownLanguage(code.to_owned()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_language_code_parses_back_to_itself() {
        for language in Language::ALL {
            assert_eq!(
                language.code().parse::<Language>().ok(),
                Some(language),
                "{language}"
            );
        }
    }

    #[test]
    fn regions_round_trip_through_serde_as_lowercase_names() {
        for (region, name) in Region::ALL.into_iter().zip(["global", "cn", "bilibili"]) {
            let json = serde_json::json!(name);
            assert_eq!(
                serde_json::to_value(region).ok(),
                Some(json.clone()),
                "{name}"
            );
            assert_eq!(serde_json::from_value(json).ok(), Some(region), "{name}");
        }
    }

    #[test]
    fn a_code_outside_the_fifteen_is_refused() {
        assert!(
            "en-gb".parse::<Language>().is_err(),
            "en-gb isn't a HoYoPlay code"
        );
    }
}
