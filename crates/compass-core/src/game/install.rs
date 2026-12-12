use std::collections::{BTreeMap, HashSet};
use std::fs::{self, FileType};
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};
use std::time::SystemTime;

use open_shen_install::{detect, paths};

use super::voice::{audio_lang_text, parse_audio_lang};
use super::{GameError, Version, VoicePack, config_ini};
use crate::hyp::Region;

const CONFIG_INI: &str = "config.ini";
/// What `write_replacing` leaves behind if it dies before the rename.
const CONFIG_INI_TEMPORARY: &str = "config.compass-tmp";
const GAME_VERSION: &str = "game_version";
const STAGED_PRELOAD: &str = ".patching/compass_preload";
const AUDIO_LANG: &str = "audio_lang_14";
const AUDIO_ASSETS: &str = "StreamingAssets/AudioAssets";

/// Present while a job writes game files, so a failed one reads as an unknown version.
const PATCHING_MARKER: &str = ".compass_patching";

/// Folders in no Sophon manifest: screenshots, and the editor the official launcher installs.
const UNLISTED_FOLDERS: [&str; 2] = ["ScreenShot", "BeyondAssets"];

/// Where fischl stages its jobs, under the game folder.
const STAGING_FOLDERS: [&str; 3] = [".downloading", ".patching", ".repairing"];

/// fischl's mark of a finished preload, whose `.patching` stays until the update.
const FINISHED_PRELOAD: &str = ".patching/.preload";

/// The game's hot-update data and `audio_lang_14`, under the data folder.
const PERSISTENT: &str = "Persistent";

/// Ends the names of the game's file lists, like `Audio_English(US)_pkg_version`.
const PKG_VERSION: &str = "pkg_version";

const SCAN_CHUNK_BYTES: u64 = 1 << 20;

/// Longer than any release tag, so a tag one read cuts in two is whole in the next.
const TAG_OVERLAP_BYTES: usize = 64;

/// What each executable's last scan found, so one with no tag isn't reread on every lookup.
static SCANNED: Mutex<BTreeMap<PathBuf, (ExecutableStamp, Option<Version>)>> =
    Mutex::new(BTreeMap::new());

/// An executable's size and mtime, which any update or swap of it changes.
#[derive(Clone, Copy, PartialEq, Eq)]
struct ExecutableStamp {
    size: u64,
    modified: SystemTime,
}

/// The top-level entries of a folder, the game's own apart from everything else.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Entries {
    pub game: Vec<PathBuf>,
    pub other: Vec<PathBuf>,
}

/// A patch from `from` to `tag`, and the manifests a preload or an update finished for it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PatchRecord {
    pub tag: Version,
    pub from: Version,
    /// The `manifest.id` of each, which changes when a manifest is republished.
    pub manifests: Vec<String>,
}

