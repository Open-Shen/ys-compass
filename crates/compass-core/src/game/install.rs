use std::collections::HashSet;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::Deserialize;

use super::voice::{audio_lang_text, parse_audio_lang};
use super::{GameError, Version, VoicePack, config_ini};
use crate::hyp::Region;

const CONFIG_INI: &str = "config.ini";
const GAME_VERSION: &str = "game_version";
const STAGED_PRELOAD: &str = ".patching/compass_preload";
const SDK_PKG_VERSION: &str = "sdk_pkg_version";
const AUDIO_LANG: &str = "audio_lang_14";
const AUDIO_ASSETS: &str = "StreamingAssets/AudioAssets";

/// Present while a patch runs, so a failed one reads as an unknown version.
const PATCHING_MARKER: &str = ".compass_patching";

/// Files in no Sophon manifest that a repair keeps: Compass's, and the editor's version list.
const KEPT_FILES: [&str; 3] = [CONFIG_INI, "config.toml", "beyond_pkg_version"];

/// Folders in no Sophon manifest: screenshots, and the editor the official launcher installs.
const KEPT_FOLDERS: [&str; 2] = ["ScreenShot", "BeyondAssets"];

/// Where fischl stages its jobs, under the game folder.
const STAGING_FOLDERS: [&str; 3] = [".downloading", ".patching", ".repairing"];

/// The game's hot-update data and `audio_lang_14`, under the data folder.
const PERSISTENT: &str = "Persistent";

/// The blobs a finished preload left in `.patching`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StagedPreload {
    pub tag: Version,
    pub from: Version,
    /// The `matching_field` of each manifest the preload covered.
    pub categories: Vec<String>,
}

/// A game folder and its region; `check` it before a job writes into it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Install {
    folder: PathBuf,
    region: Region,
}

#[derive(Deserialize)]
struct SdkFile {
    #[serde(rename = "remoteName")]
    remote_name: String,
}

impl Install {
    /// Opens an existing install, reading its region from the executable and `config.ini`.
    pub fn open(folder: &Path) -> Result<Self, GameError> {
        let folder = canonical_folder(folder)?;
        let region = detect_region(&folder)?;

        Ok(Self { folder, region })
    }

    /// Opens a folder for a fresh install of `region`, creating it when missing.
    pub fn prepare(folder: &Path, region: Region) -> Result<Self, GameError> {
        fs::create_dir_all(folder)?;

        Ok(Self { folder: canonical_folder(folder)?, region })
    }

    /// Checks the folder is still a safe game folder; run before every job but install.
    pub fn check(&self) -> Result<(), GameError> {
        self.check_target()?;
        if !self.executable().is_file() || !self.data_dir().is_dir() {
            return Err(GameError::NotAGameFolder(self.folder.clone()));
        }

        Ok(())
    }

    /// Checks the folder is safe to write into, game or not.
    pub fn check_target(&self) -> Result<(), GameError> {
        refuse_reserved(&self.folder, std::env::home_dir().as_deref())?;
        self.check_links()
    }

    pub fn folder(&self) -> &Path {
        &self.folder
    }

    pub fn region(&self) -> Region {
        self.region
    }

    pub fn executable(&self) -> PathBuf {
        self.folder.join(self.region.executable())
    }

    pub fn data_dir(&self) -> PathBuf {
        self.folder.join(self.region.data_folder())
    }

    /// The `game_version` in `config.ini`, or `None` when there's no file or no valid value.
    ///
    /// Also `None` while a patch is unfinished, so the next update repairs.
    pub fn installed_version(&self) -> Result<Option<Version>, GameError> {
        if self.folder.join(PATCHING_MARKER).try_exists()? {
            return Ok(None);
        }

        let Some(text) = read_optional(&self.folder.join(CONFIG_INI))? else {
            return Ok(None);
        };

        let Some(value) = config_ini::value(&text, GAME_VERSION) else {
            return Ok(None);
        };

        match value.parse() {
            Ok(version) => Ok(Some(version)),
            Err(error) => {
                tracing::warn!("ignoring config.ini's game_version: {error}");
                Ok(None)
            }
        }
    }

