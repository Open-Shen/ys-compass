use std::collections::{BTreeMap, HashSet};
use std::fs::{self, FileType};
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock, PoisonError, mpsc};
use std::time::{Duration, Instant, SystemTime};
use std::{iter, thread};

use open_shen_install::{detect, paths};
use tracing::debug;

use super::voice::{audio_lang_text, parse_audio_lang};
use super::{GameError, Version, VoicePack, config_ini, starts_with_plain};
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

/// How long the link checks wait on the other listed installs, a network drive among them.
const REACH_WAIT: Duration = Duration::from_secs(2);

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

/// Should a delete also remove the game files behind the folder's links?
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LinkedFiles {
    Keep,
    Delete,
}

/// A folder link a job writes through, and the folder it resolves to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FollowedLink {
    pub link: PathBuf,
    pub target: PathBuf,
}

/// What the uninstall dialog showed: the folder's real path and the links it goes through.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Shown {
    pub folder: PathBuf,
    pub links: Vec<FollowedLink>,
}

/// The other listed installs' folders, and what they use once a check first needs it.
#[derive(Debug, Default)]
pub struct OtherInstalls {
    folders: Vec<PathBuf>,
    reach: OnceLock<Vec<PathBuf>>,
}

impl OtherInstalls {
    pub fn new(folders: Vec<PathBuf>) -> Self {
        Self { folders, reach: OnceLock::new() }
    }

    /// The real paths no link of this install may share: each install, its data and its links.
    fn reach(&self) -> &[PathBuf] {
        self.reach.get_or_init(|| listed_reach(&self.folders))
    }
}

/// Bytes of the game's files, by the folder's file lists and on its own drive.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct DriveShare {
    /// Every file the lists name.
    pub listed: u64,
    /// The listed files not behind a followed link.
    pub on_drive: u64,
    /// What those take now.
    pub present: u64,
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
    pub fn check(&self, others: &OtherInstalls) -> Result<Vec<FollowedLink>, GameError> {
        let written = Written::job(&self.folder, self.region);
        let links = self.check_target(&written, others)?;
        self.check_game()?;

        Ok(links)
    }

    /// Checks the folder is safe to write into, game or not, returning the links it follows.
    fn check_target(
        &self,
        written: &Written,
        others: &OtherInstalls,
    ) -> Result<Vec<FollowedLink>, GameError> {
        refuse_reserved(&self.folder, std::env::home_dir().as_deref())?;
        let links = self.links(written, others, Purpose::Write)?;
        self.check_writable()?;

        Ok(links)
    }

    /// Checks the folder is safe for a fresh install: writable, and holding only the game's files.
    pub fn check_fresh(&self, others: &OtherInstalls) -> Result<Vec<FollowedLink>, GameError> {
        let written = Written::fresh(&self.folder, self.region);
        let links = self.check_target(&written, others)?;
        if !split_entries(&self.folder, self.region)?.other.is_empty() {
            return Err(GameError::NotEmpty(self.folder.clone()));
        }

        Ok(links)
    }

    /// Checks the folder is a game folder delete may empty.
    ///
    /// Skips the links, which only a delete of the linked files checks.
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

    /// Lists the folder links a launch writes `targets` through, refusing any that isn't safe.
    pub(crate) fn launch_links(
        &self,
        targets: &[PathBuf],
        others: &OtherInstalls,
    ) -> Result<Vec<FollowedLink>, GameError> {
        self.links(&Written::launch(targets), others, Purpose::Write)
    }

    /// Lists the folder links and mount points a delete of the linked files goes through.
    ///
    /// Leaves out the links it only removes: file links and links shared with another install.
    pub fn delete_links(&self, others: &OtherInstalls) -> Result<Vec<FollowedLink>, GameError> {
        let written = Written::job(&self.folder, self.region);
        self.links(&written, others, Purpose::Delete)
    }

    fn links(
        &self,
        written: &Written,
        others: &OtherInstalls,
        purpose: Purpose,
    ) -> Result<Vec<FollowedLink>, GameError> {
        let home = std::env::home_dir();
        check_links(&self.folder, written, home.as_deref(), others, purpose)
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
    /// `None` while a job is unfinished, so the next update resumes or repairs.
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

        write_unlinked(&path, record_text(staged).as_bytes())
    }

    /// The patch an update left unfinished, when it can pick up where it stopped.
    pub fn unfinished_patch(&self) -> Option<PatchRecord> {
        read_record(&self.folder.join(PATCHING_MARKER))
    }

    /// Marks a patch under way that the next update can pick up.
    pub(crate) fn record_patch(&self, record: &PatchRecord) -> io::Result<()> {
        self.write_marker(record_text(record).as_bytes())
    }

    /// Marks a job under way that only a repair can settle.
    pub(crate) fn mark_patching(&self) -> io::Result<()> {
        self.write_marker(b"")
    }

    fn write_marker(&self, contents: &[u8]) -> io::Result<()> {
        write_unlinked(&self.folder.join(PATCHING_MARKER), contents)
    }

    pub(crate) fn clear_patching_mark(&self) -> io::Result<()> {
        match fs::remove_file(self.folder.join(PATCHING_MARKER)) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
            _ => Ok(()),
        }
    }

    /// Bytes the game's files take, through the `followed` links only.
    ///
    /// Skips fischl's staging and the folders no manifest holds.
    pub(crate) fn size_on_disk(&self, followed: &[FollowedLink]) -> Result<u64, GameError> {
        let links: Vec<_> = followed.iter().map(|link| link.link.as_path()).collect();
        let mut total: u64 = 0;
        walk_files(&self.folder, &self.folder, &links, &mut |relative, file| {
            let top = relative.split('/').next().unwrap_or_default();
            if !STAGING_FOLDERS.contains(&top) && !UNLISTED_FOLDERS.contains(&top) {
                total = total.saturating_add(file.len());
            }
        })?;

        Ok(total)
    }

    /// Deletes the game's own top-level entries, then the folder once nothing else is left.
    ///
    /// Behind each of `followed`, only the files the lists name go, deepest first.
    /// Returns the entries that stayed.
    pub fn delete(
        &self,
        followed: &[FollowedLink],
        others: &OtherInstalls,
    ) -> Result<Vec<PathBuf>, GameError> {
        self.check_deletable()?;
        refuse_listed(&self.folder, others)?;
        let written = Written::job(&self.folder, self.region);

        self.mark_patching()?;

        // Deepest first, while the links leading to each target still stand.
        for link in followed.iter().rev() {
            let relative = relative_name(&self.folder, &link.link);
            let emptied = remove_listed(&link.target, &relative, &written)?;
            if emptied && link.link != link.target {
                remove_emptied(&link.target)?;
            }
        }

        let entries = split_entries(&self.folder, self.region)?;
        let marker = self.folder.join(PATCHING_MARKER);
        let mut kept = entries.other;
        for path in entries.game.iter().filter(|path| **path != marker) {
            if !remove_tree(path)? {
                kept.push(path.clone());
            }
        }

        self.clear_patching_mark()?;
        if kept.is_empty() {
            fs::remove_dir(&self.folder)?;
        }

        Ok(kept)
    }

    /// What the game's files take on the folder's own drive, when every list gives sizes.
    pub(crate) fn drive_share(
        &self,
        followed: &[FollowedLink],
    ) -> Result<Option<DriveShare>, GameError> {
        let linked: Vec<_> = followed
            .iter()
            .map(|link| relative_name(&self.folder, &link.link))
            .collect();
        let (mut listed, mut on_drive, mut files) = (0_u64, 0_u64, 0_usize);
        for list in pkg_version_files(&self.folder) {
            for file in listed_files(&list) {
                let Some(size) = file.size else {
                    return Ok(None);
                };
                listed = listed.saturating_add(size);
                if !linked.iter().any(|link| is_under(&file.name, link)) {
                    on_drive = on_drive.saturating_add(size);
                }

                files += 1;
            }
        }

        if files == 0 {
            return Ok(None);
        }

        let present = self.size_on_disk(&[])?;

        Ok(Some(DriveShare { listed, on_drive, present }))
    }

    /// Refuses a hard-linked game file, which an in-place job rewrites under every name it has.
    ///
    /// Windows passes everything: std can't count a file's links there yet.
    pub(crate) fn refuse_hard_links(&self, followed: &[FollowedLink]) -> Result<(), GameError> {
        let written = Written::job(&self.folder, self.region);
        let links: Vec<_> = followed.iter().map(|link| link.link.as_path()).collect();
        let mut shared = None;
        walk_files(&self.folder, &self.folder, &links, &mut |relative, file| {
            let written = written.place(&relative.to_ascii_lowercase()).is_some();
            if shared.is_none() && written && hard_links(file) > 1 {
                shared = Some(relative);
            }
        })?;

        match shared {
            Some(relative) => Err(GameError::HardLinked(self.folder.join(relative))),
            None => Ok(()),
        }
    }

    fn check_writable(&self) -> Result<(), GameError> {
        probe_writable(&self.folder)
    }

    /// The lowercased md5 the folder's `*pkg_version` lists for a `/`-joined path, any case.
    pub(crate) fn listed_md5(&self, relative: &str) -> Option<String> {
        let wanted = relative.to_ascii_lowercase();
        let file_name = wanted.rsplit('/').next().unwrap_or(&wanted);
        let names_it = |line: &str| line.to_ascii_lowercase().contains(file_name);

        pkg_version_files(&self.folder)
            .iter()
            .flat_map(|list| listed_lines(list, names_it))
            .find(|file| file.name == wanted)
            .and_then(|file| file.md5)
    }
}