/// A game folder and its region.
///
/// `check` it before a job writes into it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Install {
    folder: PathBuf,
    region: Region,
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

    /// Checks the folder is still a safe game folder, returning the links a job writes through.
    ///
    /// Runs before every job but install.
    pub fn check(&self) -> Result<Vec<PathBuf>, GameError> {
        let links = self.check_target()?;
        self.check_game()?;

        Ok(links)
    }

    /// Checks the folder is safe to write into, game or not, returning the links it follows.
    pub fn check_target(&self) -> Result<Vec<PathBuf>, GameError> {
        refuse_reserved(&self.folder, std::env::home_dir().as_deref())?;
        let links = self.followed_links()?;
        self.check_writable()?;

        Ok(links)
    }

    /// Checks the folder is safe for a fresh install: writable, and holding only the game's files.
    pub fn check_fresh(&self) -> Result<Vec<PathBuf>, GameError> {
        let links = self.check_target()?;
        if !split_entries(&self.folder, self.region)?.other.is_empty() {
            return Err(GameError::NotEmpty(self.folder.clone()));
        }

        Ok(links)
    }

    /// Checks the folder is a game folder delete may empty.
    ///
    /// Skips the links: delete removes a link, never what it points at.
    pub fn check_deletable(&self) -> Result<(), GameError> {
        refuse_reserved(&self.folder, std::env::home_dir().as_deref())?;
        self.check_writable()?;
        self.check_game()
    }

    fn check_game(&self) -> Result<(), GameError> {
        if !self.executable().is_file() || !self.data_dir().is_dir() {
            return Err(GameError::NotAGameFolder(self.folder.clone()));
        }

        Ok(())
    }

    /// The links under the game's own entries a job writes through, once each is checked safe.
    pub fn followed_links(&self) -> Result<Vec<PathBuf>, GameError> {
        followed_links(&self.folder, self.region, std::env::home_dir().as_deref())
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

    /// The `game_version` in `config.ini`, or else the executable's, written back to it.
    ///
    /// `None` while a job is unfinished, so the next update repairs.
    pub fn installed_version(&self) -> Result<Option<Version>, GameError> {
        if let Some(version) = self.finished_version()? {
            return Ok(Some(version));
        }

        if self.holds_unfinished_job() {
            return Ok(None);
        }

        Ok(self.executable_version())
    }

    /// The `game_version` in `config.ini`, or `None` while a job is unfinished.
    pub(crate) fn finished_version(&self) -> Result<Option<Version>, GameError> {
        if self.folder.join(PATCHING_MARKER).try_exists()? {
            return Ok(None);
        }

        self.written_version()
    }

    /// The version in the executable's release tag, like `OSRELWin7.2.0`.
    fn executable_version(&self) -> Option<Version> {
        let path = self.executable();
        match self.scan_executable(&path) {
            Ok(version) => version,
            Err(error) if error.kind() == io::ErrorKind::NotFound => None,
            Err(error) => {
                tracing::warn!("couldn't read a version from {}: {error}", path.display());
                None
            }
        }
    }

    /// Scans the executable once per build of it, writing what it finds to `config.ini`.
    fn scan_executable(&self, path: &Path) -> io::Result<Option<Version>> {
        let metadata = fs::metadata(path)?;
        let stamp = ExecutableStamp {
            size: metadata.len(),
            modified: metadata.modified()?,
        };

        let remembered = SCANNED
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(path)
            .copied();
        if let Some((seen, version)) = remembered
            && seen == stamp
        {
            return Ok(version);
        }

        let file = fs::File::open(path)?;
        let version = scan_release_version(file, release_marker(self.region), SCAN_CHUNK_BYTES)?;
        if let Some(version) = version {
            let executable = self.region.executable();
            tracing::info!("config.ini had no game_version; read {version} from {executable}");
            if let Err(error) = self.write_version_only(&version) {
                tracing::warn!("couldn't write game_version: {error}");
            }
        }

        SCANNED
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(path.to_path_buf(), (stamp, version));

        Ok(version)
    }

    /// Did a job stop partway? A finished preload's `.patching` doesn't count.
    fn holds_unfinished_job(&self) -> bool {
        let preloaded = self.folder.join(FINISHED_PRELOAD).is_file();
        self.folder.join(PATCHING_MARKER).exists()
            || STAGING_FOLDERS.iter().any(|name| {
                let preload_folder = preloaded && Path::new(FINISHED_PRELOAD).starts_with(name);
                !preload_folder && self.folder.join(name).exists()
            })
    }

    /// The `game_version` in `config.ini`, even mid-patch.
    pub fn written_version(&self) -> Result<Option<Version>, GameError> {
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

    /// Writes `game_version` alone: with no `config.ini`, a Bilibili folder reads as CN.
    fn write_version_only(&self, version: &Version) -> Result<(), GameError> {
        let path = self.folder.join(CONFIG_INI);
        let text = read_optional(&path)?.unwrap_or_default();

        write_replacing(
            &path,
            &config_ini::with_value(&text, GAME_VERSION, &version.to_string()),
        )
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
    /// The folders count so a repair still fixes a pack the list forgot.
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
    pub fn staged_preload(&self) -> Option<PatchRecord> {
        read_record(&self.folder.join(STAGED_PRELOAD))
    }

    pub(crate) fn write_staged_preload(&self, staged: &PatchRecord) -> io::Result<()> {
        let path = self.folder.join(STAGED_PRELOAD);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }

        fs::write(path, record_text(staged))
    }

    /// The patch an update left unfinished, when it can pick up where it stopped.
    pub fn unfinished_patch(&self) -> Option<PatchRecord> {
        read_record(&self.folder.join(PATCHING_MARKER))
    }

    /// Marks a patch under way that the next update can pick up.
    pub(crate) fn record_patch(&self, record: &PatchRecord) -> io::Result<()> {
        fs::write(self.folder.join(PATCHING_MARKER), record_text(record))
    }

    /// Marks a job under way that only a repair can settle.
    pub(crate) fn mark_patching(&self) -> io::Result<()> {
        fs::write(self.folder.join(PATCHING_MARKER), b"")
    }

    pub(crate) fn clear_patching_mark(&self) -> io::Result<()> {
        match fs::remove_file(self.folder.join(PATCHING_MARKER)) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
            _ => Ok(()),
        }
    }

    /// Bytes the game's files take, links not followed.
    ///
    /// Skips fischl's staging and the folders no manifest holds.
    pub(crate) fn size_on_disk(&self) -> Result<u64, GameError> {
        let mut total: u64 = 0;
        walk_files(&self.folder, &self.folder, &mut |relative, size| {
            let top = relative.split('/').next().unwrap_or_default();
            if !STAGING_FOLDERS.contains(&top) && !UNLISTED_FOLDERS.contains(&top) {
                total = total.saturating_add(size);
            }
        })?;

        Ok(total)
    }

    /// Deletes the game's own top-level entries, then the folder once nothing else is left.
    ///
    /// Returns the entries that stayed.
    pub fn delete(&self) -> Result<Vec<PathBuf>, GameError> {
        self.check_deletable()?;
        self.mark_patching()?;

        let entries = split_entries(&self.folder, self.region)?;
        let marker = self.folder.join(PATCHING_MARKER);
        for path in entries.game.iter().filter(|path| **path != marker) {
            remove_entry(path)?;
        }

        self.clear_patching_mark()?;
        if entries.other.is_empty() {
            fs::remove_dir(&self.folder)?;
        }

        Ok(entries.other)
    }

    fn check_writable(&self) -> Result<(), GameError> {
        probe_writable(&self.folder)
    }
}