    /// Writes `game_version`, keeping every other key, seeding the region's keys when missing.
    pub fn write_version(&self, version: &Version) -> Result<(), GameError> {
        let path = self.folder.join(CONFIG_INI);
        let mut text = read_optional(&path)?.unwrap_or_default();
        for (key, value) in channel_keys(self.region) {
            if config_ini::value(&text, key).is_none() {
                text = config_ini::with_value(&text, key, value);
            }
        }

        text = config_ini::with_value(&text, GAME_VERSION, &version.to_string());

        write_replacing(&path, &text)
    }

    /// Packs `audio_lang_14` names, plus any whose voice folder is on disk.
    ///
    /// The folders count so a repair never prunes a pack the list forgot.
    pub fn voice_packs(&self) -> Result<Vec<VoicePack>, GameError> {
        let text = read_optional(&self.audio_lang_path())?;
        let mut packs = text.map_or_default(|text| parse_audio_lang(&text));

        let audio = self.data_dir().join(AUDIO_ASSETS);
        for pack in VoicePack::ALL {
            if !packs.contains(&pack) && holds_entries(&audio.join(pack.folder_name())) {
                packs.push(pack);
            }
        }

        Ok(packs)
    }

    pub fn write_voice_packs(&self, packs: &[VoicePack]) -> Result<(), GameError> {
        let path = self.audio_lang_path();
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }

        write_replacing(&path, &audio_lang_text(packs))
    }

    fn audio_lang_path(&self) -> PathBuf {
        self.data_dir().join(PERSISTENT).join(AUDIO_LANG)
    }

    /// What a finished preload staged in `.patching`, if anything.
    pub fn staged_preload(&self) -> Option<StagedPreload> {
        let text = fs::read_to_string(self.folder.join(STAGED_PRELOAD)).ok()?;
        let mut lines = text.lines().map(str::trim);
        let tag = lines.next()?.parse().ok()?;
        let from = lines.next()?.parse().ok()?;
        let categories = lines
            .filter(|line| !line.is_empty())
            .map(str::to_owned)
            .collect();

        Some(StagedPreload { tag, from, categories })
    }

    /// Writes the target and source versions, then one category per line.
    pub(crate) fn write_staged_preload(&self, staged: &StagedPreload) -> io::Result<()> {
        let path = self.folder.join(STAGED_PRELOAD);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }

        let mut text = format!("{}\n{}\n", staged.tag, staged.from);
        for category in &staged.categories {
            text.push_str(category);
            text.push('\n');
        }

        fs::write(path, text)
    }

    pub(crate) fn mark_patching(&self) -> io::Result<()> {
        fs::write(self.folder.join(PATCHING_MARKER), b"")
    }

    pub(crate) fn clear_patching_mark(&self) -> io::Result<()> {
        match fs::remove_file(self.folder.join(PATCHING_MARKER)) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
            _ => Ok(()),
        }
    }

    /// Relative paths a repair keeps besides the manifests' files, with the caller's `extras`.
    pub fn keep_files(&self, extras: &[String]) -> Result<HashSet<String>, GameError> {
        let mut keep: HashSet<String> = KEPT_FILES.iter().map(|&file| file.to_owned()).collect();
        keep.extend(extras.iter().map(|extra| relative_key(extra)));

        let persistent = format!("{}/{PERSISTENT}", self.region.data_folder());
        for folder in KEPT_FOLDERS.into_iter().chain([persistent.as_str()]) {
            walk_files(
                &self.folder,
                &self.folder.join(folder),
                &mut |relative, _| {
                    keep.insert(relative);
                },
            )?;
        }

        if let Some(list) = read_optional(&self.folder.join(SDK_PKG_VERSION))? {
            keep.insert(SDK_PKG_VERSION.to_owned());
            for line in list.lines().filter(|line| !line.trim().is_empty()) {
                match serde_json::from_str::<SdkFile>(line) {
                    Ok(file) => _ = keep.insert(relative_key(&file.remote_name)),
                    Err(error) => tracing::warn!("skipping an sdk_pkg_version line: {error}"),
                }
            }
        }

        Ok(keep)
    }

    /// Bytes the game's files take, links not followed.
    ///
    /// Skips fischl's staging and the folders no manifest holds.
    pub(crate) fn size_on_disk(&self) -> Result<u64, GameError> {
        let mut total: u64 = 0;
        walk_files(&self.folder, &self.folder, &mut |relative, size| {
            let top = relative.split('/').next().unwrap_or_default();
            if !STAGING_FOLDERS.contains(&top) && !KEPT_FOLDERS.contains(&top) {
                total = total.saturating_add(size);
            }
        })?;

        Ok(total)
    }

    /// Refuses any link under the folder: fischl writes through them, and a prune deletes them.
    fn check_links(&self) -> Result<(), GameError> {
        match first_link(&self.folder)? {
            Some(link) => Err(GameError::Link(link)),
            None => Ok(()),
        }
    }
}

