//! The game settings Compass edits outside the game: languages, window mode and resolution.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde_json::Map;

use super::install::write_replacing;
use super::{GameError, Install, VoicePack, user_reg};
use crate::hyp::{Language, Region};

const GENERAL_DATA: &str = "GENERAL_DATA_h2389025596";
const FULLSCREEN: &str = "Screenmanager Is Fullscreen mode_h3981298716";
const WIDTH: &str = "Screenmanager Resolution Width_h182942802";
const HEIGHT: &str = "Screenmanager Resolution Height_h2627697771";
const TEXT_LANGUAGE: &str = "deviceLanguageType";
const VOICE_LANGUAGE: &str = "deviceVoiceLanguageType";

/// Text languages in the game's menu order, numbered from 1.
const TEXT_LANGUAGES: [Language; 15] = [
    Language::EnUs,
    Language::ZhCn,
    Language::ZhTw,
    Language::FrFr,
    Language::DeDe,
    Language::EsEs,
    Language::PtPt,
    Language::RuRu,
    Language::JaJp,
    Language::KoKr,
    Language::ThTh,
    Language::ViVn,
    Language::IdId,
    Language::TrTr,
    Language::ItIt,
];

/// Voice languages numbered from 0.
const VOICE_LANGUAGES: [VoicePack; 4] = [
    VoicePack::Chinese,
    VoicePack::EnglishUs,
    VoicePack::Japanese,
    VoicePack::Korean,
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WindowMode {
    Fullscreen,
    Windowed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Resolution {
    pub width: u32,
    pub height: u32,
}

/// What the game saved, each `None` when missing or unreadable.
///
/// As a change, only the `Some` fields are written.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GameSettings {
    pub text_language: Option<Language>,
    pub voice_language: Option<VoicePack>,
    pub window_mode: Option<WindowMode>,
    pub resolution: Option<Resolution>,
}

/// A registry value as the game stores it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Value {
    Binary(Vec<u8>),
    Dword(u32),
}

impl Install {
    /// Reads the settings from the registry, or from the prefix's `user.reg` when one is given.
    pub fn read_settings(&self, wine_prefix: Option<&Path>) -> Result<GameSettings, GameError> {
        let key = settings_key(self.region());
        let Some(prefix) = wine_prefix else {
            return registry::read(key);
        };

        let text = read_user_reg(prefix)?;
        if !user_reg::has_key(&text, key) {
            return Err(GameError::NoSettings);
        }

        Ok(decode(|name| user_reg::read_value(&text, key, name)))
    }

    /// Writes the change's `Some` fields, refusing while the game runs.
    pub fn write_settings(
        &self,
        wine_prefix: Option<&Path>,
        change: &GameSettings,
    ) -> Result<(), GameError> {
        self.refuse_while_running(wine_prefix)?;

        let key = settings_key(self.region());
        let Some(prefix) = wine_prefix else {
            return registry::write(key, change);
        };

        let mut text = read_user_reg(prefix)?;
        if !user_reg::has_key(&text, key) {
            return Err(GameError::NoSettings);
        }

        let writes = encode(|name| user_reg::read_value(&text, key, name), change)?;
        for (name, value) in writes {
            text = user_reg::set_value(&text, key, name, &value).ok_or(GameError::NoSettings)?;
        }

        // Checked again, since the game or Wine may have started while we read.
        self.refuse_while_running(wine_prefix)?;
        write_replacing(&user_reg_path(prefix), &text)
    }

    #[cfg_attr(
        windows,
        expect(unused_variables, reason = "Windows has no wineserver to look for")
    )]
    fn refuse_while_running(&self, wine_prefix: Option<&Path>) -> Result<(), GameError> {
        if self.is_running() {
            return Err(GameError::GameRunning);
        }

        #[cfg(not(windows))]
        if wine_prefix.is_some_and(|prefix| super::process::wineserver_running(&prefix.join("pfx")))
        {
            return Err(GameError::WineserverRunning);
        }

        Ok(())
    }
}

