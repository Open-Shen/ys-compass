//! What a launch adds to the game for its server mode and mods, and putting it in place.

use std::ffi::OsString;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::{fs, io};

use md5::{Digest, Md5};
use open_shen_install::astrolabe::{self, Note};
use tracing::{debug, warn};

use super::{GameError, Install, OtherInstalls, Version, starts_with_plain};
use crate::hyp::Region;
use crate::mods::{self, InstallMods, Mod, ModsError, Placement, Plan, Target};
use crate::openshen::patch_config::{self, Change, PatchConfigError};
use crate::openshen::swap::PatchSwap;
use crate::openshen::{self, AddressError, Edition, ServerAddress, ServerMode};
use crate::settings::{self, Lenient};

/// The patch reads its settings from beside the game executable.
const PATCH_CONFIG: &str = "config.toml";

/// The backup folder of a game whose `config.ini` names no version.
const UNKNOWN_VERSION: &str = "unknown";

/// The original the patch loads from beside the game executable, and the backup's name.
const ORIGINAL: &str = "AstrolabeOrig.dll";

/// Where installers before the client's layout kept the original, beside `Astrolabe.dll`.
const LEGACY_ORIGINAL: &str = "Astrolabe.dll.orig";

/// The game's arguments, the patch it needs and where its mods go.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LaunchPlan {
    pub args: Vec<String>,
    pub edition: Option<Edition>,
    pub mods: Plan,
    /// Should a Global Open Shen launch place the GM panel, once it finds a 7.2 client?
    pub gm_overlay: bool,
}

