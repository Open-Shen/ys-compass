//! The data folder and `compass.toml`, the one settings file.

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::{env, fs, io};

use serde::de::DeserializeOwned;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use tracing::warn;

use crate::compat::LinuxOptions;
use crate::game::VoicePack;
use crate::hyp::Region;
use crate::mods::InstallMods;
use crate::network::NetworkSettings;
use crate::openshen::swap::PatchSwap;
use crate::openshen::{ServerMode, ServerSettings};

pub const SETTINGS_FILE: &str = "compass.toml";

/// A file with this name beside the binary keeps the data folder beside it too.
const PORTABLE_MARKER: &str = "portable";

#[cfg(unix)]
pub(crate) const OWNER_ONLY: u32 = 0o600;

const PORTABLE_DATA_DIR: &str = "ys-compass-data";
const APP_DIR: &str = "ys-compass";

#[derive(Debug, thiserror::Error)]
pub enum SettingsError {
    #[error("can't find the folder the binary is in: {0}")]
    ExeDir(io::Error),
    #[error("the binary's path has no parent folder: {0}")]
    ExeWithoutDir(PathBuf),
    #[error("no data folder: neither the portable marker nor the platform folder is set")]
    NoDataDir,
    #[error("{path}: {source}")]
    Io { path: PathBuf, source: io::Error },
    #[error("{path}: {source}")]
    Parse {
        path: PathBuf,
        source: Box<toml::de::Error>,
    },
    #[error("can't encode the settings: {0}")]
    Encode(#[from] toml::ser::Error),
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub launcher: Launcher,
    pub installs: Vec<Install>,
    pub network: Lenient<NetworkSettings>,
    /// The Local server's settings while no install is on show, for a machine that only hosts.
    pub server: ServerSettings,
    /// Keys this version doesn't know, written back so a downgrade doesn't lose them.
    #[serde(flatten)]
    pub extra: toml::Table,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Launcher {
    /// One of the 15 game language codes, like `en-us`.
    pub language: String,
    #[serde(deserialize_with = "or_default")]
    pub appearance: Appearance,
    pub high_contrast: bool,
    /// On forces reduced motion, off follows the OS.
    pub reduced_motion: bool,
    /// kB of 1000 bytes per second, fischl's unit. `None` is unlimited.
    pub download_speed_limit_kb: Option<u32>,
    #[serde(deserialize_with = "or_default")]
    pub close: CloseBehaviour,
    /// The `n` the next install id takes.
    ///
    /// It never goes down, so a new install can't inherit a removed one's prefix.
    pub next_install_number: u32,
    /// The sha256 of the last `open-shen.toml` Compass wrote, shared by every install.
    pub server_config_sha256: Option<String>,
    /// The region whose install the launcher shows.
    ///
    /// Unknown when the file has none, so the launcher can pick a region with an install.
    #[serde(default = "unsaved_region", skip_serializing_if = "is_unsaved_region")]
    pub region: Lenient<Region>,
    /// The install the launcher shows, or none while a new one is being added.
    pub install: Option<InstallId>,
    #[serde(deserialize_with = "or_default")]
    pub window_size: WindowSize,
    pub background: Lenient<BackgroundSettings>,
    #[serde(deserialize_with = "or_default")]
    pub log_level: LogLevel,
    /// Should Compass look for newer versions of itself and of the Open Shen files it keeps?
    pub check_for_updates: bool,
    #[serde(flatten)]
    pub extra: toml::Table,
}

impl Default for Launcher {
    fn default() -> Self {
        Self {
            language: "en-us".to_owned(),
            appearance: Appearance::default(),
            high_contrast: false,
            reduced_motion: false,
            download_speed_limit_kb: None,
            close: CloseBehaviour::default(),
            next_install_number: 0,
            server_config_sha256: None,
            region: Lenient::Known(Region::Global),
            install: None,
            window_size: WindowSize::default(),
            background: Lenient::default(),
            log_level: LogLevel::default(),
            check_for_updates: true,
            extra: toml::Table::new(),
        }
    }
}

impl Launcher {
    /// The background settings, reset to the defaults first if this version can't read them.
    pub fn background_mut(&mut self) -> &mut BackgroundSettings {
        if let Lenient::Unknown(_) = self.background {
            self.background = Lenient::default();
        }

        match &mut self.background {
            Lenient::Known(background) => background,
            Lenient::Unknown(_) => unreachable!("replaced just above"),
        }
    }
}

/// App Settings' App Background and Video Background sections.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "independent switches, one per settings row"
)]
pub struct BackgroundSettings {
    /// Should `custom_path` replace the region's art?
    pub custom: bool,
    /// An image or a video.
    pub custom_path: Option<PathBuf>,
    /// Should a video background show its poster instead?
    pub force_static: bool,
    pub keep_playing_unfocused: bool,
    pub use_ffmpeg: bool,
    /// A folder holding `ffmpeg`, searched before `PATH`.
    pub ffmpeg_path: Option<PathBuf>,
    /// The regions whose video background the user paused, kept across starts.
    pub paused: Vec<Region>,
    #[serde(flatten)]
    pub extra: toml::Table,
}