fn canonical_folder(folder: &Path) -> Result<PathBuf, GameError> {
    let folder = fs::canonicalize(folder)?;
    refuse_reserved(&folder, std::env::home_dir().as_deref())?;

    Ok(folder)
}

fn refuse_reserved(folder: &Path, home: Option<&Path>) -> Result<(), GameError> {
    let home = home.and_then(|home| fs::canonicalize(home).ok());
    if folder.parent().is_none() || home.is_some_and(|home| home.starts_with(folder)) {
        return Err(GameError::RefusedFolder(folder.to_path_buf()));
    }

    Ok(())
}

fn detect_region(folder: &Path) -> Result<Region, GameError> {
    let holds = |region: Region| {
        folder.join(region.executable()).is_file() && folder.join(region.data_folder()).is_dir()
    };

    if holds(Region::Global) {
        return Ok(Region::Global);
    }

    if !holds(Region::Cn) {
        return Err(GameError::NotAGameFolder(folder.to_path_buf()));
    }

    let text = read_optional(&folder.join(CONFIG_INI))?.unwrap_or_default();
    let bilibili = config_ini::value(&text, "cps") == Some("bilibili")
        || config_ini::value(&text, "channel") == Some("14");

    Ok(if bilibili {
        Region::Bilibili
    } else {
        Region::Cn
    })
}

/// `channel`, `cps` and `sub_channel` as the official launcher writes them.
const fn channel_keys(region: Region) -> [(&'static str, &'static str); 3] {
    match region {
        Region::Global => [("channel", "1"), ("cps", "hoyoverse"), ("sub_channel", "0")],
        Region::Cn => [("channel", "1"), ("cps", "mihoyo"), ("sub_channel", "1")],
        Region::Bilibili => [("channel", "14"), ("cps", "bilibili"), ("sub_channel", "0")],
    }
}

fn read_optional(path: &Path) -> Result<Option<String>, GameError> {
    match fs::read_to_string(path) {
        Ok(text) => Ok(Some(text)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error.into()),
    }
}

/// Writes through a temporary file, so a crash never leaves `path` half written.
fn write_replacing(path: &Path, text: &str) -> Result<(), GameError> {
    let temporary = path.with_extension("compass-tmp");
    fs::write(&temporary, text)?;
    fs::rename(&temporary, path)?;

    Ok(())
}

fn holds_entries(dir: &Path) -> bool {
    fs::read_dir(dir).is_ok_and(|mut entries| entries.next().is_some())
}

/// `.\mods\a.txt` and `/mods/a.txt` both become `mods/a.txt`, the form the keep set holds.
fn relative_key(path: &str) -> String {
    let path = path.replace('\\', "/");
    let mut rest = path.as_str();
    while let Some(next) = rest.strip_prefix("./").or_else(|| rest.strip_prefix('/')) {
        rest = next;
    }

    rest.to_owned()
}

/// The first link under `dir`, links not followed; a missing `dir` holds none.
fn first_link(dir: &Path) -> Result<Option<PathBuf>, GameError> {
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error.into()),
    };

    for entry in entries {
        let entry = entry?;
        let kind = entry.file_type()?;
        if kind.is_symlink() {
            return Ok(Some(entry.path()));
        }

        if kind.is_dir()
            && let Some(link) = first_link(&entry.path())?
        {
            return Ok(Some(link));
        }
    }

    Ok(None)
}