/// Writes and removes a probe file: Windows ACLs don't show in permission bits.
fn probe_writable(dir: &Path) -> Result<(), GameError> {
    let probe = dir.join(format!(".compass-probe-{}", std::process::id()));
    match fs::write(&probe, b"").and_then(|()| fs::remove_file(&probe)) {
        Err(error)
            if matches!(
                error.kind(),
                io::ErrorKind::PermissionDenied | io::ErrorKind::ReadOnlyFilesystem
            ) =>
        {
            Err(GameError::NotWritable(dir.to_path_buf()))
        }
        result => Ok(result?),
    }
}

/// Sorts the folder's top-level entries into the region's game files and everything else.
///
/// The game's files are the fixed names plus every top-level name its `pkg_version` lists.
pub fn split_entries(folder: &Path, region: Region) -> Result<Entries, GameError> {
    let listed = match fs::read_dir(folder) {
        Ok(entries) => entries.collect::<io::Result<Vec<_>>>()?,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Entries::default()),
        Err(error) => return Err(error.into()),
    };

    let mut known: HashSet<String> = [
        region.executable(),
        region.data_folder(),
        CONFIG_INI,
        CONFIG_INI_TEMPORARY,
        PATCHING_MARKER,
    ]
    .into_iter()
    .chain(UNLISTED_FOLDERS)
    .chain(STAGING_FOLDERS)
    .map(str::to_ascii_lowercase)
    .collect();

    for entry in &listed {
        let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
        if name.ends_with(PKG_VERSION) && entry.file_type()?.is_file() {
            known.insert(name);
            known.extend(listed_top_names(&entry.path()));
        }
    }

    let mut entries = Entries::default();
    for entry in listed {
        let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
        if known.contains(&name) {
            entries.game.push(entry.path());
        } else {
            entries.other.push(entry.path());
        }
    }

    Ok(entries)
}

/// The lowercased first path part of each `remoteName` in a `pkg_version` file.
///
/// One JSON object per line: `{"remoteName": "GenshinImpact_Data/a.dat", "md5": ...}`.
fn listed_top_names(path: &Path) -> HashSet<String> {
    #[derive(serde::Deserialize)]
    struct Listed {
        #[serde(rename = "remoteName")]
        remote_name: String,
    }

    let text = fs::read_to_string(path).unwrap_or_default();
    text.lines()
        .filter_map(|line| serde_json::from_str::<Listed>(line).ok())
        .filter_map(|listed| {
            let top = listed
                .remote_name
                .split(['/', '\\'])
                .next()?
                .to_ascii_lowercase();
            (!top.is_empty() && top != "..").then_some(top)
        })
        .collect()
}

/// Removes a file, a folder or a link, never what a link points at.
pub(crate) fn remove_entry(path: &Path) -> io::Result<()> {
    let kind = fs::symlink_metadata(path)?.file_type();
    if kind.is_dir() {
        fs::remove_dir_all(path)
    } else if is_folder_link(kind) {
        fs::remove_dir(path)
    } else {
        fs::remove_file(path)
    }
}

/// Windows removes a folder link or a junction as a folder; `remove_file` fails on one.
#[cfg(windows)]
fn is_folder_link(kind: FileType) -> bool {
    std::os::windows::fs::FileTypeExt::is_symlink_dir(&kind)
}

#[cfg(not(windows))]
fn is_folder_link(_: FileType) -> bool {
    false
}

/// Refuses a folder whose path, or any folder above it, is a link.
pub fn refuse_linked_folder(folder: &Path) -> Result<(), GameError> {
    let folder = std::path::absolute(folder)?;
    for path in folder.ancestors() {
        if fs::symlink_metadata(path)?.file_type().is_symlink() {
            return Err(GameError::LinkedFolder(path.to_path_buf()));
        }
    }

    Ok(())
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
    match detect::region(folder) {
        Some(detect::Region::Global) => Ok(Region::Global),
        Some(detect::Region::Bilibili) => Ok(Region::Bilibili),
        Some(_) => Ok(Region::Cn),
        None => Err(GameError::NotAGameFolder(folder.to_path_buf())),
    }
}

/// What opens the release tag in the region's executable.
const fn release_marker(region: Region) -> &'static [u8] {
    match region {
        Region::Global => b"OSREL",
        Region::Cn | Region::Bilibili => b"CNREL",
    }
}

/// The one version every release tag in `reader` names, read `chunk` bytes at a time.
fn scan_release_version(
    mut reader: impl Read,
    marker: &[u8],
    chunk: u64,
) -> io::Result<Option<Version>> {
    let mut window = Vec::new();
    let mut found = None;
    loop {
        window.drain(..window.len().saturating_sub(TAG_OVERLAP_BYTES));
        if reader.by_ref().take(chunk).read_to_end(&mut window)? == 0 {
            return Ok(found);
        }

        for version in release_versions(&window, marker) {
            if found.is_some_and(|seen| seen != version) {
                return Ok(None);
            }
            found = Some(version);
        }
    }
}

/// The version of each `<marker><letters><x.y.z>` tag in `bytes` that a later byte closes.
fn release_versions<'a>(bytes: &'a [u8], marker: &'a [u8]) -> impl Iterator<Item = Version> + 'a {
    (0..bytes.len())
        .filter(move |&start| bytes[start..].starts_with(marker))
        .filter_map(move |start| tag_version(&bytes[start + marker.len()..]))
}