fn user_reg_path(prefix: &Path) -> PathBuf {
    prefix.join("pfx").join("user.reg")
}

/// A prefix the game hasn't run in yet has no `user.reg`.
fn read_user_reg(prefix: &Path) -> Result<String, GameError> {
    match fs::read_to_string(user_reg_path(prefix)) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Err(GameError::NoSettings),
        read => Ok(read?),
    }
}

/// The game's key under `HKEY_CURRENT_USER`.
const fn settings_key(region: Region) -> &'static str {
    match region {
        Region::Global => r"Software\miHoYo\Genshin Impact",
        Region::Cn | Region::Bilibili => r"Software\miHoYo\原神",
    }
}

fn decode(value: impl Fn(&str) -> Option<Value>) -> GameSettings {
    let general = value(GENERAL_DATA).and_then(|value| general_data(&value));
    let number = |key| general.as_ref()?.get(key)?.as_u64();
    let dword = |name| match value(name) {
        Some(Value::Dword(number)) => Some(number),
        _ => None,
    };

    let window_mode = match dword(FULLSCREEN) {
        Some(1) => Some(WindowMode::Fullscreen),
        Some(0) => Some(WindowMode::Windowed),
        _ => None,
    };
    let resolution = match (dword(WIDTH), dword(HEIGHT)) {
        (Some(width), Some(height)) if width > 0 && height > 0 => {
            Some(Resolution { width, height })
        }
        _ => None,
    };

    GameSettings {
        text_language: number(TEXT_LANGUAGE).and_then(text_language),
        voice_language: number(VOICE_LANGUAGE).and_then(voice_language),
        window_mode,
        resolution,
    }
}

/// The values to write for `change`, given what's stored now.
fn encode(
    value: impl Fn(&str) -> Option<Value>,
    change: &GameSettings,
) -> Result<Vec<(&'static str, Value)>, GameError> {
    let text = change
        .text_language
        .and_then(|language| TEXT_LANGUAGES.iter().position(|known| *known == language))
        .map(|index| index + 1);
    let voice = change
        .voice_language
        .and_then(|voice| VOICE_LANGUAGES.iter().position(|known| *known == voice));

    let mut writes = Vec::new();
    if text.is_some() || voice.is_some() {
        let mut blob = match value(GENERAL_DATA) {
            Some(Value::Binary(blob)) => blob,
            Some(Value::Dword(_)) => return Err(GameError::SettingsUnreadable(GENERAL_DATA)),
            None => return Err(GameError::NoSettings),
        };
        for (key, number) in [(TEXT_LANGUAGE, text), (VOICE_LANGUAGE, voice)] {
            if let Some(number) = number {
                blob = set_number(&blob, key, number)
                    .ok_or(GameError::SettingsUnreadable(GENERAL_DATA))?;
            }
        }
        writes.push((GENERAL_DATA, Value::Binary(blob)));
    }

    if let Some(mode) = change.window_mode {
        let fullscreen = u32::from(mode == WindowMode::Fullscreen);
        writes.push((FULLSCREEN, Value::Dword(fullscreen)));
    }

    if let Some(Resolution { width, height }) = change.resolution {
        writes.push((WIDTH, Value::Dword(width)));
        writes.push((HEIGHT, Value::Dword(height)));
    }

    Ok(writes)
}

fn text_language(number: u64) -> Option<Language> {
    let index = usize::try_from(number.checked_sub(1)?).ok()?;
    TEXT_LANGUAGES.get(index).copied()
}

fn voice_language(number: u64) -> Option<VoicePack> {
    VOICE_LANGUAGES.get(usize::try_from(number).ok()?).copied()
}

/// The blob's JSON, which the game ends with NUL bytes.
fn json_part(blob: &[u8]) -> (&[u8], &[u8]) {
    let end = blob
        .iter()
        .rposition(|&byte| byte != 0)
        .map_or(0, |last| last + 1);
    blob.split_at(end)
}