impl Default for BackgroundSettings {
    fn default() -> Self {
        Self {
            custom: false,
            custom_path: None,
            force_static: false,
            keep_playing_unfocused: true,
            use_ffmpeg: true,
            ffmpeg_path: None,
            paused: Vec::new(),
            extra: toml::Table::new(),
        }
    }
}

fn unsaved_region() -> Lenient<Region> {
    Lenient::Unknown(toml::Value::String(String::new()))
}

fn is_unsaved_region(region: &Lenient<Region>) -> bool {
    *region == unsaved_region()
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Appearance {
    System,
    Light,
    #[default]
    Dark,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CloseBehaviour {
    #[default]
    Quit,
    Minimize,
}

/// Collapse's two window profiles, 1280x720 and 1024x576.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum WindowSize {
    #[default]
    Normal,
    Small,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LogLevel {
    Error,
    Warning,
    #[default]
    Info,
    Debug,
    Trace,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct InstallId(pub String);

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Install {
    pub id: InstallId,
    pub name: String,
    pub folder: PathBuf,
    pub region: Lenient<Region>,
    #[serde(deserialize_with = "server_mode")]
    pub server_mode: Lenient<ServerMode>,
    pub hosted_address: Option<String>,
    /// Should an Open Shen launch of a Global install load the GM panel?
    pub gm_overlay: bool,
    /// Should Compass stop offering updates for this install?
    pub version_hold: bool,
    pub launch_args: Vec<String>,
    pub env: BTreeMap<String, String>,
    /// What a fresh install downloads.
    ///
    /// Once it's installed, the game's `audio_lang_14` is the truth.
    pub voice_packs: Vec<Lenient<VoicePack>>,
    pub linux: Lenient<LinuxOptions>,
    pub mods: Lenient<InstallMods>,
    pub play_time_secs: u64,
    pub server: ServerSettings,
    pub patch_swap: Option<PatchSwap>,
    #[serde(flatten)]
    pub extra: toml::Table,
}

impl Default for Install {
    fn default() -> Self {
        Self {
            id: InstallId::default(),
            name: String::new(),
            folder: PathBuf::new(),
            region: Lenient::Known(Region::Global),
            server_mode: Lenient::default(),
            hosted_address: None,
            gm_overlay: false,
            version_hold: false,
            launch_args: Vec::new(),
            env: BTreeMap::new(),
            voice_packs: Vec::new(),
            linux: Lenient::default(),
            mods: Lenient::default(),
            play_time_secs: 0,
            server: ServerSettings::default(),
            patch_swap: None,
            extra: toml::Table::new(),
        }
    }
}

/// A typed value, or the value as saved when this version can't read it.
///
/// The unread value is written back unchanged, so a downgrade loses nothing.
#[derive(Clone, Debug, PartialEq)]
pub enum Lenient<T> {
    Known(T),
    Unknown(toml::Value),
}

impl<T> Lenient<T> {
    pub fn known(&self) -> Option<&T> {
        match self {
            Self::Known(value) => Some(value),
            Self::Unknown(_) => None,
        }
    }
}

impl<T: Clone + Default> Lenient<T> {
    /// The value, or the default in place of one this version can't read.
    pub fn get_or_default(&self) -> T {
        self.known().cloned().unwrap_or_default()
    }
}

impl<T: Default> Default for Lenient<T> {
    fn default() -> Self {
        Self::Known(T::default())
    }
}

impl<T: Serialize> Serialize for Lenient<T> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::Known(value) => value.serialize(serializer),
            Self::Unknown(value) => value.serialize(serializer),
        }
    }
}

impl<'de, T: DeserializeOwned> Deserialize<'de> for Lenient<T> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        toml::Value::deserialize(deserializer).map(Self::from_value)
    }
}

impl<T: DeserializeOwned> Lenient<T> {
    fn from_value(value: toml::Value) -> Self {
        match T::deserialize(value.clone()) {
            Ok(known) => Self::Known(known),
            Err(error) => {
                warn!("keeping a settings value this version can't read: {error}");
                Self::Unknown(value)
            }
        }
    }
}

/// Reads a server mode, taking the app shell's `"local"` as the local server.
fn server_mode<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Lenient<ServerMode>, D::Error> {
    let value = toml::Value::deserialize(deserializer)?;
    if value.as_str() == Some("local") {
        return Ok(Lenient::Known(ServerMode::LocalServer));
    }

    Ok(Lenient::from_value(value))
}

/// Reads an enum, or its default when the value is one a newer version wrote.
fn or_default<'de, D, T>(deserializer: D) -> Result<T, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de> + Default,
{
    let value = toml::Value::deserialize(deserializer)?;

    Ok(T::deserialize(value).unwrap_or_else(|error| {
        warn!("unknown settings value, using the default: {error}");
        T::default()
    }))
}