/// `7.2.0` from `Win7.2.0\0`, or `None` when the tag is malformed or runs off the end.
fn tag_version(tail: &[u8]) -> Option<Version> {
    let letters = tail
        .iter()
        .take_while(|byte| byte.is_ascii_alphabetic())
        .count();
    if letters == 0 {
        return None;
    }

    let number = &tail[letters..];
    let length = number
        .iter()
        .position(|byte| !byte.is_ascii_digit() && *byte != b'.')?;

    str::from_utf8(&number[..length]).ok()?.parse().ok()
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
pub(super) fn write_replacing(path: &Path, text: &str) -> Result<(), GameError> {
    let temporary = path.with_extension("compass-tmp");
    fs::write(&temporary, text)?;
    fs::rename(&temporary, path)?;

    Ok(())
}

/// The target and source versions, then one manifest id per line.
fn record_text(record: &PatchRecord) -> String {
    let mut text = format!("{}\n{}\n", record.tag, record.from);
    for manifest in &record.manifests {
        text.push_str(manifest);
        text.push('\n');
    }

    text
}

fn read_record(path: &Path) -> Option<PatchRecord> {
    let text = fs::read_to_string(path).ok()?;
    let mut lines = text.lines().map(str::trim);
    let tag = lines.next()?.parse().ok()?;
    let from = lines.next()?.parse().ok()?;
    let manifests = lines
        .filter(|line| !line.is_empty())
        .map(str::to_owned)
        .collect();

    Some(PatchRecord { tag, from, manifests })
}

fn holds_entries(dir: &Path) -> bool {
    fs::read_dir(dir).is_ok_and(|mut entries| entries.next().is_some())
}

fn followed_links(
    folder: &Path,
    region: Region,
    home: Option<&Path>,
) -> Result<Vec<PathBuf>, GameError> {
    let mut walk = LinkWalk {
        home,
        claimed: vec![folder.to_path_buf()],
        followed: Vec::new(),
    };
    for entry in split_entries(folder, region)?.game {
        let kind = fs::symlink_metadata(&entry)?.file_type();
        walk.visit(&entry, kind)?;
    }

    Ok(walk.followed)
}

/// A walk over the game's entries that checks each link before going through it.
struct LinkWalk<'a> {
    home: Option<&'a Path>,
    /// The game folder, then each followed link's target. No two may overlap.
    claimed: Vec<PathBuf>,
    followed: Vec<PathBuf>,
}