/// Writes and removes a probe file: Windows ACLs don't show in permission bits.
fn probe_writable(dir: &Path) -> Result<(), GameError> {
    let probe = dir.join(format!(".compass-probe-{}", std::process::id()));
    match write_unlinked(&probe, b"").and_then(|()| fs::remove_file(&probe)) {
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

#[cfg(unix)]
fn hard_links(file: &fs::Metadata) -> u64 {
    std::os::unix::fs::MetadataExt::nlink(file)
}

#[cfg(not(unix))]
fn hard_links(_: &fs::Metadata) -> u64 {
    1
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
fn listed_top_names(path: &Path) -> HashSet<String> {
    listed_files(path)
        .into_iter()
        .filter_map(|file| file.name.split('/').next().map(str::to_owned))
        .collect()
}

/// A file a `pkg_version` file lists.
struct ListedFile {
    /// Lowercased and `/`-joined.
    name: String,
    size: Option<u64>,
    /// Lowercased.
    md5: Option<String>,
}

/// One JSON object per line: `{"remoteName": "GenshinImpact_Data/a.dat", "fileSize": 1, ...}`.
fn listed_files(path: &Path) -> Vec<ListedFile> {
    listed_lines(path, |_| true)
}

/// `listed_files`, parsing only the lines `keep` passes.
fn listed_lines(path: &Path, keep: impl Fn(&str) -> bool) -> Vec<ListedFile> {
    #[derive(serde::Deserialize)]
    struct Listed {
        #[serde(rename = "remoteName")]
        remote_name: String,
        #[serde(rename = "fileSize")]
        file_size: Option<u64>,
        md5: Option<String>,
    }

    let text = fs::read_to_string(path).unwrap_or_default();
    text.lines()
        .filter(|line| keep(line))
        .filter_map(|line| serde_json::from_str::<Listed>(line).ok())
        .filter_map(|listed| {
            let name = listed.remote_name.replace('\\', "/").to_ascii_lowercase();
            let safe = name.split('/').all(|part| !part.is_empty() && part != "..");
            let md5 = listed
                .md5
                .filter(|md5| !md5.is_empty())
                .map(|md5| md5.to_ascii_lowercase());
            safe.then_some(ListedFile { name, size: listed.file_size, md5 })
        })
        .collect()
}

/// The folder's `*pkg_version` files, plain files only.
fn pkg_version_files(folder: &Path) -> Vec<PathBuf> {
    let Ok(entries) = fs::read_dir(folder) else {
        return Vec::new();
    };

    entries
        .flatten()
        .filter(|entry| {
            let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
            name.ends_with(PKG_VERSION) && entry.file_type().is_ok_and(|kind| kind.is_file())
        })
        .map(|entry| entry.path())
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

/// Removes `path` and everything under it, never what a link points at.
///
/// Returns whether it's gone: a mount point stays, and so do the folders above it.
#[cfg(unix)]
fn remove_tree(path: &Path) -> io::Result<bool> {
    // Checked again right before reading, so a folder swapped for a link isn't followed.
    if !fs::symlink_metadata(path)?.is_dir() {
        fs::remove_file(path)?;
        return Ok(true);
    }

    if is_mount_root(path)? {
        return Ok(false);
    }

    let mut emptied = true;
    for entry in fs::read_dir(path)? {
        let entry = entry?;
        if entry.file_type()?.is_dir() {
            emptied &= remove_tree(&entry.path())?;
        } else {
            fs::remove_file(entry.path())?;
        }
    }

    if emptied {
        fs::remove_dir(path)?;
    }

    Ok(emptied)
}

/// Windows mounts a volume on a folder as a reparse point, which `remove_entry` only unlinks.
#[cfg(not(unix))]
fn remove_tree(path: &Path) -> io::Result<bool> {
    remove_entry(path)?;

    Ok(true)
}

/// Removes a link target the delete emptied, leaving one its drive or parent won't let go.
fn remove_emptied(target: &Path) -> io::Result<()> {
    match fs::remove_dir(target) {
        Err(error)
            if matches!(
                error.kind(),
                io::ErrorKind::ResourceBusy | io::ErrorKind::PermissionDenied
            ) =>
        {
            debug!("kept the emptied {}: {error}", target.display());
            Ok(())
        }
        result => result,
    }
}

/// Removes the files the lists name under `dir`, at `relative`, and the folders that empties.
///
/// A link on a written path is only unlinked, and a mount point under `dir` is left.
/// Returns whether `dir` is empty now.
fn remove_listed(dir: &Path, relative: &str, written: &Written) -> io::Result<bool> {
    let mut emptied = true;
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
        let relative = format!("{relative}/{name}");
        let (path, place) = (entry.path(), written.place(&relative));
        let kind = entry.file_type()?;

        let removed = if kind.is_symlink() {
            place.is_some()
        } else if kind.is_dir() {
            place == Some(Place::Folder)
                && !is_mount_root(&path)?
                && remove_listed(&path, &relative, written)?
        } else {
            place == Some(Place::Whole)
        };

        if removed {
            remove_entry(&path)?;
        }

        emptied &= removed;
    }

    Ok(emptied)
}

/// Is something mounted on the folder at `path`? Only `statx` sees a bind mount on one drive.
#[cfg(target_os = "linux")]
fn is_mount_root(path: &Path) -> io::Result<bool> {
    use std::os::unix::ffi::OsStrExt;

    let name = std::ffi::CString::new(path.as_os_str().as_bytes())?;
    let mut found = std::mem::MaybeUninit::<libc::statx>::zeroed();
    let flags = libc::AT_SYMLINK_NOFOLLOW;
    // SAFETY: `name` is NUL-terminated and `found` has room for one `statx`.
    let failed =
        unsafe { libc::statx(libc::AT_FDCWD, name.as_ptr(), flags, 0, found.as_mut_ptr()) };
    if failed != 0 {
        return on_another_device(path);
    }

    // SAFETY: all zeroes is a valid `statx`, and the call above filled it in.
    let found = unsafe { found.assume_init() };
    let root = u64::from(libc::STATX_ATTR_MOUNT_ROOT.unsigned_abs());
    if found.stx_attributes_mask & root == 0 {
        return on_another_device(path);
    }

    Ok(found.stx_attributes & root != 0)
}

#[cfg(all(unix, not(target_os = "linux")))]
fn is_mount_root(path: &Path) -> io::Result<bool> {
    on_another_device(path)
}

/// Windows mounts a volume as a reparse point, which the walks treat as a link.
#[cfg(not(unix))]
#[expect(clippy::unnecessary_wraps, reason = "Unix can fail to read the folder")]
fn is_mount_root(_: &Path) -> io::Result<bool> {
    Ok(false)
}

/// Is `path` on another device than its parent? Kernels before 5.8 can't say more.
#[cfg(unix)]
fn on_another_device(path: &Path) -> io::Result<bool> {
    use std::os::unix::fs::MetadataExt;

    let parent = path.parent().unwrap_or(path);

    Ok(fs::symlink_metadata(path)?.dev() != fs::metadata(parent)?.dev())
}

/// Writes `path` in place of a link at its name, never through it.
fn write_unlinked(path: &Path, contents: &[u8]) -> io::Result<()> {
    if path.is_symlink() {
        remove_entry(path)?;
    }

    fs::write(path, contents)
}

/// `path` under `folder` as the lists name it, lowercased and `/`-joined.
fn relative_name(folder: &Path, path: &Path) -> String {
    let relative = path.strip_prefix(folder).unwrap_or(path);
    let parts: Vec<_> = relative.iter().map(|part| part.to_string_lossy()).collect();

    parts.join("/").to_ascii_lowercase()
}

/// Is `path` the `/`-joined `folder` or under it?
fn is_under(path: &str, folder: &str) -> bool {
    path.strip_prefix(folder)
        .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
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
    let folder = dunce::canonicalize(folder)?;
    refuse_reserved(&folder, std::env::home_dir().as_deref())?;

    Ok(folder)
}

fn refuse_reserved(folder: &Path, home: Option<&Path>) -> Result<(), GameError> {
    // Both canonical, so another spelling or a link to the same folder still matches.
    let canonical = dunce::canonicalize(folder).unwrap_or_else(|_| folder.to_path_buf());
    let home = home.and_then(|home| dunce::canonicalize(home).ok());
    if folder.parent().is_none() || home.is_some_and(|home| starts_with_plain(&home, &canonical)) {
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
    write_unlinked(&temporary, text.as_bytes())?;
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

/// Paths a job or a launch writes, relative to the game folder, `/`-joined and lowercased.
#[derive(Debug, Default)]
struct Written {
    /// Written whole, so never through a link.
    whole: HashSet<String>,
    /// Written under, so a folder link here is followed.
    folders: HashSet<String>,
    /// Folders no file list covers, where every link counts but those under `Persistent`.
    unlisted: Vec<String>,
}

/// Where a path sits among the written ones.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Place {
    Whole,
    Folder,
}

impl Written {
    /// What a job writes: every listed file, the lists and fischl's staging.
    ///
    /// Without the game's list every top-level file and the data folder count,
    /// and a voice folder without its own.
    fn job(folder: &Path, region: Region) -> Self {
        let mut written = Self::default();
        let mut read = HashSet::new();
        let mut files = Vec::new();
        for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
            let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
            if !fs::metadata(entry.path()).is_ok_and(|found| found.is_dir()) {
                files.push(name.clone());
            }

            if !name.ends_with(PKG_VERSION) {
                continue;
            }

            if entry.file_type().is_ok_and(|kind| kind.is_file()) {
                for file in listed_files(&entry.path()) {
                    written.add(&file.name);
                    read.insert(name.clone());
                }
            }

            written.whole.insert(name);
        }

        let data = region.data_folder().to_ascii_lowercase();
        if !read.contains(PKG_VERSION) {
            written.whole.extend(files);
            written.unlisted.push(data.clone());
        }

        for pack in VoicePack::ALL {
            let list = format!("audio_{}_{PKG_VERSION}", pack.folder_name());
            if !read.contains(&list.to_ascii_lowercase()) {
                let voice = format!("{data}/{AUDIO_ASSETS}/{}", pack.folder_name());
                let voice = voice.to_ascii_lowercase();
                written.add_parents(&voice);
                written.unlisted.push(voice);
            }
        }

        written
            .whole
            .extend(STAGING_FOLDERS.iter().map(|name| (*name).to_owned()));

        written
    }

    /// What a fresh install writes: a job's paths, and `audio_lang_14`.
    fn fresh(folder: &Path, region: Region) -> Self {
        let mut written = Self::job(folder, region);
        let audio_lang = format!("{}/{PERSISTENT}/{AUDIO_LANG}", region.data_folder());
        written.add(&audio_lang.to_ascii_lowercase());

        written
    }

    /// What a launch writes: each of `targets`.
    fn launch(targets: &[PathBuf]) -> Self {
        let mut written = Self::default();
        for target in targets {
            let parts: Vec<_> = target.iter().map(|part| part.to_string_lossy()).collect();
            written.add(&parts.join("/").to_ascii_lowercase());
        }

        written
    }

    fn add(&mut self, name: &str) {
        self.add_parents(name);
        self.whole.insert(name.to_owned());
    }

    fn add_parents(&mut self, name: &str) {
        let mut folder = name;
        while let Some((parent, _)) = folder.rsplit_once('/') {
            self.folders.insert(parent.to_owned());
            folder = parent;
        }
    }

    fn place(&self, relative: &str) -> Option<Place> {
        if self.whole.contains(relative) {
            return Some(Place::Whole);
        }

        if self.folders.contains(relative) {
            return Some(Place::Folder);
        }

        let unlisted = self
            .unlisted
            .iter()
            .find(|folder| is_under(relative, folder))?;
        let persistent = format!("{unlisted}/{}", PERSISTENT.to_ascii_lowercase());

        (!is_under(relative, &persistent)).then_some(Place::Folder)
    }
}

/// Why the links are walked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Purpose {
    /// A job or a launch writes through them.
    Write,
    /// A delete takes the game's files behind them, and behind mount points too.
    Delete,
    /// Another install's walk, noting where every link leads and checking none.
    Reach,
}

/// What each of `folders` uses, each read on its own thread so a dead drive can't stall a launch.
fn listed_reach(folders: &[PathBuf]) -> Vec<PathBuf> {
    let deadline = Instant::now() + REACH_WAIT;
    let reads: Vec<_> = folders
        .iter()
        .map(|folder| {
            let (sender, read) = mpsc::channel();
            let owned = folder.clone();
            thread::spawn(move || sender.send(used_by(&owned)).ok());
            (folder, read)
        })
        .collect();

    let mut reach = Vec::new();
    for (folder, read) in reads {
        if let Ok(used) = read.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
            reach.extend(used);
        } else {
            debug!(
                "skipped {} in the link checks: it didn't answer",
                folder.display()
            );
        }
    }

    reach
}

/// The real paths of `folder`, its data folder and every link on its written paths.
fn used_by(folder: &Path) -> Vec<PathBuf> {
    let Ok(real) = dunce::canonicalize(folder) else {
        return Vec::new();
    };

    let region = detect_region(&real).unwrap_or(Region::Global);
    let written = Written::job(&real, region);
    let none = OtherInstalls::default();
    let mut walk = LinkWalk {
        written: &written,
        home: None,
        purpose: Purpose::Reach,
        others: &none,
        claimed: vec![real.clone()],
        followed: Vec::new(),
    };

    // A walk cut short by an unreadable folder still counts what it found.
    let _ = walk.visit(&real, "");
    let data = [Region::Global, Region::Cn].map(|region| real.join(region.data_folder()));
    let data = data
        .iter()
        .filter_map(|path| dunce::canonicalize(path).ok());
    let targets = walk.followed.into_iter().map(|link| link.target);

    iter::once(real).chain(data).chain(targets).collect()
}

/// Walks the written paths under `folder`, checking each link on them.
fn check_links(
    folder: &Path,
    written: &Written,
    home: Option<&Path>,
    others: &OtherInstalls,
    purpose: Purpose,
) -> Result<Vec<FollowedLink>, GameError> {
    let mut walk = LinkWalk {
        written,
        home,
        purpose,
        others,
        claimed: vec![folder.to_path_buf()],
        followed: Vec::new(),
    };

    walk.visit(folder, "")?;

    Ok(walk.followed)
}

/// A walk down the written paths that checks each link before going through it.
struct LinkWalk<'a> {
    written: &'a Written,
    home: Option<&'a Path>,
    purpose: Purpose,
    others: &'a OtherInstalls,
    /// The game folder, then each followed link's target. No two may overlap.
    claimed: Vec<PathBuf>,
    followed: Vec<FollowedLink>,
}

