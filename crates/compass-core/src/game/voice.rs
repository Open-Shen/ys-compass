use serde::{Deserialize, Serialize};

/// A voice pack, as `audio_lang_14` names its folder and the API names its category.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum VoicePack {
    #[serde(rename = "zh-cn")]
    Chinese,
    #[serde(rename = "en-us")]
    EnglishUs,
    #[serde(rename = "ja-jp")]
    Japanese,
    #[serde(rename = "ko-kr")]
    Korean,
}

impl VoicePack {
    pub const ALL: [Self; 4] = [Self::Chinese, Self::EnglishUs, Self::Japanese, Self::Korean];

    pub const fn folder_name(self) -> &'static str {
        match self {
            Self::Chinese => "Chinese",
            Self::EnglishUs => "English(US)",
            Self::Japanese => "Japanese",
            Self::Korean => "Korean",
        }
    }

    /// The category's `matching_field` in `getGameBranches` and the Sophon builds.
    pub const fn code(self) -> &'static str {
        match self {
            Self::Chinese => "zh-cn",
            Self::EnglishUs => "en-us",
            Self::Japanese => "ja-jp",
            Self::Korean => "ko-kr",
        }
    }

    pub fn from_folder_name(name: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|pack| pack.folder_name() == name)
    }

    pub fn from_code(code: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|pack| pack.code() == code)
    }
}

pub(super) fn parse_audio_lang(text: &str) -> Vec<VoicePack> {
    let mut packs = Vec::new();
    for name in text
        .lines()
        .map(|line| line.trim_start_matches('\u{feff}').trim())
    {
        match VoicePack::from_folder_name(name) {
            Some(pack) if !packs.contains(&pack) => packs.push(pack),
            Some(_) => {}
            None if name.is_empty() => {}
            None => tracing::debug!("audio_lang_14 names an unknown voice folder {name:?}"),
        }
    }

    packs
}

pub(super) fn audio_lang_text(packs: &[VoicePack]) -> String {
    let mut text = String::new();
    for pack in packs {
        text.push_str(pack.folder_name());
        text.push_str("\r\n");
    }

    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn audio_lang_round_trips_with_crlf_like_the_game_writes() {
        let text = "Chinese\r\nEnglish(US)\r\n";
        let packs = parse_audio_lang(text);
        assert_eq!(packs, [VoicePack::Chinese, VoicePack::EnglishUs], "parsed");
        assert_eq!(audio_lang_text(&packs), text, "written back unchanged");
    }

    #[test]
    fn unknown_and_repeated_voice_folders_are_skipped() {
        let packs = parse_audio_lang("Korean\nKlingon\n\nKorean\nJapanese");
        assert_eq!(packs, [VoicePack::Korean, VoicePack::Japanese], "parsed");
    }

    #[test]
    fn a_bom_before_the_first_folder_is_ignored() {
        let packs = parse_audio_lang("\u{feff}Japanese\r\nKorean\r\n");
        assert_eq!(packs, [VoicePack::Japanese, VoicePack::Korean], "parsed");
    }

    #[test]
    fn voice_packs_round_trip_through_serde_as_their_codes() {
        for pack in VoicePack::ALL {
            let json = serde_json::json!(pack.code());
            assert_eq!(
                serde_json::to_value(pack).ok(),
                Some(json.clone()),
                "{pack:?}"
            );
            assert_eq!(serde_json::from_value(json).ok(), Some(pack), "{pack:?}");
        }
    }

    #[test]
    fn folder_names_map_to_category_codes() {
        assert_eq!(
            VoicePack::from_folder_name("English(US)").map(VoicePack::code),
            Some("en-us")
        );
        assert_eq!(
            VoicePack::from_code("ko-kr"),
            Some(VoicePack::Korean),
            "korean"
        );
    }
}