impl LinkWalk<'_> {
    fn visit(&mut self, path: &Path, kind: FileType) -> Result<(), GameError> {
        let is_dir = if kind.is_symlink() {
            self.follow(path)?
        } else {
            kind.is_dir()
        };
        if !is_dir {
            return Ok(());
        }

        for entry in fs::read_dir(path)? {
            let entry = entry?;
            self.visit(&entry.path(), entry.file_type()?)?;
        }

        Ok(())
    }

    /// Checks `link` is safe to write through, returning whether it leads to a folder.
    fn follow(&mut self, link: &Path) -> Result<bool, GameError> {
        let target =
            fs::canonicalize(link).map_err(|_| GameError::LinkUnreachable(link.to_path_buf()))?;

        // Overlap also catches every loop, so the walk always ends.
        let overlaps =
            |claimed: &PathBuf| claimed.starts_with(&target) || target.starts_with(claimed);
        if self.claimed.iter().any(overlaps) {
            return Err(GameError::LinkOverlaps(link.to_path_buf()));
        }

        if target
            .ancestors()
            .any(|dir| paths::game_data_dir(dir).is_some())
        {
            return Err(GameError::LinkIntoGame(link.to_path_buf()));
        }

        refuse_reserved(&target, self.home)?;
        let is_dir = target.is_dir();
        if is_dir {
            probe_writable(&target)?;
        }

        self.claimed.push(target);
        self.followed.push(link.to_path_buf());

        Ok(is_dir)
    }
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

    fn names(paths: &[PathBuf]) -> Vec<String> {
        let mut names: Vec<_> = paths
            .iter()
            .filter_map(|path| path.file_name())
            .map(|name| name.to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }

    /// A game folder with a `pkg_version`, the file it lists, a note and another game beside it.
    fn crowded_game_folder() -> tempfile::TempDir {
        let dir = game_folder(Region::Global);
        let list = concat!(
            r#"{"remoteName": "GenshinImpact_Data/Managed/a.dat", "md5": "", "fileSize": 1}"#,
            "\n",
            r#"{"remoteName": "UnityPlayer.dll", "md5": "", "fileSize": 1}"#,
            "\n",
        );
        fs::write(dir.path().join("pkg_version"), list).expect("list");
        fs::write(dir.path().join("UnityPlayer.dll"), b"").expect("dll");
        fs::write(dir.path().join(CONFIG_INI), "[General]\r\n").expect("ini");
        fs::write(dir.path().join("notes.txt"), b"mine").expect("note");
        fs::create_dir(dir.path().join("OtherGame")).expect("other game");
        dir
    }

    #[test]
    fn entries_split_into_the_games_files_and_everything_else() {
        let dir = crowded_game_folder();
        let entries = split_entries(dir.path(), Region::Global).expect("lists");
        assert_eq!(
            names(&entries.game),
            [
                "GenshinImpact.exe",
                "GenshinImpact_Data",
                "UnityPlayer.dll",
                "config.ini",
                "pkg_version"
            ],
            "game"
        );
        assert_eq!(names(&entries.other), ["OtherGame", "notes.txt"], "other");
    }

    #[test]
    fn a_fresh_install_takes_an_empty_or_half_downloaded_folder_only() {
        let dir = tempfile::tempdir().expect("temp dir");
        let install = Install::prepare(&dir.path().join("game"), Region::Global).expect("ok");
        assert!(install.check_fresh().is_ok(), "empty");

        fs::create_dir(install.folder().join(".downloading")).expect("staging");
        fs::write(install.folder().join("GenshinImpact.exe"), b"").expect("exe");
        assert!(install.check_fresh().is_ok(), "half downloaded");

        fs::write(install.folder().join("thesis.docx"), b"").expect("file");
        let refused = install.check_fresh();
        assert!(
            matches!(refused, Err(GameError::NotEmpty(_))),
            "{refused:?}"
        );
    }

    #[test]
    fn a_missing_folder_holds_no_entries() {
        let dir = tempfile::tempdir().expect("temp dir");
        let entries = split_entries(&dir.path().join("gone"), Region::Global).expect("lists");
        assert_eq!(entries, Entries::default());
    }

    #[test]
    fn deleting_removes_the_game_and_keeps_everything_else() {
        let dir = crowded_game_folder();
        let install = Install::open(dir.path()).expect("opens");
        let kept = install.delete().expect("deletes");
        assert_eq!(names(&kept), ["OtherGame", "notes.txt"], "reported");

        let mut left: Vec<_> = fs::read_dir(dir.path())
            .expect("folder stays")
            .map(|entry| entry.expect("entry").file_name())
            .collect();
        left.sort();
        assert_eq!(left, ["OtherGame", "notes.txt"], "on disk");
    }

    #[test]
    fn deleting_a_folder_holding_only_the_game_removes_the_folder() {
        let dir = tempfile::tempdir().expect("temp dir");
        let folder = dir.path().join("game");
        fs::create_dir(&folder).expect("folder");
        fs::write(folder.join("GenshinImpact.exe"), b"").expect("exe");
        fs::create_dir(folder.join("GenshinImpact_Data")).expect("data");
        fs::create_dir(folder.join(".downloading")).expect("staging");

        let kept = Install::open(&folder)
            .expect("opens")
            .delete()
            .expect("deletes");
        assert!(kept.is_empty(), "{kept:?}");
        assert!(!folder.exists(), "folder gone");
    }

    #[cfg(unix)]
    #[test]
    fn deleting_removes_a_link_into_another_game_and_leaves_that_game() {
        use std::os::unix::fs::symlink;

        let other = game_folder(Region::Global);
        let precious = other.path().join("GenshinImpact_Data/Plugins/precious");
        fs::write(&precious, b"").expect("file");
        let dir = game_folder(Region::Global);
        let link = dir.path().join("GenshinImpact_Data/Plugins/link");
        symlink(other.path().join("GenshinImpact_Data"), &link).expect("link");

        let kept = Install::open(dir.path()).expect("opens").delete();
        assert!(kept.is_ok_and(|kept| kept.is_empty()), "deleted");
        assert!(!dir.path().exists(), "game gone");
        assert!(precious.exists(), "other game untouched");
    }

    #[cfg(unix)]
    #[test]
    fn deleting_a_linked_data_folder_removes_the_link_and_leaves_its_files() {
        use std::os::unix::fs::symlink;

        let drive = tempfile::tempdir().expect("temp dir");
        let data = drive.path().join("GenshinImpact_Data");
        fs::create_dir(&data).expect("data");
        fs::write(data.join("data.unity3d"), b"").expect("file");
        let dir = tempfile::tempdir().expect("temp dir");
        let folder = dir.path().join("game");
        fs::create_dir(&folder).expect("folder");
        fs::write(folder.join("GenshinImpact.exe"), b"").expect("exe");
        symlink(&data, folder.join("GenshinImpact_Data")).expect("link");

        let kept = Install::open(&folder).expect("opens").delete();
        assert!(kept.is_ok_and(|kept| kept.is_empty()), "deleted");
        assert!(!folder.exists(), "folder and link gone");
        assert!(data.join("data.unity3d").exists(), "target untouched");
    }

    #[cfg(unix)]
    #[test]
    fn a_folder_reached_through_a_link_is_refused() {
        use std::os::unix::fs::symlink;

        let dir = game_folder(Region::Global);
        let links = tempfile::tempdir().expect("temp dir");
        symlink(dir.path(), links.path().join("game")).expect("folder link");
        let refused = refuse_linked_folder(&links.path().join("game"));
        assert!(
            matches!(refused, Err(GameError::LinkedFolder(_))),
            "folder: {refused:?}"
        );

        let parent = dir.path().parent().expect("temp dirs have a parent");
        symlink(parent, links.path().join("parent")).expect("parent link");
        let name = dir.path().file_name().expect("temp dirs have a name");
        let refused = refuse_linked_folder(&links.path().join("parent").join(name));
        assert!(
            matches!(refused, Err(GameError::LinkedFolder(_))),
            "parent: {refused:?}"
        );

        let plain = fs::canonicalize(dir.path()).expect("canonical");
        assert!(refuse_linked_folder(&plain).is_ok(), "plain path");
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
    fn followed(dir: &Path) -> Result<Vec<PathBuf>, GameError> {
        Install::open(dir).expect("opens").check()
    }

    #[cfg(unix)]
    #[test]
    fn a_link_beside_the_game_is_ignored_even_when_broken() {
        use std::os::unix::fs::symlink;

        let tool = tempfile::tempdir().expect("temp dir");
        let dir = game_folder(Region::Global);
        symlink(tool.path(), dir.path().join("gi-dlss")).expect("tool link");
        symlink(dir.path().join("gone"), dir.path().join("stale")).expect("broken link");
        symlink(dir.path(), dir.path().join("loop")).expect("loop");

        let links = followed(dir.path());
        assert!(links.is_ok_and(|links| links.is_empty()), "ignored");
    }

    #[cfg(unix)]
    #[test]
    fn a_linked_data_folder_is_followed_with_the_links_inside_it() {
        use std::os::unix::fs::symlink;

        let drive = tempfile::tempdir().expect("temp dir");
        let data = drive.path().join("GenshinImpact_Data");
        fs::create_dir(&data).expect("data");
        let persistent = tempfile::tempdir().expect("temp dir");
        symlink(persistent.path(), data.join(PERSISTENT)).expect("inner link");
        let dir = tempfile::tempdir().expect("temp dir");
        let folder = fs::canonicalize(dir.path()).expect("canonical");
        fs::write(folder.join("GenshinImpact.exe"), b"").expect("exe");
        let link = folder.join("GenshinImpact_Data");
        symlink(&data, &link).expect("link");

        let links = followed(&folder).expect("followed");
        assert_eq!(links, [link.clone(), link.join(PERSISTENT)]);
    }

    #[cfg(unix)]
    #[test]
    fn a_link_into_another_game_folder_is_refused() {
        use std::os::unix::fs::symlink;

        let other = game_folder(Region::Global);
        let dir = game_folder(Region::Global);
        let link = dir.path().join("GenshinImpact_Data/Managed");
        symlink(other.path().join("GenshinImpact_Data/Plugins"), &link).expect("link");

        let refused = followed(dir.path());
        assert!(
            matches!(&refused, Err(GameError::LinkIntoGame(path)) if *path == link),
            "{refused:?}"
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_link_back_into_the_game_or_onto_another_links_target_is_refused() {
        use std::os::unix::fs::symlink;

        let inside = game_folder(Region::Global);
        let data = inside.path().join("GenshinImpact_Data");
        symlink(inside.path().join("GenshinImpact.exe"), data.join("exe")).expect("link");
        let refused = followed(inside.path());
        assert!(
            matches!(refused, Err(GameError::LinkOverlaps(_))),
            "inside: {refused:?}"
        );

        let above = game_folder(Region::Global);
        let parent = above.path().parent().expect("temp dirs have a parent");
        symlink(parent, above.path().join("GenshinImpact_Data/up")).expect("link");
        let refused = followed(above.path());
        assert!(
            matches!(refused, Err(GameError::LinkOverlaps(_))),
            "above: {refused:?}"
        );

        let shared = tempfile::tempdir().expect("temp dir");
        let twice = game_folder(Region::Global);
        let data = twice.path().join("GenshinImpact_Data");
        symlink(shared.path(), data.join("a")).expect("link");
        symlink(shared.path(), data.join("b")).expect("link");
        let refused = followed(twice.path());
        assert!(
            matches!(refused, Err(GameError::LinkOverlaps(_))),
            "twice: {refused:?}"
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_broken_link_or_a_loop_of_links_is_unreachable() {
        use std::os::unix::fs::symlink;

        let broken = game_folder(Region::Global);
        let data = broken.path().join("GenshinImpact_Data");
        symlink(broken.path().join("gone"), data.join("gone")).expect("link");
        let refused = followed(broken.path());
        assert!(
            matches!(refused, Err(GameError::LinkUnreachable(_))),
            "broken: {refused:?}"
        );

        let looped = game_folder(Region::Global);
        let data = looped.path().join("GenshinImpact_Data");
        symlink(data.join("y"), data.join("x")).expect("link");
        symlink(data.join("x"), data.join("y")).expect("link");
        let refused = followed(looped.path());
        assert!(
            matches!(refused, Err(GameError::LinkUnreachable(_))),
            "loop: {refused:?}"
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_link_to_a_folder_holding_the_home_folder_is_refused() {
        use std::os::unix::fs::symlink;

        let root = tempfile::tempdir().expect("temp dir");
        let root = fs::canonicalize(root.path()).expect("canonical");
        let home = root.join("users/kobe");
        fs::create_dir_all(&home).expect("home");
        let dir = game_folder(Region::Global);
        symlink(
            root.join("users"),
            dir.path().join("GenshinImpact_Data/users"),
        )
        .expect("link");

        let refused = followed_links(dir.path(), Region::Global, Some(&home));
        assert!(
            matches!(&refused, Err(GameError::RefusedFolder(path)) if *path == root.join("users")),
            "{refused:?}"
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_link_to_a_folder_compass_cant_write_is_refused() {
        use std::os::unix::fs::{PermissionsExt, symlink};

        let locked = tempfile::tempdir().expect("temp dir");
        let dir = game_folder(Region::Global);
        symlink(locked.path(), dir.path().join("GenshinImpact_Data/locked")).expect("link");
        fs::set_permissions(locked.path(), fs::Permissions::from_mode(0o555)).expect("read only");
        let refused = followed(dir.path());
        fs::set_permissions(locked.path(), fs::Permissions::from_mode(0o755)).expect("writable");
        assert!(
            matches!(refused, Err(GameError::NotWritable(_))),
            "{refused:?}"
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_folder_compass_cant_write_is_refused_and_the_probe_leaves_nothing() {
        use std::os::unix::fs::PermissionsExt;

        let dir = game_folder(Region::Global);
        let install = Install::open(dir.path()).expect("opens");
        fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o555)).expect("read only");
        let refused = install.check();
        fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o755)).expect("writable");
        assert!(
            matches!(refused, Err(GameError::NotWritable(_))),
            "{refused:?}"
        );

        assert!(install.check().is_ok(), "writable again");
        let entries = fs::read_dir(dir.path()).expect("list").count();
        assert_eq!(entries, 2, "only the executable and the data folder");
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
    fn a_half_finished_patch_hides_the_version() {
        let dir = game_folder(Region::Global);
        let install = Install::open(dir.path()).expect("opens");
        install.write_version(&version("7.1.0")).expect("writes");
        install.mark_patching().expect("marks");
        assert_eq!(
            install.installed_version().ok(),
            Some(None),
            "unknown mid-patch"
        );

        install.clear_patching_mark().expect("clears");
        assert_eq!(
            install.installed_version().ok().flatten(),
            Some(version("7.1.0")),
            "known again"
        );
    }

    const GLOBAL_TAG: &[u8] = b"\0\0OSRELWin7.2.0\0\0";

    fn release_versions_in(bytes: &[u8], region: Region) -> Vec<Version> {
        release_versions(bytes, release_marker(region)).collect()
    }

    #[test]
    fn a_release_tag_gives_its_version() {
        assert_eq!(
            release_versions_in(GLOBAL_TAG, Region::Global),
            [version("7.2.0")]
        );
    }

    #[test]
    fn a_release_tag_of_another_region_is_ignored() {
        assert_eq!(release_versions_in(GLOBAL_TAG, Region::Cn), [], "cn");
        assert_eq!(
            release_versions_in(b"\0CNRELWin7.2.0\0", Region::Global),
            [],
            "global"
        );
        assert_eq!(
            release_versions_in(b"\0CNRELWin7.2.0\0", Region::Bilibili),
            [version("7.2.0")],
            "bilibili"
        );
    }

    #[test]
    fn bytes_without_a_whole_release_tag_give_no_version() {
        for bytes in [
            &b"\0\0nothing here\0"[..],
            b"\0OSREL7.2.0\0",
            b"\0OSRELWin7.2\0",
            b"\0OSRELWin7.2.0",
        ] {
            assert_eq!(
                release_versions_in(bytes, Region::Global),
                [],
                "{}",
                bytes.escape_ascii()
            );
        }
    }

    #[test]
    fn a_release_tag_split_across_reads_is_read_whole() {
        let mut bytes = vec![0; 100];
        bytes.extend_from_slice(b"OSRELWin7.2.10\0");
        bytes.extend_from_slice(&[0; 100]);
        for chunk in 1..=bytes.len() as u64 {
            let found = scan_release_version(&bytes[..], b"OSREL", chunk).expect("reads");
            assert_eq!(found, Some(version("7.2.10")), "chunk {chunk}");
        }
    }

    #[test]
    fn release_tags_that_disagree_give_no_version() {
        let mut bytes = GLOBAL_TAG.to_vec();
        bytes.extend_from_slice(GLOBAL_TAG);
        let found = scan_release_version(&bytes[..], b"OSREL", 4).expect("reads");
        assert_eq!(found, Some(version("7.2.0")), "a repeat");

        bytes.extend_from_slice(b"OSRELWin7.3.0\0");
        let found = scan_release_version(&bytes[..], b"OSREL", 4).expect("reads");
        assert_eq!(found, None, "two versions");
    }

    #[test]
    fn a_missing_game_version_is_read_from_the_executable_and_written() {
        let dir = game_folder(Region::Global);
        fs::write(dir.path().join("GenshinImpact.exe"), GLOBAL_TAG).expect("exe");
        let install = Install::open(dir.path()).expect("opens");
        assert_eq!(
            install.installed_version().ok().flatten(),
            Some(version("7.2.0")),
            "read"
        );

        let written = fs::read_to_string(dir.path().join(CONFIG_INI)).expect("ini");
        assert_eq!(
            config_ini::value(&written, GAME_VERSION),
            Some("7.2.0"),
            "version written"
        );
        assert_eq!(config_ini::value(&written, "cps"), None, "channel left out");
    }

    #[test]
    fn a_cn_executable_writes_only_game_version() {
        let dir = game_folder(Region::Cn);
        fs::write(dir.path().join("YuanShen.exe"), b"\0CNRELWin7.2.0\0").expect("exe");
        let install = Install::open(dir.path()).expect("opens");
        assert_eq!(install.region(), Region::Cn, "bilibili reads as cn here");
        assert_eq!(
            install.installed_version().ok().flatten(),
            Some(version("7.2.0"))
        );

        let written = fs::read_to_string(dir.path().join(CONFIG_INI)).expect("ini");
        for key in ["channel", "cps", "sub_channel"] {
            assert_eq!(config_ini::value(&written, key), None, "{key}");
        }
    }

    #[test]
    fn a_leftover_job_folder_stops_the_executable_scan() {
        let dir = game_folder(Region::Global);
        fs::write(dir.path().join("GenshinImpact.exe"), GLOBAL_TAG).expect("exe");
        let install = Install::open(dir.path()).expect("opens");
        for folder in [".downloading", ".patching", ".repairing"] {
            let path = dir.path().join(folder);
            fs::create_dir(&path).expect("job folder");
            assert_eq!(install.installed_version().ok(), Some(None), "{folder}");
            assert!(!dir.path().join(CONFIG_INI).exists(), "{folder} wrote");
            fs::remove_dir(&path).expect("removed");
        }

        fs::create_dir(dir.path().join(".patching")).expect("preload folder");
        fs::write(dir.path().join(".patching/.preload"), b"").expect("preload mark");
        assert_eq!(
            install.installed_version().ok().flatten(),
            Some(version("7.2.0")),
            "a finished preload"
        );
    }

    #[test]
    fn an_unreadable_executable_gives_no_version() {
        let dir = tempfile::tempdir().expect("temp dir");
        fs::create_dir(dir.path().join("GenshinImpact.exe")).expect("a folder for an exe");
        let install = Install::prepare(dir.path(), Region::Global).expect("ok");
        assert_eq!(install.installed_version().ok(), Some(None));
    }

    #[test]
    fn a_scan_is_remembered_until_the_executable_changes() {
        let dir = game_folder(Region::Global);
        let exe = dir.path().join("GenshinImpact.exe");
        fs::write(&exe, vec![0; GLOBAL_TAG.len()]).expect("untagged exe");
        let install = Install::open(dir.path()).expect("opens");
        assert_eq!(install.installed_version().ok(), Some(None), "untagged");

        let modified = fs::metadata(&exe).and_then(|meta| meta.modified());
        let modified = modified.expect("mtime");
        fs::write(&exe, GLOBAL_TAG).expect("tagged exe");
        let set_modified = |time| {
            let file = fs::File::options().write(true).open(&exe).expect("exe");
            file.set_modified(time).expect("mtime set");
        };
        set_modified(modified);
        assert_eq!(install.installed_version().ok(), Some(None), "remembered");

        set_modified(modified + std::time::Duration::from_secs(1));
        assert_eq!(
            install.installed_version().ok().flatten(),
            Some(version("7.2.0")),
            "rescanned"
        );
    }

    #[test]
    fn the_executable_isnt_read_over_config_ini_or_mid_patch() {
        let dir = game_folder(Region::Global);
        fs::write(dir.path().join("GenshinImpact.exe"), GLOBAL_TAG).expect("exe");
        let install = Install::open(dir.path()).expect("opens");
        install.mark_patching().expect("marks");
        assert_eq!(install.installed_version().ok(), Some(None), "mid-patch");
        assert!(!dir.path().join(CONFIG_INI).exists(), "nothing written");

        install.clear_patching_mark().expect("clears");
        install.write_version(&version("7.1.0")).expect("writes");
        assert_eq!(
            install.installed_version().ok().flatten(),
            Some(version("7.1.0")),
            "config.ini wins"
        );
    }

    #[test]
    fn a_missing_executable_gives_no_version() {
        let dir = tempfile::tempdir().expect("temp dir");
        let install = Install::prepare(dir.path(), Region::Global).expect("ok");
        assert_eq!(install.installed_version().ok(), Some(None));
    }

    fn record() -> PatchRecord {
        PatchRecord {
            tag: version("7.3.0"),
            from: version("7.2.0"),
            manifests: vec!["manifest_game".to_owned(), "manifest_en".to_owned()],
        }
    }

    #[test]
    fn a_staged_preload_reads_back_its_versions_and_manifests() {
        let dir = game_folder(Region::Global);
        let install = Install::open(dir.path()).expect("opens");
        assert_eq!(install.staged_preload(), None, "nothing staged");

        install.write_staged_preload(&record()).expect("writes");
        assert_eq!(install.staged_preload(), Some(record()), "staged");
    }

    #[test]
    fn a_recorded_patch_can_be_picked_up_and_a_bare_mark_cant() {
        let dir = game_folder(Region::Global);
        let install = Install::open(dir.path()).expect("opens");
        install.write_version(&version("7.2.0")).expect("writes");

        install.record_patch(&record()).expect("records");
        assert_eq!(install.unfinished_patch(), Some(record()), "resumable");
        assert_eq!(install.installed_version().ok(), Some(None), "unknown");
        assert_eq!(
            install.written_version().ok().flatten(),
            Some(version("7.2.0")),
            "still written"
        );

        install.mark_patching().expect("marks");
        assert_eq!(install.unfinished_patch(), None, "repair only");
    }
}