impl LinkWalk<'_> {
    /// Visits the written entries of `dir`, which sits at `relative` in the game folder.
    fn visit(&mut self, dir: &Path, relative: &str) -> Result<(), GameError> {
        for entry in fs::read_dir(dir)? {
            let entry = entry?;
            let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
            let relative = if relative.is_empty() {
                name
            } else {
                format!("{relative}/{name}")
            };

            let Some(place) = self.written.place(&relative) else {
                continue;
            };

            let path = entry.path();
            let kind = entry.file_type()?;
            if kind.is_symlink() {
                if !self.follow(&path, place)? {
                    continue;
                }
            } else if !kind.is_dir() || place == Place::Whole {
                continue;
            } else if self.purpose == Purpose::Delete && is_mount_root(&path)? {
                let mounted = FollowedLink { link: path.clone(), target: path.clone() };
                self.followed.push(mounted);
            }

            self.visit(&path, &relative)?;
        }

        Ok(())
    }

    /// Checks a link on a written path leads to a folder that's safe to go through.
    ///
    /// A delete skips the links it only removes, returning false.
    fn follow(&mut self, link: &Path, place: Place) -> Result<bool, GameError> {
        if self.purpose == Purpose::Reach {
            return Ok(self.note(link));
        }

        let purpose = self.purpose;
        let skip = |error: GameError| match (purpose, error) {
            (Purpose::Delete, GameError::Link(_) | GameError::Shared(_)) => Ok(false),
            (_, error) => Err(error),
        };

        if place == Place::Whole {
            return skip(GameError::Link(link.to_path_buf()));
        }

        let target = match dunce::canonicalize(link) {
            Ok(target) => target,
            Err(error) if is_unreachable(&error) => {
                return Err(GameError::LinkUnreachable(link.to_path_buf()));
            }
            Err(error) => return Err(error.into()),
        };

        if !target.is_dir() {
            return skip(GameError::Link(link.to_path_buf()));
        }

        let overlaps = |claimed: &PathBuf| {
            starts_with_plain(claimed, &target) || starts_with_plain(&target, claimed)
        };
        if self.others.reach().iter().any(overlaps) {
            return skip(GameError::Shared(link.to_path_buf()));
        }

        if self.claimed.iter().any(overlaps) {
            return Err(GameError::LinkOverlaps(link.to_path_buf()));
        }

        let in_game = target
            .ancestors()
            .any(|dir| paths::game_data_dir(dir).is_some());
        if in_game {
            return Err(GameError::LinkIntoGame(link.to_path_buf()));
        }

        refuse_reserved(&target, self.home)?;

        // Permission bits only: a probe file would land in the user's own folder.
        // Windows' read-only bit on a folder is Explorer's customization flag, not a lock.
        #[cfg(unix)]
        if fs::metadata(&target)?.permissions().readonly() {
            return Err(GameError::NotWritable(target));
        }

        self.claimed.push(target.clone());
        self.followed
            .push(FollowedLink { link: link.to_path_buf(), target });

        Ok(true)
    }

    /// Notes where a link leads, returning whether to go on inside it.
    fn note(&mut self, link: &Path) -> bool {
        let Ok(target) = dunce::canonicalize(link) else {
            return false;
        };

        let inside = target.is_dir()
            && !self.claimed.iter().any(|claimed| {
                starts_with_plain(claimed, &target) || starts_with_plain(&target, claimed)
            });
        if inside {
            self.claimed.push(target.clone());
        }

        self.followed
            .push(FollowedLink { link: link.to_path_buf(), target });

        inside
    }
}