fn general_data(value: &Value) -> Option<Map<String, serde_json::Value>> {
    let Value::Binary(blob) = value else {
        return None;
    };

    serde_json::from_slice(json_part(blob).0).ok()
}

/// Rewrites one top-level integer in the blob's text, so every other byte stays the game's.
///
/// `None` unless the key holds a plain integer written exactly once as `"key":n`.
fn set_number(blob: &[u8], key: &str, number: usize) -> Option<Vec<u8>> {
    let (json, nuls) = json_part(blob);
    let parsed: Map<String, serde_json::Value> = serde_json::from_slice(json).ok()?;
    let current = parsed.get(key)?.as_u64()?;
    let text = str::from_utf8(json).ok()?;

    let written = format!("\"{key}\":{current}");
    let mut found = text.match_indices(&written).filter(|(at, _)| {
        !text[at + written.len()..].starts_with(|next: char| next.is_ascii_digit() || next == '.')
    });
    let (at, _) = found.next()?;
    if found.next().is_some() {
        return None;
    }

    let mut out = Vec::with_capacity(blob.len() + 2);
    out.extend_from_slice(&json[..at]);
    out.extend_from_slice(format!("\"{key}\":{number}").as_bytes());
    out.extend_from_slice(&json[at + written.len()..]);
    out.extend_from_slice(nuls);

    Some(out)
}

#[cfg(windows)]
mod registry {
    use std::borrow::Cow;
    use std::io;

    use winreg::enums::{HKEY_CURRENT_USER, KEY_QUERY_VALUE, KEY_SET_VALUE, RegType};
    use winreg::{RegKey, RegValue};

    use super::{GameError, GameSettings, Value, decode, encode};

    fn open(path: &str, access: u32) -> Result<RegKey, GameError> {
        match RegKey::predef(HKEY_CURRENT_USER).open_subkey_with_flags(path, access) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => Err(GameError::NoSettings),
            opened => Ok(opened?),
        }
    }

    fn value(key: &RegKey, name: &str) -> Option<Value> {
        let raw = key.get_raw_value(name).ok()?;
        match raw.vtype {
            RegType::REG_BINARY => Some(Value::Binary(raw.bytes.into_owned())),
            RegType::REG_DWORD => {
                let bytes = <[u8; 4]>::try_from(raw.bytes.as_ref()).ok()?;
                Some(Value::Dword(u32::from_le_bytes(bytes)))
            }
            _ => None,
        }
    }

    pub(super) fn read(path: &str) -> Result<GameSettings, GameError> {
        let key = open(path, KEY_QUERY_VALUE)?;

        Ok(decode(|name| value(&key, name)))
    }

    pub(super) fn write(path: &str, change: &GameSettings) -> Result<(), GameError> {
        let key = open(path, KEY_QUERY_VALUE | KEY_SET_VALUE)?;
        for (name, written) in encode(|name| value(&key, name), change)? {
            let raw = match written {
                Value::Binary(bytes) => RegValue {
                    bytes: Cow::Owned(bytes),
                    vtype: RegType::REG_BINARY,
                },
                Value::Dword(number) => RegValue {
                    bytes: Cow::Owned(number.to_le_bytes().to_vec()),
                    vtype: RegType::REG_DWORD,
                },
            };
            key.set_raw_value(name, &raw)?;
        }

        Ok(())
    }
}

/// Without a registry, only a Wine prefix holds the settings.
#[cfg(not(windows))]
mod registry {
    use super::{GameError, GameSettings};

    pub(super) fn read(_path: &str) -> Result<GameSettings, GameError> {
        Err(GameError::NoSettings)
    }