impl Settings {
    /// Reads the settings file, writing back a `[server]` table it lacks.
    ///
    /// `None` when it doesn't exist yet.
    pub fn load(path: &Path) -> Result<Option<Self>, SettingsError> {
        let text = match fs::read_to_string(path) {
            Ok(text) => text,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(source) => return Err(SettingsError::Io { path: path.to_owned(), source }),
        };

        let mut settings: Self = toml::from_str(&text).map_err(|source| SettingsError::Parse {
            path: path.to_owned(),
            source: Box::new(source),
        })?;

        // Before dunce, Windows folders were saved verbatim, as `\\?\C:\...`.
        for install in &mut settings.installs {
            install.folder = dunce::simplified(&install.folder).to_path_buf();
        }

        // Its default draws a new admin token on every load until one is saved.
        let lacks_server = text
            .parse::<toml::Table>()
            .is_ok_and(|table| !table.contains_key("server"));
        if lacks_server && let Err(error) = settings.save(path) {
            warn!("couldn't save the new [server] table: {error}");
        }

        Ok(Some(settings))
    }

    /// Writes the settings to a temp file beside `path`, then renames it over `path`.
    pub fn save(&self, path: &Path) -> Result<(), SettingsError> {
        let text = toml::to_string_pretty(self)?;
        let temp = path.with_extension("toml.tmp");
        let io_error = |source| SettingsError::Io { path: path.to_owned(), source };

        let mut file = fs::File::create(&temp).map_err(io_error)?;
        // It holds every install's admin token.
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            file.set_permissions(fs::Permissions::from_mode(OWNER_ONLY))
                .map_err(io_error)?;
        }
        file.write_all(text.as_bytes()).map_err(io_error)?;
        file.sync_all().map_err(io_error)?;
        drop(file);

        if let Err(source) = fs::rename(&temp, path) {
            fs::remove_file(&temp).ok();
            return Err(io_error(source));
        }

        #[cfg(unix)]
        sync_parent(path).map_err(io_error)?;

        Ok(())
    }

    /// The server settings of `install`, or the launcher's own for none.
    pub fn server_of(&self, install: Option<&InstallId>) -> Option<&ServerSettings> {
        let Some(id) = install else {
            return Some(&self.server);
        };

        let found = self.installs.iter().find(|install| install.id == *id)?;
        Some(&found.server)
    }

    pub fn server_of_mut(&mut self, install: Option<&InstallId>) -> Option<&mut ServerSettings> {
        let Some(id) = install else {
            return Some(&mut self.server);
        };

        let found = self.installs.iter_mut().find(|install| install.id == *id)?;
        Some(&mut found.server)
    }
}

/// Flushes the rename itself, which `sync_all` on the file doesn't cover on Linux.
#[cfg(unix)]
fn sync_parent(path: &Path) -> io::Result<()> {
    match path.parent() {
        Some(dir) => fs::File::open(dir)?.sync_all(),
        None => Ok(()),
    }
}

/// Where a settings file that won't parse is moved, so the next save can't wipe it.
///
/// `None` for every other error: the file may be fine, so it stays where it is.
pub fn broken_file_backup(error: &SettingsError, unix_secs: u64) -> Option<PathBuf> {
    let SettingsError::Parse { path, .. } = error else {
        return None;
    };

    Some(path.with_extension(format!("toml.broken-{unix_secs}")))
}

/// Is `data_dir` the portable folder beside the binary?
pub fn is_portable(data_dir: &Path) -> bool {
    data_dir.file_name() == Some(PORTABLE_DATA_DIR.as_ref())
}

/// `ys-compass-data` beside the binary when a `portable` file sits there, else the platform folder.
pub fn data_dir() -> Result<PathBuf, SettingsError> {
    let exe = env::current_exe().map_err(SettingsError::ExeDir)?;
    let Some(exe_dir) = exe.parent() else {
        return Err(SettingsError::ExeWithoutDir(exe));
    };

    resolve_data_dir(exe_dir, |name| env::var_os(name)).ok_or(SettingsError::NoDataDir)
}

fn resolve_data_dir(exe_dir: &Path, var: impl Fn(&str) -> Option<OsString>) -> Option<PathBuf> {
    if exe_dir.join(PORTABLE_MARKER).exists() {
        return Some(exe_dir.join(PORTABLE_DATA_DIR));
    }

    platform_data_home(var).map(|home| home.join(APP_DIR))
}

#[cfg(windows)]
fn platform_data_home(var: impl Fn(&str) -> Option<OsString>) -> Option<PathBuf> {
    var("LOCALAPPDATA").map(PathBuf::from)
}