#[derive(Debug, thiserror::Error)]
pub enum LaunchRefusal {
    #[error("the server mode was set by a newer version")]
    UnknownMode,
    #[error("hosted address: {0}")]
    Hosted(#[from] AddressError),
    #[error("mods are enabled on official servers and the ban-risk notice isn't accepted")]
    BanRisk,
    #[error(transparent)]
    Mods(#[from] ModsError),
}

/// What a launch put in the game folder, persisted before each file moves.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LaunchFiles {
    pub placement: Option<Placement>,
    pub swap: Option<PatchSwap>,
}

#[derive(Debug, thiserror::Error)]
pub enum LaunchFilesError {
    #[error(transparent)]
    Game(#[from] GameError),
    #[error(transparent)]
    Mods(#[from] ModsError),
    #[error("client patch: {0}")]
    Patch(#[source] Box<open_shen_install::Error>),
    #[error(transparent)]
    PatchConfig(#[from] PatchConfigError),
    #[error("file access: {0}")]
    Io(#[from] io::Error),
    #[error("the launch record couldn't be saved, so no file was moved")]
    NotSaved,
    #[error("a known client patch or its original is still in the game folder")]
    LeftoverPatch,
    #[error("the game was updated while patched, so the AstrolabeOrig.dll beside it is stale")]
    StaleBackup,
    #[error("{0} is a link, so the client patch can't be swapped in")]
    PatchThroughLink(PathBuf),
    #[error("nothing at hand could replace Astrolabe.dll, so it went to {}", .0.display())]
    MovedAside(PathBuf),
    /// `original`: an original sits beside the game too.
    #[error("Astrolabe.dll is neither the game's own nor a client Compass knows")]
    ForeignPatch { original: bool },
    #[error("no copy of the game's own Astrolabe.dll for {version} is at hand")]
    NeedsOfficial { version: Version },
    #[error("{} isn't the Astrolabe.dll the game's pkg_version lists", .0.display())]
    OfficialMismatch(PathBuf),
}

/// What a launch wants at `Plugins/Astrolabe.dll`.
#[derive(Clone, Copy, Debug)]
pub enum Astrolabe<'a> {
    /// An Open Shen client patch, swapped in for the launch.
    Client(&'a Path),
    /// The game's own; `known` holds the sha256 of every client Compass fetched.
    Official { known: &'a [String] },
    /// Whatever is there, for one Launch Anyway.
    AsFound,
}

impl<'a> Astrolabe<'a> {
    fn client(self) -> Option<&'a Path> {
        match self {
            Self::Client(client) => Some(client),
            Self::Official { .. } | Self::AsFound => None,
        }
    }
}

/// What sits at `Plugins/Astrolabe.dll`, judged by the md5 the game's `pkg_version` lists.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Found {
    Missing,
    Official,
    /// A client patch Compass fetched.
    Client,
    /// Not the listed md5, and not a client Compass knows.
    Foreign,
    /// No md5 is listed to judge it by, and it isn't a client Compass knows.
    Unlisted,
}

impl From<open_shen_install::Error> for LaunchFilesError {
    fn from(error: open_shen_install::Error) -> Self {
        Self::Patch(Box::new(error))
    }
}

impl LaunchFilesError {
    /// Is a file held by another process for a moment, as Windows does right after the game exits?
    pub fn is_transient(&self) -> bool {
        let io = match self {
            Self::Io(io) | Self::Game(GameError::Io(io)) | Self::Mods(ModsError::Io(io)) => io,
            Self::Patch(patch) => match &**patch {
                open_shen_install::Error::Io(io)
                | open_shen_install::Error::File { source: io, .. } => io,
                _ => return false,
            },
            _ => return false,
        };

        io.kind() == io::ErrorKind::ResourceBusy
            || cfg!(windows) && matches!(io.raw_os_error(), Some(32 | 33))
    }
}

impl LaunchFiles {
    pub fn is_clean(&self) -> bool {
        self.swap.is_none() && self.placement.as_ref().is_none_or(Placement::is_clean)
    }
}

/// Should an Official launch show the ban-risk notice first?
pub fn needs_ban_risk_notice(install: &settings::Install) -> bool {
    install.server_mode == Lenient::Known(ServerMode::Official)
        && install
            .mods
            .known()
            .is_some_and(|mods| !mods.loaded().is_empty() && !mods.ban_risk_accepted)
}

/// Plans a launch of `install`, with `library` holding every mod Compass has.
///
/// `local` is where the Local server's config file binds its HTTP listener.
pub fn launch_plan(
    install: &settings::Install,
    library: &[Mod],
    local: SocketAddr,
) -> Result<LaunchPlan, LaunchRefusal> {
    let Some(&mode) = install.server_mode.known() else {
        return Err(LaunchRefusal::UnknownMode);
    };
    if needs_ban_risk_notice(install) {
        return Err(LaunchRefusal::BanRisk);
    }

    let hosted = match (mode, &install.hosted_address) {
        (ServerMode::Hosted, Some(typed)) => Some(ServerAddress::parse(typed)?),
        _ => None,
    };
    let mut args = install.launch_args.clone();
    args.extend(openshen::launch_args(mode, hosted.as_ref(), local)?);

    // A mods table a newer version wrote launches without mods.
    let enabled: Vec<Mod> = install
        .mods
        .known()
        .into_iter()
        .flat_map(InstallMods::loaded)
        .filter_map(|id| library.iter().find(|loaded| loaded.id == *id))
        .cloned()
        .collect();
    let target = match mode {
        ServerMode::Official => Target::Official,
        _ => Target::OpenShen,
    };

    let gm_overlay = install.gm_overlay
        && target == Target::OpenShen
        && install.region.known() == Some(&Region::Global);

    Ok(LaunchPlan {
        args,
        edition: mode.patch_edition(),
        mods: mods::plan(&enabled, target)?,
        gm_overlay,
    })
}

/// Puts the mods and the patch in place, calling `persist` before each file moves.
///
/// Whatever a crash left is settled first. A failure undoes what was done.
/// An Official launch is refused while an original sits beside the game, in either layout,
/// and over an `Astrolabe.dll` that isn't the game's own, unless it's launched as found.
pub fn stage(
    game: &Install,
    others: &[PathBuf],
    mods: &Plan,
    astrolabe: Astrolabe<'_>,
    backup_root: &Path,
    files: &mut LaunchFiles,
    persist: &mut dyn FnMut(&LaunchFiles) -> bool,
) -> Result<(), LaunchFilesError> {
    let client = astrolabe.client();
    if mods.copies.is_empty() && client.is_none() && files.is_clean() {
        return refuse_leftover_patch(game, astrolabe);
    }

    refuse_while_running(game)?;
    settle(game, backup_root, files, persist)?;
    if client.is_none() {
        refuse_leftover_patch(game, astrolabe)?;
    }

    let without_theirs =
        unrecorded_gm_overlay(game, mods).or_else(|| installers_gm_panel(game, mods));
    let mods = without_theirs.as_ref().unwrap_or(mods);
    let staged = place(game, others, mods, client, backup_root, files, persist);
    if staged.is_err()
        && let Err(error) = settle(game, backup_root, files, persist)
    {
        warn!("can't undo a launch that failed halfway: {error}");
    }

    staged
}

/// Takes out a GM panel no record names when it's the kept one; any other is the user's.
///
/// With the user's in the way, the launch places neither our panel nor our entry.
fn unrecorded_gm_overlay(game: &Install, mods: &Plan) -> Option<Plan> {
    let found = game.folder().join(patch_config::GM_OVERLAY);
    if found.symlink_metadata().is_err() {
        return None;
    }

    if is_kept_gm_overlay(&found, mods.kept_gm_overlay.as_deref()) {
        warn!(
            "taking out {}, Compass placed it but lost the record",
            found.display()
        );
        let Err(error) = remove_gm_overlay(game, &found) else {
            return None;
        };
        warn!("couldn't take out {}: {error}", found.display());
    }

    let planned = mods
        .chainload
        .iter()
        .any(|entry| entry == patch_config::GM_OVERLAY);
    if !planned {
        return None;
    }

    warn!("leaving {} alone, Compass didn't place it", found.display());

    Some(mods.without_gm_overlay())
}

/// Leaves ours out while the installer's panel is in the game, so it never loads two.
fn installers_gm_panel(game: &Install, mods: &Plan) -> Option<Plan> {
    let theirs = game.folder().join(open_shen_install::gm::ENTRY);
    let planned = mods
        .chainload
        .iter()
        .any(|entry| entry == patch_config::GM_OVERLAY);
    if !planned || theirs.symlink_metadata().is_err() {
        return None;
    }

    warn!(
        "leaving out Compass's GM panel, {} is already in the game",
        theirs.display()
    );

    Some(mods.without_gm_overlay())
}

/// Is `found` byte for byte the kept panel?
fn is_kept_gm_overlay(found: &Path, kept: Option<&Path>) -> bool {
    let hash = |path: &Path| astrolabe::sha256_file(path).ok();
    kept.and_then(hash)
        .is_some_and(|kept| hash(found) == Some(kept))
}

fn remove_gm_overlay(game: &Install, found: &Path) -> Result<(), LaunchFilesError> {
    let config = game.folder().join(PATCH_CONFIG);
    patch_config::set_chainload_in_file(&config, patch_config::GM_OVERLAY, Change::Remove)?;

    fs::remove_file(found)?;

    // Only an empty `mods` folder goes, so the next placement records it as its own.
    if let Some(mods_dir) = found.parent() {
        fs::remove_dir(mods_dir).ok();
    }

    Ok(())
}

fn place(
    game: &Install,
    others: &[PathBuf],
    mods: &Plan,
    client: Option<&Path>,
    backup_root: &Path,
    files: &mut LaunchFiles,
    persist: &mut dyn FnMut(&LaunchFiles) -> bool,
) -> Result<(), LaunchFilesError> {
    let targets: Vec<_> = mods.copies.iter().map(|copy| copy.to.clone()).collect();
    game.launch_links(&targets, &OtherInstalls::new(others.to_vec()))?;
    if client.is_some() {
        refuse_linked_plugins(game)?;
    }

    if !mods.copies.is_empty() {
        let mut record = InstallMods::default();
        record.record_placement(mods, game.folder())?;
        files.placement = record.placement;
        save(files, persist)?;

        let placement = files.placement.as_mut().expect("recorded above");
        let placed = placement.place(game.folder());
        save(files, persist)?;
        placed?;
    }

    let Some(client) = client else {
        return Ok(());
    };

    let game_version = version_folder(game);
    let config = game.folder().join(PATCH_CONFIG);
    let chainload = patch_config::unlisted_chainload(&config, &mods.chainload)?;

    // A patch over the game's own original is taken over, with a copy kept aside.
    let prior = astrolabe::sha256_file(&astrolabe_file(game))
        .ok()
        .filter(|_| has_listed_original(game));
    if prior.is_some() {
        copy_foreign_aside(game)?;
    }

    files.swap = Some(PatchSwap {
        client_sha256: astrolabe::sha256_file(client)?,
        game_version: game_version.clone(),
        chainload: chainload.clone(),
    });
    save(files, persist)?;

    let backup = backup_root.join(&game_version);
    fs::create_dir_all(&backup)?;
    if let Err(error) =
        astrolabe::patch_game(game.folder(), client, &backup, prior.as_deref(), &log_note)
    {
        // Refused before any write: a kept record would make every later launch a leftover.
        if matches!(
            error,
            open_shen_install::Error::NotAGame
                | open_shen_install::Error::OutsideGame(_)
                | open_shen_install::Error::ForeignBackup(_)
                | open_shen_install::Error::TwoOriginals(..)
        ) {
            files.swap = None;
            save(files, persist)?;
        }

        return Err(error.into());
    }

    astrolabe::back_up(game.folder(), &backup)?;
    for entry in &chainload {
        patch_config::set_chainload_in_file(&config, entry, Change::Add)?;
    }

    Ok(())
}

/// Refuses a `Plugins` folder that resolves outside the game: the installer's swap refuses it.
fn refuse_linked_plugins(game: &Install) -> Result<(), LaunchFilesError> {
    let data = game.data_dir();
    let plugins = data.join("Plugins");
    if dunce::canonicalize(&plugins).is_ok_and(|real| !starts_with_plain(&real, game.folder())) {
        let link = if data.is_symlink() { data } else { plugins };
        return Err(LaunchFilesError::PatchThroughLink(link));
    }

    Ok(())
}

/// The backup folder's name for the game's version as `config.ini` gives it.
fn version_folder(game: &Install) -> String {
    game.finished_version()
        .ok()
        .flatten()
        .map_or_else(|| UNKNOWN_VERSION.to_owned(), |version| version.to_string())
}

/// Undoes what `files` records, keeping in it only what couldn't be undone.
///
/// With nothing recorded it touches nothing, not even the process list.
/// A swap the restore left an original behind for stays recorded: `StaleBackup` when the game's
/// version moved on since, `LeftoverPatch` when it didn't.
pub fn settle(
    game: &Install,
    backup_root: &Path,
    files: &mut LaunchFiles,
    persist: &mut dyn FnMut(&LaunchFiles) -> bool,
) -> Result<(), LaunchFilesError> {
    if files.is_clean() {
        return Ok(());
    }

    refuse_while_running(game)?;
    let mut left = None;
    if let Some(swap) = files.swap.clone() {
        let backup = backup_root.join(&swap.game_version);
        astrolabe::restore_game(game.folder(), &backup, Some(&swap.client_sha256), &log_note)?;
        if leftover_originals(game).is_empty() {
            forget_swap(game, &swap, files, persist)?;
        } else if version_folder(game) == swap.game_version {
            left = Some(LaunchFilesError::LeftoverPatch);
        } else {
            left = Some(LaunchFilesError::StaleBackup);
        }
    }

    clean_placement(game, files, persist)?;
    left.map_or(Ok(()), Err)
}

/// Moves the `AstrolabeOrig.dll` an official update left stale aside, then settles the rest.
///
/// The original stays in the backup folder too, so nothing is lost.
pub fn discard_stale_backup(
    game: &Install,
    backup_root: &Path,
    files: &mut LaunchFiles,
    persist: &mut dyn FnMut(&LaunchFiles) -> bool,
) -> Result<(), LaunchFilesError> {
    refuse_while_running(game)?;
    if let Some(swap) = files.swap.clone() {
        if version_folder(game) != swap.game_version {
            for original in leftover_originals(game) {
                move_aside(&original)?;
            }
        }
        forget_swap(game, &swap, files, persist)?;
    }

    settle(game, backup_root, files, persist)
}

/// Puts back the game's own `Astrolabe.dll`, from an original only over a client Compass knows.
///
/// Anything else live goes aside with every original, then a copy with the listed md5 goes in.
/// With none at hand it's `NeedsOfficial` and nothing moves; with no md5 or version, `MovedAside`.
/// The swap record goes either way, so it can't block the Repair that follows.
pub fn restore_leftover_patch(
    game: &Install,
    backup_root: &Path,
    known: &[String],
    files: &mut LaunchFiles,
    persist: &mut dyn FnMut(&LaunchFiles) -> bool,
) -> Result<(), LaunchFilesError> {
    refuse_while_running(game)?;
    let swap = files.swap.clone();
    let mut known = known.to_vec();
    known.extend(swap.iter().map(|swap| swap.client_sha256.clone()));

    let restored = match judge(game, &known)? {
        found @ (Found::Missing | Found::Client) => {
            let version = swap
                .as_ref()
                .map_or_else(|| version_folder(game), |swap| swap.game_version.clone());
            let current = (found == Found::Client)
                .then(|| astrolabe::sha256_file(&astrolabe_file(game)))
                .transpose()?;
            astrolabe::restore_game(
                game.folder(),
                &backup_root.join(version),
                current.as_deref(),
                &log_note,
            )?;

            put_back_listed(game, backup_root, &known)
        }
        Found::Official | Found::Foreign => put_back_listed(game, backup_root, &known),
        Found::Unlisted if leftover_originals(game).is_empty() => Ok(()),
        Found::Unlisted => {
            refuse_linked_plugins(game)?;
            Err(LaunchFilesError::MovedAside(set_aside(game)?))
        }
    };

    if let Some(swap) = swap {
        forget_swap(game, &swap, files, persist)?;
    }

    clean_placement(game, files, persist)?;

    restored
}

/// Leaves the md5 `pkg_version` lists live, from a copy at hand, with every original aside.
fn put_back_listed(
    game: &Install,
    backup_root: &Path,
    known: &[String],
) -> Result<(), LaunchFilesError> {
    let found = judge(game, known)?;
    if matches!(found, Found::Missing | Found::Unlisted) {
        return Ok(());
    }

    let relative = astrolabe_relative(game.region());
    let Some(md5) = game.listed_md5(&relative) else {
        // Only a known client gets here, one no original went back over.
        refuse_linked_plugins(game)?;
        return Err(LaunchFilesError::MovedAside(set_aside(game)?));
    };

    refuse_linked_plugins(game)?;
    if found == Found::Official {
        for original in leftover_originals(game) {
            move_aside(&original)?;
        }
        return Ok(());
    }

    if let Some(local) = local_official(game, backup_root, &md5)? {
        return put_back_official(game, &local);
    }

    // Left live until the official file is in hand, so a failed download can't leave none.
    match game.finished_version()? {
        Some(version) => Err(LaunchFilesError::NeedsOfficial { version }),
        None => Err(LaunchFilesError::MovedAside(set_aside(game)?)),
    }
}

/// Copies `official` in as `Plugins/Astrolabe.dll`, setting aside what's there and every original.
///
/// Refuses a file whose md5 isn't the one the game's `pkg_version` lists, unless the live file
/// already is `official`: then the list is stale and only the originals move.
pub fn put_back_official(game: &Install, official: &Path) -> Result<(), LaunchFilesError> {
    refuse_while_running(game)?;
    refuse_linked_plugins(game)?;

    let astro = astrolabe_file(game);
    let md5 = md5_file(official)?;
    if astro.is_file() && md5_file(&astro)? == md5 {
        warn!(
            "{} is the official file, so pkg_version is stale",
            astro.display()
        );
        for original in leftover_originals(game) {
            move_aside(&original)?;
        }

        return Ok(());
    }

    let listed = game.listed_md5(&astrolabe_relative(game.region()));
    if listed.as_deref() != Some(md5.as_str()) {
        warn!(
            "{} has md5 {md5}, pkg_version lists {listed:?}",
            official.display()
        );
        return Err(LaunchFilesError::OfficialMismatch(official.to_path_buf()));
    }

    let mut part = astro.clone().into_os_string();
    part.push(".part");
    let part = PathBuf::from(part);
    if let Err(error) = fs::copy(official, &part) {
        fs::remove_file(&part).ok();
        return Err(error.into());
    }

    let aside = if astro.symlink_metadata().is_ok() {
        let aside = move_aside(&astro)?;
        warn!("{} went to {}", astro.display(), aside.display());
        Some(aside)
    } else {
        None
    };

    if let Err(error) = fs::rename(&part, &astro) {
        if let Some(aside) = aside {
            fs::rename(&aside, &astro).ok();
        }
        fs::remove_file(&part).ok();
        return Err(error.into());
    }

    for original in leftover_originals(game) {
        move_aside(&original)?;
    }

    Ok(())
}

/// Copies the live `Astrolabe.dll` aside, so a Repair can't overwrite the only copy.
///
/// A copy already set aside isn't made again.
pub fn copy_foreign_aside(game: &Install) -> Result<(), LaunchFilesError> {
    refuse_linked_plugins(game)?;

    let astro = astrolabe_file(game);
    if !astro.is_file() {
        return Ok(());
    }

    let md5 = md5_file(&astro)?;
    let plugins = game.data_dir().join("Plugins");
    for kept in named_like(&plugins, "Astrolabe.dll.aside") {
        if kept.is_file() && md5_file(&kept)? == md5 {
            return Ok(());
        }
    }

    let aside = free_aside(&astro);
    fs::copy(&astro, &aside)?;
    warn!("{} copied to {}", astro.display(), aside.display());

    Ok(())
}

/// A copy of the game's own `Astrolabe.dll` at hand: an original, one set aside, or a backup.
fn local_official(game: &Install, backup_root: &Path, md5: &str) -> io::Result<Option<PathBuf>> {
    let plugins = game.data_dir().join("Plugins");
    let mut candidates = named_like(game.folder(), ORIGINAL);
    candidates.extend(named_like(&plugins, LEGACY_ORIGINAL));
    for backup in fs::read_dir(backup_root).into_iter().flatten().flatten() {
        candidates.extend([ORIGINAL, LEGACY_ORIGINAL].map(|name| backup.path().join(name)));
    }

    for candidate in candidates {
        if candidate.is_file() && md5_file(&candidate)? == md5 {
            return Ok(Some(candidate));
        }
    }

    Ok(None)
}

/// The files in `folder` named `name`, or `name` plus a suffix such as `.aside-2`.
fn named_like(folder: &Path, name: &str) -> Vec<PathBuf> {
    let mut found: Vec<PathBuf> = fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|entry| entry.file_name().to_string_lossy().starts_with(name))
        .map(|entry| entry.path())
        .collect();
    found.sort();

    found
}

/// Moves the live `Astrolabe.dll` and every original aside, giving where the live one went.
fn set_aside(game: &Install) -> io::Result<PathBuf> {
    let astro = astrolabe_file(game);
    let aside = move_aside(&astro)?;
    warn!("{} went to {}", astro.display(), aside.display());
    for original in leftover_originals(game) {
        let moved = move_aside(&original)?;
        warn!("{} went to {}", original.display(), moved.display());
    }

    Ok(aside)
}

fn judge(game: &Install, known: &[String]) -> io::Result<Found> {
    let astro = astrolabe_file(game);
    if !astro.is_file() {
        return Ok(Found::Missing);
    }

    let listed = game.listed_md5(&astrolabe_relative(game.region()));
    if let Some(listed) = &listed
        && md5_file(&astro)? == *listed
    {
        return Ok(Found::Official);
    }

    let sha256 = astrolabe::sha256_file(&astro)?;
    if known
        .iter()
        .any(|known| known.eq_ignore_ascii_case(&sha256))
    {
        return Ok(Found::Client);
    }

    Ok(if listed.is_some() {
        Found::Foreign
    } else {
        Found::Unlisted
    })
}

/// Where the game keeps the file a client patch replaces, spelled as `pkg_version` spells it.
pub(crate) fn astrolabe_relative(region: Region) -> String {
    format!("{}/Plugins/Astrolabe.dll", region.data_folder())
}

fn astrolabe_file(game: &Install) -> PathBuf {
    game.folder().join(astrolabe_relative(game.region()))
}

fn md5_file(path: &Path) -> io::Result<String> {
    let mut hasher = Md5::new();
    io::copy(&mut fs::File::open(path)?, &mut hasher)?;

    Ok(format!("{:x}", hasher.finalize()))
}

/// Is an original beside the game the `Astrolabe.dll` the game's `pkg_version` lists?
fn has_listed_original(game: &Install) -> bool {
    let Some(listed) = game.listed_md5(&astrolabe_relative(game.region())) else {
        return false;
    };

    leftover_originals(game)
        .iter()
        .any(|original| md5_file(original).is_ok_and(|md5| md5 == listed))
}

/// The originals an install or a launch left beside the game, in either installer's layout.
fn leftover_originals(game: &Install) -> Vec<PathBuf> {
    let plugins = game.data_dir().join("Plugins");
    [game.folder().join(ORIGINAL), plugins.join(LEGACY_ORIGINAL)]
        .into_iter()
        .filter(|path| path.exists())
        .collect()
}

/// Renames `path` to the first free `<name>.aside`, `<name>.aside-2` and so on.
fn move_aside(path: &Path) -> io::Result<PathBuf> {
    let aside = free_aside(path);
    fs::rename(path, &aside)?;

    Ok(aside)
}

fn free_aside(path: &Path) -> PathBuf {
    let named = |suffix: &str| {
        let mut name = OsString::from(path.as_os_str());
        name.push(suffix);
        PathBuf::from(name)
    };
    let mut aside = named(".aside");
    let mut taken = 1;
    while aside.exists() {
        taken += 1;
        aside = named(&format!(".aside-{taken}"));
    }

    aside
}

/// Takes the swap's chainload entries out and drops it from the record.
fn forget_swap(
    game: &Install,
    swap: &PatchSwap,
    files: &mut LaunchFiles,
    persist: &mut dyn FnMut(&LaunchFiles) -> bool,
) -> Result<(), LaunchFilesError> {
    // The original is back, so a config the user broke can't hold it hostage.
    let config = game.folder().join(PATCH_CONFIG);
    for entry in &swap.chainload {
        if let Err(error) = patch_config::set_chainload_in_file(&config, entry, Change::Remove) {
            warn!("can't take {entry} out of the patch's chainload list: {error}");
        }
    }

    files.swap = None;
    save(files, persist)
}

fn clean_placement(
    game: &Install,
    files: &mut LaunchFiles,
    persist: &mut dyn FnMut(&LaunchFiles) -> bool,
) -> Result<(), LaunchFilesError> {
    if let Some(placement) = files.placement.as_mut()
        && !placement.is_clean()
    {
        let cleaned = placement.clean(game.folder());
        if placement.is_clean() {
            files.placement = None;
        }
        save(files, persist)?;
        cleaned?;
    }

    Ok(())
}

fn refuse_leftover_patch(game: &Install, astrolabe: Astrolabe<'_>) -> Result<(), LaunchFilesError> {
    let original = !leftover_originals(game).is_empty();
    let found = match astrolabe {
        Astrolabe::Official { known } => judge(game, known)?,
        Astrolabe::Client(_) | Astrolabe::AsFound => Found::Missing,
    };

    match found {
        Found::Client => Err(LaunchFilesError::LeftoverPatch),
        Found::Foreign => Err(LaunchFilesError::ForeignPatch { original }),
        Found::Unlisted if original => Err(LaunchFilesError::ForeignPatch { original }),
        _ if original => Err(LaunchFilesError::LeftoverPatch),
        _ => Ok(()),
    }
}

fn refuse_while_running(game: &Install) -> Result<(), GameError> {
    if game.is_running() {
        return Err(GameError::GameRunning);
    }

    Ok(())
}

fn save(
    files: &LaunchFiles,
    persist: &mut dyn FnMut(&LaunchFiles) -> bool,
) -> Result<(), LaunchFilesError> {
    if persist(files) {
        Ok(())
    } else {
        Err(LaunchFilesError::NotSaved)
    }
}

fn log_note(note: Note) {
    match note {
        Note::Log(line) => debug!("{line}"),
        Note::Warn(line) => warn!("{line}"),
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::PathBuf;

    use super::*;
    use crate::hyp::Region;
    use crate::mods::{ChainloadDll, ModId, ModManifest, ProxyDll};

    const ARGS: [&str; 2] = ["-screen-fullscreen", "0"];
    const LOCAL: SocketAddr =
        SocketAddr::new(std::net::IpAddr::V4(std::net::Ipv4Addr::LOCALHOST), 8080);

    fn install(mode: ServerMode) -> settings::Install {
        settings::Install {
            server_mode: Lenient::Known(mode),
            launch_args: ARGS.map(str::to_owned).to_vec(),
            ..settings::Install::default()
        }
    }

    #[derive(Clone, Copy)]
    enum Notice {
        Accepted,
        Unaccepted,
    }

    fn with_mods(
        mut install: settings::Install,
        ids: &[&str],
        notice: Notice,
    ) -> settings::Install {
        install.mods = Lenient::Known(InstallMods {
            enabled: ids.iter().map(|id| mod_id(id)).collect(),
            ban_risk_accepted: matches!(notice, Notice::Accepted),
            ..InstallMods::default()
        });
        install
    }

    fn mod_id(id: &str) -> ModId {
        ModId::try_from(id.to_owned()).expect("valid id")
    }

    #[derive(Clone, Copy)]
    enum Loads<'a> {
        Proxy(&'a str),
        Chainload,
    }

    fn library_mod(dir: &Path, id: &str, loads: Loads<'_>) -> Mod {
        let file = "mod.dll".to_owned();
        let (proxy, chainload) = match loads {
            Loads::Proxy(name) => (Some(ProxyDll { file, name: name.to_owned() }), None),
            Loads::Chainload => (None, Some(ChainloadDll { file })),
        };

        Mod {
            id: mod_id(id),
            dir: dir.join(id),
            manifest: ModManifest {
                name: id.to_owned(),
                proxy,
                chainload,
                companion: None,
            },
        }
    }

    fn args_with(extra: &[&str]) -> Vec<String> {
        ARGS.iter()
            .chain(extra)
            .map(|arg| (*arg).to_owned())
            .collect()
    }

    #[test]
    fn official_without_mods_adds_nothing_to_the_launch() {
        let library = [library_mod(
            Path::new("/data/mods"),
            "reshade",
            Loads::Proxy("dxgi.dll"),
        )];

        let plan = launch_plan(&install(ServerMode::Official), &library, LOCAL).expect("plans");

        assert_eq!(
            plan,
            LaunchPlan { args: args_with(&[]), ..LaunchPlan::default() }
        );
    }

    #[cfg(not(windows))]
    #[test]
    fn official_without_mods_builds_the_linux_command_as_before() {
        use std::collections::BTreeMap;

        use crate::compat::{
            Companion, LaunchInput, Runner, RunnerSource, SteamRuntime, Wrappers, launch_command,
        };

        let install = install(ServerMode::Official);
        let plan = launch_plan(&install, &[], LOCAL).expect("plans");
        let runner = Runner {
            name: "GE-Proton10-26".to_owned(),
            path: PathBuf::from("/data/runners/GE-Proton10-26"),
            source: RunnerSource::Downloaded,
            runtime: Some(SteamRuntime::Sniper),
        };
        let (wrappers, env) = (Wrappers::default(), BTreeMap::new());
        let input = |args: &[String], overrides: &[String]| {
            let input = LaunchInput {
                install_dir: Path::new("/games/GI"),
                exe: "GenshinImpact.exe",
                args,
                runner: &runner,
                prefix: Path::new("/data/prefixes/global-1"),
                steamrt_root: Path::new("/data/steamrt"),
                wrappers: &wrappers,
                dll_overrides: overrides,
                companion: Companion::Off,
                env: &env,
            };
            launch_command(&input).expect("builds")
        };

        let before = input(&install.launch_args, &[]);
        let now = input(&plan.args, &plan.mods.dll_overrides);

        assert_eq!(now, before, "same command and environment");
        assert_eq!(
            now.env["WINEDLLOVERRIDES"], "lsteamclient=d",
            "no mod overrides"
        );
        assert!(
            !now.args.iter().any(|arg| arg == "--server"),
            "no server flag"
        );
    }

    #[cfg(not(windows))]
    #[test]
    fn a_proxy_mods_override_reaches_the_linux_command() {
        use std::collections::BTreeMap;

        use crate::compat::{
            Companion, LaunchInput, Runner, RunnerSource, Wrappers, launch_command,
        };

        let library = [library_mod(
            Path::new("/data/mods"),
            "reshade",
            Loads::Proxy("dxgi.dll"),
        )];
        let install = with_mods(
            install(ServerMode::Official),
            &["reshade"],
            Notice::Accepted,
        );
        let plan = launch_plan(&install, &library, LOCAL).expect("plans");
        let runner = Runner {
            name: "System Wine".to_owned(),
            path: PathBuf::from("/usr/bin/wine"),
            source: RunnerSource::SystemWine,
            runtime: None,
        };
        let (wrappers, env) = (Wrappers::default(), BTreeMap::new());
        let input = LaunchInput {
            install_dir: Path::new("/games/GI"),
            exe: "GenshinImpact.exe",
            args: &plan.args,
            runner: &runner,
            prefix: Path::new("/data/prefixes/global-1"),
            steamrt_root: Path::new("/data/steamrt"),
            wrappers: &wrappers,
            dll_overrides: &plan.mods.dll_overrides,
            companion: Companion::Off,
            env: &env,
        };

        let command = launch_command(&input).expect("builds");

        assert_eq!(command.env["WINEDLLOVERRIDES"], "lsteamclient=d;dxgi=n,b");
    }

    #[test]
    fn hosted_sends_a_bare_address_with_its_port_as_typed() {
        let mut hosted = install(ServerMode::Hosted);
        hosted.hosted_address = Some(" play.example.org:8080 ".to_owned());

        let plan = launch_plan(&hosted, &[], LOCAL).expect("plans");

        assert_eq!(
            plan.args,
            args_with(&["--server", "play.example.org:8080"]),
            "args"
        );
        assert_eq!(plan.edition, Some(Edition::Patch), "edition");
    }

    #[test]
    fn hosted_sends_a_url_as_the_patch_reads_it() {
        let mut hosted = install(ServerMode::Hosted);
        hosted.hosted_address = Some("HTTPS://play.example.org:443/os".to_owned());

        let plan = launch_plan(&hosted, &[], LOCAL).expect("plans");

        assert_eq!(
            plan.args,
            args_with(&["--server", "https://play.example.org/os"])
        );
    }

    #[test]
    fn hosted_without_a_good_address_is_refused() {
        let mut hosted = install(ServerMode::Hosted);
        let missing = launch_plan(&hosted, &[], LOCAL);
        hosted.hosted_address = Some("ftp://play.example.org".to_owned());
        let schemed = launch_plan(&hosted, &[], LOCAL);

        assert!(
            matches!(missing, Err(LaunchRefusal::Hosted(AddressError::Empty))),
            "missing: {missing:?}"
        );
        assert!(
            matches!(
                schemed,
                Err(LaunchRefusal::Hosted(AddressError::UnsupportedScheme(_)))
            ),
            "scheme: {schemed:?}"
        );
    }

    #[test]
    fn a_saved_bare_address_on_port_443_is_refused_with_its_https_url() {
        let mut hosted = install(ServerMode::Hosted);
        hosted.hosted_address = Some("play.example.net:443".to_owned());

        let refused = launch_plan(&hosted, &[], LOCAL);

        assert!(
            matches!(
                &refused,
                Err(LaunchRefusal::Hosted(AddressError::BareHttpsPort(url)))
                    if url == "https://play.example.net"
            ),
            "{refused:?}"
        );
    }

    #[test]
    fn the_local_server_is_reached_at_its_bound_address() {
        let bound = SocketAddr::from(([192, 168, 1, 5], 18080));
        let plan = launch_plan(&install(ServerMode::LocalServer), &[], bound).expect("plans");

        assert_eq!(
            plan.args,
            args_with(&["--server", "http://192.168.1.5:18080"])
        );
    }

    #[test]
    fn offline_swaps_in_its_own_edition_with_no_server_address() {
        let plan = launch_plan(&install(ServerMode::Offline), &[], LOCAL).expect("plans");

        assert_eq!(plan.edition, Some(Edition::Offline), "edition");
        assert_eq!(plan.args, args_with(&[]), "no --server");
    }

    #[test]
    fn a_mode_this_version_cant_read_is_refused() {
        let mut unknown = install(ServerMode::Official);
        unknown.server_mode = Lenient::Unknown(toml::Value::from("lan"));

        let unknown = launch_plan(&unknown, &[], LOCAL);

        assert!(
            matches!(unknown, Err(LaunchRefusal::UnknownMode)),
            "unknown: {unknown:?}"
        );
    }

    #[test]
    fn an_official_launch_with_mods_needs_the_notice_accepted() {
        let library = [library_mod(
            Path::new("/data/mods"),
            "reshade",
            Loads::Proxy("dxgi.dll"),
        )];
        let unaccepted = with_mods(
            install(ServerMode::Official),
            &["reshade"],
            Notice::Unaccepted,
        );
        let accepted = with_mods(
            install(ServerMode::Official),
            &["reshade"],
            Notice::Accepted,
        );
        let open_shen = with_mods(
            install(ServerMode::LocalServer),
            &["reshade"],
            Notice::Unaccepted,
        );

        let refused = launch_plan(&unaccepted, &library, LOCAL);
        let placed = launch_plan(&accepted, &library, LOCAL).expect("plans");
        let not_asked = launch_plan(&open_shen, &library, LOCAL);

        assert!(needs_ban_risk_notice(&unaccepted), "notice");
        assert!(
            matches!(refused, Err(LaunchRefusal::BanRisk)),
            "refused: {refused:?}"
        );
        assert_eq!(
            placed.mods.dll_overrides,
            ["dxgi=n,b"],
            "placed once accepted"
        );
        assert!(!needs_ban_risk_notice(&open_shen), "no notice in Open Shen");
        assert!(not_asked.is_ok(), "open shen: {not_asked:?}");
    }

    #[test]
    fn only_enabled_mods_in_the_library_are_planned() {
        let library = [
            library_mod(Path::new("/data/mods"), "reshade", Loads::Proxy("dxgi.dll")),
            library_mod(Path::new("/data/mods"), "gi-dlss", Loads::Chainload),
        ];
        let install = with_mods(
            install(ServerMode::LocalServer),
            &["gi-dlss", "gone"],
            Notice::Unaccepted,
        );

        let plan = launch_plan(&install, &library, LOCAL).expect("plans");

        assert_eq!(plan.mods.chainload, ["mods/gi-dlss/mod.dll"], "chainload");
        assert!(plan.mods.dll_overrides.is_empty(), "reshade stays off");
    }

    #[test]
    fn other_mods_switched_off_place_nothing_and_skip_the_notice() {
        let library = [library_mod(
            Path::new("/data/mods"),
            "reshade",
            Loads::Proxy("dxgi.dll"),
        )];
        let mut install = with_mods(
            install(ServerMode::Official),
            &["reshade"],
            Notice::Unaccepted,
        );
        if let Lenient::Known(mods) = &mut install.mods {
            mods.others_enabled = false;
        }

        let plan = launch_plan(&install, &library, LOCAL).expect("plans");

        assert!(!needs_ban_risk_notice(&install), "no notice");
        assert_eq!(plan.mods, Plan::default(), "nothing placed");

        if let Lenient::Known(mods) = &mut install.mods {
            mods.others_enabled = true;
            mods.ban_risk_accepted = true;
        }

        let replanned = launch_plan(&install, &library, LOCAL).expect("plans");

        assert_eq!(
            replanned.mods.dll_overrides,
            ["dxgi=n,b"],
            "switched back on, reshade loads"
        );
    }

    #[test]
    fn two_proxies_of_one_name_are_refused() {
        let library = [
            library_mod(Path::new("/data/mods"), "reshade", Loads::Proxy("dxgi.dll")),
            library_mod(Path::new("/data/mods"), "other", Loads::Proxy("DXGI.dll")),
        ];
        let install = with_mods(
            install(ServerMode::Official),
            &["reshade", "other"],
            Notice::Accepted,
        );

        let refused = launch_plan(&install, &library, LOCAL);

        assert!(
            matches!(
                refused,
                Err(LaunchRefusal::Mods(ModsError::ProxyConflict { .. }))
            ),
            "{refused:?}"
        );
    }

    /// A game folder, a patch, a chainload mod and a proxy mod, all in one temp folder.
    struct Bench {
        _root: tempfile::TempDir,
        game: Install,
        client: PathBuf,
        /// The client's sha256, as `known_clients` would give it.
        known: Vec<String>,
        backup_root: PathBuf,
        library: Vec<Mod>,
    }

    const ORIGINAL: &[u8] = b"the game's own Astrolabe.dll";
    const PLUGINS_ASTROLABE: &str = "GenshinImpact_Data/Plugins/Astrolabe.dll";
    const LEGACY: &str = "GenshinImpact_Data/Plugins/Astrolabe.dll.orig";
    const CLIENT: &[u8] = b"the client patch";

    impl Bench {
        fn new() -> Self {
            let root = tempfile::tempdir().expect("temp dir");
            let folder = root.path().join("game");
            let plugins = folder.join(Region::Global.data_folder()).join("Plugins");
            fs::create_dir_all(&plugins).expect("plugins");
            fs::write(folder.join(Region::Global.executable()), b"").expect("exe");
            fs::write(plugins.join("Astrolabe.dll"), ORIGINAL).expect("original");
            fs::write(folder.join("config.ini"), "[General]\ngame_version=7.2.0\n").expect("ini");

            let client = root.path().join("client.dll");
            fs::write(&client, CLIENT).expect("client");

            let mods_dir = root.path().join("mods");
            let library = vec![
                library_mod(&mods_dir, "reshade", Loads::Proxy("dxgi.dll")),
                library_mod(&mods_dir, "gi-dlss", Loads::Chainload),
            ];
            for loaded in &library {
                fs::create_dir_all(&loaded.dir).expect("mod dir");
                fs::write(loaded.dir.join("mod.dll"), loaded.id.as_str()).expect("mod file");
            }

            Self {
                game: Install::open(&folder).expect("a game folder"),
                known: vec![astrolabe::sha256_file(&client).expect("hash")],
                client,
                backup_root: root.path().join("astrolabe").join("global-1"),
                library,
                _root: root,
            }
        }

        fn path(&self, relative: &str) -> PathBuf {
            self.game.folder().join(relative)
        }

        fn astrolabe_for(&self, plan: &LaunchPlan) -> Astrolabe<'_> {
            match plan.edition {
                Some(_) => Astrolabe::Client(&self.client),
                None => Astrolabe::Official { known: &self.known },
            }
        }

        fn astrolabe(&self) -> Vec<u8> {
            fs::read(self.path("GenshinImpact_Data/Plugins/Astrolabe.dll")).expect("astrolabe")
        }

        fn open_shen_plan(&self) -> LaunchPlan {
            let install = with_mods(
                install(ServerMode::LocalServer),
                &["reshade", "gi-dlss"],
                Notice::Unaccepted,
            );
            launch_plan(&install, &self.library, LOCAL).expect("plans")
        }

        fn stage(&self, plan: &LaunchPlan, files: &mut LaunchFiles) -> Vec<LaunchFiles> {
            let mut saved = Vec::new();
            let mut persist = |files: &LaunchFiles| {
                saved.push(files.clone());
                true
            };
            stage(
                &self.game,
                &[],
                &plan.mods,
                self.astrolabe_for(plan),
                &self.backup_root,
                files,
                &mut persist,
            )
            .expect("stages");
            saved
        }

        fn settle(&self, files: &mut LaunchFiles) -> Vec<LaunchFiles> {
            let mut saved = Vec::new();
            let mut persist = |files: &LaunchFiles| {
                saved.push(files.clone());
                true
            };
            settle(&self.game, &self.backup_root, files, &mut persist).expect("settles");
            saved
        }

        fn assert_vanilla(&self) {
            assert_eq!(self.astrolabe(), ORIGINAL, "original back");
            assert!(
                !self.path("AstrolabeOrig.dll").exists(),
                "no AstrolabeOrig.dll"
            );
            assert!(!self.path("dxgi.dll").exists(), "proxy gone");
            assert!(!self.path("mods").exists(), "chainload folder gone");
            let config = fs::read_to_string(self.path(PATCH_CONFIG)).unwrap_or_default();
            assert!(
                !config.contains("gi-dlss"),
                "chainload entry gone: {config}"
            );
        }
    }

    #[test]
    fn an_open_shen_launch_swaps_in_the_patch_and_mods_then_puts_everything_back() {
        let bench = Bench::new();
        let plan = bench.open_shen_plan();
        let mut files = LaunchFiles::default();

        let saved = bench.stage(&plan, &mut files);

        assert_eq!(bench.astrolabe(), CLIENT, "patch in Plugins");
        assert_eq!(
            fs::read(bench.path("AstrolabeOrig.dll")).expect("orig"),
            ORIGINAL,
            "orig"
        );
        assert_eq!(
            fs::read(bench.path("dxgi.dll")).expect("proxy"),
            b"reshade",
            "proxy"
        );
        assert_eq!(
            fs::read(bench.path("mods/gi-dlss/mod.dll")).expect("chainload"),
            b"gi-dlss",
            "chainload file"
        );
        let config = fs::read_to_string(bench.path(PATCH_CONFIG)).expect("config");
        assert!(
            config.contains("mods/gi-dlss/mod.dll"),
            "chainload entry: {config}"
        );
        let swap = files.swap.clone().expect("swap recorded");
        assert_eq!(swap.game_version, "7.2.0", "version");
        assert_eq!(swap.chainload, ["mods/gi-dlss/mod.dll"], "entries recorded");
        assert!(
            saved
                .iter()
                .any(|record| record.swap.is_some() && record.placement.is_some()),
            "the swap was saved"
        );

        bench.settle(&mut files);

        bench.assert_vanilla();
        assert!(files.is_clean(), "record cleared: {files:?}");
    }

    #[test]
    fn each_record_is_saved_before_its_files_move() {
        let bench = Bench::new();
        let plan = bench.open_shen_plan();
        let mut files = LaunchFiles::default();
        let mut seen = Vec::new();
        let mut persist = |record: &LaunchFiles| {
            let proxy = bench.path("dxgi.dll").exists();
            let patched = bench.astrolabe() == CLIENT;
            seen.push((
                record.placement.is_some(),
                record.swap.is_some(),
                proxy,
                patched,
            ));
            true
        };

        stage(
            &bench.game,
            &[],
            &plan.mods,
            Astrolabe::Client(&bench.client),
            &bench.backup_root,
            &mut files,
            &mut persist,
        )
        .expect("stages");

        let placement_first = seen
            .iter()
            .find(|(placement, ..)| *placement)
            .expect("placement");
        let swap_first = seen.iter().find(|(_, swap, ..)| *swap).expect("swap");
        assert!(!placement_first.2, "placement saved before the proxy moved");
        assert!(!swap_first.3, "swap saved before the patch moved");
    }

    #[test]
    fn a_failed_save_moves_no_file() {
        let bench = Bench::new();
        let plan = bench.open_shen_plan();
        let mut files = LaunchFiles::default();

        let staged = stage(
            &bench.game,
            &[],
            &plan.mods,
            Astrolabe::Client(&bench.client),
            &bench.backup_root,
            &mut files,
            &mut |_| false,
        );

        assert!(
            matches!(staged, Err(LaunchFilesError::NotSaved)),
            "{staged:?}"
        );
        bench.assert_vanilla();
    }

    #[test]
    fn a_failed_swap_undoes_the_mods_already_placed() {
        let bench = Bench::new();
        let plan = bench.open_shen_plan();
        let mut files = LaunchFiles::default();
        let missing = bench.backup_root.join("no-such-client.dll");

        let staged = stage(
            &bench.game,
            &[],
            &plan.mods,
            Astrolabe::Client(&missing),
            &bench.backup_root,
            &mut files,
            &mut |_| true,
        );

        assert!(staged.is_err(), "missing patch fails");
        bench.assert_vanilla();
        assert!(files.is_clean(), "nothing left recorded: {files:?}");
    }

    const INSTALLERS_PATCH: &[u8] = b"the installer's offline patch";

    #[test]
    fn a_game_the_installer_patched_takes_ours_and_settles_to_vanilla() {
        let bench = Bench::new();
        bench.list_astrolabe(ORIGINAL);
        fs::write(bench.path(PLUGINS_ASTROLABE), INSTALLERS_PATCH).expect("installer's patch");
        fs::write(bench.path("AstrolabeOrig.dll"), ORIGINAL).expect("installer's original");
        let plan = bench.open_shen_plan();
        let mut files = LaunchFiles::default();

        try_stage(&bench, &plan, &mut files).expect("stages");

        assert_eq!(bench.astrolabe(), CLIENT, "ours in Plugins");
        let original = fs::read(bench.path("AstrolabeOrig.dll")).expect("orig");
        assert_eq!(original, ORIGINAL, "the original kept");

        bench.settle(&mut files);

        bench.assert_vanilla();
        assert!(files.is_clean(), "record cleared: {files:?}");
    }

    #[test]
    fn a_swap_refused_before_it_starts_leaves_no_record() {
        let bench = Bench::new();
        bench.list_astrolabe(ORIGINAL);
        fs::write(bench.path(PLUGINS_ASTROLABE), FOREIGN).expect("foreign");
        fs::write(bench.path("AstrolabeOrig.dll"), b"someone else's original").expect("orig");
        let plan = bench.open_shen_plan();
        let mut files = LaunchFiles::default();

        let staged = try_stage(&bench, &plan, &mut files);

        assert!(
            matches!(staged, Err(LaunchFilesError::Patch(_))),
            "{staged:?}"
        );
        assert!(files.is_clean(), "nothing left recorded: {files:?}");
        assert_eq!(bench.astrolabe(), FOREIGN, "left as found");
        assert!(
            bench.path("AstrolabeOrig.dll").is_file(),
            "their original stays"
        );
    }

    #[test]
    fn a_foreign_dll_taken_over_is_kept_aside() {
        let bench = Bench::new();
        bench.list_astrolabe(ORIGINAL);
        fs::write(bench.path(PLUGINS_ASTROLABE), FOREIGN).expect("foreign");
        fs::write(bench.path("AstrolabeOrig.dll"), ORIGINAL).expect("the game's original");
        let plan = bench.open_shen_plan();
        let mut files = LaunchFiles::default();

        try_stage(&bench, &plan, &mut files).expect("stages");
        bench.settle(&mut files);

        bench.assert_vanilla();
        assert_eq!(bench.aside(PLUGINS_ASTROLABE), FOREIGN, "never deleted");
    }

    #[cfg(unix)]
    #[test]
    fn a_swap_that_fails_after_writing_the_original_keeps_its_record() {
        use std::os::unix::fs::PermissionsExt;

        let bench = Bench::new();
        let plugins = bench.path("GenshinImpact_Data/Plugins");
        let mode = |mode| fs::set_permissions(&plugins, fs::Permissions::from_mode(mode));
        let plan = bench.open_shen_plan();
        let mut files = LaunchFiles::default();

        mode(0o555).expect("read-only Plugins");
        let staged = try_stage(&bench, &plan, &mut files);
        mode(0o755).expect("writable Plugins");

        assert!(
            matches!(staged, Err(LaunchFilesError::Patch(_))),
            "{staged:?}"
        );
        assert!(files.swap.is_some(), "record kept: {files:?}");

        bench.settle(&mut files);

        bench.assert_vanilla();
        assert!(files.is_clean(), "record cleared: {files:?}");
    }

    #[test]
    fn official_without_mods_touches_and_saves_nothing() {
        let bench = Bench::new();
        let plan =
            launch_plan(&install(ServerMode::Official), &bench.library, LOCAL).expect("plans");
        let mut files = LaunchFiles::default();

        let saved = bench.stage(&plan, &mut files);
        let settled = bench.settle(&mut files);

        assert!(saved.is_empty() && settled.is_empty(), "no save");
        assert_eq!(bench.astrolabe(), ORIGINAL, "untouched");
        assert!(!bench.path(PATCH_CONFIG).exists(), "no patch config");
    }

    fn crashed_swap(bench: &Bench) -> LaunchFiles {
        LaunchFiles {
            placement: None,
            swap: Some(PatchSwap {
                client_sha256: astrolabe::sha256_file(&bench.client).expect("hash"),
                game_version: "7.2.0".to_owned(),
                chainload: Vec::new(),
            }),
        }
    }

    #[test]
    fn a_crash_right_after_the_swap_was_saved_settles_to_vanilla() {
        let bench = Bench::new();
        let mut files = crashed_swap(&bench);

        bench.settle(&mut files);

        bench.assert_vanilla();
        assert!(files.is_clean(), "{files:?}");
    }

    #[test]
    fn a_crash_after_the_original_was_copied_settles_to_vanilla() {
        let bench = Bench::new();
        fs::write(bench.path("AstrolabeOrig.dll"), ORIGINAL).expect("orig");
        let mut files = crashed_swap(&bench);

        bench.settle(&mut files);

        bench.assert_vanilla();
        assert!(files.is_clean(), "{files:?}");
    }

    #[test]
    fn a_crash_while_the_game_ran_patched_settles_to_vanilla() {
        let bench = Bench::new();
        let plan = bench.open_shen_plan();
        let mut files = LaunchFiles::default();
        bench.stage(&plan, &mut files);
        let mut reloaded = files.clone();

        bench.settle(&mut reloaded);

        bench.assert_vanilla();
        assert!(reloaded.is_clean(), "{reloaded:?}");
    }

    #[test]
    fn a_crash_with_mods_half_placed_settles_to_vanilla() {
        let bench = Bench::new();
        let plan = bench.open_shen_plan();
        let mut record = InstallMods::default();
        record
            .record_placement(&plan.mods, bench.game.folder())
            .expect("records");
        fs::write(bench.path("dxgi.dll"), b"reshade").expect("one placed");
        let mut files = LaunchFiles { placement: record.placement, swap: None };

        bench.settle(&mut files);

        bench.assert_vanilla();
        assert!(files.is_clean(), "{files:?}");
    }

    #[test]
    fn a_new_launch_settles_what_the_last_one_left_first() {
        let bench = Bench::new();
        let plan = bench.open_shen_plan();
        let mut files = crashed_swap(&bench);
        fs::write(bench.path("AstrolabeOrig.dll"), ORIGINAL).expect("orig");

        bench.stage(&plan, &mut files);
        bench.settle(&mut files);

        bench.assert_vanilla();
    }

    fn official_plan(bench: &Bench, mods: &[&str]) -> LaunchPlan {
        let install = with_mods(install(ServerMode::Official), mods, Notice::Accepted);
        launch_plan(&install, &bench.library, LOCAL).expect("plans")
    }

    fn try_stage(
        bench: &Bench,
        plan: &LaunchPlan,
        files: &mut LaunchFiles,
    ) -> Result<(), LaunchFilesError> {
        stage(
            &bench.game,
            &[],
            &plan.mods,
            bench.astrolabe_for(plan),
            &bench.backup_root,
            files,
            &mut |_| true,
        )
    }

    #[cfg(unix)]
    #[test]
    fn a_launch_refuses_a_mods_link_into_another_game() {
        let bench = Bench::new();
        let root = bench
            .game
            .folder()
            .parent()
            .expect("the bench holds the game");
        let other = root.join("other");
        fs::create_dir_all(other.join("GenshinImpact_Data")).expect("other data");
        fs::write(other.join("GenshinImpact.exe"), b"").expect("other exe");
        std::os::unix::fs::symlink(&other, bench.path("mods")).expect("mods link");

        let staged = try_stage(&bench, &bench.open_shen_plan(), &mut LaunchFiles::default());
        assert!(
            matches!(
                staged,
                Err(LaunchFilesError::Game(GameError::LinkIntoGame(_)))
            ),
            "{staged:?}"
        );
        assert!(
            !other.join("gi-dlss").exists(),
            "nothing placed in the other game"
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_patch_launch_refuses_a_plugins_folder_linked_out_of_the_game() {
        let bench = Bench::new();
        let root = bench
            .game
            .folder()
            .parent()
            .expect("the bench holds the game");
        let moved = root.join("Plugins");
        fs::rename(bench.path("GenshinImpact_Data/Plugins"), &moved).expect("move");
        let plugins = bench.path("GenshinImpact_Data/Plugins");
        std::os::unix::fs::symlink(&moved, &plugins).expect("plugins link");

        let staged = try_stage(&bench, &bench.open_shen_plan(), &mut LaunchFiles::default());
        assert!(
            matches!(&staged, Err(LaunchFilesError::PatchThroughLink(path)) if *path == plugins),
            "{staged:?}"
        );
        assert_eq!(
            fs::read(moved.join("Astrolabe.dll")).ok(),
            Some(ORIGINAL.to_vec())
        );
    }

    #[test]
    fn an_official_launch_is_refused_while_astrolabe_orig_sits_beside_the_game() {
        let bench = Bench::new();
        fs::write(
            bench.path("GenshinImpact_Data/Plugins/Astrolabe.dll"),
            CLIENT,
        )
        .expect("patch");
        fs::write(bench.path("AstrolabeOrig.dll"), ORIGINAL).expect("orig");

        for mods in [&[][..], &["reshade"][..]] {
            let plan = official_plan(&bench, mods);
            let mut files = LaunchFiles::default();

            let staged = try_stage(&bench, &plan, &mut files);

            assert!(
                matches!(staged, Err(LaunchFilesError::LeftoverPatch)),
                "{mods:?}: {staged:?}"
            );
            assert!(!bench.path("dxgi.dll").exists(), "{mods:?}: no mod placed");
            assert!(files.is_clean(), "{mods:?}: nothing recorded");
        }
    }

    #[test]
    fn an_official_launch_is_refused_while_an_old_installer_original_sits_in_plugins() {
        let bench = Bench::new();
        fs::write(bench.path(PLUGINS_ASTROLABE), CLIENT).expect("patch");
        fs::write(bench.path(LEGACY), ORIGINAL).expect("legacy orig");

        let plan = official_plan(&bench, &[]);
        let staged = try_stage(&bench, &plan, &mut LaunchFiles::default());

        assert!(
            matches!(staged, Err(LaunchFilesError::LeftoverPatch)),
            "{staged:?}"
        );
    }

    fn restore(
        bench: &Bench,
        known: &[&[u8]],
        files: &mut LaunchFiles,
    ) -> Result<(), LaunchFilesError> {
        let known: Vec<String> = known.iter().map(|bytes| sha256(bytes)).collect();
        restore_leftover_patch(&bench.game, &bench.backup_root, &known, files, &mut |_| {
            true
        })
    }

    fn sha256(bytes: &[u8]) -> String {
        let file = tempfile::NamedTempFile::new().expect("temp file");
        fs::write(file.path(), bytes).expect("write");
        astrolabe::sha256_file(file.path()).expect("hash")
    }

    #[test]
    fn restoring_over_a_known_client_puts_the_original_back() {
        let bench = Bench::new();
        fs::write(bench.path(PLUGINS_ASTROLABE), CLIENT).expect("patch");
        fs::write(bench.path("AstrolabeOrig.dll"), ORIGINAL).expect("orig");

        restore(
            &bench,
            &[b"another build", CLIENT],
            &mut LaunchFiles::default(),
        )
        .expect("restores");

        bench.assert_vanilla();
        let plan = official_plan(&bench, &[]);
        assert!(
            try_stage(&bench, &plan, &mut LaunchFiles::default()).is_ok(),
            "plays"
        );
    }

    #[test]
    fn restoring_with_no_astrolabe_puts_the_original_back() {
        let bench = Bench::new();
        fs::remove_file(bench.path(PLUGINS_ASTROLABE)).expect("no dll");
        fs::write(bench.path("AstrolabeOrig.dll"), ORIGINAL).expect("orig");

        restore(&bench, &[], &mut LaunchFiles::default()).expect("restores");

        bench.assert_vanilla();
    }

    #[test]
    fn restoring_over_a_listed_update_moves_every_original_aside() {
        let bench = Bench::new();
        fs::write(bench.path(PLUGINS_ASTROLABE), UPDATED).expect("update");
        bench.list_astrolabe(UPDATED);
        fs::write(bench.path("AstrolabeOrig.dll"), ORIGINAL).expect("orig");
        fs::write(bench.path(LEGACY), ORIGINAL).expect("legacy orig");
        fs::write(bench.path("AstrolabeOrig.dll.aside"), b"an earlier one").expect("taken");
        let mut files = crashed_swap(&bench);

        restore(&bench, &[CLIENT], &mut files).expect("restores");

        let aside = bench.path("AstrolabeOrig.dll.aside-2");
        assert_eq!(
            fs::read(&aside).expect("aside"),
            ORIGINAL,
            "never over a file"
        );
        assert_eq!(
            fs::read(bench.path("AstrolabeOrig.dll.aside")).expect("earlier"),
            b"an earlier one"
        );
        assert_eq!(
            fs::read(bench.path(&format!("{LEGACY}.aside"))).expect("legacy aside"),
            ORIGINAL
        );
        assert!(!bench.path("AstrolabeOrig.dll").exists(), "beside the exe");
        assert!(!bench.path(LEGACY).exists(), "in Plugins");
        assert_eq!(bench.astrolabe(), UPDATED, "the update left alone");
        assert!(files.is_clean(), "the record can't block Repair: {files:?}");
        let plan = official_plan(&bench, &[]);
        assert!(
            try_stage(&bench, &plan, &mut LaunchFiles::default()).is_ok(),
            "no longer refused"
        );
    }

    #[test]
    fn restoring_trusts_the_client_its_own_record_names() {
        let bench = Bench::new();
        let plan = bench.open_shen_plan();
        let mut files = LaunchFiles::default();
        bench.stage(&plan, &mut files);

        restore(&bench, &[], &mut files).expect("restores");

        bench.assert_vanilla();
        assert!(files.is_clean(), "{files:?}");
    }

    fn md5(bytes: &[u8]) -> String {
        format!("{:x}", Md5::digest(bytes))
    }

    impl Bench {
        /// Lists the md5 of `bytes` for `Plugins/Astrolabe.dll` in the game's `pkg_version`.
        fn list_astrolabe(&self, bytes: &[u8]) {
            let line = format!(
                r#"{{"remoteName": "{PLUGINS_ASTROLABE}", "md5": "{}", "fileSize": {}}}"#,
                md5(bytes),
                bytes.len()
            );
            fs::write(self.path("pkg_version"), line).expect("list");
        }

        fn aside(&self, relative: &str) -> Vec<u8> {
            fs::read(self.path(&format!("{relative}.aside"))).expect("set aside")
        }
    }

    const FOREIGN: &[u8] = b"another server's patch";

    fn judged(bench: &Bench, known: &[&[u8]]) -> Found {
        let known: Vec<String> = known.iter().map(|bytes| sha256(bytes)).collect();
        judge(&bench.game, &known).expect("reads")
    }

    #[test]
    fn judge_tells_the_games_own_dll_from_a_client_and_a_foreign_one() {
        let bench = Bench::new();
        assert_eq!(judged(&bench, &[]), Found::Unlisted, "nothing listed");

        bench.list_astrolabe(ORIGINAL);
        assert_eq!(judged(&bench, &[]), Found::Official, "the listed md5");

        fs::write(bench.path(PLUGINS_ASTROLABE), CLIENT).expect("patch");
        assert_eq!(judged(&bench, &[CLIENT]), Found::Client, "a known client");
        assert_eq!(judged(&bench, &[]), Found::Foreign, "someone else's");

        fs::remove_file(bench.path(PLUGINS_ASTROLABE)).expect("gone");
        assert_eq!(judged(&bench, &[]), Found::Missing, "missing");
    }

    #[test]
    fn an_official_launch_refuses_a_foreign_dll_with_or_without_an_original() {
        let bench = Bench::new();
        bench.list_astrolabe(ORIGINAL);
        fs::write(bench.path(PLUGINS_ASTROLABE), FOREIGN).expect("foreign");
        let plan = official_plan(&bench, &[]);

        let staged = try_stage(&bench, &plan, &mut LaunchFiles::default());
        assert!(
            matches!(
                staged,
                Err(LaunchFilesError::ForeignPatch { original: false })
            ),
            "{staged:?}"
        );

        fs::write(bench.path("AstrolabeOrig.dll"), ORIGINAL).expect("orig");
        let staged = try_stage(&bench, &plan, &mut LaunchFiles::default());
        assert!(
            matches!(
                staged,
                Err(LaunchFilesError::ForeignPatch { original: true })
            ),
            "{staged:?}"
        );
        assert_eq!(bench.astrolabe(), FOREIGN, "nothing moved");
    }

    #[test]
    fn an_official_launch_passes_the_listed_dll_and_one_nothing_lists() {
        let bench = Bench::new();
        let plan = official_plan(&bench, &[]);
        let staged = try_stage(&bench, &plan, &mut LaunchFiles::default());
        assert!(staged.is_ok(), "no list: {staged:?}");

        bench.list_astrolabe(ORIGINAL);
        let staged = try_stage(&bench, &plan, &mut LaunchFiles::default());
        assert!(staged.is_ok(), "the listed md5: {staged:?}");
    }

    #[test]
    fn an_official_launch_refuses_a_known_client_with_no_original_as_a_leftover() {
        let bench = Bench::new();
        bench.list_astrolabe(ORIGINAL);
        fs::write(bench.path(PLUGINS_ASTROLABE), CLIENT).expect("patch");
        let plan = official_plan(&bench, &[]);

        let staged = try_stage(&bench, &plan, &mut LaunchFiles::default());

        assert!(
            matches!(staged, Err(LaunchFilesError::LeftoverPatch)),
            "{staged:?}"
        );
    }

    #[test]
    fn launch_anyway_starts_over_a_foreign_dll_but_not_over_an_original() {
        let bench = Bench::new();
        bench.list_astrolabe(ORIGINAL);
        fs::write(bench.path(PLUGINS_ASTROLABE), FOREIGN).expect("foreign");
        let plan = official_plan(&bench, &[]);
        let anyway = || {
            stage(
                &bench.game,
                &[],
                &plan.mods,
                Astrolabe::AsFound,
                &bench.backup_root,
                &mut LaunchFiles::default(),
                &mut |_| true,
            )
        };

        assert!(anyway().is_ok(), "launches as found");
        assert_eq!(bench.astrolabe(), FOREIGN, "left in place");

        fs::write(bench.path("AstrolabeOrig.dll"), ORIGINAL).expect("orig");
        let staged = anyway();
        assert!(
            matches!(staged, Err(LaunchFilesError::LeftoverPatch)),
            "an original still refuses: {staged:?}"
        );
    }

    #[test]
    fn restoring_a_foreign_dll_puts_back_a_listed_original_and_keeps_the_foreign_one_aside() {
        let bench = Bench::new();
        bench.list_astrolabe(ORIGINAL);
        fs::write(bench.path(PLUGINS_ASTROLABE), FOREIGN).expect("foreign");
        fs::write(bench.path("AstrolabeOrig.dll"), ORIGINAL).expect("orig");

        restore(&bench, &[CLIENT], &mut LaunchFiles::default()).expect("restores");

        assert_eq!(bench.astrolabe(), ORIGINAL, "the listed one is back");
        assert_eq!(bench.aside(PLUGINS_ASTROLABE), FOREIGN, "never deleted");
        assert_eq!(bench.aside("AstrolabeOrig.dll"), ORIGINAL, "the copy kept");
        assert!(
            !bench.path("AstrolabeOrig.dll").exists(),
            "none beside the game"
        );
        assert!(
            !bench.path(&format!("{PLUGINS_ASTROLABE}.part")).exists(),
            "no part file"
        );
        let plan = official_plan(&bench, &[]);
        let staged = try_stage(&bench, &plan, &mut LaunchFiles::default());
        assert!(staged.is_ok(), "plays: {staged:?}");
    }

    #[test]
    fn restoring_a_foreign_dll_takes_the_installs_backup() {
        let bench = Bench::new();
        bench.list_astrolabe(ORIGINAL);
        fs::write(bench.path(PLUGINS_ASTROLABE), FOREIGN).expect("foreign");
        let backup = bench.backup_root.join("7.1.0").join("AstrolabeOrig.dll");
        fs::create_dir_all(backup.parent().expect("a folder")).expect("backup folder");
        fs::write(&backup, ORIGINAL).expect("backup");

        restore(&bench, &[], &mut LaunchFiles::default()).expect("restores");

        assert_eq!(bench.astrolabe(), ORIGINAL, "from the backup");
        assert_eq!(bench.aside(PLUGINS_ASTROLABE), FOREIGN, "never deleted");
        assert!(backup.is_file(), "the backup stays");
    }

    #[test]
    fn restoring_a_foreign_dll_with_no_copy_at_hand_moves_nothing_until_the_official_one_is_in() {
        let bench = Bench::new();
        bench.list_astrolabe(ORIGINAL);
        fs::write(bench.path(PLUGINS_ASTROLABE), FOREIGN).expect("foreign");
        fs::write(bench.path("AstrolabeOrig.dll"), b"an older original").expect("orig");
        let plan = official_plan(&bench, &[]);

        for attempt in ["first", "after a failed download"] {
            let restored = restore(&bench, &[], &mut LaunchFiles::default());

            let Err(LaunchFilesError::NeedsOfficial { version }) = restored else {
                panic!("{attempt}: {restored:?}");
            };
            assert_eq!(version.to_string(), "7.2.0", "{attempt}");
            assert_eq!(bench.astrolabe(), FOREIGN, "{attempt}: nothing moved");
            let staged = try_stage(&bench, &plan, &mut LaunchFiles::default());
            assert!(
                matches!(
                    staged,
                    Err(LaunchFilesError::ForeignPatch { original: true })
                ),
                "{attempt}: still refused: {staged:?}"
            );
        }

        let fetched = bench.game.folder().with_file_name("fetched.dll");
        fs::write(&fetched, ORIGINAL).expect("fetched");
        put_back_official(&bench.game, &fetched).expect("places");

        assert_eq!(bench.astrolabe(), ORIGINAL, "placed");
        assert_eq!(bench.aside(PLUGINS_ASTROLABE), FOREIGN, "never deleted");
        assert_eq!(bench.aside("AstrolabeOrig.dll"), b"an older original");
        let staged = try_stage(&bench, &plan, &mut LaunchFiles::default());
        assert!(staged.is_ok(), "plays: {staged:?}");
    }

    #[test]
    fn restoring_an_unlisted_dll_beside_an_original_moves_both_aside() {
        let bench = Bench::new();
        fs::write(bench.path(PLUGINS_ASTROLABE), FOREIGN).expect("foreign");
        fs::write(bench.path("AstrolabeOrig.dll"), ORIGINAL).expect("orig");

        let restored = restore(&bench, &[], &mut LaunchFiles::default());

        let Err(LaunchFilesError::MovedAside(aside)) = restored else {
            panic!("{restored:?}");
        };
        assert_eq!(aside, bench.path(&format!("{PLUGINS_ASTROLABE}.aside")));
        assert_eq!(fs::read(&aside).expect("aside"), FOREIGN, "never deleted");
        assert!(!bench.path(PLUGINS_ASTROLABE).exists(), "not left live");
        assert_eq!(bench.aside("AstrolabeOrig.dll"), ORIGINAL);
    }

    #[test]
    fn restoring_a_known_client_with_nothing_to_put_back_moves_it_aside() {
        let bench = Bench::new();
        fs::write(bench.path(PLUGINS_ASTROLABE), CLIENT).expect("patch");
        let plan = official_plan(&bench, &[]);
        let staged = try_stage(&bench, &plan, &mut LaunchFiles::default());
        assert!(
            matches!(staged, Err(LaunchFilesError::LeftoverPatch)),
            "{staged:?}"
        );

        let restored = restore(&bench, &[CLIENT], &mut LaunchFiles::default());

        let Err(LaunchFilesError::MovedAside(aside)) = restored else {
            panic!("{restored:?}");
        };
        assert_eq!(fs::read(&aside).expect("aside"), CLIENT, "never deleted");
        let staged = try_stage(&bench, &plan, &mut LaunchFiles::default());
        assert!(staged.is_ok(), "no longer refused: {staged:?}");
    }

    #[test]
    fn a_foreign_dll_is_copied_aside_once_and_stays_live() {
        let bench = Bench::new();
        fs::write(bench.path(PLUGINS_ASTROLABE), FOREIGN).expect("foreign");

        copy_foreign_aside(&bench.game).expect("copies");
        copy_foreign_aside(&bench.game).expect("copies again");

        assert_eq!(bench.astrolabe(), FOREIGN, "still live");
        assert_eq!(bench.aside(PLUGINS_ASTROLABE), FOREIGN, "kept aside");
        let second = bench.path(&format!("{PLUGINS_ASTROLABE}.aside-2"));
        assert!(!second.exists(), "copied once");
    }

    #[test]
    fn a_dll_goes_aside_under_the_first_free_name() {
        let bench = Bench::new();
        let astro = bench.path(PLUGINS_ASTROLABE);
        fs::write(bench.path(&format!("{PLUGINS_ASTROLABE}.aside")), b"first").expect("taken");

        let aside = move_aside(&astro).expect("moves");

        assert_eq!(aside, bench.path(&format!("{PLUGINS_ASTROLABE}.aside-2")));
        assert_eq!(fs::read(&aside).expect("aside"), ORIGINAL);
        assert!(!astro.exists(), "moved");
    }

    #[test]
    fn putting_back_refuses_a_file_pkg_version_doesnt_list_and_leaves_no_part() {
        let bench = Bench::new();
        bench.list_astrolabe(ORIGINAL);
        fs::write(bench.path(PLUGINS_ASTROLABE), FOREIGN).expect("foreign");
        let fetched = bench.game.folder().with_file_name("fetched.dll");
        fs::write(&fetched, b"the wrong tag").expect("fetched");
        let part = bench.path(&format!("{PLUGINS_ASTROLABE}.part"));

        let placed = put_back_official(&bench.game, &fetched);

        assert!(
            matches!(placed, Err(LaunchFilesError::OfficialMismatch(_))),
            "{placed:?}"
        );
        assert_eq!(bench.astrolabe(), FOREIGN, "nothing moved");
        assert!(!part.exists(), "no part file");

        fs::write(&fetched, ORIGINAL).expect("the right tag");
        put_back_official(&bench.game, &fetched).expect("places");

        assert_eq!(bench.astrolabe(), ORIGINAL, "placed");
        assert_eq!(bench.aside(PLUGINS_ASTROLABE), FOREIGN, "never deleted");
        assert!(!part.exists(), "no part file");
    }

    #[test]
    fn putting_back_the_live_file_keeps_it_when_pkg_version_is_stale() {
        let bench = Bench::new();
        bench.list_astrolabe(b"what an older build shipped");
        fs::write(bench.path("AstrolabeOrig.dll"), b"an older original").expect("orig");
        let fetched = bench.game.folder().with_file_name("fetched.dll");
        fs::write(&fetched, ORIGINAL).expect("fetched");

        put_back_official(&bench.game, &fetched).expect("keeps it");

        assert_eq!(bench.astrolabe(), ORIGINAL, "left live");
        assert!(
            !bench.path(&format!("{PLUGINS_ASTROLABE}.aside")).exists(),
            "not set aside"
        );
        assert_eq!(bench.aside("AstrolabeOrig.dll"), b"an older original");
    }

    #[cfg(unix)]
    #[test]
    fn putting_back_refuses_a_plugins_folder_linked_out_of_the_game() {
        let bench = Bench::new();
        bench.list_astrolabe(ORIGINAL);
        let root = bench
            .game
            .folder()
            .parent()
            .expect("the bench holds the game");
        let moved = root.join("Plugins");
        fs::rename(bench.path("GenshinImpact_Data/Plugins"), &moved).expect("move");
        std::os::unix::fs::symlink(&moved, bench.path("GenshinImpact_Data/Plugins"))
            .expect("plugins link");
        let fetched = root.join("fetched.dll");
        fs::write(&fetched, ORIGINAL).expect("fetched");

        let placed = put_back_official(&bench.game, &fetched);

        assert!(
            matches!(placed, Err(LaunchFilesError::PatchThroughLink(_))),
            "{placed:?}"
        );
        assert!(!moved.join("Astrolabe.dll.aside").exists(), "nothing moved");
    }

    const UPDATED: &[u8] = b"the game's next Astrolabe.dll";

    impl Bench {
        /// `HoYoPlay` updating the patched folder: a new `Astrolabe.dll` and version.
        fn update_game(&self) {
            fs::write(self.path(PLUGINS_ASTROLABE), UPDATED).expect("update");
            fs::write(self.path("config.ini"), "[General]\ngame_version=7.3.0\n").expect("ini");
        }
    }

    #[test]
    fn a_swap_an_official_update_overtook_stays_recorded_as_a_stale_backup() {
        let bench = Bench::new();
        let plan = bench.open_shen_plan();
        let mut files = LaunchFiles::default();
        bench.stage(&plan, &mut files);
        bench.update_game();

        let settled = settle(&bench.game, &bench.backup_root, &mut files, &mut |_| true);

        assert!(
            matches!(settled, Err(LaunchFilesError::StaleBackup)),
            "{settled:?}"
        );
        assert!(files.swap.is_some(), "swap kept");
        assert!(files.placement.is_none(), "mods still cleaned");
        assert!(!bench.path("dxgi.dll").exists(), "proxy gone");
        assert_eq!(bench.astrolabe(), UPDATED, "update left alone");
    }

    #[test]
    fn a_stale_backup_keeps_its_record_with_the_backup_copy_gone() {
        let bench = Bench::new();
        let plan = bench.open_shen_plan();
        let mut files = LaunchFiles::default();
        bench.stage(&plan, &mut files);
        bench.update_game();
        fs::remove_dir_all(bench.backup_root.join("7.2.0")).expect("backup gone");

        let settled = settle(&bench.game, &bench.backup_root, &mut files, &mut |_| true);

        assert!(
            matches!(settled, Err(LaunchFilesError::StaleBackup)),
            "{settled:?}"
        );
        assert!(files.swap.is_some(), "swap kept");
        assert_eq!(
            fs::read(bench.path("AstrolabeOrig.dll")).expect("orig"),
            ORIGINAL
        );
    }

    #[test]
    fn the_backup_folder_isnt_named_from_the_executable() {
        let bench = Bench::new();
        fs::remove_file(bench.path("config.ini")).expect("no ini");
        fs::write(bench.path("GenshinImpact.exe"), b"\0OSRELWin7.2.0\0").expect("exe");

        assert_eq!(version_folder(&bench.game), UNKNOWN_VERSION);
        assert!(!bench.path("config.ini").exists(), "nothing written");
    }

    #[test]
    fn another_dll_at_the_same_version_isnt_stale_and_keeps_the_record() {
        let bench = Bench::new();
        let plan = bench.open_shen_plan();
        let mut files = LaunchFiles::default();
        bench.stage(&plan, &mut files);
        fs::write(bench.path(PLUGINS_ASTROLABE), b"a dev build").expect("dev build");

        let settled = settle(&bench.game, &bench.backup_root, &mut files, &mut |_| true);

        assert!(
            matches!(settled, Err(LaunchFilesError::LeftoverPatch)),
            "{settled:?}"
        );
        assert!(files.swap.is_some(), "swap kept");
        assert_eq!(
            fs::read(bench.path("AstrolabeOrig.dll")).expect("orig"),
            ORIGINAL
        );
    }

    #[test]
    fn discarding_a_stale_backup_lets_the_next_open_shen_launch_patch_the_update() {
        let bench = Bench::new();
        let plan = bench.open_shen_plan();
        let mut files = LaunchFiles::default();
        bench.stage(&plan, &mut files);
        bench.update_game();
        let _ = settle(&bench.game, &bench.backup_root, &mut files, &mut |_| true);

        discard_stale_backup(&bench.game, &bench.backup_root, &mut files, &mut |_| true)
            .expect("discards");

        assert!(files.is_clean(), "{files:?}");
        assert!(
            !bench.path("AstrolabeOrig.dll").exists(),
            "stale copy moved"
        );
        assert_eq!(
            fs::read(bench.path("AstrolabeOrig.dll.aside")).expect("aside"),
            ORIGINAL,
            "never deleted"
        );
        assert_eq!(bench.astrolabe(), UPDATED, "update kept");
        assert!(
            bench
                .backup_root
                .join("7.2.0")
                .join("AstrolabeOrig.dll")
                .is_file(),
            "the old original stays backed up"
        );
        bench.stage(&plan, &mut files);
        assert_eq!(bench.astrolabe(), CLIENT, "patched again");
    }

    #[test]
    fn only_a_held_file_is_transient() {
        let busy = io::Error::from(io::ErrorKind::ResourceBusy);
        assert!(LaunchFilesError::Io(busy).is_transient(), "busy");
        let held = io::Error::from(io::ErrorKind::ResourceBusy);
        let moved = open_shen_install::Error::File {
            action: "move into",
            path: PathBuf::new(),
            source: held,
        };
        assert!(
            LaunchFilesError::from(moved).is_transient(),
            "inside the patch's error"
        );
        let missing = io::Error::from(io::ErrorKind::NotFound);
        assert!(!LaunchFilesError::Io(missing).is_transient(), "missing");
        assert!(!LaunchFilesError::LeftoverPatch.is_transient(), "refusal");
        #[cfg(windows)]
        assert!(
            LaunchFilesError::Io(io::Error::from_raw_os_error(32)).is_transient(),
            "sharing violation"
        );
    }

    #[test]
    fn settling_keeps_a_chainload_entry_the_user_listed_before_the_launch() {
        let bench = Bench::new();
        let plan = bench.open_shen_plan();
        let theirs = "chainload = [\"mods/gi-dlss/mod.dll\"]\n";
        fs::write(bench.path(PATCH_CONFIG), theirs).expect("their config");
        let mut files = LaunchFiles::default();

        bench.stage(&plan, &mut files);
        assert!(
            files
                .swap
                .as_ref()
                .is_some_and(|swap| swap.chainload.is_empty()),
            "{files:?}"
        );
        bench.settle(&mut files);

        assert_eq!(
            fs::read_to_string(bench.path(PATCH_CONFIG)).expect("config"),
            theirs
        );
    }

    #[test]
    fn the_gm_panel_is_planned_only_for_a_global_install_in_an_open_shen_mode() {
        use ServerMode::{Hosted, LocalServer, Official, Offline};

        let cases = [
            (Official, Some(Region::Global), false, "official"),
            (Offline, Some(Region::Global), true, "offline"),
            (Hosted, Some(Region::Global), true, "hosted"),
            (LocalServer, Some(Region::Global), true, "local"),
            (LocalServer, Some(Region::Cn), false, "cn"),
            (LocalServer, None, false, "an unread region"),
        ];

        for (mode, region, planned, case) in cases {
            let mut install = settings::Install {
                gm_overlay: true,
                hosted_address: Some("play.example.org".to_owned()),
                ..install(mode)
            };

            install.region = region.map_or_else(|| Lenient::Unknown("mars".into()), Lenient::Known);
            let plan = launch_plan(&install, &[], LOCAL).expect("plans");
            assert_eq!(plan.gm_overlay, planned, "{case}");

            install.gm_overlay = false;
            let plan = launch_plan(&install, &[], LOCAL).expect("plans");
            assert!(!plan.gm_overlay, "{case}, switched off");
        }
    }

    #[test]
    fn a_gm_launch_places_the_panel_and_its_entry_then_takes_both_out() {
        let bench = Bench::new();
        let panel = bench.client.with_file_name("gm_overlay.dll");
        fs::write(&panel, b"the GM panel").expect("panel");
        let mut plan = bench.open_shen_plan();
        plan.mods.add_gm_overlay(panel);
        let mut files = LaunchFiles::default();

        bench.stage(&plan, &mut files);

        assert_eq!(
            fs::read(bench.path(patch_config::GM_OVERLAY)).expect("placed"),
            b"the GM panel"
        );
        let config = fs::read_to_string(bench.path(PATCH_CONFIG)).expect("config");
        assert!(config.contains(patch_config::GM_OVERLAY), "{config}");

        bench.settle(&mut files);

        bench.assert_vanilla();
        let config = fs::read_to_string(bench.path(PATCH_CONFIG)).unwrap_or_default();
        assert!(!config.contains("gm_overlay"), "{config}");
        assert!(files.is_clean(), "record cleared: {files:?}");
    }

    #[test]
    fn a_gm_panel_already_in_the_game_folder_is_left_alone_and_the_launch_goes_on() {
        let bench = Bench::new();
        let panel = bench.client.with_file_name("gm_overlay.dll");
        fs::write(&panel, b"the GM panel").expect("panel");
        let theirs = bench.path(patch_config::GM_OVERLAY);
        fs::create_dir_all(theirs.parent().expect("mods dir")).expect("mods dir");
        fs::write(&theirs, b"their own GM panel").expect("theirs");
        let config = bench.path(PATCH_CONFIG);
        patch_config::set_chainload_in_file(&config, patch_config::GM_OVERLAY, Change::Add)
            .expect("their entry");
        let mut plan = bench.open_shen_plan();
        plan.mods.add_gm_overlay(panel.clone());
        plan.mods.kept_gm_overlay = Some(panel);
        let mut files = LaunchFiles::default();

        bench.stage(&plan, &mut files);

        assert_eq!(bench.astrolabe(), CLIENT, "patched");
        assert_eq!(fs::read(&theirs).expect("theirs"), b"their own GM panel");

        bench.settle(&mut files);

        assert_eq!(
            fs::read(&theirs).expect("theirs"),
            b"their own GM panel",
            "kept"
        );
        let text = fs::read_to_string(&config).expect("config");
        assert!(
            text.contains(patch_config::GM_OVERLAY),
            "their entry kept: {text}"
        );
        assert!(files.is_clean(), "record cleared: {files:?}");
    }

    #[test]
    fn the_installers_gm_panel_keeps_ours_out() {
        let bench = Bench::new();
        let panel = bench.client.with_file_name("gm_overlay.dll");
        fs::write(&panel, b"the GM panel").expect("panel");
        let installers = bench.path(open_shen_install::gm::ENTRY);
        fs::create_dir_all(installers.parent().expect("mods dir")).expect("mods dir");
        fs::write(&installers, b"the installer's GM panel").expect("installer's");
        let mut plan = bench.open_shen_plan();
        plan.mods.add_gm_overlay(panel);
        let mut files = LaunchFiles::default();

        bench.stage(&plan, &mut files);

        assert_eq!(bench.astrolabe(), CLIENT, "patched");
        assert!(
            !bench.path(patch_config::GM_OVERLAY).exists(),
            "ours left out"
        );
        let config = fs::read_to_string(bench.path(PATCH_CONFIG)).unwrap_or_default();
        assert!(!config.contains("gm_overlay"), "{config}");

        bench.settle(&mut files);

        assert!(installers.exists(), "installer's kept");
        assert!(files.is_clean(), "record cleared: {files:?}");
    }

    #[test]
    fn an_unrecorded_gm_panel_matching_the_kept_one_goes_with_its_entry_switch_on_or_off() {
        for switched_on in [false, true] {
            let bench = Bench::new();
            let kept = bench.client.with_file_name("gm_overlay.dll");
            fs::write(&kept, b"the GM panel").expect("kept");
            let lost = bench.path(patch_config::GM_OVERLAY);
            fs::create_dir_all(lost.parent().expect("mods dir")).expect("mods dir");
            fs::write(&lost, b"the GM panel").expect("a lost record's panel");
            let config = bench.path(PATCH_CONFIG);
            patch_config::set_chainload_in_file(&config, patch_config::GM_OVERLAY, Change::Add)
                .expect("a lost record's entry");
            let mut plan = bench.open_shen_plan();
            if switched_on {
                plan.mods.add_gm_overlay(kept.clone());
            }
            plan.mods.kept_gm_overlay = Some(kept);
            let mut files = LaunchFiles::default();

            bench.stage(&plan, &mut files);

            assert_eq!(lost.exists(), switched_on, "placed again only when on");
            let text = fs::read_to_string(&config).expect("config");
            assert_eq!(
                text.contains(patch_config::GM_OVERLAY),
                switched_on,
                "listed only when on: {text}"
            );

            bench.settle(&mut files);

            bench.assert_vanilla();
            let text = fs::read_to_string(&config).unwrap_or_default();
            assert!(!text.contains("gm_overlay"), "on {switched_on}: {text}");
        }
    }
}
