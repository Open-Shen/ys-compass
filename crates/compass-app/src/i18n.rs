//! UI strings, one flat JSON map per language in `locales/`, English filling the gaps.

use std::collections::{BTreeMap, HashMap};
use std::fmt::Display;
use std::sync::{LazyLock, PoisonError, RwLock};

const EN_US: &str = include_str!("../../../locales/en-us.json");

static ENGLISH: LazyLock<HashMap<String, String>> = LazyLock::new(|| parse(EN_US));
static CHOSEN: RwLock<BTreeMap<String, String>> = RwLock::new(BTreeMap::new());

/// The game's 15 text languages; their codes are the launcher API's `language` values too.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Locale {
    #[default]
    EnUs,
    ZhCn,
    ZhTw,
    FrFr,
    DeDe,
    EsEs,
    PtPt,
    RuRu,
    JaJp,
    KoKr,
    ThTh,
    ViVn,
    IdId,
    TrTr,
    ItIt,
}

impl Locale {
    pub(crate) const ALL: [Self; 15] = [
        Self::EnUs,
        Self::ZhCn,
        Self::ZhTw,
        Self::FrFr,
        Self::DeDe,
        Self::EsEs,
        Self::PtPt,
        Self::RuRu,
        Self::JaJp,
        Self::KoKr,
        Self::ThTh,
        Self::ViVn,
        Self::IdId,
        Self::TrTr,
        Self::ItIt,
    ];

    pub(crate) const fn code(self) -> &'static str {
        match self {
            Self::EnUs => "en-us",
            Self::ZhCn => "zh-cn",
            Self::ZhTw => "zh-tw",
            Self::FrFr => "fr-fr",
            Self::DeDe => "de-de",
            Self::EsEs => "es-es",
            Self::PtPt => "pt-pt",
            Self::RuRu => "ru-ru",
            Self::JaJp => "ja-jp",
            Self::KoKr => "ko-kr",
            Self::ThTh => "th-th",
            Self::ViVn => "vi-vn",
            Self::IdId => "id-id",
            Self::TrTr => "tr-tr",
            Self::ItIt => "it-it",
        }
    }

    /// The language's name in itself, as the language picker lists it.
    pub(crate) const fn native_name(self) -> &'static str {
        match self {
            Self::EnUs => "English",
            Self::ZhCn => "简体中文",
            Self::ZhTw => "繁體中文",
            Self::FrFr => "Français",
            Self::DeDe => "Deutsch",
            Self::EsEs => "Español",
            Self::PtPt => "Português",
            Self::RuRu => "Русский",
            Self::JaJp => "日本語",
            Self::KoKr => "한국어",
            Self::ThTh => "ภาษาไทย",
            Self::ViVn => "Tiếng Việt",
            Self::IdId => "Bahasa Indonesia",
            Self::TrTr => "Türkçe",
            Self::ItIt => "Italiano",
        }
    }

    pub(crate) fn from_code(code: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|locale| locale.code() == code)
    }

    /// Maps an OS locale tag (`zh_TW.UTF-8`, `zh-Hant-HK`, `pt-BR`) onto one of the 15.
    pub(crate) fn from_system(tag: &str) -> Option<Self> {
        let tag = tag
            .split(['.', '@'])
            .next()?
            .to_ascii_lowercase()
            .replace('_', "-");
        let mut parts = tag.split('-');
        let language = parts.next()?;
        let traditional = parts.any(|part| matches!(part, "hant" | "tw" | "hk" | "mo"));

        Some(match language {
            "en" => Self::EnUs,
            "zh" if traditional => Self::ZhTw,
            "zh" => Self::ZhCn,
            "fr" => Self::FrFr,
            "de" => Self::DeDe,
            "es" => Self::EsEs,
            "pt" => Self::PtPt,
            "ru" => Self::RuRu,
            "ja" => Self::JaJp,
            "ko" => Self::KoKr,
            "th" => Self::ThTh,
            "vi" => Self::ViVn,
            "id" | "in" => Self::IdId,
            "tr" => Self::TrTr,
            "it" => Self::ItIt,
            _ => return None,
        })
    }

    /// Does this language need glyphs the bundled faces don't have?
    pub(crate) const fn needs_system_font(self) -> bool {
        matches!(
            self,
            Self::RuRu
                | Self::ViVn
                | Self::ThTh
                | Self::ZhCn
                | Self::ZhTw
                | Self::JaJp
                | Self::KoKr
        )
    }

    /// The closest of GPUI Kit's own locales, for the strings its components draw.
    const fn kit_locale(self) -> &'static str {
        match self {
            Self::ZhCn => "zh-CN",
            Self::ZhTw => "zh-TW",
            Self::RuRu => "ru",
            Self::JaJp => "ja",
            Self::PtPt => "pt-BR",
            Self::ItIt => "it",
            _ => "en",
        }
    }

    fn source(self) -> Option<&'static str> {
        match self {
            Self::EnUs => Some(EN_US),
            _ => None,
        }
    }
}

fn parse(text: &str) -> HashMap<String, String> {
    serde_json::from_str(text).expect("locale files are flat string maps")
}

/// Switches every later `t` and `tf` call, and Kit's own strings, to `locale`.
pub(crate) fn set_locale(locale: Locale) {
    let chosen = locale.source().map_or_else(HashMap::new, parse);
    *CHOSEN.write().unwrap_or_else(PoisonError::into_inner) = chosen.into_iter().collect();
    gpui_kit::component::set_locale(locale.kit_locale());
}