    pub(super) fn write(_path: &str, _change: &GameSettings) -> Result<(), GameError> {
        Err(GameError::NoSettings)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIXTURE: &str = include_str!("../../tests/fixtures/game/user.reg");
    const GENSHIN: &str = settings_key(Region::Global);

    fn stored(name: &str) -> Option<Value> {
        user_reg::read_value(FIXTURE, GENSHIN, name)
    }

    fn blob(json: &str) -> impl Fn(&str) -> Option<Value> {
        let mut bytes = json.as_bytes().to_vec();
        bytes.push(0);
        move |name| (name == GENERAL_DATA).then(|| Value::Binary(bytes.clone()))
    }

    /// A Global game folder and a prefix holding the fixture's `user.reg`.
    fn install_with_prefix() -> (tempfile::TempDir, Install, tempfile::TempDir) {
        let folder = tempfile::tempdir().expect("temp dir");
        fs::write(folder.path().join(Region::Global.executable()), b"").expect("exe");
        fs::create_dir(folder.path().join(Region::Global.data_folder())).expect("data");
        let install = Install::open(folder.path()).expect("game folder");

        let prefix = tempfile::tempdir().expect("temp dir");
        fs::create_dir(prefix.path().join("pfx")).expect("pfx");
        fs::write(prefix.path().join("pfx/user.reg"), FIXTURE).expect("user.reg");

        (folder, install, prefix)
    }

    #[test]
    fn the_saved_prefix_reads_as_english_windowed_at_720p() {
        let settings = decode(stored);

        assert_eq!(
            settings,
            GameSettings {
                text_language: Some(Language::EnUs),
                voice_language: Some(VoicePack::EnglishUs),
                window_mode: Some(WindowMode::Windowed),
                resolution: Some(Resolution { width: 1280, height: 720 }),
            }
        );
    }

    #[test]
    fn languages_number_in_the_game_menu_order() {
        let text = |number: u32| decode(blob(&format!("{{\"deviceLanguageType\":{number}}}")));
        let voice =
            |number: u32| decode(blob(&format!("{{\"deviceVoiceLanguageType\":{number}}}")));

        assert_eq!(text(2).text_language, Some(Language::ZhCn), "2");
        assert_eq!(text(9).text_language, Some(Language::JaJp), "9");
        assert_eq!(text(15).text_language, Some(Language::ItIt), "15");
        assert_eq!(text(0).text_language, None, "0");
        assert_eq!(text(16).text_language, None, "16");
        assert_eq!(voice(0).voice_language, Some(VoicePack::Chinese), "0");
        assert_eq!(voice(3).voice_language, Some(VoicePack::Korean), "3");
        assert_eq!(voice(4).voice_language, None, "4");
    }

    #[test]
    fn a_language_change_edits_only_that_number_in_the_blob() {
        let change = GameSettings {
            text_language: Some(Language::JaJp),
            ..GameSettings::default()
        };

        let writes = encode(stored, &change).expect("encodes");

        let Some(Value::Binary(before)) = stored(GENERAL_DATA) else {
            panic!("fixture blob");
        };
        let [(GENERAL_DATA, Value::Binary(after))] = writes.as_slice() else {
            panic!("one blob write: {writes:?}");
        };
        let differing: Vec<_> = before
            .iter()
            .zip(after)
            .filter(|(old, new)| old != new)
            .collect();
        assert_eq!(after.len(), before.len(), "same length");
        assert_eq!(differing, [(&b'1', &b'9')], "one digit");
    }

    #[test]
    fn a_full_change_reads_back_and_leaves_every_other_value_alone() {
        let change = GameSettings {
            text_language: Some(Language::ItIt),
            voice_language: Some(VoicePack::Korean),
            window_mode: Some(WindowMode::Fullscreen),
            resolution: Some(Resolution { width: 1920, height: 1080 }),
        };

        let mut text = FIXTURE.to_owned();
        for (name, value) in encode(stored, &change).expect("encodes") {
            text = user_reg::set_value(&text, GENSHIN, name, &value).expect("key");
        }

        assert_eq!(
            decode(|name| user_reg::read_value(&text, GENSHIN, name)),
            change
        );
        for unchanged in ["\"HDD_h193457325\"=dword:00000000", "\"z:\"=\"hd\""] {
            assert!(text.contains(unchanged), "{unchanged}");
        }
        assert_eq!(text.lines().count(), FIXTURE.lines().count(), "line count");
    }

    #[test]
    fn an_empty_change_writes_nothing() {
        assert_eq!(
            encode(stored, &GameSettings::default()).ok(),
            Some(Vec::new())
        );
    }

    #[test]
    fn a_blob_that_isnt_json_refuses_a_language_change() {
        let change = GameSettings {
            voice_language: Some(VoicePack::Japanese),
            ..GameSettings::default()
        };

        let refused = encode(blob("{\"deviceVoiceLanguageType\":1"), &change);

        assert!(
            matches!(refused, Err(GameError::SettingsUnreadable(GENERAL_DATA))),
            "{refused:?}"
        );
    }

    #[test]
    fn a_language_change_without_the_blob_has_no_settings() {
        let change = GameSettings {
            text_language: Some(Language::EnUs),
            ..GameSettings::default()
        };

        let refused = encode(|_| None, &change);

        assert!(matches!(refused, Err(GameError::NoSettings)), "{refused:?}");
    }

    #[test]
    fn a_language_that_isnt_a_plain_number_is_kept_and_refused() {
        let json = "{\"deviceLanguageType\":\"en\"}";
        let change = GameSettings {
            text_language: Some(Language::DeDe),
            ..GameSettings::default()
        };

        assert_eq!(decode(blob(json)).text_language, None, "reads as unknown");
        assert!(
            matches!(
                encode(blob(json), &change),
                Err(GameError::SettingsUnreadable(GENERAL_DATA))
            ),
            "refused"
        );
    }

    #[test]
    fn an_unknown_window_mode_reads_as_none_and_is_left_alone() {
        let value = |name: &str| (name == FULLSCREEN).then_some(Value::Dword(7));
        let change = GameSettings {
            resolution: Some(Resolution { width: 2560, height: 1440 }),
            ..GameSettings::default()
        };

        let writes = encode(value, &change).expect("encodes");

        assert_eq!(decode(value).window_mode, None, "unknown");
        assert_eq!(
            writes,
            [(WIDTH, Value::Dword(2560)), (HEIGHT, Value::Dword(1440))]
        );
    }

    #[test]
    fn a_prefix_writes_and_reads_back_through_user_reg() {
        let (_folder, install, prefix) = install_with_prefix();
        let change = GameSettings {
            window_mode: Some(WindowMode::Fullscreen),
            ..GameSettings::default()
        };

        install
            .write_settings(Some(prefix.path()), &change)
            .expect("written");

        let read = install.read_settings(Some(prefix.path())).expect("read");
        assert_eq!(read.window_mode, Some(WindowMode::Fullscreen), "changed");
        assert_eq!(read.text_language, Some(Language::EnUs), "kept");
        let left: Vec<_> = fs::read_dir(prefix.path().join("pfx"))
            .expect("pfx")
            .map(|entry| entry.expect("entry").file_name())
            .collect();
        assert_eq!(left, ["user.reg"], "no temporary file left");
    }

    #[test]
    fn a_prefix_without_the_game_key_has_no_settings() {
        let (_folder, install, prefix) = install_with_prefix();
        let user_reg = prefix.path().join("pfx/user.reg");
        let change = GameSettings {
            window_mode: Some(WindowMode::Windowed),
            ..GameSettings::default()
        };

        fs::write(
            &user_reg,
            "WINE REGISTRY Version 2\n\n[Software\\\\Wine] 1\n",
        )
        .expect("write");
        let without_key = install.read_settings(Some(prefix.path()));
        let write_without_key = install.write_settings(Some(prefix.path()), &change);
        fs::remove_file(&user_reg).expect("remove");
        let without_file = install.read_settings(Some(prefix.path()));

        assert!(
            matches!(without_key, Err(GameError::NoSettings)),
            "{without_key:?}"
        );
        assert!(
            matches!(write_without_key, Err(GameError::NoSettings)),
            "{write_without_key:?}"
        );
        assert!(
            matches!(without_file, Err(GameError::NoSettings)),
            "{without_file:?}"
        );
    }
}