/// Calls `found` with each file's `/`-joined path relative to `root` and its size.
fn walk_files(
    root: &Path,
    dir: &Path,
    found: &mut dyn FnMut(String, u64),
) -> Result<(), GameError> {
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error.into()),
    };

    for entry in entries {
        let entry = entry?;
        let kind = entry.file_type()?;
        if kind.is_dir() {
            walk_files(root, &entry.path(), found)?;
        } else if kind.is_file()
            && let Ok(relative) = entry.path().strip_prefix(root)
        {
            let parts: Vec<_> = relative.iter().map(|part| part.to_string_lossy()).collect();
            found(parts.join("/"), entry.metadata()?.len());
        }
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn game_folder(region: Region) -> tempfile::TempDir {
        let dir = tempfile::tempdir().expect("temp dir");
        fs::write(dir.path().join(region.executable()), b"").expect("exe");
        fs::create_dir_all(dir.path().join(region.data_folder()).join("Plugins")).expect("data");
        dir
    }

    fn version(text: &str) -> Version {
        text.parse().expect("test versions are well formed")
    }

    #[test]
    fn a_folder_with_the_executable_and_data_folder_opens_as_its_region() {
        let dir = game_folder(Region::Global);
        let install = Install::open(dir.path()).expect("opens");
        assert_eq!(install.region(), Region::Global, "region");
    }

    #[test]
    fn a_folder_without_the_data_folder_is_refused() {
        let dir = tempfile::tempdir().expect("temp dir");
        fs::write(dir.path().join("GenshinImpact.exe"), b"").expect("exe");
        let error = Install::open(dir.path()).err();
        assert!(
            matches!(error, Some(GameError::NotAGameFolder(_))),
            "{error:?}"
        );
    }

    #[test]
    fn cn_and_bilibili_are_told_apart_by_config_ini() {
        let dir = game_folder(Region::Cn);
        fs::write(
            dir.path().join(CONFIG_INI),
            "[General]\r\nchannel=1\r\ncps=mihoyo\r\n",
        )
        .expect("ini");
        assert_eq!(
            Install::open(dir.path())
                .map(|install| install.region())
                .ok(),
            Some(Region::Cn)
        );

        fs::write(
            dir.path().join(CONFIG_INI),
            "[General]\r\nchannel=14\r\ncps=bilibili\r\n",
        )
        .expect("ini");
        let region = Install::open(dir.path())
            .map(|install| install.region())
            .ok();
        assert_eq!(region, Some(Region::Bilibili), "bilibili");
    }

    #[test]
    fn the_drive_root_and_the_home_folder_are_refused() {
        assert!(matches!(
            refuse_reserved(Path::new("/"), None),
            Err(GameError::RefusedFolder(_))
        ));

        let home = tempfile::tempdir().expect("temp dir");
        let refused = refuse_reserved(home.path(), Some(home.path()));
        assert!(
            matches!(refused, Err(GameError::RefusedFolder(_))),
            "{refused:?}"
        );
        assert!(
            refuse_reserved(&home.path().join("games"), Some(home.path())).is_ok(),
            "child"
        );
    }

    #[test]
    fn a_folder_holding_the_home_folder_is_refused() {
        let root = tempfile::tempdir().expect("temp dir");
        let root = fs::canonicalize(root.path()).expect("canonical");
        let home = root.join("users/kobe");
        fs::create_dir_all(&home).expect("home");
        let refused = refuse_reserved(&root.join("users"), Some(&home));
        assert!(
            matches!(refused, Err(GameError::RefusedFolder(_))),
            "{refused:?}"
        );
    }

    #[cfg(unix)]
    #[test]
    fn an_outside_link_still_opens_but_check_refuses_it() {
        use std::os::unix::fs::symlink;

        let outside = tempfile::tempdir().expect("temp dir");
        let dir = game_folder(Region::Global);
        symlink(outside.path(), dir.path().join("gi-dlss")).expect("link");
        let install = Install::open(dir.path()).expect("an outside link still opens");
        let refused = install.check();
        assert!(matches!(refused, Err(GameError::Link(_))), "{refused:?}");
    }

    #[cfg(unix)]
    #[test]
    fn check_refuses_a_link_nested_deep_or_pointing_inside() {
        use std::os::unix::fs::symlink;

        let deep = game_folder(Region::Global);
        let audio = deep
            .path()
            .join("GenshinImpact_Data/StreamingAssets/AudioAssets");
        fs::create_dir_all(&audio).expect("audio");
        symlink(deep.path().join("GenshinImpact.exe"), audio.join("x")).expect("link");
        let refused = Install::open(deep.path()).expect("opens").check();
        assert!(
            matches!(refused, Err(GameError::Link(_))),
            "deep: {refused:?}"
        );

        let inner = game_folder(Region::Global);
        fs::write(inner.path().join("real.dll"), b"").expect("target");
        symlink(
            inner.path().join("real.dll"),
            inner.path().join("alias.dll"),
        )
        .expect("link");
        let refused = Install::open(inner.path()).expect("opens").check();
        assert!(
            matches!(refused, Err(GameError::Link(_))),
            "inner: {refused:?}"
        );
    }

    #[test]
    fn the_version_round_trips_and_keeps_keys_compass_doesnt_own() {
        let dir = game_folder(Region::Global);
        let original = "\u{feff}[General]\r\nchannel=1\r\ncps=hoyoverse\r\ngame_version=7.1.0\r\nsub_channel=0\r\n";
        fs::write(dir.path().join(CONFIG_INI), original).expect("ini");
        let install = Install::open(dir.path()).expect("opens");
        assert_eq!(
            install.installed_version().ok().flatten(),
            Some(version("7.1.0")),
            "read"
        );

        install.write_version(&version("7.2.0")).expect("writes");
        let written = fs::read_to_string(dir.path().join(CONFIG_INI)).expect("ini");
        assert_eq!(
            written,
            original.replace("7.1.0", "7.2.0"),
            "only the version changed"
        );
    }

    #[test]
    fn a_fresh_bilibili_install_seeds_its_channel_so_it_reads_back() {
        let dir = tempfile::tempdir().expect("temp dir");
        let install = Install::prepare(&dir.path().join("game"), Region::Bilibili).expect("ok");
        assert_eq!(
            install.installed_version().ok().flatten(),
            None,
            "no config.ini yet"
        );

        install.write_version(&version("7.2.0")).expect("writes");
        fs::write(install.executable(), b"").expect("exe");
        fs::create_dir_all(install.data_dir()).expect("data");
        let reopened = Install::open(install.folder()).expect("opens");
        assert_eq!(reopened.region(), Region::Bilibili, "region reads back");
        assert_eq!(
            reopened.installed_version().ok().flatten(),
            Some(version("7.2.0"))
        );
    }

    #[test]
    fn voice_packs_round_trip_through_audio_lang_14() {
        let dir = game_folder(Region::Global);
        let install = Install::open(dir.path()).expect("opens");
        assert_eq!(
            install.voice_packs().ok(),
            Some(Vec::new()),
            "no file means no packs"
        );

        install
            .write_voice_packs(&[VoicePack::Korean, VoicePack::Chinese])
            .expect("writes");
        let packs = install.voice_packs().ok();
        assert_eq!(
            packs,
            Some(vec![VoicePack::Korean, VoicePack::Chinese]),
            "read back"
        );
    }

    #[test]
    fn a_voice_folder_on_disk_counts_even_when_audio_lang_14_forgot_it() {
        let dir = game_folder(Region::Global);
        let english = dir
            .path()
            .join("GenshinImpact_Data/StreamingAssets/AudioAssets/English(US)");
        fs::create_dir_all(&english).expect("voice folder");
        fs::write(english.join("1001.pck"), b"").expect("voice file");
        let install = Install::open(dir.path()).expect("opens");
        assert_eq!(
            install.voice_packs().ok(),
            Some(vec![VoicePack::EnglishUs]),
            "found on disk"
        );
    }

    #[test]
    fn an_empty_voice_folder_doesnt_count() {
        let dir = game_folder(Region::Global);
        let japanese = dir
            .path()
            .join("GenshinImpact_Data/StreamingAssets/AudioAssets/Japanese");
        fs::create_dir_all(japanese).expect("voice folder");
        let install = Install::open(dir.path()).expect("opens");
        assert_eq!(install.voice_packs().ok(), Some(Vec::new()), "empty folder");
    }

    #[test]
    fn a_half_finished_patch_hides_the_version_and_isnt_kept() {
        let dir = game_folder(Region::Global);
        let install = Install::open(dir.path()).expect("opens");
        install.write_version(&version("7.1.0")).expect("writes");
        install.mark_patching().expect("marks");
        assert_eq!(
            install.installed_version().ok(),
            Some(None),
            "unknown mid-patch"
        );
        let keep = install.keep_files(&[]).expect("walks");
        assert!(!keep.contains(PATCHING_MARKER), "{keep:?}");

        install.clear_patching_mark().expect("clears");
        assert_eq!(
            install.installed_version().ok().flatten(),
            Some(version("7.1.0")),
            "known again"
        );
    }

    #[test]
    fn keep_files_normalises_backslashes_and_leading_dots() {
        let dir = game_folder(Region::Global);
        fs::write(
            dir.path().join(SDK_PKG_VERSION),
            "{\"remoteName\": \"./PCGameSDK.dll\"}\r\n",
        )
        .expect("sdk list");
        let install = Install::open(dir.path()).expect("opens");
        let keep = install
            .keep_files(&[r"mods\a.txt".to_owned()])
            .expect("walks");
        assert!(keep.contains("mods/a.txt"), "{keep:?}");
        assert!(keep.contains("PCGameSDK.dll"), "{keep:?}");
    }

    #[test]
    fn keep_files_holds_everything_outside_the_manifests_a_repair_must_not_prune() {
        let dir = game_folder(Region::Global);
        let shots = dir.path().join("ScreenShot/2026");
        fs::create_dir_all(&shots).expect("shots");
        fs::write(shots.join("a.png"), b"").expect("shot");
        fs::write(dir.path().join("ScreenShot/b.png"), b"").expect("shot");
        fs::create_dir_all(dir.path().join("BeyondAssets/Editor")).expect("editor");
        fs::write(dir.path().join("BeyondAssets/Editor/Beyond.exe"), b"").expect("editor");
        let persistent = dir.path().join("GenshinImpact_Data/Persistent");
        fs::create_dir_all(&persistent).expect("persistent");
        fs::write(persistent.join("audio_lang_14"), b"Chinese\r\n").expect("audio");
        fs::write(
            dir.path().join(SDK_PKG_VERSION),
            "{\"remoteName\": \"PCGameSDK.dll\", \"md5\": \"x\", \"fileSize\": 1}\r\n",
        )
        .expect("sdk list");

        let install = Install::open(dir.path()).expect("opens");
        let keep = install
            .keep_files(&["mods/note.txt".to_owned()])
            .expect("walks");
        for path in [
            "config.ini",
            "config.toml",
            "ScreenShot/2026/a.png",
            "ScreenShot/b.png",
            "BeyondAssets/Editor/Beyond.exe",
            "beyond_pkg_version",
            "GenshinImpact_Data/Persistent/audio_lang_14",
            "sdk_pkg_version",
            "PCGameSDK.dll",
            "mods/note.txt",
        ] {
            assert!(keep.contains(path), "{path} should be kept: {keep:?}");
        }
    }

    #[test]
    fn a_staged_preload_reads_back_its_versions_and_categories() {
        let dir = game_folder(Region::Global);
        let install = Install::open(dir.path()).expect("opens");
        assert_eq!(install.staged_preload(), None, "nothing staged");

        let staged = StagedPreload {
            tag: version("7.3.0"),
            from: version("7.2.0"),
            categories: vec!["game".to_owned(), "en-us".to_owned()],
        };
        install.write_staged_preload(&staged).expect("writes");
        assert_eq!(install.staged_preload(), Some(staged), "staged");
    }
}