/// The text for `key`, English when the language lacks it, the key itself when both do.
pub(crate) fn t(key: &str) -> String {
    lookup(&CHOSEN.read().unwrap_or_else(PoisonError::into_inner), key)
}

fn lookup(chosen: &BTreeMap<String, String>, key: &str) -> String {
    chosen
        .get(key)
        .or_else(|| ENGLISH.get(key))
        .cloned()
        .unwrap_or_else(|| key.to_owned())
}

/// [`t`] with each `{name}` replaced by its value, in one pass so values aren't rescanned.
pub(crate) fn tf(key: &str, args: &[(&str, &dyn Display)]) -> String {
    let template = t(key);
    let mut text = String::with_capacity(template.len());
    let mut rest = template.as_str();
    while let Some(open) = rest.find('{') {
        text.push_str(&rest[..open]);
        rest = &rest[open..];

        let arg = rest.find('}').and_then(|close| {
            let (_, value) = args.iter().find(|(name, _)| *name == &rest[1..close])?;
            Some((close, value))
        });
        if let Some((close, value)) = arg {
            text.push_str(&value.to_string());
            rest = &rest[close + 1..];
        } else {
            text.push('{');
            rest = &rest[1..];
        }
    }

    text.push_str(rest);
    text
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::{Path, PathBuf};

    use super::*;

    #[test]
    fn every_locale_has_exactly_the_keys_english_has() {
        for locale in Locale::ALL {
            let Some(source) = locale.source() else {
                continue;
            };
            let strings = parse(source);
            for key in ENGLISH.keys() {
                assert!(strings.contains_key(key), "{} lacks {key}", locale.code());
            }
            for key in strings.keys() {
                assert!(
                    ENGLISH.contains_key(key),
                    "{} has stray key {key}",
                    locale.code()
                );
            }
        }
    }

    /// The literal keys of every `t("...")` and `tf("...")` call outside test code.
    fn keys_used_in(source: &str) -> Vec<&str> {
        let code = source.split("#[cfg(test)]").next().unwrap_or(source);
        let mut keys = Vec::new();
        for needle in ["t(\"", "tf(\""] {
            for (at, _) in code.match_indices(needle) {
                let named_t = code[..at]
                    .chars()
                    .next_back()
                    .is_none_or(|before| !before.is_alphanumeric() && before != '_');
                let rest = &code[at + needle.len()..];
                if let (true, Some(end)) = (named_t, rest.find('"')) {
                    keys.push(&rest[..end]);
                }
            }
        }

        keys
    }

    fn rust_files(dir: &Path, found: &mut Vec<PathBuf>) {
        for entry in fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                rust_files(&path, found);
            } else if path.extension().is_some_and(|ext| ext == "rs") {
                found.push(path);
            }
        }
    }

    #[test]
    fn every_key_the_code_asks_for_is_in_english() {
        let mut files = Vec::new();
        rust_files(
            &Path::new(env!("CARGO_MANIFEST_DIR")).join("src"),
            &mut files,
        );

        for file in files {
            let source = fs::read_to_string(&file).unwrap();
            for key in keys_used_in(&source) {
                assert!(
                    ENGLISH.contains_key(key),
                    "{} asks for {key}, which en-us.json lacks",
                    file.display()
                );
            }
        }
    }

    #[test]
    fn every_locale_file_is_embedded() {
        let locales = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../locales");
        for entry in fs::read_dir(locales).unwrap() {
            let path = entry.unwrap().path();
            let code = path.file_stem().unwrap().to_string_lossy();
            let locale = Locale::from_code(&code);
            assert!(
                locale.and_then(Locale::source).is_some(),
                "{} isn't embedded",
                path.display()
            );
        }
    }

    #[test]
    fn every_code_round_trips() {
        for locale in Locale::ALL {
            assert_eq!(
                Locale::from_code(locale.code()),
                Some(locale),
                "{}",
                locale.code()
            );
        }
    }

    #[test]
    fn system_tags_map_onto_the_nearest_game_language() {
        let cases = [
            ("en_GB.UTF-8", Some(Locale::EnUs)),
            ("zh_TW.UTF-8", Some(Locale::ZhTw)),
            ("zh-Hant-HK", Some(Locale::ZhTw)),
            ("zh-Hans-CN", Some(Locale::ZhCn)),
            ("zh_CN", Some(Locale::ZhCn)),
            ("pt-BR", Some(Locale::PtPt)),
            ("ja", Some(Locale::JaJp)),
            ("de_DE@euro", Some(Locale::DeDe)),
            ("C", None),
            ("nl-NL", None),
        ];
        for (tag, expected) in cases {
            assert_eq!(Locale::from_system(tag), expected, "{tag}");
        }
    }

    #[test]
    fn a_missing_key_falls_back_to_english_then_the_key() {
        let english_key = ENGLISH.keys().next().expect("en-us.json has keys");
        let chosen = BTreeMap::from([("only.here".to_owned(), "chosen".to_owned())]);

        assert_eq!(
            lookup(&chosen, "only.here"),
            "chosen",
            "the chosen language wins"
        );
        assert_eq!(
            lookup(&chosen, english_key),
            ENGLISH[english_key],
            "then English"
        );
        assert_eq!(
            lookup(&chosen, "missing.key"),
            "missing.key",
            "then the key"
        );
    }

    #[test]
    fn placeholders_are_filled_by_name() {
        assert_eq!(tf("missing.{n}", &[("n", &3)]), "missing.3");
    }

    #[test]
    fn a_value_is_never_filled_again() {
        assert_eq!(
            tf("missing.{a} {b} {c}", &[("a", &"{b}"), ("b", &1)]),
            "missing.{b} 1 {c}"
        );
    }
}