#[cfg(not(windows))]
fn platform_data_home(var: impl Fn(&str) -> Option<OsString>) -> Option<PathBuf> {
    let xdg = var("XDG_DATA_HOME").map(PathBuf::from);
    if let Some(xdg) = xdg.filter(|path| path.is_absolute()) {
        return Some(xdg);
    }

    var("HOME").map(|home| PathBuf::from(home).join(".local/share"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::compat::{RunnerId, Wrappers};

    #[cfg(windows)]
    #[test]
    fn a_folder_saved_verbatim_loads_plain() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(SETTINGS_FILE);
        let text = "[[installs]]\nid = \"global-1\"\nfolder = '\\\\?\\B:\\Games\\Genshin Impact'\n";
        fs::write(&path, text).unwrap();

        let loaded = Settings::load(&path).unwrap().unwrap();

        assert_eq!(
            loaded.installs[0].folder,
            PathBuf::from(r"B:\Games\Genshin Impact")
        );
    }

    fn vars<'a>(pairs: &'a [(&'a str, &'a str)]) -> impl Fn(&str) -> Option<OsString> + 'a {
        move |name| {
            let (_, value) = pairs.iter().find(|(key, _)| *key == name)?;
            Some(OsString::from(value))
        }
    }

    #[test]
    fn the_portable_marker_keeps_the_data_folder_beside_the_binary() {
        let exe_dir = tempfile::tempdir().unwrap();
        fs::write(exe_dir.path().join(PORTABLE_MARKER), "").unwrap();

        let chosen = resolve_data_dir(exe_dir.path(), vars(&[("XDG_DATA_HOME", "/data")]));

        assert_eq!(
            chosen,
            Some(exe_dir.path().join("ys-compass-data")),
            "marker wins"
        );
        assert!(
            is_portable(&exe_dir.path().join("ys-compass-data")),
            "portable"
        );
        assert!(
            !is_portable(Path::new("/data/ys-compass")),
            "platform folder"
        );
    }

    #[cfg(not(windows))]
    #[test]
    fn without_the_marker_the_data_folder_is_under_xdg_data_home() {
        let exe_dir = tempfile::tempdir().unwrap();

        let chosen = resolve_data_dir(
            exe_dir.path(),
            vars(&[("XDG_DATA_HOME", "/data"), ("HOME", "/home/me")]),
        );

        assert_eq!(
            chosen,
            Some(PathBuf::from("/data/ys-compass")),
            "XDG_DATA_HOME is used"
        );
    }

    #[cfg(not(windows))]
    #[test]
    fn an_unset_or_relative_xdg_data_home_falls_back_to_local_share() {
        let exe_dir = tempfile::tempdir().unwrap();
        let expected = Some(PathBuf::from("/home/me/.local/share/ys-compass"));

        let unset = resolve_data_dir(exe_dir.path(), vars(&[("HOME", "/home/me")]));
        let relative = resolve_data_dir(
            exe_dir.path(),
            vars(&[("XDG_DATA_HOME", "data"), ("HOME", "/home/me")]),
        );

        assert_eq!(unset, expected, "unset XDG_DATA_HOME falls back");
        assert_eq!(relative, expected, "relative XDG_DATA_HOME is ignored");
    }

    #[cfg(windows)]
    #[test]
    fn without_the_marker_the_data_folder_is_under_local_app_data() {
        let exe_dir = tempfile::tempdir().unwrap();

        let chosen = resolve_data_dir(exe_dir.path(), vars(&[("LOCALAPPDATA", r"C:\Users\me")]));

        assert_eq!(
            chosen,
            Some(PathBuf::from(r"C:\Users\me\ys-compass")),
            "LOCALAPPDATA"
        );
    }

    #[cfg(unix)]
    #[test]
    fn the_settings_file_is_readable_only_by_its_owner() {
        use std::os::unix::fs::PermissionsExt as _;

        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(SETTINGS_FILE);
        fs::write(&path, "").unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o644)).unwrap();

        Settings::default().save(&path).unwrap();

        let mode = fs::metadata(&path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600, "mode {mode:o}");
    }

    #[test]
    fn settings_round_trip_through_the_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(SETTINGS_FILE);
        let settings = Settings {
            launcher: Launcher {
                language: "ja-jp".to_owned(),
                appearance: Appearance::System,
                high_contrast: true,
                reduced_motion: true,
                download_speed_limit_kb: Some(2500),
                close: CloseBehaviour::Minimize,
                next_install_number: 3,
                server_config_sha256: Some("ab12".to_owned()),
                region: Lenient::Known(Region::Bilibili),
                install: Some(InstallId("bilibili-2".to_owned())),
                window_size: WindowSize::Small,
                background: Lenient::Known(BackgroundSettings {
                    custom: true,
                    custom_path: Some(PathBuf::from("/art/bg.webm")),
                    force_static: true,
                    keep_playing_unfocused: false,
                    use_ffmpeg: false,
                    ffmpeg_path: Some(PathBuf::from("/opt/ffmpeg")),
                    paused: vec![Region::Cn],
                    extra: toml::Table::new(),
                }),
                log_level: LogLevel::Debug,
                check_for_updates: false,
                extra: toml::Table::new(),
            },
            installs: vec![Install {
                id: InstallId("global-1".to_owned()),
                name: "Genshin Impact".to_owned(),
                folder: PathBuf::from("/games/Genshin Impact"),
                region: Lenient::Known(Region::Cn),
                server_mode: Lenient::Known(ServerMode::Hosted),
                hosted_address: Some("play.example.net:443".to_owned()),
                gm_overlay: true,
                version_hold: true,
                launch_args: vec!["-screen-fullscreen".to_owned(), "0".to_owned()],
                env: BTreeMap::from([("DXVK_HUD".to_owned(), "fps".to_owned())]),
                voice_packs: vec![
                    Lenient::Known(VoicePack::Japanese),
                    Lenient::Known(VoicePack::EnglishUs),
                ],
                linux: Lenient::Known(LinuxOptions {
                    runner: Some(RunnerId::Downloaded("GE-Proton10-26".to_owned())),
                    prefix: Some(PathBuf::from("/prefixes/main")),
                    wrappers: Wrappers { gamemode: true, ..Wrappers::default() },
                    extra: toml::Table::new(),
                }),
                mods: Lenient::default(),
                play_time_secs: 3600,
                server: ServerSettings {
                    http_port: 18080,
                    advertise_host: Some("play.example.org".to_owned()),
                    ..ServerSettings::default()
                },
                patch_swap: Some(PatchSwap {
                    client_sha256: "cd34".to_owned(),
                    game_version: "7.2.0".to_owned(),
                    chainload: vec!["mods/gi-dlss/gi_dlss.dll".to_owned()],
                }),
                extra: toml::Table::new(),
            }],
            network: Lenient::Known(NetworkSettings {
                method: crate::network::Method::Playit,
                frps_address: "frps.example.org".to_owned(),
                ..NetworkSettings::default()
            }),
            server: ServerSettings { game_port: 22102, ..ServerSettings::default() },
            extra: toml::Table::new(),
        };

        settings.save(&path).unwrap();
        let loaded = Settings::load(&path).unwrap();

        assert_eq!(loaded, Some(settings), "what was saved loads back");
    }

    #[test]
    fn saving_twice_replaces_the_file_and_leaves_no_temp_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(SETTINGS_FILE);
        let mut settings = Settings::default();

        settings.save(&path).unwrap();
        settings.launcher.high_contrast = true;
        settings.save(&path).unwrap();

        let loaded = Settings::load(&path).unwrap().unwrap();
        let names: Vec<_> = fs::read_dir(dir.path())
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect();
        assert!(loaded.launcher.high_contrast, "the second save wins");
        assert_eq!(
            names,
            [OsString::from(SETTINGS_FILE)],
            "only the settings file is left"
        );
    }

    #[test]
    fn unknown_keys_are_ignored_on_load() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(SETTINGS_FILE);
        let text = r#"
            future_top = 1

            [launcher]
            language = "de-de"
            future_launcher = "x"

            [[installs]]
            id = "a"
            name = "Main"
            runner = "GE-Proton10-1"

            [future_table]
            key = true
        "#;
        fs::write(&path, text).unwrap();

        let loaded = Settings::load(&path).unwrap().unwrap();

        assert_eq!(
            loaded.launcher.language, "de-de",
            "known launcher keys survive"
        );
        assert_eq!(loaded.installs.len(), 1, "the install loads");
        assert_eq!(
            loaded.installs[0].name, "Main",
            "known install keys survive"
        );
    }

    #[test]
    fn unknown_keys_survive_a_load_and_save() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(SETTINGS_FILE);
        let text = r#"
            future_top = 1

            [launcher]
            future_launcher = "x"

            [[installs]]
            id = "a"
            runner = "GE-Proton10-1"

            [future_table]
            key = true
        "#;
        fs::write(&path, text).unwrap();

        Settings::load(&path).unwrap().unwrap().save(&path).unwrap();
        let saved: toml::Table = fs::read_to_string(&path).unwrap().parse().unwrap();

        assert_eq!(saved["future_top"].as_integer(), Some(1), "top-level key");
        assert_eq!(
            saved["launcher"]["future_launcher"].as_str(),
            Some("x"),
            "launcher key"
        );
        assert_eq!(
            saved["installs"][0]["runner"].as_str(),
            Some("GE-Proton10-1"),
            "install key"
        );
        assert_eq!(
            saved["future_table"]["key"].as_bool(),
            Some(true),
            "unknown table"
        );
    }

    #[test]
    fn missing_background_settings_load_as_collapse_defaults() {
        let launcher: Launcher = toml::from_str("language = \"en-us\"").unwrap();
        let partial: Launcher = toml::from_str("[background]\ncustom = true").unwrap();

        let defaults = launcher.background.get_or_default();
        assert!(defaults.keep_playing_unfocused, "keep playing unfocused");
        assert!(defaults.use_ffmpeg, "FFmpeg on");
        assert!(
            !defaults.custom && !defaults.force_static,
            "custom and static off"
        );
        let partial = partial.background.get_or_default();
        assert!(partial.custom, "the saved key");
        assert!(partial.use_ffmpeg, "the rest default");
    }

    #[test]
    fn an_unreadable_background_table_is_kept_until_it_changes() {
        let mut launcher: Launcher = toml::from_str("[background]\ncustom = \"yes\"").unwrap();

        let saved = toml::to_string(&launcher).unwrap();
        launcher.background_mut().force_static = true;

        assert!(saved.contains("custom = \"yes\""), "written back: {saved}");
        assert_eq!(
            launcher.background.known(),
            Some(&BackgroundSettings {
                force_static: true,
                ..BackgroundSettings::default()
            }),
            "reset to the defaults, then changed"
        );
    }

    #[test]
    fn an_unknown_enum_value_falls_back_to_its_default() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(SETTINGS_FILE);
        let text = r#"
            [launcher]
            language = "de-de"
            appearance = "sepia"
            close = "tray"
        "#;
        fs::write(&path, text).unwrap();

        let launcher = Settings::load(&path).unwrap().unwrap().launcher;

        assert_eq!(launcher.appearance, Appearance::default(), "appearance");
        assert_eq!(launcher.close, CloseBehaviour::default(), "close");
        assert_eq!(
            launcher.language, "de-de",
            "the rest of the file still loads"
        );
    }

    #[test]
    fn the_window_size_is_normal_unless_small_is_saved() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(SETTINGS_FILE);
        fs::write(&path, "[launcher]\nwindow_size = \"huge\"\n").unwrap();

        let launcher = Settings::load(&path).unwrap().unwrap().launcher;
        assert_eq!(launcher.window_size, WindowSize::Normal, "unknown value");
        assert_eq!(
            Launcher::default().window_size,
            WindowSize::Normal,
            "missing value"
        );

        let mut settings = Settings::default();
        settings.launcher.window_size = WindowSize::Small;
        settings.save(&path).unwrap();

        let launcher = Settings::load(&path).unwrap().unwrap().launcher;
        assert_eq!(launcher.window_size, WindowSize::Small, "round trip");
        let text = fs::read_to_string(&path).unwrap();
        assert!(
            text.contains("window_size = \"small\""),
            "lowercase on disk"
        );
    }

    #[test]
    fn the_log_level_is_info_in_an_old_file_and_survives_a_save() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(SETTINGS_FILE);
        fs::write(&path, "[launcher]\nlanguage = \"en-us\"\n").unwrap();

        let launcher = Settings::load(&path).unwrap().unwrap().launcher;
        assert_eq!(launcher.log_level, LogLevel::Info, "old file");
        assert_eq!(Launcher::default().log_level, LogLevel::Info, "default");

        fs::write(&path, "[launcher]\nlog_level = \"loud\"\n").unwrap();
        let launcher = Settings::load(&path).unwrap().unwrap().launcher;
        assert_eq!(launcher.log_level, LogLevel::Info, "unknown value");

        let mut settings = Settings::default();
        settings.launcher.log_level = LogLevel::Warning;
        settings.save(&path).unwrap();

        let launcher = Settings::load(&path).unwrap().unwrap().launcher;
        assert_eq!(launcher.log_level, LogLevel::Warning, "round trip");
        let text = fs::read_to_string(&path).unwrap();
        assert!(
            text.contains("log_level = \"warning\""),
            "lowercase on disk"
        );
    }

    #[test]
    fn the_install_on_show_is_none_until_one_is_saved() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(SETTINGS_FILE);
        fs::write(&path, "[launcher]\nlanguage = \"en-us\"\n").unwrap();

        let launcher = Settings::load(&path).unwrap().unwrap().launcher;
        assert_eq!(launcher.install, None, "missing value");

        let mut settings = Settings::default();
        settings.launcher.install = Some(InstallId("global-2".to_owned()));
        settings.save(&path).unwrap();

        let launcher = Settings::load(&path).unwrap().unwrap().launcher;
        assert_eq!(
            launcher.install,
            Some(InstallId("global-2".to_owned())),
            "round trip"
        );
    }

    #[test]
    fn only_a_file_that_wont_parse_is_moved_aside() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(SETTINGS_FILE);
        fs::write(&path, "[launcher\n").unwrap();
        let parse = Settings::load(&path).unwrap_err();
        let io = SettingsError::Io {
            path,
            source: io::Error::from(io::ErrorKind::PermissionDenied),
        };

        assert_eq!(
            broken_file_backup(&parse, 1_700_000_000),
            Some(dir.path().join("compass.toml.broken-1700000000")),
            "a parse error keeps the file under a timestamped name"
        );
        assert_eq!(
            broken_file_backup(&io, 1_700_000_000),
            None,
            "an I/O error leaves it alone"
        );
    }

    #[test]
    fn a_failed_rename_leaves_no_temp_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(SETTINGS_FILE);
        fs::create_dir(&path).unwrap();
        fs::write(path.join("inside"), "").unwrap();

        let saved = Settings::default().save(&path);

        assert!(saved.is_err(), "can't rename a file over a folder");
        assert!(
            !dir.path().join("compass.toml.tmp").exists(),
            "the temp file is removed"
        );
    }

    #[test]
    fn a_missing_file_is_none_and_an_empty_one_is_the_defaults() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(SETTINGS_FILE);

        let missing = Settings::load(&path).unwrap();
        fs::write(&path, "").unwrap();
        let empty = Settings::load(&path).unwrap().expect("an empty file loads");
        // Each default draws its own admin token.
        let defaults = Settings {
            server: ServerSettings {
                admin_token: empty.server.admin_token.clone(),
                ..ServerSettings::default()
            },
            ..Settings::default()
        };

        assert_eq!(missing, None, "no file is the first start");
        assert_eq!(empty, defaults, "an empty file is all defaults");
    }

    #[test]
    fn a_file_without_the_server_table_keeps_one_admin_token_across_loads() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(SETTINGS_FILE);
        fs::write(&path, "[launcher]\nlanguage = \"ja-jp\"\n").unwrap();

        let first = Settings::load(&path).unwrap().unwrap();
        let second = Settings::load(&path).unwrap().unwrap();

        assert_eq!(first.server.admin_token, second.server.admin_token);
        assert_eq!(second.launcher.language, "ja-jp", "the rest kept");
    }

    #[test]
    fn a_broken_file_is_an_error_naming_the_path() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(SETTINGS_FILE);
        fs::write(&path, "[launcher\n").unwrap();

        let error = Settings::load(&path).unwrap_err();

        assert!(
            matches!(error, SettingsError::Parse { .. }),
            "parse error, got {error}"
        );
        assert!(
            error.to_string().contains(SETTINGS_FILE),
            "names the file: {error}"
        );
    }

    #[test]
    fn the_app_shells_string_values_load_as_typed_fields() {
        let text = r#"
            [[installs]]
            id = "cn-1"
            region = "cn"
            server_mode = "local"

            [[installs]]
            id = "bilibili-1"
            region = "bilibili"
            server_mode = "hosted"
        "#;

        let installs = toml::from_str::<Settings>(text).unwrap().installs;

        assert_eq!(installs[0].region, Lenient::Known(Region::Cn), "region");
        assert_eq!(
            installs[0].server_mode,
            Lenient::Known(ServerMode::LocalServer),
            "the shell's `local` is the local server"
        );
        assert_eq!(
            installs[1].region,
            Lenient::Known(Region::Bilibili),
            "region"
        );
        assert_eq!(
            installs[1].server_mode,
            Lenient::Known(ServerMode::Hosted),
            "mode"
        );
        assert_eq!(
            installs[1].linux,
            Lenient::default(),
            "missing table is the default"
        );
    }

    #[test]
    fn values_this_version_cant_read_survive_a_load_and_save() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(SETTINGS_FILE);
        let text = r#"
            [[installs]]
            id = "a"
            name = "Main"
            region = "atlantis"
            server_mode = "lan_party"
            voice_packs = ["en-us", "klingon"]

            [installs.linux]
            runner = { flatpak = "org.winehq.Wine" }
        "#;
        fs::write(&path, text).unwrap();

        let loaded = Settings::load(&path).unwrap().unwrap();
        loaded.save(&path).unwrap();
        let saved: toml::Table = fs::read_to_string(&path).unwrap().parse().unwrap();
        let install = &saved["installs"][0];

        assert_eq!(
            loaded.installs[0].name, "Main",
            "the rest of the install loads"
        );
        assert_eq!(loaded.installs[0].region.known(), None, "unknown region");
        assert_eq!(install["region"].as_str(), Some("atlantis"), "region kept");
        assert_eq!(
            install["server_mode"].as_str(),
            Some("lan_party"),
            "mode kept"
        );
        assert_eq!(
            install["voice_packs"][1].as_str(),
            Some("klingon"),
            "voice packs kept"
        );
        assert_eq!(
            install["linux"]["runner"]["flatpak"].as_str(),
            Some("org.winehq.Wine"),
            "linux options kept"
        );
    }

    #[test]
    fn keys_a_newer_version_added_to_linux_wrappers_and_mods_survive() {
        let text = r#"
            [[installs]]
            id = "a"

            [installs.linux]
            runner = { downloaded = "GE-Proton10-26" }
            vkbasalt = true

            [installs.linux.wrappers]
            gamemode = true
            obs_capture = true

            [installs.mods]
            ban_risk_accepted = true
            profile = "pvp"
        "#;

        let loaded: Settings = toml::from_str(text).unwrap();
        let saved: toml::Table = toml::to_string(&loaded).unwrap().parse().unwrap();
        let install = &saved["installs"][0];

        assert!(
            loaded.installs[0].linux.known().is_some(),
            "linux still typed"
        );
        assert_eq!(
            install["linux"]["vkbasalt"].as_bool(),
            Some(true),
            "linux key"
        );
        assert_eq!(
            install["linux"]["wrappers"]["obs_capture"].as_bool(),
            Some(true),
            "wrappers key"
        );
        assert_eq!(install["mods"]["profile"].as_str(), Some("pvp"), "mods key");
    }

    #[test]
    fn the_network_table_is_optional_and_a_newer_one_survives_a_save() {
        let missing: Settings = toml::from_str("[launcher]\n").unwrap();
        assert_eq!(missing.network, Lenient::default(), "no table");

        let text = r#"
            [network]
            method = "frp"
            frps_address = "frps.example.org"
            relay = "eu"
        "#;
        let loaded: Settings = toml::from_str(text).unwrap();
        let network = loaded.network.known().expect("typed");
        assert_eq!(network.method, crate::network::Method::Frp, "method");
        let saved: toml::Table = toml::to_string(&loaded).unwrap().parse().unwrap();
        assert_eq!(saved["network"]["relay"].as_str(), Some("eu"), "new key");

        let newer: Settings = toml::from_str("[network]\nmethod = \"pcp\"\n").unwrap();
        assert_eq!(newer.network.known(), None, "unknown method");
        let saved: toml::Table = toml::to_string(&newer).unwrap().parse().unwrap();
        assert_eq!(saved["network"]["method"].as_str(), Some("pcp"), "kept");
    }

    #[test]
    fn an_unknown_voice_pack_keeps_the_known_ones() {
        let text = r#"
            [[installs]]
            id = "a"
            voice_packs = ["ja-jp", "klingon"]
        "#;

        let loaded: Settings = toml::from_str(text).unwrap();
        let packs = &loaded.installs[0].voice_packs;

        assert_eq!(packs[0], Lenient::Known(VoicePack::Japanese), "known");
        assert_eq!(packs[1].known(), None, "unknown");
    }

    #[test]
    fn a_missing_region_is_global_and_an_empty_one_is_kept() {
        let text = r#"
            [[installs]]
            id = "a"

            [[installs]]
            id = "b"
            region = ""
        "#;

        let installs = toml::from_str::<Settings>(text).unwrap().installs;

        assert_eq!(
            installs[0].region,
            Lenient::Known(Region::Global),
            "missing"
        );
        assert_eq!(
            installs[1].region.known(),
            None,
            "the shell's empty default"
        );
    }

    #[test]
    fn a_missing_shown_region_loads_as_unknown_and_a_saved_one_as_known() {
        let missing = toml::from_str::<Settings>("[launcher]\n").unwrap();
        let saved = toml::from_str::<Settings>("[launcher]\nregion = \"cn\"\n").unwrap();

        assert_eq!(missing.launcher.region.known(), None, "missing");
        assert_eq!(saved.launcher.region, Lenient::Known(Region::Cn), "saved");
        assert_eq!(
            Launcher::default().region,
            Lenient::Known(Region::Global),
            "first start"
        );
    }

    #[test]
    fn an_unsaved_shown_region_stays_out_of_the_file_and_reloads_unsaved() {
        let fresh = toml::from_str::<Settings>("[launcher]\n").unwrap();
        let text = toml::to_string(&fresh).unwrap();
        let saved: toml::Table = text.parse().unwrap();
        let reloaded = toml::from_str::<Settings>(&text).unwrap();

        assert!(saved["launcher"].get("region").is_none(), "{text}");
        assert_eq!(reloaded.launcher.region.known(), None, "still unsaved");
    }

    #[test]
    fn the_server_table_is_optional_and_survives_a_save() {
        let missing: Settings = toml::from_str("[launcher]\n").unwrap();
        assert_eq!(
            missing.server.http_port,
            ServerSettings::default().http_port,
            "no table"
        );

        let loaded: Settings = toml::from_str("[server]\nhttp_port = 8080\n").unwrap();
        assert_eq!(loaded.server.http_port, 8080, "loaded");
        let saved: Settings = toml::from_str(&toml::to_string(&loaded).unwrap()).unwrap();
        assert_eq!(saved.server, loaded.server, "saved");
    }

    #[test]
    fn server_of_reads_the_install_or_the_launchers_own_for_none() {
        let id = InstallId("global-1".to_owned());
        let mut settings = Settings::default();
        settings.server.http_port = 1;
        settings
            .installs
            .push(Install { id: id.clone(), ..Install::default() });
        settings.installs[0].server.http_port = 2;

        let port = |settings: &Settings, install| {
            settings.server_of(install).map(|server| server.http_port)
        };
        assert_eq!(port(&settings, None), Some(1), "launcher");
        assert_eq!(port(&settings, Some(&id)), Some(2), "install");
        let gone = InstallId("global-2".to_owned());
        assert_eq!(port(&settings, Some(&gone)), None, "removed install");

        settings.server_of_mut(None).expect("launcher").http_port = 3;
        settings
            .server_of_mut(Some(&id))
            .expect("install")
            .http_port = 4;
        assert_eq!(settings.server.http_port, 3, "launcher, saved");
        assert_eq!(settings.installs[0].server.http_port, 4, "install, saved");
        assert!(
            settings.server_of_mut(Some(&gone)).is_none(),
            "removed install, mutably"
        );
    }
}