/// ELOOP, or Windows' `ERROR_CANT_RESOLVE_FILENAME`: `ErrorKind::FilesystemLoop` is unstable.
#[cfg(not(windows))]
const LINK_LOOP: i32 = 40;
#[cfg(windows)]
const LINK_LOOP: i32 = 1921;

/// Is the link's target missing, or a loop of links?
///
/// Anything else, like a Windows ACL, keeps its own cause.
fn is_unreachable(error: &io::Error) -> bool {
    error.kind() == io::ErrorKind::NotFound || error.raw_os_error() == Some(LINK_LOOP)
}

/// Is `folder` itself a link?
///
/// The trailing separator is dropped first, since it would resolve the link.
pub fn is_linked(folder: &Path) -> bool {
    folder.components().collect::<PathBuf>().is_symlink()
}

/// Refuses deleting `folder` when it holds what another listed install uses.
pub fn refuse_listed(folder: &Path, others: &OtherInstalls) -> Result<(), GameError> {
    let real = dunce::canonicalize(folder)?;
    if others
        .reach()
        .iter()
        .any(|used| starts_with_plain(used, &real))
    {
        return Err(GameError::Shared(folder.to_path_buf()));
    }

    Ok(())
}

/// Calls `found` with each file's `/`-joined path relative to `root` and its metadata.
///
/// Goes through a link only when it's one of `links`.
fn walk_files(
    root: &Path,
    dir: &Path,
    links: &[&Path],
    found: &mut dyn FnMut(String, &fs::Metadata),
) -> Result<(), GameError> {
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error.into()),
    };

    for entry in entries {
        let entry = entry?;
        let kind = entry.file_type()?;
        if kind.is_dir() || links.contains(&entry.path().as_path()) {
            walk_files(root, &entry.path(), links, found)?;
        } else if kind.is_file()
            && let Ok(relative) = entry.path().strip_prefix(root)
        {
            let parts: Vec<_> = relative.iter().map(|part| part.to_string_lossy()).collect();
            found(parts.join("/"), &entry.metadata()?);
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
    fn listed_md5_finds_a_backslashed_line_in_either_data_folder_in_any_case() {
        for region in [Region::Global, Region::Cn] {
            let dir = game_folder(region);
            let data = region.data_folder();
            let line = format!(
                r#"{{"remoteName": "{data}\\Plugins\\ASTROLABE.dll", "md5": "ABCDEF01", "fileSize": 2}}"#
            );
            fs::write(dir.path().join("pkg_version"), line).expect("list");
            let install = Install::open(dir.path()).expect("a game");

            let md5 = install.listed_md5(&format!("{data}/Plugins/Astrolabe.dll"));

            assert_eq!(md5.as_deref(), Some("abcdef01"), "{region:?}");
        }
    }

    #[test]
    fn listed_md5_is_none_without_a_line_or_a_list() {
        let dir = game_folder(Region::Global);
        let install = Install::open(dir.path()).expect("a game");
        let astrolabe = "GenshinImpact_Data/Plugins/Astrolabe.dll";
        assert_eq!(install.listed_md5(astrolabe), None, "no list");

        let other = r#"{"remoteName": "UnityPlayer.dll", "md5": "aa", "fileSize": 1}"#;
        fs::write(dir.path().join("pkg_version"), other).expect("list");
        assert_eq!(install.listed_md5(astrolabe), None, "no line");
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
        assert!(
            install.check_fresh(&OtherInstalls::default()).is_ok(),
            "empty"
        );

        fs::create_dir(install.folder().join(".downloading")).expect("staging");
        fs::write(install.folder().join("GenshinImpact.exe"), b"").expect("exe");
        assert!(
            install.check_fresh(&OtherInstalls::default()).is_ok(),
            "half downloaded"
        );

        fs::write(install.folder().join("thesis.docx"), b"").expect("file");
        let refused = install.check_fresh(&OtherInstalls::default());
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
        let kept = install
            .delete(&[], &OtherInstalls::default())
            .expect("deletes");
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
            .delete(&[], &OtherInstalls::default())
            .expect("deletes");
        assert!(kept.is_empty(), "{kept:?}");
        assert!(!folder.exists(), "folder gone");
    }

    /// A game folder with its data folder linked to `<drive>/GenshinImpact_Data`, beside a note.
    #[cfg(unix)]
    fn linked_data_folder() -> (tempfile::TempDir, PathBuf, PathBuf) {
        let root = tempfile::tempdir().expect("temp dir");
        let root_path = dunce::canonicalize(root.path()).expect("canonical");
        let data = root_path.join("drive/GenshinImpact_Data");
        fs::create_dir_all(data.join("Managed")).expect("data");
        fs::write(data.join("Managed/a.dat"), b"").expect("file");
        fs::write(root_path.join("drive/note.txt"), b"mine").expect("note");
        let folder = root_path.join("game");
        fs::create_dir(&folder).expect("folder");
        fs::write(folder.join("GenshinImpact.exe"), b"").expect("exe");
        let list =
            r#"{"remoteName": "GenshinImpact_Data/Managed/a.dat", "md5": "", "fileSize": 1}"#;
        fs::write(folder.join("pkg_version"), list).expect("list");
        std::os::unix::fs::symlink(&data, folder.join("GenshinImpact_Data")).expect("link");
        (root, folder, data)
    }

    #[cfg(unix)]
    #[test]
    fn deleting_with_linked_files_kept_removes_each_link_and_leaves_the_targets() {
        use std::os::unix::fs::symlink;

        let (_root, folder, data) = linked_data_folder();
        let other = game_folder(Region::Global);
        let precious = other.path().join("GenshinImpact_Data/Plugins/precious");
        fs::write(&precious, b"").expect("file");
        symlink(other.path(), folder.join("BeyondAssets")).expect("link into a game");

        let kept = Install::open(&folder)
            .expect("opens")
            .delete(&[], &OtherInstalls::default());
        assert!(kept.is_ok_and(|kept| kept.is_empty()), "deleted");
        assert!(!folder.exists(), "folder and links gone");
        assert!(data.join("Managed/a.dat").exists(), "data target untouched");
        assert!(precious.exists(), "other game untouched");
    }

    /// Deletes the folder at `folder` with the files behind its links.
    #[cfg(unix)]
    fn delete_linked(folder: &Path, others: &[PathBuf]) -> Result<Vec<PathBuf>, GameError> {
        let others = OtherInstalls::new(others.to_vec());
        let install = Install::open(folder).expect("opens");
        let followed = install.delete_links(&others)?;
        install.delete(&followed, &others)
    }

    #[cfg(unix)]
    #[test]
    fn deleting_through_a_link_removes_only_the_listed_files_and_the_folders_they_emptied() {
        let (root, folder, data) = linked_data_folder();
        let outside = root.path().join("cache");
        fs::create_dir(&outside).expect("cache");
        fs::write(outside.join("mine"), b"").expect("cache file");
        std::os::unix::fs::symlink(&outside, data.join("webCaches")).expect("unlisted link");
        let unlisted = data.join("Genshin Impact Game");
        fs::create_dir(&unlisted).expect("unlisted install");
        fs::write(unlisted.join("GenshinImpact.exe"), b"").expect("its exe");
        fs::write(data.join("notes.txt"), b"mine").expect("note");

        let kept = delete_linked(&folder, &[]);
        assert!(kept.is_ok_and(|kept| kept.is_empty()), "deleted");
        assert!(!folder.exists(), "folder gone");
        assert!(
            !data.join("Managed").exists(),
            "listed file and its folder gone"
        );
        assert!(data.join("notes.txt").exists(), "note in the target kept");
        assert!(
            unlisted.join("GenshinImpact.exe").exists(),
            "unlisted install kept"
        );
        assert!(
            data.join("webCaches").is_symlink(),
            "link off the lists kept"
        );
        assert!(outside.join("mine").exists(), "nothing behind it touched");
        assert!(
            root.path().join("drive/note.txt").exists(),
            "beside the target kept"
        );
    }

    #[cfg(unix)]
    #[test]
    fn deleting_through_a_link_removes_a_target_the_listed_files_emptied() {
        let (_root, folder, data) = linked_data_folder();
        let kept = delete_linked(&folder, &[]);
        assert!(kept.is_ok_and(|kept| kept.is_empty()), "deleted");
        assert!(!data.exists(), "target gone");
    }

    #[cfg(unix)]
    #[test]
    fn a_link_shared_with_another_listed_install_is_only_unlinked_on_delete() {
        let (root, folder, data) = linked_data_folder();
        let other = root.path().join("other");
        fs::create_dir(&other).expect("other");
        fs::write(other.join("GenshinImpact.exe"), b"").expect("other exe");
        std::os::unix::fs::symlink(&data, other.join("GenshinImpact_Data")).expect("shared");

        let kept = delete_linked(&folder, std::slice::from_ref(&other));
        assert!(kept.is_ok_and(|kept| kept.is_empty()), "deleted");
        assert!(!folder.exists(), "folder and link gone");
        assert!(
            data.join("Managed/a.dat").exists(),
            "shared target untouched"
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_link_another_listed_install_shares_deeper_down_is_refused_and_only_unlinked() {
        let root = tempfile::tempdir().expect("temp dir");
        let root = dunce::canonicalize(root.path()).expect("canonical");
        let shared = root.join("drive/StreamingAssets");
        fs::create_dir_all(&shared).expect("shared");
        fs::write(shared.join("a.blk"), b"").expect("file");
        let list = r#"{"remoteName": "GenshinImpact_Data/StreamingAssets/a.blk", "md5": "", "fileSize": 1}"#;
        let [mine, theirs] = ["mine", "theirs"].map(|name| {
            let folder = root.join(name);
            fs::create_dir_all(folder.join("GenshinImpact_Data")).expect("data");
            fs::write(folder.join("GenshinImpact.exe"), b"").expect("exe");
            fs::write(folder.join("pkg_version"), list).expect("list");
            let link = folder.join("GenshinImpact_Data/StreamingAssets");
            std::os::unix::fs::symlink(&shared, link).expect("link");
            folder
        });

        let others = OtherInstalls::new(vec![theirs]);
        let install = Install::open(&mine).expect("opens");
        let refused = install.check(&others);
        assert!(
            matches!(refused, Err(GameError::Shared(_))),
            "job: {refused:?}"
        );

        let followed = install.delete_links(&others);
        assert!(followed.as_ref().is_ok_and(Vec::is_empty), "{followed:?}");
        let kept = install.delete(&[], &others);
        assert!(kept.is_ok(), "{kept:?}");
        assert!(!mine.exists(), "mine gone");
        assert!(shared.join("a.blk").exists(), "their file kept");
    }

    #[cfg(unix)]
    #[test]
    fn deleting_an_install_another_listed_one_links_into_is_refused() {
        let folder = game_folder(Region::Global);
        let plugins = folder.path().join("GenshinImpact_Data/Plugins");
        let theirs = game_folder(Region::Global);
        let link = theirs.path().join("GenshinImpact_Data/Plugins");
        fs::remove_dir(&link).expect("their plugins");
        std::os::unix::fs::symlink(&plugins, &link).expect("link");

        let others = OtherInstalls::new(vec![theirs.path().to_path_buf()]);
        let refused = Install::open(folder.path())
            .expect("opens")
            .delete(&[], &others);
        assert!(matches!(refused, Err(GameError::Shared(_))), "{refused:?}");
        assert!(plugins.exists(), "what they link to kept");
    }

    #[cfg(unix)]
    #[test]
    fn deleting_through_a_link_goes_on_when_the_emptied_target_cant_go() {
        use std::os::unix::fs::PermissionsExt;

        let (root, folder, data) = linked_data_folder();
        let drive = root.path().join("drive");
        fs::set_permissions(&drive, fs::Permissions::from_mode(0o555)).expect("read-only");
        let kept = delete_linked(&folder, &[]);
        fs::set_permissions(&drive, fs::Permissions::from_mode(0o755)).expect("writable");

        assert!(kept.is_ok_and(|kept| kept.is_empty()), "deleted");
        assert!(!folder.exists(), "folder gone");
        assert!(!data.join("Managed").exists(), "listed files gone");
        assert!(data.exists(), "target stayed");
    }

    /// Runs the test named `name` again inside a user namespace, where it can mount.
    ///
    /// Returns true inside it, after leaving the mark that shows the body ran.
    #[cfg(target_os = "linux")]
    fn in_namespace(name: &str) -> bool {
        if let Some(mark) = std::env::var_os("COMPASS_TEST_NAMESPACE") {
            fs::write(mark, b"").expect("mark");
            return true;
        }

        let test = format!(
            "{}::{name}",
            module_path!().trim_start_matches("compass_core::")
        );
        if !namespaces_work() {
            eprintln!("skipping {test}: no user namespaces here");
            return false;
        }

        let marks = tempfile::tempdir().expect("temp dir");
        let mark = marks.path().join("ran");
        let rerun = std::process::Command::new("unshare")
            .args(["--user", "--map-root-user", "--mount"])
            .arg(std::env::current_exe().expect("test binary"))
            .args(["--exact", &test, "--test-threads=1"])
            .env("COMPASS_TEST_NAMESPACE", &mark)
            .status()
            .expect("unshare runs");
        assert!(rerun.success(), "{test} failed in its namespace");
        assert!(mark.exists(), "{test} never ran in its namespace");

        false
    }

    /// Can this user make a namespace? Only a refusal skips; any other failure fails.
    #[cfg(target_os = "linux")]
    fn namespaces_work() -> bool {
        let tried = std::process::Command::new("unshare")
            .args(["--user", "--map-root-user", "--mount", "true"])
            .output()
            .expect("unshare runs");
        if tried.status.success() {
            return true;
        }

        let error = String::from_utf8_lossy(&tried.stderr);
        assert!(
            error.contains("Operation not permitted"),
            "unshare failed: {error}"
        );

        false
    }

    /// Something mounted on a folder until it drops, so the temp dir can go.
    #[cfg(target_os = "linux")]
    struct Mounted(PathBuf);

    #[cfg(target_os = "linux")]
    impl Mounted {
        fn tmpfs(dir: &Path) -> Self {
            Self::run(&["-t", "tmpfs", "compass-test"], dir)
        }

        /// Binds `from` on `dir`, which keeps the device `from` is on.
        fn bind(from: &Path, dir: &Path) -> Self {
            Self::run(&["--bind", &from.to_string_lossy()], dir)
        }

        fn run(args: &[&str], dir: &Path) -> Self {
            let mounted = std::process::Command::new("mount")
                .args(args)
                .arg(dir)
                .status()
                .expect("mount runs");
            assert!(mounted.success(), "mounted");

            Self(dir.to_path_buf())
        }
    }

    #[cfg(target_os = "linux")]
    impl Drop for Mounted {
        fn drop(&mut self) {
            let _ = std::process::Command::new("umount").arg(&self.0).status();
        }
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn deleting_with_linked_files_kept_leaves_a_mounted_folder_untouched() {
        if !in_namespace("deleting_with_linked_files_kept_leaves_a_mounted_folder_untouched") {
            return;
        }

        let dir = crowded_game_folder();
        let mounted = dir.path().join("GenshinImpact_Data/Managed");
        fs::create_dir_all(&mounted).expect("mount point");
        let _tmpfs = Mounted::tmpfs(&mounted);
        fs::write(mounted.join("a.dat"), b"").expect("listed file");
        fs::write(mounted.join("mine"), b"").expect("unlisted file");

        let kept = Install::open(dir.path())
            .expect("opens")
            .delete(&[], &OtherInstalls::default());
        assert!(kept.is_ok(), "{kept:?}");
        assert!(mounted.join("a.dat").exists(), "listed file kept");
        assert!(mounted.join("mine").exists(), "unlisted file kept");
        assert!(
            !dir.path().join("UnityPlayer.dll").exists(),
            "the rest deleted"
        );
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn deleting_with_linked_files_kept_leaves_a_bind_mount_untouched() {
        if !in_namespace("deleting_with_linked_files_kept_leaves_a_bind_mount_untouched") {
            return;
        }

        let source = tempfile::tempdir().expect("temp dir");
        fs::write(source.path().join("a.dat"), b"").expect("listed file");
        fs::write(source.path().join("mine"), b"").expect("unlisted file");
        let dir = crowded_game_folder();
        let mounted = dir.path().join("GenshinImpact_Data/Managed");
        fs::create_dir_all(&mounted).expect("mount point");
        let _bind = Mounted::bind(source.path(), &mounted);

        let kept = Install::open(dir.path())
            .expect("opens")
            .delete(&[], &OtherInstalls::default());
        assert!(kept.is_ok(), "{kept:?}");
        assert!(source.path().join("a.dat").exists(), "listed file kept");
        assert!(source.path().join("mine").exists(), "unlisted file kept");
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn deleting_linked_files_takes_only_the_listed_files_on_a_mounted_folder() {
        if !in_namespace("deleting_linked_files_takes_only_the_listed_files_on_a_mounted_folder") {
            return;
        }

        let dir = crowded_game_folder();
        let mounted = dir.path().join("GenshinImpact_Data/Managed");
        fs::create_dir_all(&mounted).expect("mount point");
        let _tmpfs = Mounted::tmpfs(&mounted);
        fs::write(mounted.join("a.dat"), b"").expect("listed file");
        fs::write(mounted.join("mine"), b"").expect("unlisted file");

        let install = Install::open(dir.path()).expect("opens");
        let followed = install
            .delete_links(&OtherInstalls::default())
            .expect("listed");
        assert_eq!(
            followed,
            [FollowedLink { link: mounted.clone(), target: mounted.clone() }],
            "the mount point is listed"
        );

        let kept = install.delete(&followed, &OtherInstalls::default());
        assert!(kept.is_ok(), "{kept:?}");
        assert!(!mounted.join("a.dat").exists(), "listed file deleted");
        assert!(mounted.join("mine").exists(), "unlisted file kept");
    }

    #[cfg(unix)]
    #[test]
    fn a_linked_patching_marker_is_replaced_not_written_through() {
        let dir = game_folder(Region::Global);
        let outside = tempfile::tempdir().expect("temp dir");
        let mine = outside.path().join("mine");
        fs::write(&mine, b"mine").expect("file");
        let marker = dir.path().join(PATCHING_MARKER);
        std::os::unix::fs::symlink(&mine, &marker).expect("link");

        Install::open(dir.path())
            .expect("opens")
            .mark_patching()
            .expect("marks");
        assert_eq!(
            fs::read(&mine).ok(),
            Some(b"mine".to_vec()),
            "target untouched"
        );
        assert!(!marker.is_symlink(), "a plain marker now");
    }

    #[cfg(unix)]
    #[test]
    fn a_linked_folder_reads_as_linked_with_a_trailing_separator_too() {
        let dir = game_folder(Region::Global);
        let links = tempfile::tempdir().expect("temp dir");
        let link = links.path().join("game");
        std::os::unix::fs::symlink(dir.path(), &link).expect("link");

        assert!(is_linked(&link), "plain");
        assert!(
            is_linked(Path::new(&format!("{}/", link.display()))),
            "trailing"
        );
        assert!(!is_linked(dir.path()), "real folder");
    }

    #[cfg(unix)]
    #[test]
    fn deleting_a_folder_holding_what_another_listed_install_uses_is_refused() {
        let root = tempfile::tempdir().expect("temp dir");
        let root = dunce::canonicalize(root.path()).expect("canonical");
        let folder = root.join("game");
        fs::create_dir_all(folder.join("GenshinImpact_Data")).expect("game");
        let shared =
            |others: &[PathBuf]| refuse_listed(&folder, &OtherInstalls::new(others.to_vec()));

        let same = shared(std::slice::from_ref(&folder));
        assert!(matches!(same, Err(GameError::Shared(_))), "same: {same:?}");

        let inside = shared(&[folder.join("nested")]);
        fs::create_dir(folder.join("nested")).expect("nested");
        let inside_now = shared(&[folder.join("nested")]);
        assert!(inside.is_ok(), "missing folders are skipped");
        assert!(
            matches!(inside_now, Err(GameError::Shared(_))),
            "inside: {inside_now:?}"
        );

        let other = root.join("other");
        fs::create_dir(&other).expect("other");
        std::os::unix::fs::symlink(
            folder.join("GenshinImpact_Data"),
            other.join("GenshinImpact_Data"),
        )
        .expect("data link");
        let data = shared(std::slice::from_ref(&other));
        assert!(matches!(data, Err(GameError::Shared(_))), "data: {data:?}");

        let elsewhere = root.join("elsewhere");
        fs::create_dir(&elsewhere).expect("elsewhere");
        assert!(shared(&[elsewhere]).is_ok(), "unrelated");

        let outer = shared(std::slice::from_ref(&root));
        assert!(outer.is_ok(), "inside another: {outer:?}");
    }

    #[cfg(windows)]
    #[test]
    fn removing_a_junction_leaves_its_target() {
        let dir = tempfile::tempdir().expect("temp dir");
        let target = dir.path().join("target");
        fs::create_dir(&target).expect("target");
        fs::write(target.join("kept"), b"").expect("file");
        let junction = dir.path().join("junction");
        let made = std::process::Command::new("cmd")
            .arg("/C")
            .arg("mklink")
            .arg("/J")
            .arg(&junction)
            .arg(&target)
            .status()
            .expect("mklink runs");
        assert!(made.success(), "junction made");

        remove_entry(&junction).expect("removes");
        assert!(junction.symlink_metadata().is_err(), "junction gone");
        assert!(target.join("kept").exists(), "target kept");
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

        let plain = dunce::canonicalize(dir.path()).expect("canonical");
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
        let root = dunce::canonicalize(root.path()).expect("canonical");
        let home = root.join("users/kobe");
        fs::create_dir_all(&home).expect("home");
        let refused = refuse_reserved(&root.join("users"), Some(&home));
        assert!(
            matches!(refused, Err(GameError::RefusedFolder(_))),
            "{refused:?}"
        );
    }

    #[cfg(unix)]
    fn followed(dir: &Path) -> Result<Vec<FollowedLink>, GameError> {
        Install::open(dir)
            .expect("opens")
            .check(&OtherInstalls::default())
    }

    #[cfg(unix)]
    #[test]
    fn a_link_off_the_written_paths_is_ignored_even_when_broken() {
        use std::os::unix::fs::symlink;

        let dir = crowded_game_folder();
        let tool = tempfile::tempdir().expect("temp dir");
        let data = dir.path().join("GenshinImpact_Data");
        symlink(tool.path(), dir.path().join("gi-dlss")).expect("tool link");
        symlink(dir.path().join("gone"), data.join("webCaches")).expect("broken link");
        symlink(dir.path(), dir.path().join("ScreenShot")).expect("loop");
        symlink(dir.path().join("gone"), data.join(PERSISTENT)).expect("broken persistent");

        let links = followed(dir.path());
        assert!(links.is_ok_and(|links| links.is_empty()), "ignored");
    }

    #[cfg(unix)]
    #[test]
    fn a_top_level_file_link_is_refused_without_the_games_file_list() {
        let dir = game_folder(Region::Global);
        let build = tempfile::tempdir().expect("temp dir");
        fs::write(build.path().join("UnityPlayer.dll"), b"mine").expect("dll");
        let link = dir.path().join("UnityPlayer.dll");
        std::os::unix::fs::symlink(build.path().join("UnityPlayer.dll"), &link).expect("link");

        let refused = followed(dir.path());
        assert!(
            matches!(&refused, Err(GameError::Link(path)) if *path == link),
            "{refused:?}"
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_hard_linked_game_file_is_refused_where_a_job_writes_in_place() {
        let (root, folder, data) = linked_data_folder();
        fs::write(folder.join("notes.txt"), b"mine").expect("note");
        fs::hard_link(folder.join("notes.txt"), root.path().join("notes")).expect("not listed");
        let install = Install::open(&folder).expect("opens");
        let links = install.check(&OtherInstalls::default()).expect("followed");
        let plain = install.refuse_hard_links(&links);
        assert!(plain.is_ok(), "{plain:?}");

        fs::hard_link(data.join("Managed/a.dat"), root.path().join("copy")).expect("hard link");
        let refused = install.refuse_hard_links(&links);
        assert!(
            matches!(&refused, Err(GameError::HardLinked(path)) if path.ends_with("Managed/a.dat")),
            "{refused:?}"
        );
    }

    #[cfg(unix)]
    #[test]
    fn the_write_probe_never_writes_through_a_link() {
        let dir = game_folder(Region::Global);
        let outside = tempfile::tempdir().expect("temp dir");
        let mine = outside.path().join("mine");
        fs::write(&mine, b"mine").expect("file");
        let probe = dir
            .path()
            .join(format!(".compass-probe-{}", std::process::id()));
        std::os::unix::fs::symlink(&mine, probe).expect("link");

        let probed = probe_writable(dir.path());
        assert!(probed.is_ok(), "{probed:?}");
        assert_eq!(
            fs::read(&mine).ok(),
            Some(b"mine".to_vec()),
            "target untouched"
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_linked_data_folder_is_followed_with_the_written_links_inside_it() {
        use std::os::unix::fs::symlink;

        let (root, folder, data) = linked_data_folder();
        let managed = data.with_file_name("managed");
        fs::rename(data.join("Managed"), &managed).expect("move");
        symlink(&managed, data.join("Managed")).expect("inner link");
        symlink(root.path().join("gone"), data.join(PERSISTENT)).expect("ignored link");

        let link = folder.join("GenshinImpact_Data");
        let links = followed(&folder).expect("followed");
        assert_eq!(
            links,
            [
                FollowedLink { link: link.clone(), target: data },
                FollowedLink { link: link.join("Managed"), target: managed },
            ]
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_file_link_on_a_listed_path_or_a_linked_staging_folder_is_refused() {
        use std::os::unix::fs::symlink;

        let outside = tempfile::tempdir().expect("temp dir");
        fs::write(outside.path().join("mine.dll"), b"mine").expect("file");
        let dll = crowded_game_folder();
        let link = dll.path().join("UnityPlayer.dll");
        fs::remove_file(&link).expect("plain dll");
        symlink(outside.path().join("mine.dll"), &link).expect("link");
        let refused = followed(dll.path());
        assert!(
            matches!(&refused, Err(GameError::Link(path)) if *path == link),
            "file: {refused:?}"
        );

        let staging = crowded_game_folder();
        symlink(outside.path(), staging.path().join(".repairing")).expect("link");
        let refused = followed(staging.path());
        assert!(
            matches!(refused, Err(GameError::Link(_))),
            "staging: {refused:?}"
        );

        let to_file = crowded_game_folder();
        let managed = to_file.path().join("GenshinImpact_Data/Managed");
        symlink(outside.path().join("mine.dll"), &managed).expect("link");
        let refused = followed(to_file.path());
        assert!(
            matches!(refused, Err(GameError::Link(_))),
            "folder to a file: {refused:?}"
        );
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
    fn a_link_into_or_above_a_listed_install_is_refused() {
        use std::os::unix::fs::symlink;

        let root = tempfile::tempdir().expect("temp dir");
        let listed = root.path().join("listed");
        fs::create_dir_all(listed.join("half")).expect("listed, no executable yet");
        let others = OtherInstalls::new(vec![listed.clone()]);

        let into = game_folder(Region::Global);
        symlink(
            listed.join("half"),
            into.path().join("GenshinImpact_Data/Managed"),
        )
        .expect("link");
        let refused = Install::open(into.path()).expect("opens").check(&others);
        assert!(
            matches!(refused, Err(GameError::Shared(_))),
            "into: {refused:?}"
        );

        let above = game_folder(Region::Global);
        symlink(root.path(), above.path().join("GenshinImpact_Data/Managed")).expect("link");
        let refused = Install::open(above.path()).expect("opens").check(&others);
        assert!(
            matches!(refused, Err(GameError::Shared(_))),
            "above: {refused:?}"
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_link_onto_another_listed_installs_data_folder_is_refused() {
        use std::os::unix::fs::symlink;

        let (root, folder, data) = linked_data_folder();
        let other = root.path().join("other");
        fs::create_dir(&other).expect("other");
        symlink(&data, other.join("GenshinImpact_Data")).expect("shared");

        let refused = Install::open(&folder)
            .expect("opens")
            .check(&OtherInstalls::new(vec![other]));
        assert!(
            matches!(&refused, Err(GameError::Shared(path)) if *path == folder.join("GenshinImpact_Data")),
            "{refused:?}"
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_linked_file_list_is_refused_like_any_written_file() {
        let outside = tempfile::tempdir().expect("temp dir");
        let theirs = outside.path().join("pkg_version");
        fs::write(&theirs, b"").expect("their list");
        let dir = crowded_game_folder();
        let list = dir.path().join("Audio_Japanese_pkg_version");
        std::os::unix::fs::symlink(&theirs, &list).expect("link");

        let refused = followed(dir.path());
        assert!(
            matches!(&refused, Err(GameError::Link(path)) if *path == list),
            "{refused:?}"
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_voice_folder_without_its_list_has_every_link_under_it_checked() {
        use std::os::unix::fs::symlink;

        let outside = tempfile::tempdir().expect("temp dir");
        fs::write(outside.path().join("mine.pck"), b"mine").expect("file");
        let dir = crowded_game_folder();
        let voice = dir
            .path()
            .join("GenshinImpact_Data/StreamingAssets/AudioAssets/Japanese");
        fs::create_dir_all(&voice).expect("voice folder");
        let pck = voice.join("1.pck");
        symlink(outside.path().join("mine.pck"), &pck).expect("file link");

        let refused = followed(dir.path());
        assert!(
            matches!(&refused, Err(GameError::Link(path)) if *path == pck),
            "file: {refused:?}"
        );

        fs::remove_file(&pck).expect("unlinked");
        symlink(outside.path(), voice.join("Banks")).expect("folder link");
        let links = followed(dir.path()).expect("followed");
        assert_eq!(links.len(), 1, "folder: {links:?}");
    }

    #[cfg(unix)]
    #[test]
    fn a_fresh_install_checks_a_linked_persistent_folder() {
        let dir = tempfile::tempdir().expect("temp dir");
        let other = game_folder(Region::Global);
        let persistent = other.path().join("GenshinImpact_Data/Persistent");
        fs::create_dir(&persistent).expect("their persistent");
        let data = dir.path().join("game/GenshinImpact_Data");
        fs::create_dir_all(&data).expect("data");
        std::os::unix::fs::symlink(&persistent, data.join(PERSISTENT)).expect("link");

        let install = Install::prepare(&dir.path().join("game"), Region::Global).expect("ok");
        let refused = install.check_fresh(&OtherInstalls::default());
        assert!(
            matches!(refused, Err(GameError::LinkIntoGame(_))),
            "{refused:?}"
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_linked_staged_preload_or_temporary_file_is_replaced_not_written_through() {
        use std::os::unix::fs::symlink;

        let dir = game_folder(Region::Global);
        let outside = tempfile::tempdir().expect("temp dir");
        let mine = outside.path().join("mine");
        fs::write(&mine, b"mine").expect("file");
        fs::create_dir(dir.path().join(".patching")).expect("staging");
        symlink(&mine, dir.path().join(STAGED_PRELOAD)).expect("record link");
        symlink(&mine, dir.path().join(CONFIG_INI_TEMPORARY)).expect("temporary link");

        let install = Install::open(dir.path()).expect("opens");
        install.write_staged_preload(&record()).expect("staged");
        install.write_version(&version("7.2.0")).expect("written");
        assert_eq!(
            fs::read(&mine).ok(),
            Some(b"mine".to_vec()),
            "target untouched"
        );
        assert!(
            !dir.path().join(STAGED_PRELOAD).is_symlink(),
            "a plain record"
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_link_back_into_the_game_or_onto_another_links_target_is_refused() {
        use std::os::unix::fs::symlink;

        let inside = game_folder(Region::Global);
        let data = inside.path().join("GenshinImpact_Data");
        symlink(data.join("Plugins"), data.join("Managed")).expect("link");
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
    fn a_broken_link_or_a_loop_of_links_on_a_written_path_is_unreachable() {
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
        let root = dunce::canonicalize(root.path()).expect("canonical");
        let home = root.join("users/kobe");
        fs::create_dir_all(&home).expect("home");
        let dir = game_folder(Region::Global);
        symlink(
            root.join("users"),
            dir.path().join("GenshinImpact_Data/users"),
        )
        .expect("link");

        let written = Written::job(dir.path(), Region::Global);
        let refused = check_links(
            dir.path(),
            &written,
            Some(&home),
            &OtherInstalls::default(),
            Purpose::Write,
        );
        assert!(
            matches!(&refused, Err(GameError::RefusedFolder(path)) if *path == root.join("users")),
            "{refused:?}"
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_read_only_link_target_is_refused_and_nothing_is_written_into_it() {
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

        let open = tempfile::tempdir().expect("temp dir");
        let free = game_folder(Region::Global);
        symlink(open.path(), free.path().join("GenshinImpact_Data/open")).expect("link");
        let links = followed(free.path()).expect("followed");
        assert_eq!(links.len(), 1, "followed");
        let written = fs::read_dir(open.path()).expect("list").count();
        assert_eq!(written, 0, "no probe in the target");
    }

    #[cfg(unix)]
    #[test]
    fn size_on_disk_counts_through_followed_links_only() {
        let (_root, folder, data) = linked_data_folder();
        fs::write(data.join("Managed/a.dat"), b"12345").expect("file");
        let list = fs::metadata(folder.join("pkg_version"))
            .expect("list")
            .len();
        let install = Install::open(&folder).expect("opens");
        let links = install.check(&OtherInstalls::default()).expect("followed");

        assert_eq!(
            install.size_on_disk(&links).ok(),
            Some(list + 5),
            "through the link"
        );
        assert_eq!(
            install.size_on_disk(&[]).ok(),
            Some(list),
            "only the list beside it"
        );
    }

    #[cfg(unix)]
    #[test]
    fn the_drive_share_counts_the_listed_files_off_the_followed_links() {
        let (_root, folder, data) = linked_data_folder();
        let list = concat!(
            r#"{"remoteName": "GenshinImpact_Data/Managed/a.dat", "md5": "", "fileSize": 5}"#,
            "\n",
            r#"{"remoteName": "UnityPlayer.dll", "md5": "", "fileSize": 3}"#,
            "\n",
        );
        fs::write(folder.join("pkg_version"), list).expect("list");
        fs::write(folder.join("UnityPlayer.dll"), b"12").expect("dll");
        fs::write(data.join("Managed/a.dat"), b"12345").expect("file");
        let install = Install::open(&folder).expect("opens");
        let links = install.check(&OtherInstalls::default()).expect("followed");
        let list = fs::metadata(folder.join("pkg_version"))
            .expect("list")
            .len();

        assert_eq!(
            install.drive_share(&links).ok(),
            Some(Some(DriveShare {
                listed: 8,
                on_drive: 3,
                present: list + 2
            })),
            "linked"
        );
        assert_eq!(
            install
                .drive_share(&[])
                .ok()
                .flatten()
                .map(|share| share.on_drive),
            Some(8),
            "nothing followed"
        );

        fs::write(
            folder.join("pkg_version"),
            r#"{"remoteName": "UnityPlayer.dll"}"#,
        )
        .expect("list");
        assert_eq!(install.drive_share(&links).ok(), Some(None), "no sizes");
    }

    #[cfg(unix)]
    #[test]
    fn a_folder_compass_cant_write_is_refused_and_the_probe_leaves_nothing() {
        use std::os::unix::fs::PermissionsExt;

        let dir = game_folder(Region::Global);
        let install = Install::open(dir.path()).expect("opens");
        fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o555)).expect("read only");
        let refused = install.check(&OtherInstalls::default());
        fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o755)).expect("writable");
        assert!(
            matches!(refused, Err(GameError::NotWritable(_))),
            "{refused:?}"
        );

        assert!(
            install.check(&OtherInstalls::default()).is_ok(),
            "writable again"
        );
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
